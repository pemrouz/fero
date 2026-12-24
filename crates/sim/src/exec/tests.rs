//! The executive's tests: the order of a tick's steps, the outside steps
//! and the trace.

use super::*;
use alloc::collections::BTreeMap;

/// Every fault at once: 130 ticks; 2 % to crash a server for 3 to 12
/// ticks; 2 % to cut a server's links for 5 to 14 ticks; 5 % loss; 1 to 3
/// ticks of delay.
const STORM: Chaos = Chaos {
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
};

impl<W: World> Exec<W> {
    /// Runs one seed whole, in a world with no outside step.
    fn run_seed(&mut self, seed: u64, chaos: Chaos) -> Outcome {
        self.begin(seed, chaos);
        self.refuse_outside("run_seed");
        self.run();
        self.end()
    }
}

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
    let chaos = Chaos { client_loss_per_1000: 50, ..STORM };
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
        let stepped = e.run_seed(seed, STORM);
        e.begin(seed, STORM);
        for _ in 0..STORM.ticks {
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
        out.begin(seed, STORM);
        let stops = steps(&mut out);
        assert!(!stops.is_empty());
        assert_eq!(out.end(), inside.run_seed(seed, STORM), "seed {seed}");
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
    let chaos = Chaos { client_loss_per_1000: 100, ..STORM };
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
        e.begin(seed, STORM);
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
