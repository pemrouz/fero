//! The executive: the clock, the chaos, the order of steps and the trace.
//!
//! One tick, in this order:
//! 1. maybe crash one server for a while;
//! 2. maybe cut one server's links for a while;
//! 3. restart each server whose time down has ended;
//! 4. hand over each message that is due, in the order it was sent;
//! 5. maybe one client write;
//! 6. tick each live server;
//! 7. tick each client, in a world that has clients.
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
//! A scripted run, or a world's own trigger, can act at once between ticks:
//! [`Exec::crash_now`], [`Exec::cut_now`], [`Exec::cut_peers_now`],
//! [`Exec::restart_now`] and [`Exec::heal`]. None of them draws from the
//! seed.

use crate::net::{Envelope, Net, MAX_DELAY};
use crate::num::ix;
use crate::rng::Rng;
use crate::trace::Trace;
use alloc::vec;
use alloc::vec::Vec;

/// The shape of the chaos. Chances are parts per 1,000 per tick.
#[derive(Clone, Copy, Debug)]
pub struct Chaos {
    /// How many ticks a seed runs.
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
    /// The shape probe P2 runs, after experiment E-04's: 130 ticks; 2 % to
    /// crash a server for 3 to 12 ticks; 2 % to cut a server's links for 5 to
    /// 14 ticks; 5 % loss; 1 to 3 ticks of delay; a write in 60 % of ticks.
    pub const P2: Chaos = Chaos {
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
    outbox: Vec<Outgoing<W::Msg>>,
    due: Vec<Envelope<W::Msg>>,
}

impl<W: World> Exec<W> {
    #[must_use]
    pub fn new(world: W) -> Exec<W> {
        let n = world.servers();
        let k = world.clients();
        // Clients are never down, so they are alive for good.
        let alive = vec![true; ix(n + k)];
        let down_until = vec![0; ix(n + k)];
        Exec {
            world,
            chaos: Chaos::CALM,
            rng: Rng::new(0),
            net: Net::new(n, k),
            trace: Trace::new(),
            events: 0,
            now: 0,
            alive,
            down_until,
            outbox: Vec::new(),
            due: Vec::new(),
        }
    }

    #[must_use]
    pub fn world(&self) -> &W {
        &self.world
    }

    pub fn world_mut(&mut self) -> &mut W {
        &mut self.world
    }

    /// The tick about to run.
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
        for a in &mut self.alive {
            *a = true;
        }
        for d in &mut self.down_until {
            *d = 0;
        }
        self.outbox.clear();
        self.due.clear();
        self.world.reset(seed);
        self.trace.u8(T_SEED);
        self.trace.varint(seed);
    }

    /// Runs one tick.
    pub fn tick(&mut self) {
        let n = self.world.servers();
        let now = self.now;
        let c = self.chaos;
        self.trace.u8(T_TICK);
        self.trace.varint(u64::from(now));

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
        }
        for s in 0..n {
            if !self.alive[ix(s)] && self.down_until[ix(s)] == now {
                self.alive[ix(s)] = true;
                self.trace.u8(T_RESTART);
                self.trace.varint(u64::from(s));
                self.act(|w, out| w.restart(s, out));
            }
        }

        let mut due = core::mem::take(&mut self.due);
        self.net.take_due(now, &mut due);
        for e in due.drain(..) {
            let open = self.alive[ix(e.to)] && self.net.is_open(e.from, e.to, now);
            self.trace.u8(if open { T_DELIVER } else { T_UNDELIVERED });
            self.trace.varint(u64::from(e.from));
            self.trace.varint(u64::from(e.to));
            self.trace.u64(e.digest);
            if open {
                self.act(|w, out| w.deliver(e.from, e.to, e.msg, out));
            }
        }
        self.due = due;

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
        for client in n..n + self.world.clients() {
            self.trace.u8(T_CLIENT_TICK);
            self.trace.varint(u64::from(client));
            self.act(|w, out| w.tick_client(client, out));
        }
        self.now = now + 1;
    }

    /// Crashes a server at once, until the tick `until`. The same effect and
    /// trace as a crash the chaos draws. A tick already past means it stays
    /// down until [`Exec::restart_now`]. Returns false if it was down.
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
    }

    /// Restarts a server that is down, at once. The same effect and trace as
    /// a restart at the end of a crash. Returns false if it was up.
    pub fn restart_now(&mut self, server: u32) -> bool {
        assert!(server < self.world.servers(), "only a server restarts");
        if self.alive[ix(server)] {
            return false;
        }
        self.alive[ix(server)] = true;
        self.trace.u8(T_RESTART);
        self.trace.varint(u64::from(server));
        self.act(|w, out| w.restart(server, out));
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

    /// Changes the chaos from the next tick on. A message already on its
    /// way keeps its delay.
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
            if !lost {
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

    /// Runs one seed whole.
    pub fn run_seed(&mut self, seed: u64, chaos: Chaos) -> Outcome {
        self.begin(seed, chaos);
        for _ in 0..chaos.ticks {
            self.tick();
        }
        self.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    /// Two servers and one client (endpoint 2). Each tick, server 0 sends to
    /// server 1 and to the client, and the client sends to server 0.
    #[derive(Debug, Default)]
    struct Tiny {
        got: BTreeMap<(u32, u32), u32>,
        ticks: Vec<(u32, u32)>,
        crashed: Vec<u32>,
        restarted: Vec<u32>,
    }

    impl World for Tiny {
        type Msg = u32;
        fn servers(&self) -> u32 {
            2
        }
        fn clients(&self) -> u32 {
            1
        }
        fn reset(&mut self, _seed: u64) {
            *self = Tiny::default();
        }
        fn tick(&mut self, server: u32, out: &mut Out<'_, u32>) {
            self.ticks.push((server, out.now));
            if server == 0 {
                out.send(0, 1, 1, 0);
                out.send(0, 2, 2, 0);
            }
        }
        fn tick_client(&mut self, client: u32, out: &mut Out<'_, u32>) {
            self.ticks.push((client, out.now));
            out.send(client, 0, 3, 0);
        }
        fn deliver(&mut self, from: u32, to: u32, _msg: u32, _out: &mut Out<'_, u32>) {
            *self.got.entry((from, to)).or_insert(0) += 1;
        }
        fn client(&mut self, _rng: &mut Rng, _out: &mut Out<'_, u32>) {}
        fn crash(&mut self, server: u32) {
            self.crashed.push(server);
        }
        fn restart(&mut self, server: u32, _out: &mut Out<'_, u32>) {
            self.restarted.push(server);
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
        let mut e = Exec::new(Tiny::default());
        e.begin(1, Chaos::CALM);
        run(&mut e, 3);
        let want = [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1), (0, 2), (1, 2), (2, 2)];
        assert_eq!(e.world().ticks, want);
        // Sent in ticks 0 and 1, with one tick of delay.
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (2, 2, 2));
    }

    #[test]
    fn a_peers_cut_keeps_the_client_links() {
        let mut e = Exec::new(Tiny::default());
        e.begin(1, Chaos::CALM);
        e.cut_peers_now(0, 100);
        run(&mut e, 5);
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (0, 4, 4));
        assert!(e.is_cut(0) && !e.is_cut(1));
    }

    #[test]
    fn a_plain_cut_blocks_the_client_links_too() {
        let mut e = Exec::new(Tiny::default());
        e.begin(1, Chaos::CALM);
        e.cut_now(0, 100);
        run(&mut e, 5);
        assert_eq!((got(&e, 0, 1), got(&e, 0, 2), got(&e, 2, 0)), (0, 0, 0));
    }

    #[test]
    fn heal_ends_the_cuts_and_restarts() {
        let mut e = Exec::new(Tiny::default());
        e.begin(1, Chaos::CALM);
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
        let mut e = Exec::new(Tiny::default());
        e.begin(1, Chaos::CALM);
        assert!(e.crash_now(0, 2));
        run(&mut e, 3);
        assert_eq!(e.world().restarted, [0]);
        assert_eq!(e.world().ticks.iter().filter(|t| t.0 == 0).count(), 1, "server 0 ticks only in tick 2");
    }

    #[test]
    fn each_loss_chance_is_drawn_for_its_own_links() {
        let mut c = Chaos::CALM;
        c.client_loss_per_1000 = 1000;
        let mut e = Exec::new(Tiny::default());
        e.begin(1, c);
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
        let mut e = Exec::new(Tiny::default());
        e.begin(1, c);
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
}
