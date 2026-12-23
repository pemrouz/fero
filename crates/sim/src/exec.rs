//! The executive: the clock, the chaos, the order of steps and the trace.
//!
//! One tick, in this order:
//! 1. maybe crash one server for a while;
//! 2. maybe cut one server's links for a while;
//! 3. restart each server whose time down has ended;
//! 4. hand over each message that is due, in the order it was sent;
//! 5. maybe one client write;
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
    /// The chance of a client write in a tick.
    pub write_per_1000: u32,
}

impl Chaos {
    /// Every fault at once, for this file's tests: 130 ticks; 2 % to
    /// crash a server for 3 to 12 ticks; 2 % to cut a server's links for 5 to
    /// 14 ticks; 5 % loss; 1 to 3 ticks of delay; a write in 60 % of ticks.
    pub const STORM: Chaos = Chaos {
        ticks: 130,
        crash_per_1000: 20,
        crash_min: 3,
        crash_span: 10,
        cut_per_1000: 20,
        cut_min: 5,
        cut_span: 10,
        loss_per_1000: 50,
        client_loss_per_1000: 0,
        delay_min: 1,
        delay_span: 3,
        write_per_1000: 600,
    };

    /// No crash, no cut, no loss, one tick of delay, no client. For a short
    /// scripted scenario.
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
        write_per_1000: 0,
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
    /// [`Exec::tick`], [`Exec::run`] and [`Exec::run_seed`] refuse the
    /// world. Read at [`Exec::new`] and at each
    /// `begin`. False unless a world says so.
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
    /// One client write. The world draws what and where from `rng`.
    fn client(&mut self, rng: &mut Rng, out: &mut Out<'_, Self::Msg>);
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
    /// Calls into replicas: ticks, messages, client writes, restarts.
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
const T_CLIENT: u8 = 0x09;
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
        let due: Vec<u32> = self.kills.iter().filter(|k| k.0 == now).map(|k| k.1).collect();
        for server in due {
            self.kill(server);
        }

        if self.rng.chance(c.crash_per_1000) {
            let s = self.rng.below(n);
            let until = now + c.crash_min + self.rng.below(c.crash_span);
            if self.alive[ix(s)] {
                self.alive[ix(s)] = false;
                self.down_until[ix(s)] = until;
                self.trace.u8(T_CRASH);
                self.trace.varint(u64::from(s));
                self.trace.varint(u64::from(until));
                self.world.crash(s);
            }
        }
        if self.rng.chance(c.cut_per_1000) {
            let s = self.rng.below(n);
            let until = now + c.cut_min + self.rng.below(c.cut_span);
            self.net.cut(s, until);
            self.trace.u8(T_CUT);
            self.trace.varint(u64::from(s));
            self.trace.varint(u64::from(until));
            self.world.cut(s, now, until, false);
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
            if !self.alive[ix(s)] && !self.gone[ix(s)] && self.down_until[ix(s)] == now {
                self.alive[ix(s)] = true;
                self.trace.u8(T_RESTART);
                self.trace.varint(u64::from(s));
                self.act(|w, out| w.restart(s, out));
                if self.outside {
                    self.starts.push_back(s);
                    self.at = At::Restarts { next: s + 1 };
                    return;
                }
            }
        }
        let mut due = core::mem::take(&mut self.due);
        self.net.take_due(now, &mut due);
        // Handed over from the back, so in the order they were sent.
        due.reverse();
        self.due = due;
        self.at = At::Messages;
    }

    /// Phases 4 to 6 of a tick: the messages, a client write, the servers'
    /// ticks. In a world whose clients run outside, phase 4 stops after each
    /// message it hands a client.
    fn messages(&mut self) -> Option<Outside> {
        let n = self.world.servers();
        let now = self.now;
        let c = self.chaos;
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

        if self.rng.chance(c.write_per_1000) {
            self.trace.u8(T_CLIENT);
            let mut out = Out { trace: &mut self.trace, now, outbox: &mut self.outbox, events: &mut self.events };
            self.world.client(&mut self.rng, &mut out);
            self.flush();
        }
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

    /// Crashes a server at once, until the tick `until`. The same effect and
    /// trace as a crash the chaos draws. A tick already past, or the tick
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

    /// Cuts every link of a server at once, until the tick `until`. The same
    /// effect and trace as a cut the chaos draws. A tick not after now ends a
    /// cut.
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

    /// Restarts a server that is down, at once. The same effect and trace as
    /// a restart at the end of a crash; in a world whose starts run outside,
    /// the next [`Exec::step`] gives its start first. Returns false if it was
    /// up or is gone for good.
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

    /// Runs one seed whole, in a world with no outside step.
    pub fn run_seed(&mut self, seed: u64, chaos: Chaos) -> Outcome {
        self.begin(seed, chaos);
        self.refuse_outside("run_seed");
        self.run();
        self.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    /// Two servers and one client (endpoint 2). Each tick, server 0 sends to
    /// server 1 and to the client, and the client sends to server 0. As the
    /// toy outside step, its starts may run outside: each life then says
    /// hello to the other server ([`Tiny::hello`]).
    #[derive(Debug, Default)]
    struct Tiny {
        got: BTreeMap<(u32, u32), u32>,
        ticks: Vec<(u32, u32)>,
        crashed: Vec<u32>,
        restarted: Vec<u32>,
        outside: bool,
        /// Whether the client's code runs outside.
        clients_out: bool,
        /// The servers a delivery woke since phase 8 last asked.
        woke: Vec<u32>,
        /// Messages sent, and those the executive dropped.
        sent: u64,
        dropped: u64,
        /// Each cut the world was told of: server, now, until, peers.
        cuts: Vec<(u32, u32, u32, bool)>,
        log: Vec<Ev>,
        changes: Vec<Change>,
    }

    /// What the toy saw, in order.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Ev {
        /// A server restarted.
        Restart(u32),
        /// A life's app code ran, at this tick.
        Start(u32, u32),
        /// A message from, to.
        Deliver(u32, u32),
        /// An endpoint ticked, at this tick.
        Tick(u32, u32),
    }

    impl Tiny {
        fn outside() -> Tiny {
            Tiny { outside: true, ..Tiny::default() }
        }

        /// The app code of a life of `server`: hello to the other server.
        fn hello(&mut self, server: u32, out: &mut Out<'_, u32>) {
            self.log.push(Ev::Start(server, out.now));
            out.send(server, 1 - server, 4, 0);
            self.sent += 1;
        }

        fn clients_out() -> Tiny {
            Tiny { clients_out: true, ..Tiny::default() }
        }
    }

    impl World for Tiny {
        type Msg = u32;
        fn servers(&self) -> u32 {
            2
        }
        fn clients(&self) -> u32 {
            1
        }
        fn starts_outside(&self) -> bool {
            self.outside
        }
        fn clients_outside(&self) -> bool {
            self.clients_out
        }
        fn woken(&mut self, server: u32) -> bool {
            let was = self.woke.contains(&server);
            self.woke.retain(|&s| s != server);
            was
        }
        fn dropped(&mut self, _from: u32, _to: u32, _msg: u32) {
            self.dropped += 1;
        }
        fn cut(&mut self, server: u32, now: u32, until: u32, peers: bool) {
            self.cuts.push((server, now, until, peers));
        }
        fn changes(&self) -> Vec<Change> {
            self.changes.clone()
        }
        fn reset(&mut self, _seed: u64) {
            let changes = core::mem::take(&mut self.changes);
            *self = Tiny { outside: self.outside, clients_out: self.clients_out, changes, ..Tiny::default() };
        }
        fn tick(&mut self, server: u32, out: &mut Out<'_, u32>) {
            assert!(out.now < 100_000, "the run did not end by tick 100,000");
            self.ticks.push((server, out.now));
            self.log.push(Ev::Tick(server, out.now));
            if server == 0 {
                out.send(0, 1, 1, 0);
                out.send(0, 2, 2, 0);
                self.sent += 2;
            }
        }
        fn tick_client(&mut self, client: u32, out: &mut Out<'_, u32>) {
            assert!(out.now < 100_000, "the run did not end by tick 100,000");
            self.ticks.push((client, out.now));
            self.log.push(Ev::Tick(client, out.now));
            out.send(client, 0, 3, 0);
            self.sent += 1;
        }
        fn deliver(&mut self, from: u32, to: u32, _msg: u32, _out: &mut Out<'_, u32>) {
            *self.got.entry((from, to)).or_insert(0) += 1;
            self.log.push(Ev::Deliver(from, to));
            // In a world whose clients run outside, a message from the
            // client wakes its server's main thread.
            if self.clients_out && from == 2 && !self.woke.contains(&to) {
                self.woke.push(to);
            }
        }
        fn client(&mut self, _rng: &mut Rng, _out: &mut Out<'_, u32>) {}
        fn crash(&mut self, server: u32) {
            self.crashed.push(server);
        }
        fn restart(&mut self, server: u32, _out: &mut Out<'_, u32>) {
            self.restarted.push(server);
            self.log.push(Ev::Restart(server));
        }
        fn dump(&self, _trace: &mut Trace) {}
    }

    fn got(e: &Exec<Tiny>, from: u32, to: u32) -> u32 {
        e.world().got.get(&(from, to)).copied().unwrap_or(0)
    }

    fn run(e: &mut Exec<Tiny>, ticks: u32) {
        for _ in 0..ticks {
            e.tick();
        }
    }

    #[test]
    fn clients_are_ticked_after_the_servers_and_told_the_tick() {
        let mut e = begun(Tiny::default(), Chaos::CALM);
        run(&mut e, 3);
        let want = [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1), (0, 2), (1, 2), (2, 2)];
        assert_eq!(e.world().ticks, want);
        // Sent in ticks 0 and 1, with one tick of delay.
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (2, 2, 2));
    }

    #[test]
    fn a_peers_cut_keeps_the_client_links() {
        let mut e = begun(Tiny::default(), Chaos::CALM);
        e.cut_peers_now(0, 100);
        run(&mut e, 5);
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (0, 4, 4));
        assert!(e.is_cut(0) && !e.is_cut(1));
    }

    #[test]
    fn a_plain_cut_blocks_the_client_links_too() {
        let mut e = begun(Tiny::default(), Chaos::CALM);
        e.cut_now(0, 100);
        run(&mut e, 5);
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (0, 0, 0));
    }

    #[test]
    fn heal_ends_the_cuts_and_restarts() {
        let mut e = begun(Tiny::default(), Chaos::CALM);
        e.cut_now(0, 100);
        e.cut_peers_now(1, 100);
        assert!(e.crash_now(1, u32::MAX));
        assert!(!e.crash_now(1, u32::MAX), "a server that is down does not crash again");
        run(&mut e, 3);
        assert!(!e.is_up(1));
        assert_eq!(e.world().crashed, [1]);
        e.heal();
        assert!(e.is_up(1) && !e.is_cut(0) && !e.is_cut(1));
        assert_eq!(e.world().restarted, [1]);
        assert!(!e.restart_now(1), "a server that is up does not restart");
        run(&mut e, 3);
        // The message sent in the cut's last tick arrives after it: a cut is
        // looked at when a message is due.
        assert_eq!(got(&e, 0, 1), 3);
    }

    #[test]
    fn a_crash_now_restarts_at_its_tick() {
        let mut e = begun(Tiny::default(), Chaos::CALM);
        assert!(e.crash_now(0, 2));
        run(&mut e, 3);
        assert_eq!(e.world().restarted, [0]);
        assert_eq!(e.world().ticks.iter().filter(|t| t.0 == 0).count(), 1, "server 0 ticks only in tick 2");
    }

    #[test]
    fn a_late_start_waits_for_its_tick_and_a_kill_is_for_good() {
        let changes = vec![Change::Start { at: 2, server: 1 }, Change::Kill { at: 3, server: 0 }];
        let mut e = begun(Tiny { changes, ..Tiny::outside() }, calm(5));
        assert_eq!(skip(&mut e), [0, 1]);
        let want = [(0, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2), (1, 3), (2, 3), (1, 4), (2, 4)];
        assert_eq!(e.world().ticks, want, "server 1 ticks from tick 2, server 0 to tick 2");
        assert_eq!((&e.world().crashed[..], &e.world().restarted[..]), (&[0][..], &[1][..]));
        e.heal();
        assert!(!e.is_up(0) && !e.restart_now(0) && !e.crash_now(0, u32::MAX));
    }

    #[test]
    fn each_loss_chance_is_drawn_for_its_own_links() {
        let mut c = Chaos::CALM;
        c.client_loss_per_1000 = 1000;
        let mut e = begun(Tiny::default(), c);
        run(&mut e, 5);
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (4, 0, 0));
        c.client_loss_per_1000 = 0;
        c.loss_per_1000 = 1000;
        e.begin(1, c);
        run(&mut e, 5);
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (0, 4, 4));
    }

    #[test]
    fn the_longest_delay_arrives() {
        let mut c = Chaos::CALM;
        c.delay_min = MAX_DELAY;
        let mut e = begun(Tiny::default(), c);
        run(&mut e, MAX_DELAY + 1);
        assert_eq!(got(&e, 0, 1), 1);
    }

    #[test]
    #[should_panic(expected = "delay out of range")]
    fn a_delay_past_the_ring_is_refused() {
        let mut c = Chaos::CALM;
        c.delay_span = MAX_DELAY + 1;
        Exec::new(Tiny::default()).set_chaos(c);
    }

    fn calm(ticks: u32) -> Chaos {
        Chaos { ticks, ..Chaos::CALM }
    }

    fn begun(w: Tiny, chaos: Chaos) -> Exec<Tiny> {
        let mut e = Exec::new(w);
        e.begin(1, chaos);
        e
    }

    /// Steps to the end, and at each start runs `app`. Returns the starts,
    /// in order. A run that does not end in 100,000 steps fails by name.
    fn drive_with(e: &mut Exec<Tiny>, mut app: impl FnMut(&mut Exec<Tiny>, u32)) -> Vec<u32> {
        let mut starts = Vec::new();
        for _ in 0..100_000 {
            match e.step() {
                Outside::Start { server } => {
                    starts.push(server);
                    app(e, server);
                }
                Outside::End => return starts,
                Outside::Turn { .. } | Outside::Deliver { .. } | Outside::ClientTick { .. } => {}
            }
        }
        panic!("the run did not end in 100,000 steps");
    }

    /// The toy's outside code: at each start, the life's hello through `act`.
    fn drive(e: &mut Exec<Tiny>) -> Vec<u32> {
        drive_with(e, |e, server| e.act(|w, out| w.hello(server, out)))
    }

    /// Steps to the end running no app code.
    fn skip(e: &mut Exec<Tiny>) -> Vec<u32> {
        drive_with(e, |_, _| {})
    }

    /// Crashes both servers of the toy until tick 2, after its first two
    /// starts: in tick 2, phase 3 restarts both.
    fn both_down_until_2(e: &mut Exec<Tiny>, ticks: u32) {
        e.begin(1, calm(ticks));
        assert_eq!((e.step(), e.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        assert!(e.crash_now(0, 2) && e.crash_now(1, 2));
    }

    #[test]
    fn each_server_starts_after_begin_before_the_first_tick() {
        let mut e = begun(Tiny::outside(), calm(2));
        assert_eq!(e.step(), Outside::Start { server: 0 });
        assert!(e.world().log.is_empty(), "nothing runs before the first start");
        e.act(|w, out| w.hello(0, out));
        assert_eq!(drive(&mut e), [1]);
        assert_eq!(e.now(), 2);
        let want = [
            Ev::Start(0, 0),
            Ev::Start(1, 0),
            Ev::Tick(0, 0),
            Ev::Tick(1, 0),
            Ev::Tick(2, 0),
            // The hellos, sent before tick 0, arrive first in tick 1.
            Ev::Deliver(0, 1),
            Ev::Deliver(1, 0),
            Ev::Deliver(0, 1),
            Ev::Deliver(0, 2),
            Ev::Deliver(2, 0),
        ];
        assert_eq!(e.world().log[..want.len()], want);
    }

    #[test]
    fn a_restart_stops_for_its_start_before_the_next_restart_and_the_messages() {
        let mut e = begun(Tiny::outside(), calm(3));
        assert_eq!((e.step(), e.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        assert!(e.crash_now(0, 2) && e.crash_now(1, 2));
        assert_eq!(drive(&mut e), [0, 1]);
        let want = [
            Ev::Tick(2, 0),
            Ev::Tick(2, 1),
            Ev::Restart(0),
            Ev::Start(0, 2),
            Ev::Restart(1),
            Ev::Start(1, 2),
            // The client's message of tick 1 is handed over after both lives
            // started; the hellos of tick 2 are still on their way.
            Ev::Deliver(2, 0),
            Ev::Tick(0, 2),
            Ev::Tick(1, 2),
            Ev::Tick(2, 2),
        ];
        assert_eq!(e.world().log, want);
    }

    #[test]
    fn a_restart_between_steps_starts_at_the_next_step_and_a_crash_takes_it_back() {
        let mut e = begun(Tiny::outside(), calm(2));
        assert_eq!((e.step(), e.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        assert!(e.crash_now(1, u32::MAX) && e.restart_now(1));
        assert_eq!(e.step(), Outside::Start { server: 1 });
        assert_eq!(e.now(), 0, "the run did not move before the start");
        assert!(e.crash_now(1, u32::MAX) && e.restart_now(1) && e.crash_now(1, u32::MAX));
        e.heal();
        assert_eq!(e.step(), Outside::Start { server: 1 }, "only the start of the life that is up");
        assert_eq!(e.now(), 0);
        assert_eq!(e.step(), Outside::End);
        assert_eq!(e.world().restarted, [1, 1, 1]);
    }

    #[test]
    fn end_comes_between_ticks_puts_nothing_in_the_trace_and_comes_again() {
        let mut e = begun(Tiny::outside(), calm(0));
        assert_eq!(drive(&mut e), [0, 1], "a run of no tick still starts each life");
        assert_eq!(e.now(), 0, "and runs no tick");
        e.begin(1, calm(2));
        let _ = (e.step(), e.step());
        assert_eq!(e.step(), Outside::End);
        assert_eq!(e.now(), 2);
        let h = e.trace_value();
        assert_eq!(e.step(), Outside::End);
        assert_eq!((e.now(), e.trace_value()), (2, h));
    }

    #[test]
    fn a_start_is_in_the_trace_and_a_seed_runs_the_same_twice() {
        let chaos = Chaos { client_loss_per_1000: 50, ..Chaos::STORM };
        let mut e = Exec::new(Tiny::outside());
        let mut restarts = 0;
        for seed in 1..=20 {
            e.begin(seed, chaos);
            let starts = drive(&mut e);
            let first = e.end();
            assert_eq!(starts.len(), 2 + e.world().restarted.len(), "seed {seed}");
            restarts += e.world().restarted.len();
            e.begin(seed, chaos);
            assert_eq!(drive(&mut e), starts, "seed {seed}");
            assert_eq!(e.end(), first, "seed {seed}");
        }
        assert!(restarts > 0, "the chaos restarts a server in some seed");
        // With no hello, the only difference from a world whose starts run
        // inside is each start's tag in the trace.
        let mut inside = Exec::new(Tiny::default());
        e.begin(7, chaos);
        let _ = skip(&mut e);
        let (a, b) = (e.end(), inside.run_seed(7, chaos));
        assert_eq!(a.events, b.events);
        assert_ne!(a.hash, b.hash);
    }

    #[test]
    fn a_world_with_no_outside_step_ticks_as_it_steps() {
        let mut e = Exec::new(Tiny::default());
        for seed in 1..=20 {
            let stepped = e.run_seed(seed, Chaos::STORM);
            e.begin(seed, Chaos::STORM);
            for _ in 0..Chaos::STORM.ticks {
                e.tick();
            }
            assert_eq!(e.end(), stepped, "seed {seed}");
        }
    }

    #[test]
    #[should_panic(expected = "a world whose starts run outside runs by `Exec::step`, not `Exec::tick`")]
    fn tick_refuses_a_world_whose_starts_run_outside() {
        let mut e = begun(Tiny::outside(), calm(1));
        e.tick();
    }

    #[test]
    fn a_start_puts_its_tag_and_server_in_the_trace_when_given() {
        let mut e = Exec::new(Tiny::outside());
        e.begin(9, calm(1));
        let mut t = Trace::new();
        t.u8(T_SEED);
        t.varint(9);
        assert_eq!(e.trace_value(), t.value(), "the starts waiting are not in the trace");
        assert_eq!(e.step(), Outside::Start { server: 0 });
        t.u8(0x0e);
        t.varint(0);
        assert_eq!(e.trace_value(), t.value());
        // A start taken back leaves only its crash.
        assert!(e.crash_now(1, u32::MAX));
        t.u8(T_CRASH);
        t.varint(1);
        t.varint(u64::from(u32::MAX));
        assert_eq!(e.trace_value(), t.value());
        assert!(e.restart_now(1));
        t.u8(T_RESTART);
        t.varint(1);
        assert_eq!(e.trace_value(), t.value());
        assert_eq!(e.step(), Outside::Start { server: 1 });
        t.u8(0x0e);
        t.varint(1);
        assert_eq!(e.trace_value(), t.value());
    }

    #[test]
    fn a_crash_takes_back_its_own_servers_start_alone() {
        let mut e = begun(Tiny::outside(), calm(1));
        assert!(e.crash_now(1, u32::MAX));
        assert_eq!(skip(&mut e), [0]);
    }

    #[test]
    fn each_begin_reads_the_worlds_answer_again() {
        let mut e = Exec::new(Tiny::default());
        e.world_mut().outside = true;
        e.begin(1, calm(1));
        assert_eq!(skip(&mut e), [0, 1]);
        e.world_mut().outside = false;
        e.begin(1, calm(1));
        assert_eq!(e.step(), Outside::End);
        e.tick();
        // From a start in phase 3, a run of a world that now says no is a
        // fresh one.
        e.world_mut().outside = true;
        both_down_until_2(&mut e, 4);
        assert_eq!(e.step(), Outside::Start { server: 0 });
        e.world_mut().outside = false;
        let stepped = e.run_seed(1, calm(3));
        assert_eq!(stepped, Exec::new(Tiny::default()).run_seed(1, calm(3)));
    }

    #[test]
    fn begin_drops_the_starts_waiting_and_a_tick_half_run() {
        let mut e = begun(Tiny::outside(), calm(1));
        e.begin(1, calm(1));
        assert_eq!(skip(&mut e), [0, 1]);
        // From a start in phase 3, a new run is a fresh one.
        let mut fresh = begun(Tiny::outside(), calm(3));
        let want = (drive(&mut fresh), fresh.end(), fresh.world().log.clone());
        both_down_until_2(&mut e, 4);
        assert_eq!(e.step(), Outside::Start { server: 0 });
        e.begin(1, calm(3));
        assert_eq!((drive(&mut e), e.end(), e.world().log.clone()), want);
    }

    #[test]
    fn a_world_with_no_outside_step_never_holds_a_start() {
        let script = |e: &mut Exec<Tiny>| {
            e.begin(1, calm(3));
            assert!(e.crash_now(0, u32::MAX) && e.restart_now(0));
            assert!(e.crash_now(1, u32::MAX));
            e.heal();
        };
        let mut e = Exec::new(Tiny::default());
        script(&mut e);
        e.run();
        let stepped = e.end();
        script(&mut e);
        for _ in 0..3 {
            e.tick();
        }
        assert_eq!(e.end(), stepped);
    }

    #[test]
    fn a_crash_from_a_phase_3_start_that_ends_this_tick() {
        // Of a server phase 3 has looked at: down until restart_now.
        let mut e = Exec::new(Tiny::outside());
        both_down_until_2(&mut e, 4);
        assert_eq!(e.step(), Outside::Start { server: 0 });
        assert!(e.crash_now(0, 2));
        assert_eq!(skip(&mut e), [1]);
        assert!(!e.is_up(0));
        assert_eq!(e.world().restarted, [0, 1]);
        // Of a server still to come: it restarts in this tick, with its own
        // start.
        e.begin(1, calm(4));
        assert_eq!((e.step(), e.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        assert!(e.crash_now(0, 2));
        let mut seen = Vec::new();
        assert_eq!(
            drive_with(&mut e, |e, server| {
                seen.push((server, e.now()));
                if server == 0 {
                    assert!(e.crash_now(1, 2));
                }
            }),
            [0, 1]
        );
        assert_eq!(seen, [(0, 2), (1, 2)]);
        assert_eq!(e.world().restarted, [0, 1]);
    }

    #[test]
    fn the_end_is_looked_for_between_ticks_and_a_new_chaos_counts_at_once() {
        let mut e = Exec::new(Tiny::outside());
        both_down_until_2(&mut e, 4);
        assert_eq!(e.step(), Outside::Start { server: 0 });
        // Tick 2 is running: it ends before End, and loses all it sends
        // from here on, the hello of this start among them.
        e.set_chaos(Chaos { loss_per_1000: 1000, client_loss_per_1000: 1000, ..calm(2) });
        e.act(|w, out| w.hello(0, out));
        assert_eq!(e.step(), Outside::Start { server: 1 });
        assert_eq!(e.step(), Outside::End);
        assert_eq!(e.now(), 3);
        assert_eq!(e.world().log.last(), Some(&Ev::Tick(2, 2)));
        assert_eq!((got(&e, 2, 0), got(&e, 0, 1), got(&e, 1, 0), got(&e, 0, 2)), (1, 0, 0, 0));
        // After End, a restart or a later end lets the run go on.
        assert!(e.crash_now(1, u32::MAX) && e.restart_now(1));
        assert_eq!((e.step(), e.step()), (Outside::Start { server: 1 }, Outside::End));
        e.set_chaos(calm(5));
        assert_eq!(skip(&mut e), []);
        assert_eq!(e.now(), 5);
        // Tick 2's sends, the hello among them, were lost; tick 3's arrive.
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0), got(&e, 1, 0)), (1, 1, 2, 0));
    }

    #[test]
    fn restarts_between_steps_start_in_their_order() {
        let mut e = begun(Tiny::outside(), calm(1));
        assert_eq!((e.step(), e.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        assert!(e.crash_now(0, u32::MAX) && e.crash_now(1, u32::MAX));
        assert!(e.restart_now(1) && e.restart_now(0));
        assert_eq!(skip(&mut e), [1, 0]);
        // A heal restarts in server order.
        e.begin(1, calm(1));
        let _ = (e.step(), e.step());
        assert!(e.crash_now(1, u32::MAX) && e.crash_now(0, u32::MAX));
        e.heal();
        assert_eq!(skip(&mut e), [0, 1]);
    }

    #[test]
    fn a_restart_or_a_crash_between_steps_inside_a_tick() {
        let mut e = begun(Tiny::outside(), calm(4));
        assert_eq!((e.step(), e.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        assert!(e.crash_now(0, 2) && e.crash_now(1, u32::MAX));
        assert_eq!(e.step(), Outside::Start { server: 0 });
        assert_eq!(e.now(), 2);
        assert!(e.restart_now(1));
        assert_eq!(e.step(), Outside::Start { server: 1 }, "a restart inside a tick starts at the next step");
        assert_eq!(e.now(), 2);
        assert!(e.crash_now(1, u32::MAX) && e.restart_now(1) && e.crash_now(1, u32::MAX));
        assert_eq!(skip(&mut e), [], "a crash inside a tick takes its start back");
        assert!(!e.is_up(1));
    }

    /// A tick that left the run inside a tick would make every loop run
    /// away, the end never looked for; this test fails at once, by name.
    #[test]
    fn a_tick_leaves_the_run_between_ticks() {
        let mut e = begun(Tiny::default(), calm(2));
        e.tick();
        assert_eq!(e.at, At::Between);
    }

    #[test]
    #[should_panic(expected = "a world whose starts run outside runs by `Exec::step`, not `Exec::run`")]
    fn run_refuses_a_world_whose_starts_run_outside() {
        let mut e = begun(Tiny::outside(), calm(1));
        e.run();
    }

    #[test]
    #[should_panic(expected = "a world whose starts run outside runs by `Exec::step`, not `Exec::run_seed`")]
    fn run_seed_refuses_a_world_whose_starts_run_outside() {
        let _ = Exec::new(Tiny::outside()).run_seed(1, calm(1));
    }

    /// `run_seed` reads the world's answer at its own `begin`, not before.
    #[test]
    #[should_panic(expected = "a world whose starts run outside runs by `Exec::step`, not `Exec::run_seed`")]
    fn run_seed_refuses_a_world_that_says_so_after_new() {
        let mut e = Exec::new(Tiny::default());
        e.world_mut().outside = true;
        let _ = e.run_seed(1, calm(1));
    }

    /// `new` reads the world's answer too, before any `begin`.
    #[test]
    #[should_panic(expected = "a world whose starts run outside runs by `Exec::step`, not `Exec::tick`")]
    fn tick_refuses_an_outside_world_before_any_begin() {
        Exec::new(Tiny::outside()).tick();
    }
    /// Steps to the end, collecting every outside step but the starts.
    fn steps(e: &mut Exec<Tiny>) -> Vec<(Outside, u32)> {
        let mut got = Vec::new();
        for _ in 0..100_000 {
            match e.step() {
                Outside::End => return got,
                Outside::Start { .. } => {}
                o => got.push((o, e.now())),
            }
        }
        panic!("the run did not end in 100,000 steps");
    }

    #[test]
    fn a_world_whose_clients_run_outside_stops_after_each_delivery_and_tick() {
        let mut e = begun(Tiny::clients_out(), calm(3));
        let got = steps(&mut e);
        // Server 0 sends to the client at each tick, with one tick of
        // delay: a delivery in ticks 1 and 2, before the client's tick.
        let want = [
            (Outside::ClientTick { client: 2 }, 0),
            (Outside::Deliver { client: 2 }, 1),
            (Outside::ClientTick { client: 2 }, 1),
            (Outside::Deliver { client: 2 }, 2),
            (Outside::ClientTick { client: 2 }, 2),
        ];
        assert_eq!(got, want);
        // Each stop comes after the world's own call, in the tick's order.
        let at = e.world().log.iter().position(|&v| v == Ev::Deliver(0, 2));
        assert!(at.is_some_and(|i| e.world().log[i + 1] == Ev::Deliver(2, 0)), "{:?}", e.world().log);
    }

    #[test]
    fn stopping_for_the_clients_moves_no_byte_of_the_trace() {
        let mut out = Exec::new(Tiny::clients_out());
        let mut inside = Exec::new(Tiny::default());
        for seed in 1..=20 {
            out.begin(seed, Chaos::STORM);
            let stops = steps(&mut out);
            assert!(!stops.is_empty());
            assert_eq!(out.end(), inside.run_seed(seed, Chaos::STORM), "seed {seed}");
        }
    }

    #[test]
    fn a_woken_server_gets_its_turn_after_the_clients_ticks() {
        let mut e = begun(Tiny { clients_out: true, ..Tiny::outside() }, calm(3));
        let got = steps(&mut e);
        // The client sends to server 0 at each tick; it lands in the next.
        let want = [
            (Outside::ClientTick { client: 2 }, 0),
            (Outside::Deliver { client: 2 }, 1),
            (Outside::ClientTick { client: 2 }, 1),
            (Outside::Turn { server: 0 }, 1),
            (Outside::Deliver { client: 2 }, 2),
            (Outside::ClientTick { client: 2 }, 2),
            (Outside::Turn { server: 0 }, 2),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn a_turn_puts_its_tag_and_server_in_the_trace_and_a_server_down_has_none() {
        // Twins: in `b` server 0 is woken by hand in tick 0, in `a` not.
        let mut a = Exec::new(Tiny::outside());
        let mut b = Exec::new(Tiny::outside());
        a.begin(1, calm(1));
        b.begin(1, calm(1));
        assert_eq!(skip(&mut a), [0, 1]);
        assert_eq!((b.step(), b.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        b.world_mut().woke.push(0);
        assert_eq!(b.step(), Outside::Turn { server: 0 });
        assert_eq!(b.now(), 0, "the turn is inside the tick");
        // `a` ended where `b` stands but for the turn's tag and server.
        let mut t = a.trace;
        t.u8(0x0f);
        t.varint(0);
        assert_eq!(b.trace_value(), t.value());
        assert_eq!(b.step(), Outside::End);
        // A server down has no turn, though woken.
        let mut c = begun(Tiny::outside(), calm(2));
        assert_eq!((c.step(), c.step()), (Outside::Start { server: 0 }, Outside::Start { server: 1 }));
        assert!(c.crash_now(1, u32::MAX));
        c.world_mut().woke.push(1);
        assert_eq!(c.step(), Outside::End);
        assert!(c.restart_now(1));
        c.set_chaos(calm(3));
        assert_eq!(c.step(), Outside::Start { server: 1 });
        assert_eq!(c.step(), Outside::Turn { server: 1 }, "up again, it has the turn it waited for");
        assert_eq!(c.now(), 2);
    }

    #[test]
    fn every_message_is_delivered_dropped_or_still_on_its_way() {
        let chaos = Chaos { client_loss_per_1000: 100, ..Chaos::STORM };
        let mut e = Exec::new(Tiny::default());
        let mut dropped = 0;
        for seed in 1..=40 {
            e.begin(seed, chaos);
            e.run();
            let w = e.world();
            let got: u64 = w.got.values().map(|&n| u64::from(n)).sum();
            assert_eq!(w.sent, got + w.dropped + e.net.in_flight(), "seed {seed}");
            dropped += w.dropped;
        }
        assert!(dropped > 0);
    }

    #[test]
    fn the_world_is_told_of_each_cut() {
        let mut e = begun(Tiny::default(), calm(5));
        e.tick();
        e.cut_now(0, 4);
        e.cut_peers_now(1, 3);
        e.heal();
        assert_eq!(e.world().cuts, [(0, 1, 4, false), (1, 1, 3, true), (0, 1, 1, false), (1, 1, 1, true)]);
        // The chaos's own cuts too.
        let mut told = 0;
        for seed in 1..=20 {
            e.begin(seed, Chaos::STORM);
            e.run();
            told += e.world().cuts.len();
        }
        assert!(told > 0);
    }

    #[test]
    #[should_panic(expected = "a world whose clients run outside runs by `Exec::step`, not `Exec::tick`")]
    fn tick_refuses_a_world_whose_clients_run_outside() {
        Exec::new(Tiny::clients_out()).tick();
    }

    #[test]
    #[should_panic(expected = "a world whose clients run outside runs by `Exec::step`, not `Exec::run_seed`")]
    fn run_seed_refuses_a_world_that_says_its_clients_run_outside_after_new() {
        let mut e = Exec::new(Tiny::default());
        e.world_mut().clients_out = true;
        let _ = e.run_seed(1, calm(1));
    }
}
