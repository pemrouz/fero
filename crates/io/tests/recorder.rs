//! The recorder in the shell, replayed (spec/SHELL.md 2.9, "As built at
//! H7"; RECORDER R11 and R14): a real dir is a trace as it stands, and
//! each life of it replays `same` through the world's loop.
//!
//! - `a_server_of_ones_lives_replay_the_same`: two lives of one server in
//!   this process, the second restoring the first's writes.
//! - `a_quiet_servers_tapes_are_on_disk`: a dir copied while its server
//!   runs quiet, as a hard kill leaves it, under both settings (2.15, "As
//!   built at HT6: the picks", 14).
//! - `a_clean_stop_s_rows_all_reach_the_journal`: a stop while the disk
//!   holds the journal's write and more buffers wait than its queue takes,
//!   under each setting (2.15, "The clean stop: the picks", 4).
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
//!   (SHELL 2.9, "H7's review fixes", pick 2): one real `bare` each, the
//!   panic made by `FERO_BARE_PANIC` and `FERO_BARE_PANIC_KERNEL`.
//! - `bare_s_listen_leaves_a_tape_that_replays`: `bare` with its listen
//!   on, its tape read and replayed.
//!
//! Since HT4 (spec/SHELL.md 2.15, as built at HT4, pick 17) every server
//! here runs a kernel thread a group (`group`, `bare`'s default), so each
//! life is a tape a kernel thread, and each thread's replays `same`.

mod common;

use std::io::{self as stdio, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::{Disk, FileId, Handle, RealDisk};
use ::io::kthread::{self, Call, Loop};
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Trace;
use ::io::{journal, lease, links, tape};
use common::bare::{boot_dir, cluster_up, group0, load_on, logs, ports, tokens, until, Proc, LEASE};
use common::grows;
use common::replay::{replay_dir, replay_life, Replayed};
use common::Scratch;
use kernel::resource_id;
use wire::answer::DONE;
use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::tape::{kind, Event};
use wire::value::{put_value, Value};
use wire::Keys;

/// One test at a time: a replay switches every rule on for the whole
/// process, and the split-socket test switches one off.
static ONE: Mutex<()> = Mutex::new(());

/// What the server's threads stopped with, if anything.
type Halts = Arc<Mutex<Vec<String>>>;

fn port() -> String {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()
}

fn opts(dir: &Scratch, hosts: &[String], disk: Arc<dyn Disk>, halts: &Halts) -> Opts {
    let h = Arc::clone(halts);
    let l = Arc::clone(halts);
    Opts {
        project: "shop".into(),
        hosts: hosts.to_vec(),
        me: 0,
        dir: dir.path().to_path_buf(),
        disk,
        lease: lease::Dials::SHELL,
        journal: journal::Dials { segment: 16 << 20, margin: 6 << 20, ..journal::Dials::SHELL },
        links: links::Dials::default(),
        raft: kernel::Dials::default(),
        flow: kernel::flow::Dials::default(),
        run: Loop::SHELL,
        tape: tape::Dials::SHELL,
        wake: Some(kthread::unpark(thread::current())),
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        early: false,
        asks: None,
        tape_off: false,
        split: false,
        tls: None,
        meter: None,
        threads: ::io::tape::Threads::Group,
    }
}

/// Turns after each wake until `what` holds, at most `ms`: whether it did.
fn turn_until(s: &Server, ms: u64, what: impl Fn(&Server) -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut room = Room::new(1 << 20);
    while Instant::now() < end {
        // A turn only after a wake, as the page's main thread (SHELL 2.2,
        // "H6's review fixes").
        if s.wait_wake(Duration::from_millis(5)) {
            let _ = s.turn(&mut room, None);
        }
        if what(s) {
            return true;
        }
    }
    false
}

fn leads(s: &Server) -> bool {
    let st = s.stats();
    st.leads[0].load(Ordering::Acquire) && st.leads[1].load(Ordering::Acquire)
}

/// `n` writes through `load` while the test thread turns.
fn writes(s: &Server, hosts: &[String], n: u64, stream: u64) {
    let stop = Arc::new(AtomicBool::new(false));
    let o = load::Opts::new("shop", hosts, "orders", stream);
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(n, &st, true));
    assert!(turn_until(s, 30_000, |_| writer.is_finished()), "load ends");
    writer.join().unwrap().unwrap();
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    for (life, stream) in [(1, 0x11), (2, 0x22)] {
        let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), &halts)).unwrap();
        let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
        assert!(turn_until(&s, 10_000, leads), "life {life} leads");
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

/// A quiet thread's tape is on disk within 200 ms (spec/SHELL.md 2.15, "As
/// built at HT6: the picks", 14): a few writes, half a second with nothing
/// asked, and the dir copied while its server still runs. Each thread's
/// tape in the copy is the start of the one the stop leaves, and all that
/// is missing from it is ticks and the stop's own digest, so every input of
/// every write answered is there; each replays `same`.
#[test]
fn a_quiet_servers_tapes_are_on_disk() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for (threads, tapes) in [(tape::Threads::One, 1), (tape::Threads::Group, 3)] {
        let (dir, copy) = (Scratch::new(), Scratch::new());
        let hosts = vec![port()];
        let halts: Halts = Arc::default();
        let s = Server::start(Opts { threads, ..opts(&dir, &hosts, Arc::new(RealDisk), &halts) }).unwrap();
        let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
        assert!(turn_until(&s, 10_000, leads), "{threads:?}: leads");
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

/// A clean stop's rows all reach the journal (spec/SHELL.md 2.15, "The
/// clean stop: the picks", 4): 3,000 frames of a write each stepped while
/// the disk holds the journal's write, so that most of their rows wait on
/// the kernel thread's own outbox (the journal's queue takes 1,024), then a
/// stop, the disk let go 300 ms after it. Each write on the tape is an
/// entry in the journal. Red on HT5's stop: the thread ended with its
/// outbox full, and its rows went with it.
#[test]
fn a_clean_stop_s_rows_all_reach_the_journal() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for threads in [tape::Threads::One, tape::Threads::Group, tape::Threads::Shared(2)] {
        let dir = Scratch::new();
        let hosts = vec![port()];
        let halts: Halts = Arc::default();
        let disk = Arc::new(SlowReads::default());
        let as_disk: Arc<dyn Disk> = Arc::clone(&disk) as Arc<dyn Disk>;
        let s = Server::start(Opts { threads, ..opts(&dir, &hosts, as_disk, &halts) }).unwrap();
        let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
        assert!(turn_until(&s, 10_000, leads), "{threads:?}: leads");
        let mut c = TcpStream::connect(&hosts[0]).unwrap();
        c.write_all(&hello_frame()).unwrap();
        disk.held.store(true, Ordering::Release);
        let all: Vec<u8> = (1..=3_000).flat_map(|n| ask_frame(n, false)).collect();
        c.write_all(&all).unwrap();
        let asks = |s: &Server| s.views().iter().map(|v| v.stats.asks.load(Ordering::Acquire)).sum::<u64>();
        assert!(turn_until(&s, 10_000, |s| asks(s) > 3_000), "{threads:?}: {} inputs stepped", asks(&s));
        let stopper = thread::spawn(move || s.stop());
        thread::sleep(Duration::from_millis(300));
        disk.held.store(false, Ordering::Release);
        assert!(stopper.join().unwrap(), "{threads:?}: stops cleanly");
        assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
        let trace = Trace::read(&RealDisk, dir.path()).unwrap();
        let link = |e: &(u8, u32, Vec<u8>)| e.0 == kind::FRAME;
        let taken: usize = trace.lives.iter().map(|l| events_of(&l.tape).iter().filter(|e| link(e)).count()).sum();
        let rows: usize = trace.journals.iter().map(|j| j.2.len()).sum();
        assert!(taken >= 3_000, "{threads:?}: {taken} frames on the tapes");
        assert!(rows >= taken, "{threads:?}: {rows} rows in the journal, {taken} writes on the tapes");
        for (epoch, r) in replay_dir(dir.path()).unwrap() {
            assert!(matches!(r, Replayed::Same(n) if n > 0), "{threads:?} life {epoch}: {r:?}");
        }
    }
}

/// Both groups' threads paused, their journal outboxes past a cap of 4 KiB
/// while the disk holds the journal's write; then a stop, the disk let go
/// 300 ms after it. Each thread took its part of every one of 1,400 frames
/// (spec/SHELL.md 2.15, "The clean stop: the picks", 8 (a)). Red before:
/// the last pass's first step set the pause again, and the asks after it
/// stayed on the thread's queue.
#[test]
fn a_clean_stop_steps_the_asks_a_pause_holds() {
    const FRAMES: u64 = 1_400;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for threads in [tape::Threads::Group, tape::Threads::Shared(2)] {
        let dir = Scratch::new();
        let hosts = vec![port()];
        let halts: Halts = Arc::default();
        let disk = Arc::new(SlowReads::default());
        let mut o = Opts { threads, ..opts(&dir, &hosts, Arc::clone(&disk) as Arc<dyn Disk>, &halts) };
        o.run.outbox = 4 << 10;
        let s = Server::start(o).unwrap();
        let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
        assert!(turn_until(&s, 10_000, leads), "{threads:?}: leads");
        let mut c = TcpStream::connect(&hosts[0]).unwrap();
        c.write_all(&hello_frame()).unwrap();
        disk.held.store(true, Ordering::Release);
        let mut all = Vec::new();
        for n in 1..=FRAMES {
            let mut m = Vec::new();
            grows::write(&mut m, 2 * n, n, 0);
            grows::write(&mut m, 2 * n + 1, n, 1);
            all.extend_from_slice(&grows::sealed(&m));
        }
        c.write_all(&all).unwrap();
        let paused = |s: &Server| s.views().iter().filter(|v| v.stats.paused.load(Ordering::Acquire)).count();
        assert!(turn_until(&s, 10_000, |s| paused(s) == 2), "{threads:?}: {} threads paused, not 2", paused(&s));
        let stopper = thread::spawn(move || s.stop());
        thread::sleep(Duration::from_millis(300));
        disk.held.store(false, Ordering::Release);
        assert!(stopper.join().unwrap(), "{threads:?}: stops cleanly");
        assert!(halts.lock().unwrap().is_empty(), "{:?}", halts.lock().unwrap());
        let took: Vec<(u64, u64)> =
            grows::places(dir.path()).unwrap().iter().map(|(t, p)| (*t, p.len() as u64)).collect();
        assert_eq!(took.len(), 2, "{threads:?}: taken in part by thread: {took:?}");
        assert_eq!(took[0].1, took[1].1, "{threads:?}: frames taken in part by thread: {took:?}");
        assert!(took[0].1 > 1_024, "{threads:?}: more than an inbox holds: {took:?}");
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let disk = Arc::new(SlowReads::default());
    let s = Server::start(opts(&dir, &hosts, Arc::clone(&disk) as Arc<dyn Disk>, &halts)).unwrap();
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "leads");
    let views = s.views();
    let held = Arc::clone(&views[1].stats);
    grows::held_through(&held).unwrap();
    disk.held.store(true, Ordering::Release);
    let mut c = TcpStream::connect(&hosts[0]).unwrap();
    c.write_all(&hello_frame()).unwrap();
    for n in 1..=9 {
        let mut m = Vec::new();
        grows::write(&mut m, 2 * n, n, 0);
        grows::write(&mut m, 2 * n + 1, n, 1);
        c.write_all(&grows::sealed(&m)).unwrap();
    }
    thread::sleep(Duration::from_millis(200));
    let from = Instant::now();
    let stopper = thread::spawn(move || s.stop());
    let ended = |k: usize| views[k].stats.tape_closed.load(Ordering::Acquire);
    while !(ended(0) && ended(2)) && from.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(ended(0) && ended(2), "the other threads never ended");
    disk.fails.store(true, Ordering::Release);
    disk.held.store(false, Ordering::Release);
    thread::sleep(Duration::from_millis(200));
    held.gap.store(0, Ordering::Release);
    let _ = stopper.join().unwrap();
    let took = from.elapsed();
    let why = halts.lock().unwrap().clone();
    assert!(why.len() == 1 && why[0].contains("dir-condemned"), "the halt: {why:?}");
    assert!(took < Duration::from_secs(5), "the stop took {took:?}");
}

/// The real disk, with each read of a journal segment made `ms` long once
/// `on` is set, a restore that takes its time; and with each write of rows
/// (the journal thread alone calls `write_at`) waiting while `held` is set,
/// and failing once `fails` is.
#[derive(Debug, Default)]
struct SlowReads {
    ms: u64,
    on: AtomicBool,
    held: AtomicBool,
    fails: AtomicBool,
}

impl SlowReads {
    fn slow(&self, path: &Path) {
        let segment = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("journal-"));
        if segment && self.on.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(self.ms));
        }
    }
}

impl Disk for SlowReads {
    fn create_new(&self, path: &Path) -> stdio::Result<Handle> {
        RealDisk.create_new(path)
    }
    fn open_read(&self, path: &Path) -> stdio::Result<Handle> {
        RealDisk.open_read(path)
    }
    fn open_write(&self, path: &Path) -> stdio::Result<Handle> {
        RealDisk.open_write(path)
    }
    fn read_at(&self, h: &Handle, at: u64, buf: &mut [u8]) -> stdio::Result<usize> {
        self.slow(h.path());
        RealDisk.read_at(h, at, buf)
    }
    fn read_all(&self, h: &Handle) -> stdio::Result<Vec<u8>> {
        self.slow(h.path());
        RealDisk.read_all(h)
    }
    fn write_all_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> stdio::Result<()> {
        RealDisk.write_all_at(h, at, bytes)
    }
    fn write_at(&self, h: &Handle, at: u64, bytes: &[u8]) -> stdio::Result<usize> {
        while self.held.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(1));
        }
        if self.fails.load(Ordering::Acquire) {
            return Err(stdio::Error::other("a planted failure"));
        }
        RealDisk.write_at(h, at, bytes)
    }
    fn sync_data(&self, h: &Handle) -> stdio::Result<()> {
        RealDisk.sync_data(h)
    }
    fn sync_all(&self, h: &Handle) -> stdio::Result<()> {
        RealDisk.sync_all(h)
    }
    fn reserve(&self, h: &Handle, len: u64) -> stdio::Result<()> {
        RealDisk.reserve(h, len)
    }
    fn cut(&self, h: &Handle, len: u64) -> stdio::Result<()> {
        RealDisk.cut(h, len)
    }
    fn size(&self, h: &Handle) -> stdio::Result<u64> {
        RealDisk.size(h)
    }
    fn size_of(&self, path: &Path) -> stdio::Result<u64> {
        RealDisk.size_of(path)
    }
    fn modified_ns(&self, h: &Handle) -> stdio::Result<u64> {
        RealDisk.modified_ns(h)
    }
    fn set_modified_ns(&self, h: &Handle, ns: u64) -> stdio::Result<()> {
        RealDisk.set_modified_ns(h, ns)
    }
    fn hard_link(&self, from: &Path, to: &Path) -> stdio::Result<()> {
        RealDisk.hard_link(from, to)
    }
    fn rename(&self, from: &Path, to: &Path) -> stdio::Result<()> {
        RealDisk.rename(from, to)
    }
    fn remove_file(&self, path: &Path) -> stdio::Result<()> {
        RealDisk.remove_file(path)
    }
    fn create_dir(&self, path: &Path) -> stdio::Result<()> {
        RealDisk.create_dir(path)
    }
    fn sync_dir(&self, path: &Path) -> stdio::Result<()> {
        RealDisk.sync_dir(path)
    }
    fn list(&self, path: &Path) -> stdio::Result<Vec<String>> {
        RealDisk.list(path)
    }
    fn read_small(&self, path: &Path) -> stdio::Result<Vec<u8>> {
        RealDisk.read_small(path)
    }
    fn read_link(&self, path: &Path) -> stdio::Result<String> {
        RealDisk.read_link(path)
    }
    fn hold(&self, h: &Handle) -> stdio::Result<bool> {
        RealDisk.hold(h)
    }
    fn file_id(&self, h: &Handle) -> stdio::Result<FileId> {
        RealDisk.file_id(h)
    }
    fn file_id_of(&self, path: &Path) -> stdio::Result<FileId> {
        RealDisk.file_id_of(path)
    }
}

/// A client's `HELLO`, framed alone.
fn hello_frame() -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    let h = Hello {
        project: "shop",
        version: VERSION,
        lowest: VERSION,
        role: Role::Client,
        member: [0; 16],
        nonce: [6; 16],
    };
    put_hello(&mut f, &h).unwrap();
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// A frame of one `ASK`, ask `n`: a root call of method `m` when `root`
/// (numbered 0, as a call with no row is), else a write of `[part0,
/// "s<n>"]`, number `n` of stream 91.
fn ask_frame(n: u64, root: bool) -> Vec<u8> {
    let number = if root { 0 } else { n };
    let mut f = Vec::new();
    begin(&mut f);
    let head = AskHead {
        ask: n,
        kind: if root { AskKind::Call } else { AskKind::Write },
        resource: resource_id("shop", "orders"),
        check: None,
        stream: 91,
        number,
        floor: number,
        copy: 0,
        call_id: n,
        time_left: 5_000,
        before: number.saturating_sub(1),
        stage: 0,
        path: NO_PATH,
        count: u64::from(!root),
    };
    let at = begin_ask(&mut f, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(i32::try_from(n).unwrap()));
    if root {
        put_call(&mut f, "m", &v);
    } else {
        let part = load::part0();
        let row = format!("s{n}");
        put_ask_write(&mut f, Type::Update, &[Step::Text(&part), Step::Text(&row)], &[], None, Some(&v), Guard::None);
    }
    end_message(&mut f, at, 0).unwrap();
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// The code of the answer to ask `ask` on `s`, once it comes; `None` if
/// the link ends first.
fn answer_to(s: &mut TcpStream, ask: u64) -> Option<u8> {
    let mut inb = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        while inb.len() >= 12 {
            let len = usize::try_from(u32::from_le_bytes([inb[4], inb[5], inb[6], inb[7]])).unwrap();
            if inb.len() < 12 + len {
                break;
            }
            let f: Vec<u8> = inb.drain(..12 + len).collect();
            for m in frame::read(&f, CAP).unwrap().messages() {
                if m.verb == ANSWER {
                    let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                    if a.ask == ask {
                        return Some(a.code);
                    }
                }
            }
        }
        match s.read(&mut buf) {
            Ok(0) | Err(_) => return None,
            Ok(n) => inb.extend_from_slice(&buf[..n]),
        }
    }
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

/// Pick 16's wait (spec/SHELL.md 7.5; server/DESIGN.md 7.2): a root call
/// sent right after an open whose restore is slow is taken at once, waits
/// in Node for its resource's kind 10, and is answered `done` once the
/// turn hands in its end. Its frame is on the tape before the open's last
/// boot piece, and both lives replay `same`.
#[test]
fn a_root_call_during_a_slow_restore_waits_for_its_open() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), &halts)).unwrap();
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "the first life leads");
    writes(&s, &hosts, 1_000, 0x16);
    assert!(s.stop());

    // The second life: its boot reads at full speed, its open's restore
    // slowly.
    let disk = Arc::new(SlowReads { ms: 300, ..SlowReads::default() });
    let s = Server::start(opts(&dir, &hosts, Arc::clone(&disk) as Arc<dyn Disk>, &halts)).unwrap();
    disk.on.store(true, Ordering::Release);
    let from = Instant::now();
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    let mut c = TcpStream::connect(&hosts[0]).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    c.write_all(&hello_frame()).unwrap();
    c.write_all(&ask_frame(1, true)).unwrap();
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
    let hosts = vec![port()];
    let halts: Halts = Arc::default();
    let s = Server::start(opts(&dir, &hosts, Arc::new(RealDisk), &halts)).unwrap();
    let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    assert!(turn_until(&s, 10_000, leads), "the server leads");
    let frames: Vec<Vec<u8>> = (1..=40).map(|n| ask_frame(n, false)).collect();
    let sent = frames.clone();
    let writer = thread::spawn(move || {
        let mut c = TcpStream::connect(&hosts[0]).unwrap();
        c.set_nodelay(true).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        c.write_all(&hello_frame()).unwrap();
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
/// `group`: the hub hands the call whole to the front (spec/SHELL.md 2.15,
/// as built at HT4, pick 6).
const FAULT: &str = "kernel: a take, an open, a close or a fresh point on a thread of `Threads::Group` is the \
                     caller's fault: the hub hands form 12, 10 or 11 in its place (spec/SHELL.md 2.15, as built at \
                     HT1, pick 1)";

#[test]
fn a_kernel_fault_in_three_processes_loses_no_write() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let plants = Scratch::new();
    let fault: Vec<String> =
        (0..3).map(|i| plants.join(&format!("fault-{i}")).to_string_lossy().into_owned()).collect();
    let env = |i: usize| -> Vec<(&str, &str)> {
        let mut e = LEASE.to_vec();
        e.push(("FERO_BARE_FAULT", fault[i].as_str()));
        e
    };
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
    procs[k] = Proc::start(dirs[k].path(), &hosts, k, &env(k));
    assert!(until(|| procs[k].up()), "server {k} is not up again");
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
    for (i, p) in procs.into_iter().enumerate() {
        assert!(p.stop(), "server {i} did not stop cleanly");
    }

    // Every life of every dir, replayed from the dir alone.
    for (i, d) in dirs.iter().enumerate() {
        let trace = Trace::read(&RealDisk, d.path()).unwrap();
        assert_eq!(epochs(&trace), if i == k { 2 } else { 1 }, "server {i}'s lives");
        let replayed = replay_dir(d.path()).unwrap();
        for ((epoch, r), life) in replayed.iter().zip(&trace.lives) {
            // The front took the planted call and faulted; each other
            // thread handed its tape and replays `same`.
            if i == k && *epoch == trace.lives[0].epoch && life.thread == 0 {
                let events = events_of(&life.tape);
                let inputs = u64::try_from(events.iter().filter(|e| e.0 != kind::DIGEST).count()).unwrap();
                let last = events.last().map(|e| e.0);
                assert_eq!(last, Some(kind::FRESH), "server {i}'s faulted life: its tape's last event");
                assert_eq!(*r, Replayed::Fault(inputs, FAULT.into()), "server {i}'s faulted life {epoch}");
            } else {
                assert!(matches!(r, Replayed::Same(n) if *n > 0), "server {i} life {epoch}: {r:?}");
            }
        }
    }

    // Each dir booted: nothing told `done` is lost (BUILD 4.3).
    let logs: Vec<_> = (0..3).map(|i| logs(&boot_dir(dirs[i].path(), &hosts, i))).collect();
    let g0 = group0();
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

/// Starts one `bare`, waits for it to be up and a quiet moment more, makes
/// `switch`'s file, and waits for it to end: its status, and its error stream's lines once they
/// have come. The dir is left for the caller.
fn one_that_panics(dir: &Scratch, switch: &str, said: &str) -> (std::process::ExitStatus, Vec<String>) {
    let hosts = ports(1);
    let plants = Scratch::new();
    let file = plants.join("plant").to_string_lossy().into_owned();
    let mut p = Proc::start(dir.path(), &hosts, 0, &[(switch, file.as_str())]);
    assert!(until(|| p.up()), "the server is up");
    // A moment of life, so the tape holds inputs, and then of quiet, so no
    // buffer handed by its age (SHELL 2.15, HT6's pick 14) ends near the
    // panic.
    assert!(until(|| p.leads0().is_some()), "the server leads");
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

/// The panic hook in a real process (the review's plant P8): a panic on a
/// thread that is not the kernel thread ends the process by `SIGABRT`, with
/// the panic's text on its error stream. With the hook never aborting, the
/// process goes on and the row is red.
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

/// A panic on the kernel thread outside a step (SHELL 2.9, "H7's review
/// fixes", pick 2) is a kernel fault: the process ends by `SIGABRT` with
/// `kernel fault:` on its error stream, after the tape was written, and the
/// tape replays `same`. A quiet thread hands its buffer once more within
/// 210 ms of its last input that is no tick, so a tape whose ticks go on
/// 400 ms and more after that input is the fault's.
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
/// (spec/SHELL.md 2.15, as built at HT5, pick 6): a kernel fault, the
/// process ended by `SIGABRT` after every kernel thread wrote its tape, the
/// front's to the record of the call that faulted, and each replays `same`.
/// With the panic hook stopping the process at the panic, as at any other
/// of the main thread's, no tape is on disk and nothing says `kernel
/// fault:`.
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

/// `bare`'s listen (`FERO_BARE_LISTEN`), the hop's reading's switch, names
/// whole rows by a count of 0 fields: its call is on the tape, and the
/// tape reads and replays `same`. An empty list of fields is not a count
/// and leaves the tape unread.
#[test]
fn bare_s_listen_leaves_a_tape_that_replays() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = Scratch::new();
    let hosts = ports(1);
    let p = Proc::start(dir.path(), &hosts, 0, &[("FERO_BARE_LISTEN", "1")]);
    assert!(until(|| p.up()), "the server is up");
    assert!(until(|| p.leads0().is_some()), "the server leads");
    assert!(p.stop(), "the server stops cleanly");
    all_same(&dir, 1);
}
