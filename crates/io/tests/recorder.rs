//! The recorder in the shell, replayed (spec/SHELL.md 2.9; RECORDER R11
//! and R14): a real dir is a trace as it stands, and each life of it
//! replays `same` through the world's loop.
//!
//! - `a_server_of_ones_lives_replay_the_same`: two lives of one server in
//!   this process, the second restoring the first's writes.
//! - `a_quiet_servers_tapes_are_on_disk`: a dir copied while its server
//!   runs quiet, as a hard kill leaves it, under both settings (2.15).
//! - `a_clean_stop_s_rows_all_reach_the_journal`: a stop while the disk
//!   holds the journal's write and more buffers wait than its queue takes,
//!   under each setting (2.15).
//! - `a_clean_stop_steps_the_asks_a_pause_holds`: a stop while the disk
//!   holds both groups' threads paused; each takes its part of every frame
//!   handed out (the same picks, 8 (a)).
//! - `a_halt_in_the_last_pass_waits_for_no_thread_that_ended`: a journal
//!   that fails once every thread but one has ended: the last one's halt
//!   comes at once (8 (b)).
//! - `a_root_call_during_a_slow_restore_waits_for_its_open`: pick 16's
//!   wait (7.5; server/DESIGN.md 7.2).
//! - `frames_split_on_the_socket_are_whole_on_the_tape`: the split-socket
//!   test (RECORDER 2.12), `input-recorder.2`'s 1b bite.
//! - `a_kernel_fault_in_three_processes_loses_no_write`: R11's three
//!   processes. Three `bare` and `load`; group 0's leader is made to
//!   fault (`FERO_BARE_FAULT`) and must end by `SIGABRT` with `kernel
//!   fault:` on its error stream and the planted call as its tape's last
//!   event; the two left answer writes; the faulted server boots again and
//!   catches up; each dir is booted and checked as `three.rs` checks it;
//!   and every life of every dir is replayed: each `same`, but the faulted
//!   one, whose replay must fault at its tape's last input with the run's
//!   text (RECORDER 2.5's test, its 1b half).
//! - `a_panic_on_another_thread_aborts_the_process` and
//!   `a_panic_on_the_kernel_thread_outside_a_step_writes_the_tape_and_aborts`
//!   (SHELL 2.9): one real `bare` each, the panic made by
//!   `FERO_BARE_PANIC` and `FERO_BARE_PANIC_KERNEL`.
//! - `bare_s_listen_leaves_a_tape_that_replays`: `bare` with its listen
//!   on, its tape read and replayed.
//!
//! Every server here runs a kernel thread a group (`group`, `bare`'s
//! default), so each life is a tape a kernel thread, and each thread's
//! replays `same`.

mod common;

use std::cell::Cell;
use std::io::{self as stdio, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{still, Disk, Hooked, Op, RealDisk};
use ::io::load;
use ::io::server::{Opts, Server};
use ::io::tape::Trace;
use ::io::{journal, tape};
use common::bare::{cluster_up, group0, load_on, logs, read_back, tokens, until, Proc};
use common::client::{answer_to, hello, root_call, sealed, write, Client};
use common::grows;
use common::replay::{replay_dir, replay_life, Replayed};
use common::server::{self, led, load_while_turning, open, ports, turn_until, Halts};
use common::Scratch;
use wire::answer::DONE;
use wire::tape::{kind, Event};

/// One test at a time: a replay switches every rule on for the whole
/// process, and the split-socket test switches one off.
static ONE: Mutex<()> = Mutex::new(());

/// A server of one on `dir` and `disk`, with small journal files, a kernel
/// thread a group.
fn opts(dir: &Scratch, hosts: &[String], disk: Arc<dyn Disk>, halts: &Halts) -> Opts {
    Opts {
        disk,
        journal: journal::Dials { segment: 16 << 20, margin: 6 << 20, ..journal::Dials::SHELL },
        threads: tape::Threads::Group,
        ..server::opts(dir, hosts, 0, halts)
    }
}

/// `n` writes through `load` while the test thread turns.
fn writes(s: &Server, hosts: &[String], n: u64, stream: u64) {
    let o = load::Opts::new("shop", hosts, "orders", stream);
    load_while_turning(&[s], o, n, 30_000).unwrap();
}

/// How many lives a trace holds: its epochs, each with a tape a kernel
/// thread.
fn epochs(trace: &Trace) -> usize {
    let mut e: Vec<u64> = trace.lives.iter().map(|l| l.epoch).collect();
    e.dedup();
    e.len()
}

/// Each kernel thread of each life must replay `same`, with some inputs.
fn all_same(dir: &Scratch, lives: usize) {
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    assert_eq!(epochs(&trace), lives, "lives");
    let replayed = replay_dir(dir.path()).unwrap();
    for ((epoch, r), life) in replayed.iter().zip(&trace.lives) {
        assert!(matches!(r, Replayed::Same(n) if *n > 0), "life {epoch} thread {}: {r:?}", life.thread);
    }
}

/// Two lives of a server of one on loopback, the second restoring what
/// the first wrote: each replays `same` from the dir alone.
#[test]
fn a_server_of_ones_lives_replay_the_same() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    for (life, stream) in [(1, 0x11), (2, 0x22)] {
        let s = led(opts(&dir, &hosts, Arc::new(RealDisk), &halts));
        writes(&s, &hosts, 2_000, stream);
        assert!(s.stop(), "life {life} stops cleanly");
    }
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    all_same(&dir, 2);
    // The check can fail: a clean stop's last digest, one bit changed,
    // differs at its effects.
    let mut trace = Trace::read(&RealDisk, dir.path()).unwrap();
    let events = events_of(&trace.lives[0].tape);
    assert_eq!(events.last().map(|e| e.0), Some(kind::DIGEST), "a clean stop ends with a digest");
    *trace.lives[0].tape.last_mut().unwrap() ^= 1;
    let r = replay_life(&trace, &trace.lives[0]).unwrap();
    assert!(matches!(&r, Replayed::Differs(w) if w.ends_with("kind 17): its effects")), "{r:?}");
}

/// A dir's files, copied as they stand, as a hard kill leaves them.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let at = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &at);
        } else {
            std::fs::copy(e.path(), at).unwrap();
        }
    }
}

/// A quiet thread's tape is on disk within 200 ms (spec/SHELL.md 2.9): a
/// few writes, half a second with nothing asked, and the dir copied while
/// its server still runs. Each thread's tape in the copy is the start of
/// the one the stop leaves, and all that is missing from it is ticks and
/// the stop's own digest, so every input of every write answered is there;
/// each replays `same`. The disk's free count is fixed ([`STILL`]).
#[test]
fn a_quiet_servers_tapes_are_on_disk() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for (threads, tapes) in [(tape::Threads::One, 1), (tape::Threads::Group, 3)] {
        let (dir, copy) = (Scratch::new(), Scratch::new());
        let hosts = ports(1);
        let halts: Halts = Arc::default();
        let s = led(Opts { threads, ..opts(&dir, &hosts, Arc::new(still(STILL)), &halts) });
        writes(&s, &hosts, 20, 0x33);
        assert!(!turn_until(&s, 500, |_| false));
        copy_dir(dir.path(), copy.path());
        assert!(s.stop(), "{threads:?}: stops cleanly");
        assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
        let (at, end) = (Trace::read(&RealDisk, copy.path()).unwrap(), Trace::read(&RealDisk, dir.path()).unwrap());
        assert_eq!((at.lives.len(), end.lives.len()), (tapes, tapes), "{threads:?}");
        for (c, e) in at.lives.iter().zip(&end.lives) {
            let whole = &e.tape[..c.tape.len()];
            assert!(whole == c.tape, "{threads:?} thread {}: the copy is no start of the whole tape", c.thread);
            let (held, all) = (events_of(&c.tape), events_of(&e.tape));
            assert!(held.iter().any(|h| h.0 != kind::TICK && h.0 != kind::DIGEST), "{threads:?} thread {}", c.thread);
            let lost: Vec<u8> = all[held.len()..].iter().map(|h| h.0).collect();
            assert!(
                lost.iter().all(|k| *k == kind::TICK || *k == kind::DIGEST),
                "{threads:?} thread {}: a kill would lose {lost:?}",
                c.thread
            );
            let r = replay_life(&at, c).unwrap();
            assert!(matches!(r, Replayed::Same(n) if n > 0), "{threads:?} thread {}: {r:?}", c.thread);
        }
    }
}

/// A clean stop's rows all reach the journal (spec/SHELL.md 2.15): 3,000
/// frames of a write each stepped while the disk holds the journal's
/// write, so that most of their rows wait on the kernel thread's own
/// outbox (the journal's queue takes 1,024), then a stop, the disk let go
/// 300 ms after it. Each write on the tape is an entry in the journal. Red
/// on a stop where the thread ends with its outbox full: its rows go with
/// it.
#[test]
fn a_clean_stop_s_rows_all_reach_the_journal() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for threads in [tape::Threads::One, tape::Threads::Group, tape::Threads::Shared(2)] {
        let dir = Scratch::new();
        let hosts = ports(1);
        let halts: Halts = Arc::default();
        let slow = Arc::new(Slow::default());
        let s = led(Opts { threads, ..opts(&dir, &hosts, slow.disk(), &halts) });
        let mut c = TcpStream::connect(&hosts[0]).unwrap();
        c.write_all(&hello()).unwrap();
        slow.held.store(true, Ordering::Release);
        let all: Vec<u8> = (1..=3_000).flat_map(write_frame).collect();
        c.write_all(&all).unwrap();
        let asks = |s: &Server| s.views().iter().map(|v| v.stats.asks.load(Ordering::Acquire)).sum::<u64>();
        // The disk goes before a red, whose server's drop would wait on it.
        let stepped = turn_until(&s, 10_000, |s| asks(s) > 3_000);
        slow.held.store(stepped, Ordering::Release);
        assert!(stepped, "{threads:?}: {} inputs stepped", asks(&s));
        let stopper = thread::spawn(move || s.stop());
        thread::sleep(Duration::from_millis(300));
        slow.held.store(false, Ordering::Release);
        assert!(stopper.join().unwrap(), "{threads:?}: stops cleanly");
        assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
        let trace = Trace::read(&RealDisk, dir.path()).unwrap();
        let link = |e: &(u8, u32, Vec<u8>)| e.0 == kind::FRAME;
        let taken: usize = trace.lives.iter().map(|l| events_of(&l.tape).iter().filter(|e| link(e)).count()).sum();
        // A row's batch may hold several frames' writes, since the loop
        // holds a seal while more inputs wait (spec/SHELL.md 2.2).
        let mut keys = wire::Keys::new();
        let mut writes = 0;
        for row in trace.journals.iter().flat_map(|j| &j.2) {
            let r = wire::Reader::new(row).log_row().unwrap();
            if let Some(batch) = r.entry().and_then(|e| e.batch) {
                writes += wire::batch::read(batch, &mut keys).unwrap().records().count();
            }
        }
        assert!(taken >= 3_000, "{threads:?}: {taken} frames on the tapes");
        assert!(writes >= taken, "{threads:?}: {writes} writes in the journal, {taken} on the tapes");
        for (epoch, r) in replay_dir(dir.path()).unwrap() {
            assert!(matches!(r, Replayed::Same(n) if n > 0), "{threads:?} life {epoch}: {r:?}");
        }
    }
}

/// Both groups' threads paused, their journal outboxes past a cap of 4 KiB
/// while the disk holds the journal's write, and 300 frames more on their
/// inboxes; then a stop, the disk let go 300 ms after it. Each thread took
/// its part of the frames sent after the pause too (spec/SHELL.md 2.15).
/// Red before: the last pass's first step set the pause again, and the asks
/// after it stayed on the thread's queue.
#[test]
fn a_clean_stop_steps_the_asks_a_pause_holds() {
    const FRAMES: u64 = 300;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for threads in [tape::Threads::Group, tape::Threads::Shared(2)] {
        let dir = Scratch::new();
        let hosts = ports(1);
        let halts: Halts = Arc::default();
        let slow = Arc::new(Slow::default());
        let mut o = Opts { threads, ..opts(&dir, &hosts, slow.disk(), &halts) };
        o.run.outbox = 4 << 10;
        // No seal held, and a frame sent a turn until both threads pause:
        // their rows then pass the journal's queue and the outbox's cap, as
        // the fewer and larger ones of frames sealed together may not
        // (spec/SHELL.md 2.2).
        o.run.hold = 0;
        let s = led(o);
        let mut c = Client::new(&hosts[0]);
        slow.held.store(true, Ordering::Release);
        let sent = Cell::new(0);
        let frame = || {
            let n = sent.get() + 1;
            sent.set(n);
            let mut m = Vec::new();
            write(&mut m, 2 * n, n, 0);
            write(&mut m, 2 * n + 1, n, 1);
            sealed(&m)
        };
        let paused = |s: &Server| s.views().iter().filter(|v| v.stats.paused.load(Ordering::Acquire)).count();
        let both = turn_until(&s, 10_000, |s| {
            (&c.sock).write_all(&frame()).unwrap();
            paused(s) == 2
        });
        slow.held.store(both, Ordering::Release);
        assert!(both, "{threads:?}: {} threads paused, not 2", paused(&s));
        let before = sent.get();
        (0..FRAMES).for_each(|_| c.send(&frame()));
        thread::sleep(Duration::from_millis(300));
        let stopper = thread::spawn(move || s.stop());
        thread::sleep(Duration::from_millis(300));
        slow.held.store(false, Ordering::Release);
        assert!(stopper.join().unwrap(), "{threads:?}: stops cleanly");
        assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
        let took: Vec<(u64, u64)> =
            grows::places(dir.path()).unwrap().iter().map(|(t, p)| (*t, p.len() as u64)).collect();
        assert_eq!(took.len(), 2, "{threads:?}: taken in part by thread: {took:?}");
        assert_eq!(took[0].1, took[1].1, "{threads:?}: frames taken in part by thread: {took:?}");
        assert!(took[0].1 > before + FRAMES / 2, "{threads:?}: {before} before the pause: {took:?}");
    }
}

/// Group 0's thread held through a stop, writes on its inbox; the other
/// threads end; the journal's write then fails; the held thread steps its
/// asks and halts. The halt waits for no thread that ended cleanly: the
/// stop ends well before the tape's dial of 10 s (the same picks, 8 (b)).
/// Red before: 10 s, since a thread that ended had not said it handed its
/// tape.
#[test]
fn a_halt_in_the_last_pass_waits_for_no_thread_that_ended() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let slow = Arc::new(Slow::default());
    let s = led(opts(&dir, &hosts, slow.disk(), &halts));
    let views = s.views();
    let held = Arc::clone(&views[1].stats);
    grows::held_through(&held).unwrap();
    slow.held.store(true, Ordering::Release);
    let mut c = TcpStream::connect(&hosts[0]).unwrap();
    c.write_all(&hello()).unwrap();
    for n in 1..=9 {
        let mut m = Vec::new();
        write(&mut m, 2 * n, n, 0);
        write(&mut m, 2 * n + 1, n, 1);
        c.write_all(&sealed(&m)).unwrap();
    }
    thread::sleep(Duration::from_millis(200));
    let from = Instant::now();
    let stopper = thread::spawn(move || s.stop());
    let ended = |k: usize| views[k].stats.tape_closed.load(Ordering::Acquire);
    while !(ended(0) && ended(2)) && from.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(ended(0) && ended(2), "the other threads never ended");
    slow.fails.store(true, Ordering::Release);
    slow.held.store(false, Ordering::Release);
    thread::sleep(Duration::from_millis(200));
    held.gap.store(0, Ordering::Release);
    let _ = stopper.join().unwrap();
    let took = from.elapsed();
    let why = halts.lock().unwrap().clone();
    assert!(why.len() == 1 && why[0].contains("dir-condemned"), "the halt: {why:?}");
    assert!(took < Duration::from_secs(5), "the stop took {took:?}");
}

/// What a disk is slow at: each read of a journal segment takes `ms` once
/// `on` is set, a restore that takes its time; and each write of rows (the
/// journal thread alone calls `write_at`) waits while `held` is set, and
/// fails once `fails` is.
#[derive(Debug, Default)]
struct Slow {
    ms: u64,
    on: AtomicBool,
    held: AtomicBool,
    fails: AtomicBool,
}

impl Slow {
    /// The real disk, slow at these.
    fn disk(self: &Arc<Slow>) -> Arc<dyn Disk> {
        let slow = Arc::clone(self);
        Arc::new(Hooked { hook: move |op, path: &Path| slow.before(op, path), free: None })
    }

    fn before(&self, op: Op, path: &Path) -> stdio::Result<()> {
        match op {
            Op::ReadAt | Op::ReadAll => {
                // A segment, `<word>-<chain>`.
                let n = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let segment = n.get(16..17) == Some("-") && n[17..].parse::<u64>().is_ok();
                if segment && self.on.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(self.ms));
                }
            }
            Op::WriteAt => {
                while self.held.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(1));
                }
                if self.fails.load(Ordering::Acquire) {
                    return Err(stdio::Error::other("a planted failure"));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// A frame of one write, ask `n` and write `n` of group 0's stream.
fn write_frame(n: u64) -> Vec<u8> {
    let mut m = Vec::new();
    write(&mut m, n, n, 0);
    sealed(&m)
}

/// A frame of one root call, ask 1.
fn root_frame() -> Vec<u8> {
    let mut m = Vec::new();
    root_call(&mut m, 1);
    sealed(&m)
}

/// A life's tape events, owned: each one's kind, its link for a link up
/// or a frame, and a frame's bytes; none of a tape with no file yet.
fn events_of(tape: &[u8]) -> Vec<(u8, u32, Vec<u8>)> {
    let mut r = wire::Reader::new(tape.get(usize::try_from(wire::file::HEADER).unwrap()..).unwrap_or_default());
    let mut out = Vec::new();
    while !r.is_done() {
        let e = r.tape_event().unwrap();
        out.push(match e {
            Event::Frame { link, frame } => (kind::FRAME, link, frame.to_vec()),
            Event::LinkUp { link, .. } => (kind::LINK_UP, link, Vec::new()),
            e => (e.kind(), 0, Vec::new()),
        });
    }
    out
}

/// Pick 16's wait (spec/SHELL.md 2.9; server/DESIGN.md 7.2): a root call
/// sent right after an open whose restore is slow is taken at once, waits
/// in Node for its resource's kind 10, and is answered `done` once the
/// turn hands in its end. Its frame is on the tape before the open's last
/// boot piece, and both lives replay `same`.
#[test]
fn a_root_call_during_a_slow_restore_waits_for_its_open() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, Arc::new(RealDisk), &halts));
    writes(&s, &hosts, 1_000, 0x16);
    assert!(s.stop());

    // The second life: its boot reads at full speed, its open's restore
    // slowly.
    let slow = Arc::new(Slow { ms: 300, ..Slow::default() });
    let s = Server::start(opts(&dir, &hosts, slow.disk(), &halts)).unwrap();
    slow.on.store(true, Ordering::Release);
    let from = Instant::now();
    open(&s, "orders");
    let mut c = TcpStream::connect(&hosts[0]).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    c.write_all(&hello()).unwrap();
    c.write_all(&root_frame()).unwrap();
    let got = Arc::new(Mutex::new(None));
    let g = Arc::clone(&got);
    let reader = thread::spawn(move || {
        let code = answer_to(&mut c, 1);
        *g.lock().unwrap() = Some(code);
    });
    let answered = turn_until(&s, 20_000, |_| got.lock().unwrap().is_some());
    let took = from.elapsed();
    reader.join().unwrap();
    assert!(answered, "the root call is answered");
    assert_eq!(*got.lock().unwrap(), Some(Some(DONE)), "the root call ends done");
    assert!(took >= Duration::from_millis(300), "the restore was not slow: {took:?}");
    let restores: u64 = s.views().iter().map(|v| v.stats.restores.load(Ordering::Acquire)).sum();
    assert!(restores >= 1, "the open asked no restore");
    assert!(s.stop());
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());

    // The thread the call went to took its frame before its own restore's
    // last piece.
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    let last = trace.lives.last().unwrap().epoch;
    let took = trace.lives.iter().filter(|l| l.epoch == last).find_map(|life| {
        let events = events_of(&life.tape);
        let up = events.iter().find(|e| e.0 == kind::LINK_UP)?.1;
        let call = events.iter().position(|e| e.0 == kind::FRAME && e.1 == up)?;
        let last_boot = events.iter().rposition(|e| e.0 == kind::BOOT)?;
        Some((call, last_boot))
    });
    let (call, last_boot) = took.expect("a thread that took the call's frame and restored");
    assert!(call < last_boot, "the call came after the restore: event {call}, the last boot piece {last_boot}");
    all_same(&dir, 2);
}

/// The split-socket test (RECORDER 2.12): frames written to a real socket
/// in pieces, one a byte a write and the rest each cut in two at another
/// place, are each one kind 1 event, whole; with `input-recorder.2` off
/// each is two events.
#[test]
fn frames_split_on_the_socket_are_whole_on_the_tape() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(split_socket(), Ok(()), "with every rule on");
    rule::switch_off("input-recorder.2");
    let off = split_socket();
    rule::switch_all_on();
    assert!(off.is_err(), "input-recorder.2 off: the frames were whole");
}

/// One life on loopback, its frames split on the socket: whether the tape
/// holds each frame as one kind 1 event, whole, in order.
fn split_socket() -> Result<(), String> {
    let dir = Scratch::new();
    let hosts = ports(1);
    let halts: Halts = Arc::default();
    let s = led(opts(&dir, &hosts, Arc::new(RealDisk), &halts));
    let frames: Vec<Vec<u8>> = (1..=40).map(write_frame).collect();
    let sent = frames.clone();
    let writer = thread::spawn(move || {
        let mut c = TcpStream::connect(&hosts[0]).unwrap();
        c.set_nodelay(true).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        c.write_all(&hello()).unwrap();
        let pause = || thread::sleep(Duration::from_millis(2));
        for (i, f) in sent.iter().enumerate() {
            if i == 0 {
                for b in f {
                    c.write_all(&[*b]).unwrap();
                    pause();
                }
            } else {
                // Cut at a place that moves along the frame.
                let at = 1 + (i * 7) % (f.len() - 1);
                c.write_all(&f[..at]).unwrap();
                pause();
                c.write_all(&f[at..]).unwrap();
                pause();
            }
        }
        let _ = answer_to(&mut c, 40);
    });
    let done = turn_until(&s, 20_000, |_| writer.is_finished());
    writer.join().unwrap();
    assert!(done, "the writes were not answered");
    assert!(s.stop());
    assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
    // Off, a frame's head goes on as an event of its own, which a strict
    // read refuses.
    // Under `group` each frame goes whole to the thread of its asks'
    // group: each thread's frames, in order, are a part of those sent.
    let trace = Trace::read(&RealDisk, dir.path()).map_err(|e| e.to_string())?;
    let mut all = 0;
    for life in &trace.lives {
        let events = events_of(&life.tape);
        let Some(up) = events.iter().find(|e| e.0 == kind::LINK_UP).map(|e| e.1) else { continue };
        let got: Vec<&Vec<u8>> = events.iter().filter(|e| e.0 == kind::FRAME && e.1 == up).map(|e| &e.2).collect();
        let mut sent = frames.iter();
        if !got.iter().all(|g| sent.any(|f| f == *g)) {
            return Err(format!("thread {}: a frame event that is no frame sent, or out of order", life.thread));
        }
        all += got.len();
    }
    if all != frames.len() {
        return Err(format!("{all} frame events on the client's link for {} frames sent", frames.len()));
    }
    Ok(())
}

/// The planted call's text, as the front's Node panics with it under
/// `group`: the hub hands the call whole to the front (spec/SHELL.md
/// 2.15).
const FAULT: &str = "kernel: a take, an open, a close or a fresh point on a thread of `Threads::Group` is the \
                     caller's fault: the hub hands form 12, 10 or 11 in its place (spec/SHELL.md 2.15)";

#[test]
fn a_kernel_fault_in_three_processes_loses_no_write() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let plants = Scratch::new();
    let fault: Vec<String> =
        (0..3).map(|i| plants.join(&format!("fault-{i}")).to_string_lossy().into_owned()).collect();
    let env = |i: usize| -> Vec<(&str, &str)> { vec![("FERO_BARE_FAULT", fault[i].as_str())] };
    let paths: Vec<&Path> = dirs.iter().map(Scratch::path).collect();
    let (hosts, mut procs) = cluster_up(&paths, env);
    let l = load_on(&hosts, 8, 0x5ab0_7a9e, true);
    assert!(until(|| l.answered() >= 300), "the first writes are answered");
    let mut leader = None;
    assert!(
        until(|| {
            leader = (0..3).filter_map(|i| procs[i].leads0().map(|t| (t, i))).max().map(|(_, i)| i);
            leader.is_some()
        }),
        "no leader of group 0"
    );
    let k = leader.unwrap();
    std::fs::write(&fault[k], b"").unwrap();
    let mut status = None;
    assert!(
        until(|| {
            status = procs[k].child.try_wait().unwrap();
            status.is_some()
        }),
        "server {k} did not stop at its fault"
    );
    std::fs::remove_file(&fault[k]).unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.unwrap().signal(), Some(6), "server {k} did not end by SIGABRT: {:?}", status.unwrap());
    // The error stream's last lines come on their own thread.
    let said = format!("kernel fault: {FAULT}");
    assert!(until(|| procs[k].errs().contains(&said)), "server {k} said: {:?}", procs[k].errs());
    let killed_at = l.answered();
    assert!(until(|| l.answered() >= killed_at + 50), "the two left answer no write");
    let mut commit = 0;
    assert!(
        until(|| {
            let live = (0..3).filter(|&i| i != k);
            commit = live.filter(|&i| procs[i].leads0().is_some()).map(|i| procs[i].at()[1]).max().unwrap_or(0);
            commit > 0
        }),
        "no commit read"
    );
    procs[k] = Proc::start_up(dirs[k].path(), &hosts, k, &env(k));
    assert!(until(|| procs[k].at()[0] >= commit), "server {k} applied {} of {commit}", procs[k].at()[0]);
    let more = l.answered();
    assert!(until(|| l.answered() >= more + 100), "no write answered after the restart");
    let stream = l.stream;
    let done = l.end();
    assert!(
        until(|| {
            let at: Vec<[u64; 4]> = procs.iter().map(Proc::at).collect();
            at.iter().all(|a| a[0] == a[1] && a[2] == a[3] && a[0] == at[0][0] && a[2] == at[0][2])
        }),
        "the three do not settle: {:?}",
        procs.iter().map(Proc::at).collect::<Vec<_>>()
    );
    procs.into_iter().for_each(Proc::stop);

    // Every life of every dir, replayed from the dir alone, some steps
    // with their seal held (kind 27, spec/SHELL.md 2.2).
    let mut holds = 0;
    for (i, d) in dirs.iter().enumerate() {
        let trace = Trace::read(&RealDisk, d.path()).unwrap();
        holds +=
            trace.lives.iter().map(|l| events_of(&l.tape).iter().filter(|e| e.0 == kind::HELD).count()).sum::<usize>();
        assert_eq!(epochs(&trace), if i == k { 2 } else { 1 }, "server {i}'s lives");
        let replayed = replay_dir(d.path()).unwrap();
        for ((epoch, r), life) in replayed.iter().zip(&trace.lives) {
            // The front took the planted call and faulted; each other
            // thread handed its tape and replays `same`.
            if i == k && *epoch == trace.lives[0].epoch && life.thread == 0 {
                let events = events_of(&life.tape);
                let inputs = events.iter().filter(|e| e.0 != kind::DIGEST && e.0 != kind::HELD).count();
                let inputs = u64::try_from(inputs).unwrap();
                let last = events.last().map(|e| e.0);
                assert_eq!(last, Some(kind::FRESH), "server {i}'s faulted life: its tape's last event");
                assert_eq!(*r, Replayed::Fault(inputs, FAULT.into()), "server {i}'s faulted life {epoch}");
            } else {
                assert!(matches!(r, Replayed::Same(n) if *n > 0), "server {i} life {epoch}: {r:?}");
            }
        }
    }
    assert!(holds > 0, "no life held a seal, so none replayed one");

    // Each dir booted: nothing told `done` is lost (BUILD 4.3).
    let logs: Vec<_> = (0..3).map(|i| logs(&read_back(dirs[i].path()))).collect();
    let g0 = group0(dirs[0].path());
    let lowest = logs.iter().map(|l| l[&g0].1).min().unwrap();
    for (i, l) in logs.iter().enumerate().skip(1) {
        let (a, b): (Vec<_>, Vec<_>) = (logs[0][&g0].0.range(..=lowest).collect(), l[&g0].0.range(..=lowest).collect());
        assert!(a == b, "group 0 differs on server {i} up to {lowest}");
    }
    let held = tokens(stream, logs[0][&g0].0.range(..=lowest).map(|(_, (_, b))| b.as_slice()));
    let twice: Vec<_> = held.iter().filter(|(_, c)| **c > 1).collect();
    assert!(twice.is_empty(), "writes held twice: {twice:?}");
    let lost: Vec<u64> = done.iter().map(|d| d.0).filter(|n| !held.contains_key(n)).collect();
    assert!(lost.is_empty(), "answered writes not held: {lost:?}");
}

/// How long a server that is to panic is left quiet first: well past the
/// age at which a quiet thread hands its tape's buffer, 200 ms.
const QUIET: Duration = Duration::from_millis(800);

/// The free count of a quiet row's disk, fixed: 1 TiB. On the real disk
/// another process's writes move the count, and a move of 64 KiB in a
/// thread's share posts it (spec/HEAL.md 2.11): an input in the quiet,
/// which its age may still hold at a copy, or which ends a tape's quiet.
const STILL: u64 = 1 << 40;

/// Starts one `bare` on a disk whose free count is fixed ([`STILL`]),
/// waits for it to be up and a quiet moment more, makes `switch`'s file,
/// and waits for it to end: its status, and its error stream's lines once
/// they have come. The dir is left for the caller.
fn one_that_panics(dir: &Scratch, switch: &str, said: &str) -> (std::process::ExitStatus, Vec<String>) {
    let hosts = ports(1);
    let plants = Scratch::new();
    let file = plants.join("plant").to_string_lossy().into_owned();
    let still = STILL.to_string();
    let mut p = Proc::start_up(dir.path(), &hosts, 0, &[(switch, file.as_str()), ("FERO_BARE_FREE", still.as_str())]);
    // A moment of life, so the tape holds inputs, and then of quiet, so no
    // buffer handed by its age (SHELL 2.9) ends near the panic. The quiet
    // starts once both groups lead: group 1 is made once group 0's first
    // entry applies (spec/HEAL.md 2.4), so it stands an election later.
    assert!(until(|| p.leads(0) && p.leads(1)), "the server leads both groups");
    thread::sleep(QUIET);
    std::fs::write(&file, b"").unwrap();
    let mut status = None;
    assert!(
        until(|| {
            status = p.child.try_wait().unwrap();
            status.is_some()
        }),
        "the process did not stop at its panic"
    );
    assert!(until(|| p.errs().iter().any(|l| l.contains(said))), "it said {:?}, not {said:?}", p.errs());
    (status.unwrap(), p.errs())
}

/// The panic hook in a real process: a panic on a thread that is not the
/// kernel thread ends the process by `SIGABRT`, with the panic's text on
/// its error stream. With the hook never aborting, the process goes on and
/// the row is red.
#[test]
fn a_panic_on_another_thread_aborts_the_process() {
    use std::os::unix::process::ExitStatusExt;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let (status, errs) = one_that_panics(&dir, "FERO_BARE_PANIC", "a planted panic");
    assert_eq!(status.signal(), Some(6), "not SIGABRT: {status:?}");
    assert!(
        !errs.iter().any(|l| l.starts_with("kernel fault:")),
        "a kernel fault was said for another thread: {errs:?}"
    );
}

/// A panic on the kernel thread outside a step (SHELL 2.9) is a kernel
/// fault: the process ends by `SIGABRT` with `kernel fault:` on its error
/// stream, after the tape was written, and the tape replays `same`. A
/// quiet thread hands its buffer once more within 210 ms of its last input
/// that is no tick, so a tape whose ticks go on 400 ms and more after that
/// input is the fault's.
#[test]
fn a_panic_on_the_kernel_thread_outside_a_step_writes_the_tape_and_aborts() {
    use std::os::unix::process::ExitStatusExt;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let said = "kernel fault: a planted panic on the kernel thread, outside a step";
    let (status, _) = one_that_panics(&dir, "FERO_BARE_PANIC_KERNEL", said);
    assert_eq!(status.signal(), Some(6), "not SIGABRT: {status:?}");
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    assert_eq!(epochs(&trace), 1);
    assert!(trace.lives.len() >= 3, "a front and a thread a group: {}", trace.lives.len());
    for l in &trace.lives {
        let quiet = Duration::from_nanos(quiet_end_ns(&l.tape));
        assert!(quiet >= QUIET / 2, "thread {}'s tape ends {quiet:?} after its last input", l.thread);
    }
    let replayed = replay_dir(dir.path()).unwrap();
    assert!(replayed.iter().all(|r| matches!(r.1, Replayed::Same(n) if n > 0)), "{replayed:?}");
}

/// The time from the last tick before a tape's last input that is no tick
/// to its last tick, by the ticks' steady clock.
fn quiet_end_ns(tape: &[u8]) -> u64 {
    let mut r = wire::Reader::new(&tape[usize::try_from(wire::file::HEADER).unwrap()..]);
    let (mut now, mut last) = (0, 0);
    while !r.is_done() {
        match r.tape_event().unwrap() {
            Event::Tick { steady_ns, .. } => now = steady_ns,
            Event::Digest { .. } => {}
            _ => last = now,
        }
    }
    now - last
}

/// A panic of the line's hub, on the main thread of a real process
/// (spec/SHELL.md 2.15): a kernel fault, the process ended by `SIGABRT`
/// after every kernel thread wrote its tape, the front's to the record of
/// the call that faulted, and each replays `same`. With the panic hook
/// stopping the process at the panic, as at any other of the main
/// thread's, no tape is on disk and nothing says `kernel fault:`.
#[test]
fn a_panic_in_the_line_s_hub_writes_every_tape_and_aborts() {
    use std::os::unix::process::ExitStatusExt;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let said = "kernel fault: kernel: a hand-in that does not read as entries, each a local link, then a message, is the caller's fault (SHAPES 10.1 call 1)";
    let (status, _) = one_that_panics(&dir, "FERO_BARE_FAULT_HUB", said);
    assert_eq!(status.signal(), Some(6), "not SIGABRT: {status:?}");
    let trace = Trace::read(&RealDisk, dir.path()).unwrap();
    assert_eq!((epochs(&trace), trace.lives.len()), (1, 3), "a front and a thread a group");
    let last = events_of(&trace.lives[0].tape).last().map(|e| e.0);
    assert_eq!((trace.lives[0].thread, last), (0, Some(kind::CALL)), "the front's tape ends at the call's record");
    let replayed = replay_dir(dir.path()).unwrap();
    assert!(replayed.iter().all(|r| matches!(r.1, Replayed::Same(n) if n > 0)), "{replayed:?}");
}

/// `bare`'s listen (`FERO_BARE_LISTEN`), names
/// whole rows by a count of 0 fields: its call is on the tape, and the
/// tape reads and replays `same`. An empty list of fields is not a count
/// and leaves the tape unread.
#[test]
fn bare_s_listen_leaves_a_tape_that_replays() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let hosts = ports(1);
    let p = Proc::start_up(dir.path(), &hosts, 0, &[("FERO_BARE_LISTEN", "1")]);
    assert!(until(|| p.leads0().is_some()), "the server leads");
    p.stop();
    all_same(&dir, 1);
}
