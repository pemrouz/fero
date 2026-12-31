//! The executive: the clock, the chaos, the order of steps and the trace.
//!
//! One tick, in this order:
//! 1. maybe crash one server for a while;
//! 2. maybe cut one server's links for a while;
//! 3. restart each server whose time down has ended;
//! 4. hand over each message that is due, in the order it was sent;
//! 5. one draw that nothing reads;
//! 6. tick each live server;
//! 7. tick each client, in a world that has clients;
//! 8. in a world whose starts run outside, give a turn to each live server
//!    whose main thread a step woke ([`World::woken`]).
//!
//! Every choice comes from the seed. Every step is hashed into the trace:
//! first the event, then what the world did because of it, then the fate of
//! each message it sent.
//!
//! A world may also have **clients**: endpoints of the fake network after the
//! servers. Chaos never crashes or cuts a client. A message to or from a
//! client is lost by a chance of its own. A world with no clients runs exactly
//! as before: none of this draws from the seed or enters the trace.
//!
//! A world may plan **changes to its machines** ([`World::changes`], spec/HEAL.md
//! 5.1): a late first start, and a kill for good. They draw nothing.
//!
//! A scripted run, or a world's own trigger, can act at once between ticks:
//! [`Exec::crash_now`], [`Exec::cut_now`], [`Exec::cut_peers_now`],
//! [`Exec::restart_now`] and [`Exec::heal`]. None of them draws from the
//! seed.
//!
//! A world may run some steps **outside**, in JavaScript, which Rust cannot
//! wait on in a WASM call. [`Exec::step`] runs the seed until the next such
//! step and says which; the caller runs it and calls again. A life's start
//! ([`Outside::Start`]) comes in a world that says its starts run outside
//! ([`World::starts_outside`]): after [`Exec::begin`], for each server, and
//! after each restart; such a world also gives each woken server its turn
//! ([`Outside::Turn`]). A world whose clients run outside
//! ([`World::clients_outside`]) stops after each message it hands a client
//! ([`Outside::Deliver`]) and after each client's tick
//! ([`Outside::ClientTick`]). [`Exec::tick`] runs the same code for a world
//! with no outside step (the server's design, 2.1).

use crate::net::{Envelope, Net, MAX_DELAY};
use crate::num::ix;
use crate::rng::Rng;
use crate::trace::Trace;
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// The shape of the chaos. Chances are parts per 1,000 per tick.
#[derive(Clone, Copy, Debug)]
pub struct Chaos {
    /// How many ticks a seed runs, from `begin`. [`Exec::step`] reads it as
    /// the tick at which `End` comes, so a new chaos with a later one lets
    /// the run go on.
    pub ticks: u32,
    pub crash_per_1000: u32,
    /// A crash lasts `crash_min` to `crash_min + crash_span - 1` ticks.
    pub crash_min: u32,
    pub crash_span: u32,
    pub cut_per_1000: u32,
    pub cut_min: u32,
    pub cut_span: u32,
    /// The chance that one message between two servers is lost.
    pub loss_per_1000: u32,
    /// The chance that one message to or from a client is lost. Drawn only
    /// for such a message, so a world with no clients never draws it.
    pub client_loss_per_1000: u32,
    /// A message takes `delay_min` to `delay_min + delay_span - 1` ticks.
    pub delay_min: u32,
    pub delay_span: u32,
}

impl Chaos {
    /// No crash, no cut, no loss, one tick of delay. For a short scripted
    /// scenario.
    pub const CALM: Chaos = Chaos {
        ticks: 0,
        crash_per_1000: 0,
        crash_min: 1,
        crash_span: 1,
        cut_per_1000: 0,
        cut_min: 1,
        cut_span: 1,
        loss_per_1000: 0,
        client_loss_per_1000: 0,
        delay_min: 1,
        delay_span: 1,
    };
}

/// A change a seed plans to a world's machines: a first start in phase 3 of
/// tick `at`, down until then, or a kill for good in phase 1 of tick `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Start { at: u32, server: u32 },
    Kill { at: u32, server: u32 },
}

/// A message a world wants sent.
#[derive(Debug)]
struct Outgoing<M> {
    from: u32,
    to: u32,
    digest: u64,
    msg: M,
}

/// What a world writes to while it handles one event.
#[derive(Debug)]
pub struct Out<'a, M> {
    /// The trace. The world hashes its effects here, in a fixed order.
    pub trace: &'a mut Trace,
    /// The tick that is running. Between ticks, the tick about to run.
    pub now: u32,
    outbox: &'a mut Vec<Outgoing<M>>,
    events: &'a mut u64,
}

impl<M> Out<'_, M> {
    /// Sends a message to another endpoint. `digest` is the hash of its
    /// bytes.
    pub fn send(&mut self, from: u32, to: u32, digest: u64, msg: M) {
        self.outbox.push(Outgoing { from, to, digest, msg });
    }

    /// Counts one event: one call into one replica.
    pub fn event(&mut self) {
        *self.events += 1;
    }
}

/// A step [`Exec::step`] stops for, run outside Rust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// A life of `server` starts: its app code runs. A step after `begin`
    /// and after each restart.
    Start { server: u32 },
    /// The main thread of `server` takes its turn: a step woke it since
    /// its last turn (phase 8).
    Turn { server: u32 },
    /// A message reached `client`, whose code runs outside: the world has
    /// filed it (phase 4).
    Deliver { client: u32 },
    /// `client` has ticked, and its code runs outside (phase 7).
    ClientTick { client: u32 },
    /// The run has ticked the chaos's `ticks`. Call [`Exec::end`] for its
    /// outcome.
    End,
}

/// What each simulated server runs.
pub trait World {
    /// A message between two servers. It never leaves the simulator.
    type Msg;

    /// How many servers there are. They are endpoints `0..servers()`.
    fn servers(&self) -> u32;
    /// How many clients there are. They are endpoints `servers()` up. A
    /// world has none unless it says so.
    fn clients(&self) -> u32 {
        0
    }
    /// True if a life's start runs outside Rust: [`Exec::step`] stops with
    /// [`Outside::Start`] after `begin` and after each restart, and
    /// [`Exec::tick`] and [`Exec::run`] refuse the world. Read at
    /// [`Exec::new`] and at each `begin`. False unless a world says so.
    fn starts_outside(&self) -> bool {
        false
    }
    /// True if a client's code runs outside Rust: [`Exec::step`] stops with
    /// [`Outside::Deliver`] after each message it hands a client, and with
    /// [`Outside::ClientTick`] after each client's tick, and the loops that
    /// refuse a world whose starts run outside refuse this one too. Read at
    /// [`Exec::new`] and at each `begin`. False unless a world says so.
    fn clients_outside(&self) -> bool {
        false
    }
    /// In a world whose starts run outside, asked in phase 8 of each tick
    /// for each live server: whether a step woke its main thread since the
    /// world was last asked. True gives the server a turn
    /// ([`Outside::Turn`]). False unless a world says so.
    fn woken(&mut self, server: u32) -> bool {
        let _ = server;
        false
    }
    /// A message the network could not deliver, its receiver down or its
    /// path cut, and one the chaos lost unless the world takes [`World::lost`].
    /// Dropped unless a world says otherwise. It draws nothing and adds
    /// nothing to the trace.
    fn dropped(&mut self, from: u32, to: u32, msg: Self::Msg) {
        let _ = (from, to, msg);
    }
    /// A message the chaos lost as it was sent, for a world that tells such
    /// a loss from a message the network could not deliver (the full-stack
    /// world's member links send it again). [`World::dropped`] unless a
    /// world says otherwise. It draws nothing and adds nothing to the trace.
    fn lost(&mut self, from: u32, to: u32, msg: Self::Msg) {
        self.dropped(from, to, msg);
    }
    /// A server's links are cut until the tick `until`, all of them or, for
    /// `peers`, those to other servers: by the chaos, [`Exec::cut_now`] or
    /// [`Exec::cut_peers_now`]. An `until` at or before `now` ends a cut.
    /// Nothing unless a world says otherwise.
    fn cut(&mut self, server: u32, now: u32, until: u32, peers: bool) {
        let _ = (server, now, until, peers);
    }
    /// This seed's changes to its machines, asked after [`World::reset`].
    fn changes(&self) -> Vec<Change> {
        Vec::new()
    }
    /// The machine a kill planned for `server` takes, at its tick:
    /// `server`, unless a world says otherwise.
    fn kill_of(&self, server: u32) -> u32 {
        server
    }
    /// A server the world itself takes down in phase 1 of tick `now`, and
    /// the tick it is down until, asked until it gives none; one that is
    /// down already stays so till then. None unless a world says otherwise.
    fn falls(&mut self, now: u32) -> Option<(u32, u32)> {
        let _ = now;
        None
    }
    /// A machine killed for good, after its crash if it was up.
    fn gone(&mut self, _server: u32) {}
    /// Back to the first state, for this seed.
    fn reset(&mut self, seed: u64);
    /// One tick of the clock on one live server.
    fn tick(&mut self, server: u32, out: &mut Out<'_, Self::Msg>);
    /// One tick of the clock on one client. `client` is its endpoint. Only a
    /// world with clients is asked.
    fn tick_client(&mut self, client: u32, out: &mut Out<'_, Self::Msg>) {
        let _ = (client, out);
    }
    /// A message arrives at a live server, or at a client.
    fn deliver(&mut self, from: u32, to: u32, msg: Self::Msg, out: &mut Out<'_, Self::Msg>);
    /// The server stops. It keeps only what it persisted.
    fn crash(&mut self, server: u32);
    /// The server starts again from what it persisted.
    fn restart(&mut self, server: u32, out: &mut Out<'_, Self::Msg>);
    /// Hashes the final state of every replica.
    fn dump(&self, trace: &mut Trace);
}

/// The result of one run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Calls into replicas: ticks, messages, restarts.
    pub events: u64,
    /// The trace hash.
    pub hash: u64,
}

// The executive's own trace tags. A world uses tags from 0x20 up.
const T_SEED: u8 = 0x01;
const T_TICK: u8 = 0x02;
const T_CRASH: u8 = 0x03;
const T_CUT: u8 = 0x04;
const T_RESTART: u8 = 0x05;
const T_DELIVER: u8 = 0x06;
const T_UNDELIVERED: u8 = 0x07;
const T_SEND: u8 = 0x08;
const T_SERVER_TICK: u8 = 0x0a;
const T_END: u8 = 0x0b;
const T_CLIENT_TICK: u8 = 0x0c;
const T_CUT_PEERS: u8 = 0x0d;
const T_START: u8 = 0x0e;
const T_TURN: u8 = 0x0f;
const T_KILL: u8 = 0x10;

/// Where a run stands between two calls of [`Exec::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// Between ticks.
    Between,
    /// In phase 3 of the tick that is running, about to look at server
    /// `next`.
    Restarts { next: u32 },
    /// In phase 4, with the messages still to hand over in `due`, the next
    /// one last.
    Messages,
    /// In phase 7, about to tick the client at endpoint `next`.
    Clients { next: u32 },
    /// In phase 8, about to look at server `next`.
    Turns { next: u32 },
}

/// The executive around one world.
#[derive(Debug)]
pub struct Exec<W: World> {
    world: W,
    chaos: Chaos,
    rng: Rng,
    net: Net<W::Msg>,
    trace: Trace,
    events: u64,
    now: u32,
    alive: Vec<bool>,
    down_until: Vec<u32>,
    /// The machines killed for good, and this seed's kills: tick, server.
    gone: Vec<bool>,
    kills: Vec<(u32, u32)>,
    outbox: Vec<Outgoing<W::Msg>>,
    due: Vec<Envelope<W::Msg>>,
    /// The world's answer to [`World::starts_outside`].
    outside: bool,
    /// The world's answer to [`World::clients_outside`].
    clients_out: bool,
    /// Where the run stands.
    at: At,
    /// The starts not yet given, in the order they came.
    starts: VecDeque<u32>,
}

impl<W: World> Exec<W> {
    #[must_use]
    pub fn new(world: W) -> Exec<W> {
        let n = world.servers();
        let k = world.clients();
        let outside = world.starts_outside();
        let clients_out = world.clients_outside();
        Exec {
            world,
            chaos: Chaos::CALM,
            rng: Rng::new(0),
            net: Net::new(n, k),
            trace: Trace::new(),
            events: 0,
            now: 0,
            // Clients are never down, so they are alive for good.
            alive: vec![true; ix(n + k)],
            down_until: vec![0; ix(n + k)],
            gone: vec![false; ix(n + k)],
            kills: Vec::new(),
            outbox: Vec::new(),
            due: Vec::new(),
            outside,
            clients_out,
            at: At::Between,
            starts: VecDeque::new(),
        }
    }

    #[must_use]
    pub fn world(&self) -> &W {
        &self.world
    }

    pub fn world_mut(&mut self) -> &mut W {
        &mut self.world
    }

    /// Between ticks, the tick about to run; between two steps inside a
    /// tick, the tick that is running.
    #[must_use]
    pub fn now(&self) -> u32 {
        self.now
    }

    /// The trace hash so far, for tests that compare two runs tick by tick.
    #[cfg(test)]
    pub(crate) fn trace_value(&self) -> u64 {
        self.trace.value()
    }

    /// True while the server is up.
    #[must_use]
    pub fn is_up(&self, server: u32) -> bool {
        self.alive[ix(server)]
    }

    /// True while the endpoint's links are cut, by a plain cut or, for a
    /// server, by a peers cut.
    #[must_use]
    pub fn is_cut(&self, endpoint: u32) -> bool {
        self.net.is_cut(endpoint, self.now) || self.net.is_peers_cut(endpoint, self.now)
    }

    /// The chaos in force.
    #[must_use]
    pub fn chaos(&self) -> Chaos {
        self.chaos
    }

    fn check(chaos: Chaos) {
        assert!(chaos.delay_min >= 1 && chaos.delay_min + chaos.delay_span - 1 <= MAX_DELAY, "delay out of range");
    }

    /// Resets everything in place and starts a run of `seed`.
    pub fn begin(&mut self, seed: u64, chaos: Chaos) {
        Exec::<W>::check(chaos);
        self.chaos = chaos;
        self.rng = Rng::new(seed);
        self.net.reset();
        self.trace = Trace::new();
        self.events = 0;
        self.now = 0;
        self.alive.fill(true);
        self.down_until.fill(0);
        self.gone.fill(false);
        self.outbox.clear();
        self.due.clear();
        self.at = At::Between;
        self.starts.clear();
        self.world.reset(seed);
        self.kills.clear();
        for c in self.world.changes() {
            match c {
                Change::Start { at, server } => (self.alive[ix(server)], self.down_until[ix(server)]) = (false, at),
                Change::Kill { at, server } => self.kills.push((at, server)),
            }
        }
        self.outside = self.world.starts_outside();
        self.clients_out = self.world.clients_outside();
        self.trace.u8(T_SEED);
        self.trace.varint(seed);
        if self.outside {
            let alive = &self.alive;
            self.starts.extend((0..self.world.servers()).filter(|&s| alive[ix(s)]));
        }
    }

    /// Runs the seed until a step outside Rust, and says which. A start not
    /// yet given comes first, and puts its tag and server into the trace.
    /// The end is looked for only between ticks: `End` comes when the tick
    /// about to run has reached the chaos's `ticks`. It puts nothing into
    /// the trace, and comes again at each call after, unless a restart or a
    /// new chaos came between.
    pub fn step(&mut self) -> Outside {
        loop {
            if let Some(server) = self.starts.pop_front() {
                self.trace.u8(T_START);
                self.trace.varint(u64::from(server));
                return Outside::Start { server };
            }
            if self.at == At::Between && self.now >= self.chaos.ticks {
                return Outside::End;
            }
            if let Some(o) = self.advance() {
                return o;
            }
        }
    }

    /// Runs the tick from where it stands to the next stop: a phase's end,
    /// or a step outside, which it gives.
    fn advance(&mut self) -> Option<Outside> {
        match self.at {
            At::Between => {
                self.open_tick();
                None
            }
            At::Restarts { next } => {
                self.restarts(next);
                None
            }
            At::Messages => self.messages(),
            At::Clients { next } => self.clients(next),
            At::Turns { next } => self.turns(next),
        }
    }

    /// Steps until the end, in a world with no outside step: today's loop.
    pub fn run(&mut self) {
        self.refuse_outside("run");
        while self.step() != Outside::End {}
    }

    /// Runs one tick, in a world with no outside step.
    pub fn tick(&mut self) {
        self.refuse_outside("tick");
        self.open_tick();
        while self.at != At::Between {
            let none = self.advance();
            debug_assert!(none.is_none(), "a world with no outside step stopped for one");
        }
    }

    /// Only [`Exec::step`] drives a world whose starts run outside: the
    /// other loops would run it with no app code.
    fn refuse_outside(&self, by: &str) {
        assert!(!self.outside, "a world whose starts run outside runs by `Exec::step`, not `Exec::{by}`");
        assert!(!self.clients_out, "a world whose clients run outside runs by `Exec::step`, not `Exec::{by}`");
    }

    /// Phases 1 and 2 of a tick: maybe a crash, maybe a cut.
    fn open_tick(&mut self) {
        let n = self.world.servers();
        let now = self.now;
        let c = self.chaos;
        self.trace.u8(T_TICK);
        self.trace.varint(u64::from(now));
        let due: Vec<u32> = self.kills.iter().filter(|k| k.0 == now).map(|k| self.world.kill_of(k.1)).collect();
        for server in due {
            self.kill(server);
        }

        while let Some((s, until)) = self.world.falls(now) {
            if !self.crash_now(s, until) && !self.gone[ix(s)] {
                self.down_until[ix(s)] = until.max(self.down_until[ix(s)]);
            }
        }
        if self.rng.chance(c.crash_per_1000) {
            let s = self.rng.below(n);
            let until = now + c.crash_min + self.rng.below(c.crash_span);
            let _ = self.crash_now(s, until);
        }
        if self.rng.chance(c.cut_per_1000) {
            let s = self.rng.below(n);
            let until = now + c.cut_min + self.rng.below(c.cut_span);
            self.cut_now(s, until);
        }
        self.at = At::Restarts { next: 0 };
    }

    /// Phase 3 from server `from`: restarts each server whose time down has
    /// ended. In a world whose starts run outside, it stops after each
    /// restart, with its start to give; else it takes the messages due and
    /// moves to phase 4.
    fn restarts(&mut self, from: u32) {
        let now = self.now;
        for s in from..self.world.servers() {
            if self.down_until[ix(s)] == now && self.restart_now(s) && self.outside {
                self.at = At::Restarts { next: s + 1 };
                return;
            }
        }
        let mut due = core::mem::take(&mut self.due);
        self.net.take_due(now, &mut due);
        // Handed over from the back, so in the order they were sent.
        due.reverse();
        self.due = due;
        self.at = At::Messages;
    }

    /// Phases 4 to 6 of a tick: the messages, the idle draw, the servers'
    /// ticks. In a world whose clients run outside, phase 4 stops after each
    /// message it hands a client.
    fn messages(&mut self) -> Option<Outside> {
        let n = self.world.servers();
        let now = self.now;
        while let Some(e) = self.due.pop() {
            let open = self.alive[ix(e.to)] && self.net.is_open(e.from, e.to, now);
            self.trace.u8(if open { T_DELIVER } else { T_UNDELIVERED });
            self.trace.varint(u64::from(e.from));
            self.trace.varint(u64::from(e.to));
            self.trace.u64(e.digest);
            if open {
                let (from, to) = (e.from, e.to);
                self.act(|w, out| w.deliver(from, to, e.msg, out));
                if self.clients_out && to >= n {
                    return Some(Outside::Deliver { client: to });
                }
            } else {
                self.world.dropped(e.from, e.to, e.msg);
            }
        }

        // A write by the executive was drawn here. The draw stays: every
        // later choice of a seed, and so every kept trace, hangs on it.
        let _ = self.rng.next_u64();
        for s in 0..n {
            if self.alive[ix(s)] {
                self.trace.u8(T_SERVER_TICK);
                self.trace.varint(u64::from(s));
                self.act(|w, out| w.tick(s, out));
            }
        }
        self.at = At::Clients { next: n };
        None
    }

    /// Phase 7 from the client at endpoint `from`. In a world whose clients
    /// run outside, it stops after each client's tick.
    fn clients(&mut self, from: u32) -> Option<Outside> {
        let end = self.world.servers() + self.world.clients();
        for client in from..end {
            self.trace.u8(T_CLIENT_TICK);
            self.trace.varint(u64::from(client));
            self.act(|w, out| w.tick_client(client, out));
            if self.clients_out {
                self.at = At::Clients { next: client + 1 };
                return Some(Outside::ClientTick { client });
            }
        }
        if self.outside {
            self.at = At::Turns { next: 0 };
        } else {
            self.close_tick();
        }
        None
    }

    /// Phase 8 from server `from`: a turn for each live server the world
    /// says a step woke. Only a world whose starts run outside has it.
    fn turns(&mut self, from: u32) -> Option<Outside> {
        for s in from..self.world.servers() {
            if self.alive[ix(s)] && self.world.woken(s) {
                self.trace.u8(T_TURN);
                self.trace.varint(u64::from(s));
                self.at = At::Turns { next: s + 1 };
                return Some(Outside::Turn { server: s });
            }
        }
        self.close_tick();
        None
    }

    /// The tick's end: the clock moves on.
    fn close_tick(&mut self) {
        self.now += 1;
        self.at = At::Between;
    }

    /// Crashes a server at once, until the tick `until`, as the chaos does
    /// with a crash it draws. A tick already past, or the tick
    /// that is running once its phase 3 has looked at the server, means it
    /// stays down until [`Exec::restart_now`]. A start not yet given for
    /// the server is taken back. Returns false if it was down.
    pub fn crash_now(&mut self, server: u32, until: u32) -> bool {
        assert!(server < self.world.servers(), "only a server crashes");
        if !self.alive[ix(server)] {
            return false;
        }
        self.alive[ix(server)] = false;
        self.down_until[ix(server)] = until;
        self.trace.u8(T_CRASH);
        self.trace.varint(u64::from(server));
        self.trace.varint(u64::from(until));
        self.world.crash(server);
        // The life a start not yet given was for is gone.
        self.starts.retain(|&s| s != server);
        true
    }

    /// Cuts every link of a server at once, until the tick `until`, as the
    /// chaos does with a cut it draws. A tick not after now ends a cut.
    pub fn cut_now(&mut self, server: u32, until: u32) {
        assert!(server < self.world.servers(), "only a server is cut");
        self.net.cut(server, until);
        self.trace.u8(T_CUT);
        self.trace.varint(u64::from(server));
        self.trace.varint(u64::from(until));
        self.world.cut(server, self.now, until, false);
    }

    /// Cuts a server's links to other servers at once, until the tick
    /// `until`. Its links to clients stay open. A tick not after now ends a
    /// peers cut.
    pub fn cut_peers_now(&mut self, server: u32, until: u32) {
        assert!(server < self.world.servers(), "only a server is cut");
        self.net.cut_peers(server, until);
        self.trace.u8(T_CUT_PEERS);
        self.trace.varint(u64::from(server));
        self.trace.varint(u64::from(until));
        self.world.cut(server, self.now, until, true);
    }

    /// Kills a server for good: crashed if up, never restarted, not by heal.
    fn kill(&mut self, server: u32) {
        self.trace.u8(T_KILL);
        self.trace.varint(u64::from(server));
        let _ = self.crash_now(server, u32::MAX);
        self.gone[ix(server)] = true;
        self.world.gone(server);
    }

    /// Restarts a server that is down, at once, as phase 3 does at the end
    /// of a crash. In a world whose starts run outside, the next
    /// [`Exec::step`] gives its start first. Returns false if it was up or
    /// is gone for good.
    pub fn restart_now(&mut self, server: u32) -> bool {
        assert!(server < self.world.servers(), "only a server restarts");
        if self.alive[ix(server)] || self.gone[ix(server)] {
            return false;
        }
        self.alive[ix(server)] = true;
        self.trace.u8(T_RESTART);
        self.trace.varint(u64::from(server));
        self.act(|w, out| w.restart(server, out));
        if self.outside {
            self.starts.push_back(server);
        }
        true
    }

    /// Ends every cut and restarts every server that is down, at once. For
    /// the end of a run that must settle.
    pub fn heal(&mut self) {
        let now = self.now;
        for s in 0..self.world.servers() {
            if self.net.is_cut(s, now) {
                self.cut_now(s, now);
            }
            if self.net.is_peers_cut(s, now) {
                self.cut_peers_now(s, now);
            }
            let _ = self.restart_now(s);
        }
    }

    /// Changes the chaos at once: between ticks, from the next tick on;
    /// between two steps inside a tick, for the rest of that tick too. A
    /// message already on its way keeps its delay.
    pub fn set_chaos(&mut self, chaos: Chaos) {
        Exec::<W>::check(chaos);
        self.chaos = chaos;
    }

    /// Runs one step of the world outside the tick's own order, then sends
    /// what it sent. A scripted scenario uses this for its client writes.
    pub fn act<R>(&mut self, f: impl FnOnce(&mut W, &mut Out<'_, W::Msg>) -> R) -> R {
        let mut out = Out { trace: &mut self.trace, now: self.now, outbox: &mut self.outbox, events: &mut self.events };
        let r = f(&mut self.world, &mut out);
        self.flush();
        r
    }

    /// Decides the fate of each message the last step sent: lost, or late by
    /// how many ticks. A message to or from a client is lost by the clients'
    /// chance; there is no such message in a world with no clients.
    fn flush(&mut self) {
        let c = self.chaos;
        let n = self.world.servers();
        let ends = n + self.world.clients();
        let mut outbox = core::mem::take(&mut self.outbox);
        for m in outbox.drain(..) {
            assert!(m.from < ends && m.to < ends, "a message between {} and {}, not two endpoints", m.from, m.to);
            let chance = if m.from >= n || m.to >= n { c.client_loss_per_1000 } else { c.loss_per_1000 };
            let lost = self.rng.chance(chance);
            let delay = if lost { 0 } else { c.delay_min + self.rng.below(c.delay_span) };
            self.trace.u8(T_SEND);
            self.trace.varint(u64::from(m.from));
            self.trace.varint(u64::from(m.to));
            self.trace.u64(m.digest);
            self.trace.varint(u64::from(delay));
            if lost {
                self.world.lost(m.from, m.to, m.msg);
            } else {
                self.net.send(self.now, delay, Envelope { from: m.from, to: m.to, digest: m.digest, msg: m.msg });
            }
        }
        self.outbox = outbox;
    }

    /// Ends the run: hashes the final state of every replica.
    pub fn end(&mut self) -> Outcome {
        self.trace.u8(T_END);
        self.trace.varint(self.net.in_flight());
        for s in 0..self.world.servers() {
            self.trace.u8(u8::from(self.alive[ix(s)]));
        }
        self.world.dump(&mut self.trace);
        Outcome { events: self.events, hash: self.trace.value() }
    }
}

#[cfg(test)]
mod tests;
