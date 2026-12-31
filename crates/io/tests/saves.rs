//! A server saves its groups' rows by itself, and a restart reads them and
//! the lines after them, not the whole log (spec/DISK.md 2.7): real servers
//! of one on real sockets, with a small `save` dial, on the real disk or a
//! `FaultDisk`.

mod common;

use std::collections::BTreeMap;
use std::io;
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ::io::disk::{Disk, Hooked, RealDisk};
use ::io::hold::hold_line;
use ::io::journal;
use ::io::kthread::Call;
use ::io::line::TAKE_ROOM;
use ::io::load::{self, token, Load};
use ::io::room::Room;
use ::io::saves;
use ::io::server::{Opts, Server};
use ::io::tape::{Threads, Trace};
use wire::code;
use wire::file::put_header;
use wire::num::Reader;
use wire::start::{read_start, Start, Table};
use wire::tape::Event;

use common::client::{fresh_read_of, hello};
use common::fault::{FaultDisk, Keep, Op, World};
use common::replay::{replay_dir, Replayed};
use common::server::{halted, leads, open, opts, ports, turn_all, turn_until, Halts};
use common::{who, Scratch, DIALS};

/// The rows written over, each in a partition of its own, over both groups.
const ROWS: u64 = 40;

/// The bytes of a value.
const BYTES: usize = 8000;

/// One test's servers: their root, their address, and what stopped them.
struct Root {
    dir: Scratch,
    hosts: Vec<String>,
    halts: Halts,
    threads: Threads,
    /// The bytes logged between a group's saves.
    save: u64,
}

impl Root {
    fn new(threads: Threads, save: u64) -> Root {
        Root { dir: Scratch::new(), hosts: ports(1), halts: Halts::default(), threads, save }
    }

    /// The next server, its table open and led.
    #[track_caller]
    fn start(&self, disk: Arc<dyn Disk>) -> Server {
        let s = self.began(disk).unwrap();
        assert!(turn_until(&s, 10_000, leads), "the server leads both groups: {:?}", s.why("orders"));
        s
    }

    fn began(&self, disk: Arc<dyn Disk>) -> Result<Server, String> {
        let shell = journal::Dials::SHELL;
        let small = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, ..shell };
        let journal = journal::Dials { piece: 64 << 10, save: self.save, ..small };
        let o = opts(&self.dir, &self.hosts, 0, &self.halts);
        let s = Server::start(Opts { disk, journal, lease: DIALS, threads: self.threads, ..o });
        let s = s.map_err(|e| e.to_string())?;
        open(&s, "orders");
        Ok(s)
    }

    /// `n` writes of a client under `stream`, over [`ROWS`] rows, each in a
    /// partition of its own, while this thread turns `s`; what was answered,
    /// by row: its last write.
    fn wrote(&self, s: &Server, stream: u64, n: u64) -> BTreeMap<u64, u64> {
        let o = load::Opts::new("shop", &self.hosts, "orders", stream);
        let mut l = Load::new(load::Opts { window: 64, rows: ROWS, bytes: BYTES, spread: true, ..o });
        let stop = Arc::new(AtomicBool::new(false));
        let over = Arc::clone(&stop);
        let writer = thread::spawn(move || {
            let _ = l.run(n, &over, false);
            l.done().to_vec()
        });
        let ended = || writer.is_finished() || !halted(&self.halts).is_empty();
        assert!(turn_all(&[s], &mut Room::new(TAKE_ROOM), 60_000, ended), "the writes end");
        stop.store(true, Ordering::Release);
        let mut last = BTreeMap::new();
        for (n, _) in writer.join().unwrap() {
            let l = last.entry(n % ROWS).or_default();
            *l = n.max(*l);
        }
        last
    }

    /// Group `g`'s newest `start`.
    fn newest(&self, g: u16) -> Start {
        let folder = self.folder(g);
        let starts = std::fs::read_dir(&folder).unwrap().filter_map(|e| {
            let name = e.unwrap().file_name().into_string().ok()?;
            let n: u64 = name.strip_prefix("start-")?.split_once('-')?.0.parse().ok()?;
            (!name.ends_with(".new")).then_some((n, name))
        });
        let (_, name) = starts.max().expect("a start");
        read_start(&std::fs::read(folder.join(name)).unwrap()).unwrap()
    }

    fn folder(&self, g: u16) -> PathBuf {
        self.dir.path().join("data/orders").join(g.to_string())
    }

    /// The names in group `g`'s `rows/`.
    fn files(&self, g: u16) -> Vec<String> {
        let Ok(names) = std::fs::read_dir(self.folder(g).join("rows")) else { return Vec::new() };
        names.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
    }

    /// Each row read fresh from `s` holds its last
    /// answered write under `stream`, or a later one.
    fn holds(&self, s: &Server, stream: u64, last: &BTreeMap<u64, u64>) {
        let Table::Kept(id) = self.newest(0).table else { panic!("the table has no id") };
        let host = self.hosts[0].clone();
        let rows: Vec<u64> = last.keys().copied().collect();
        let reader = thread::spawn(move || {
            let mut at = TcpStream::connect(host).unwrap();
            at.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            at.write_all(&hello()).unwrap();
            let mut subs = 1u64..;
            let mut read = |r| loop {
                match fresh_read_of(&mut at, &id, subs.next().unwrap(), (&format!("p{r}"), "r")) {
                    // Not now: a client asks again.
                    Err(code::RETRY) => thread::sleep(Duration::from_millis(5)),
                    got => return (r, got),
                }
            };
            rows.into_iter().map(&mut read).collect::<Vec<_>>()
        });
        assert!(turn_all(&[s], &mut Room::new(TAKE_ROOM), 20_000, || reader.is_finished()), "the reads end");
        let head = token(stream, 0);
        let head = &head[..head.len() - 10];
        for (r, got) in reader.join().unwrap() {
            let got = String::from_utf8_lossy(&got.unwrap().unwrap_or_default()).into_owned();
            let at = got.find(head).unwrap_or_else(|| panic!("row p{r} of stream {stream} reads {got:?}"));
            let n: u64 = got[at + head.len()..][..10].parse().unwrap();
            assert!(n >= last[&r], "row p{r} holds write {n}, and {} was answered", last[&r]);
        }
    }

    /// Every life of the root replays the same from its files alone.
    fn replays(&self) {
        let trace = Trace::read(&RealDisk, self.dir.path()).unwrap();
        for ((life, r), t) in replay_dir(self.dir.path()).unwrap().iter().zip(&trace.lives) {
            assert!(matches!(r, Replayed::Same(_)), "life {life} thread {}: {r:?}", t.thread);
        }
    }

    /// What life `life`'s restores were given: the runs of saved rows, and
    /// the rows of the log.
    fn read(&self, life: u64) -> (usize, u64) {
        let trace = Trace::read(&RealDisk, self.dir.path()).unwrap();
        let (mut runs, mut rows) = (0, 0);
        for t in trace.lives.iter().filter(|t| t.epoch == life) {
            for e in wire::tape::read(&t.tape).unwrap().iter() {
                match e {
                    Event::Load { .. } => runs += 1,
                    Event::Boot { first, last, .. } => rows += (last + 1).saturating_sub(first),
                    _ => {}
                }
            }
        }
        (runs, rows)
    }
}

fn a_restart_reads_the_saved_rows(threads: Threads) {
    let root = Root::new(threads, 512 << 10);
    let s = root.start(Arc::new(RealDisk));
    let first = root.wrote(&s, 0x10, 2000);
    root.holds(&s, 0x10, &first);
    let saved = |g| root.newest(g).saved;
    assert!(turn_until(&s, 5_000, |_| (0..2).all(|g| saved(g).is_some())), "both groups are saved");
    assert!(s.stop());
    let before = [saved(0), saved(1)].map(|s| s.expect("saved").index);

    // The next start loads them, and reads the lines past their marks alone.
    let s = root.start(Arc::new(RealDisk));
    root.holds(&s, 0x10, &first);
    let second = root.wrote(&s, 0x20, 2000);
    assert!(turn_until(&s, 5_000, |_| (0..2).all(|g| saved(g).unwrap().index > before[usize::from(g)])), "saved again");
    assert!(s.stop());

    // And the one after it loads what that one saved.
    let s = root.start(Arc::new(RealDisk));
    root.holds(&s, 0x20, &second);
    assert!(s.stop());
    assert!(halted(&root.halts).is_empty(), "{:?}", halted(&root.halts));
    root.replays();
    for life in [2, 3] {
        let (runs, rows) = root.read(life);
        assert!(runs > 6, "life {life} loaded {runs} runs of two groups' saved rows");
        assert!(rows < 500, "life {life} read {rows} rows of the log, of {} writes or more", 2000 * (life - 1));
    }
}

#[test]
fn a_restart_reads_the_saved_rows_under_one() {
    a_restart_reads_the_saved_rows(Threads::One);
}

#[test]
fn a_restart_reads_the_saved_rows_under_group() {
    a_restart_reads_the_saved_rows(Threads::Group);
}

#[test]
fn a_restart_reads_the_saved_rows_under_shared() {
    a_restart_reads_the_saved_rows(Threads::Shared(2));
}

/// How a server ends in the middle of a save.
#[derive(Clone, Copy, Debug)]
enum End {
    /// Killed before the call.
    Kill,
    /// Its machine's power goes before the call.
    Before,
    /// Its machine's power goes after it.
    After,
}

/// A server that ends at a call of a save, the first of the group's or its
/// second, keeps every answered write, and its next start leaves no file of
/// the save half made.
fn ends_at(end: End, op: Op, name: &str, second: bool) {
    let (root, world) = (Root::new(Threads::Shared(2), 512 << 10), World::new());
    let d = FaultDisk::new(who(41), &world);
    d.track();
    let at = format!("{end:?} {op:?} {name}");
    let mut s = root.start(Arc::clone(&d) as Arc<dyn Disk>);
    let mut d = d;
    if second {
        root.wrote(&s, 0x70, 800);
        assert!(turn_until(&s, 5_000, |_| (0..2).all(|g| root.newest(g).saved.is_some())), "{at}: a first save");
        assert!(s.stop(), "{at}");
        d = FaultDisk::after(&d, who(42));
        s = root.start(Arc::clone(&d) as Arc<dyn Disk>);
    }
    match end {
        End::Kill => d.crash_at(op, name),
        End::Before => d.cut_at(op, name, Keep::Nothing),
        End::After => d.cut_after(op, name, Keep::Nothing),
    }
    let last = root.wrote(&s, 0x10, 4000);
    assert!(d.down(), "{at}: no such call in {} saved files", root.files(0).len() + root.files(1).len());
    drop(s);
    [41, 42].iter().for_each(|&pid| world.kill(pid));
    root.halts.lock().unwrap().clear();
    let d = FaultDisk::after(&d, who(43));
    let s = root.start(Arc::clone(&d) as Arc<dyn Disk>);
    root.holds(&s, 0x10, &last);
    let sides: Vec<String> = (0..2).flat_map(|g| root.files(g)).filter(|n| n.ends_with(".new")).collect();
    assert!(sides.is_empty(), "{at}: {sides:?} left");
    assert!(s.stop(), "{at}");
    assert!(halted(&root.halts).is_empty(), "{at}: {:?}", halted(&root.halts));
}

/// Runs the rows of `of`, two at a time.
fn each(of: &[(Op, &str, bool)], end: End) {
    let next = Mutex::new(of.iter());
    thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| loop {
                let Some(&(op, name, second)) = next.lock().unwrap().next() else { return };
                ends_at(end, op, name, second);
            });
        }
    });
}

#[test]
fn a_kill_at_any_call_of_a_save_loses_no_write() {
    each(
        &[
            (Op::CreateNew, "rows/rows-*.new", false),
            (Op::WriteAllAt, "rows/rows-*.new", true),
            (Op::SyncAll, "rows/rows-*.new", false),
            (Op::Rename, "rows/rows-*.new", true),
            (Op::SyncDir, "rows", false),
            (Op::Rename, "start-*.new", true),
        ],
        End::Kill,
    );
}

#[test]
fn a_power_cut_at_any_call_of_a_save_loses_no_write() {
    each(
        &[
            (Op::SyncAll, "rows/rows-*.new", false),
            (Op::Rename, "rows/rows-*.new", false),
            (Op::SyncDir, "rows", true),
            (Op::Rename, "start-*.new", false),
            (Op::Rename, "start-*.new", true),
        ],
        End::Before,
    );
    each(
        &[(Op::Rename, "rows/rows-*.new", true), (Op::SyncDir, "rows", false), (Op::Rename, "start-*.new", false)],
        End::After,
    );
}

/// A disk that refuses a saved rows file leaves the server as it was: the
/// rows are not saved, the writes go on, and a later save stands.
#[test]
fn a_save_the_disk_refuses_is_made_again_later() {
    let root = Root::new(Threads::Shared(2), 512 << 10);
    let refuse = Arc::new(AtomicBool::new(true));
    let refused = Arc::new(Mutex::new(0));
    let (r, n) = (Arc::clone(&refuse), Arc::clone(&refused));
    let hook = move |op, path: &Path| {
        let rows = path.parent().is_some_and(|p| p.ends_with("rows"));
        if rows && op == Op::WriteAllAt && r.load(Ordering::Acquire) {
            *n.lock().unwrap() += 1;
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        Ok(())
    };
    let s = root.start(Arc::new(Hooked { hook, free: None }));
    root.wrote(&s, 0x10, 1000);
    assert!(*refused.lock().unwrap() >= 2, "{} saves refused", refused.lock().unwrap());
    // The next one's side file may be there.
    let whole = |g| root.files(g).iter().any(|f| !f.ends_with(".new"));
    assert!((0..2).all(|g| root.newest(g).saved.is_none() && !whole(g)), "a refused save stands");
    refuse.store(false, Ordering::Release);
    let last = root.wrote(&s, 0x20, 1000);
    assert!(turn_until(&s, 5_000, |_| (0..2).all(|g| root.newest(g).saved.is_some())), "a later save stands");
    assert!(s.stop());
    let s = root.start(Arc::new(RealDisk));
    root.holds(&s, 0x20, &last);
    assert!(s.stop());
    assert!(halted(&root.halts).is_empty(), "{:?}", halted(&root.halts));
}

/// A group whose lines a take reads from many files is saved at its first
/// row, however little was logged, so no restart reads more and more files.
#[test]
fn a_group_read_from_many_files_is_saved_at_once() {
    let root = Root::new(Threads::Shared(2), 1 << 40);
    let mut starts = 0;
    let last = loop {
        starts += 1;
        assert!(starts < 20, "no save in {starts} starts");
        let s = root.start(Arc::new(RealDisk));
        let last = root.wrote(&s, 0x10 * starts, 80);
        let ranges = root.newest(0).ranges.len();
        let saved = (0..2).all(|g| root.newest(g).saved.is_some());
        let soon = ranges >= 8;
        assert!(soon || !saved, "saved with {ranges} older ranges");
        assert!(!soon || turn_until(&s, 5_000, |_| (0..2).all(|g| root.newest(g).saved.is_some())), "{ranges}");
        assert!(s.stop());
        if soon {
            break last;
        }
    };
    let s = root.start(Arc::new(RealDisk));
    root.holds(&s, 0x10 * starts, &last);
    assert!(s.stop());
    root.replays();
}

/// A saved rows file that is not there or does not read stops its table
/// alone, wherever the damage is, and one of a later form says so.
#[test]
fn a_saved_rows_file_that_does_not_read_stops_its_table_alone() {
    let flip = |at: fn(usize) -> usize| {
        move |file: &Path| {
            let mut b = std::fs::read(file).unwrap();
            let at = at(b.len());
            b[at] ^= 1;
            std::fs::write(file, b).unwrap();
        }
    };
    let later = |file: &Path| {
        let mut b = std::fs::read(file).unwrap();
        let (kind, version) = (wire::snapshot::FILE_KIND, wire::snapshot::FILE_VERSION);
        let header = Reader::new(&b).file_header(kind, version).unwrap();
        let mut head = Vec::new();
        put_header(&mut head, kind, version + 1, &header);
        b[..head.len()].copy_from_slice(&head);
        std::fs::write(file, b).unwrap();
    };
    let gone = |file: &Path| std::fs::remove_file(file).unwrap();
    let broken = |what: &str, code: &str, plant: &dyn Fn(&Path)| {
        let root = Root::new(Threads::Shared(2), 512 << 10);
        let s = root.start(Arc::new(RealDisk));
        root.wrote(&s, 0x10, 400);
        assert!(turn_until(&s, 5_000, |_| root.newest(0).saved.is_some()), "{what}: a save");
        assert!(s.stop(), "{what}");
        let file = saves::name(&root.newest(0).saved.unwrap());
        plant(&root.folder(0).join("rows").join(&file));
        let s = root.began(Arc::new(RealDisk)).unwrap();
        let stock = open(&s, "stock");
        assert!(
            turn_until(&s, 5_000, |s| s.why("orders").is_some() && s.is_open(stock)),
            "{what}: {:?}",
            s.why("orders")
        );
        let why = s.why("orders").unwrap();
        let why: Vec<&str> = why.split('\n').collect();
        assert!(why[..2] == ["broken", code] && why[3].contains(&file), "{what}: {why:?}");
        assert!(halted(&root.halts).is_empty(), "{what}: {:?}", halted(&root.halts));
        assert!(s.stop(), "{what}");
    };
    broken("no file", "journal-unreadable", &gone);
    broken("its head", "journal-unreadable", &flip(|_| 40));
    broken("its rows", "journal-unreadable", &flip(|len| len / 2));
    broken("its tables", "journal-unreadable", &flip(|len| len - 1));
    broken("a later form", "dir-version", &later);
}

/// A table closed and opened again loads the rows saved before; a save its
/// older copy began, named in the middle of that load, takes nothing from it.
#[test]
fn a_save_that_ends_in_the_middle_of_a_load_leaves_it_be() {
    let (root, d) = (Root::new(Threads::Shared(2), 512 << 10), FaultDisk::new(who(41), &World::new()));
    let s = root.start(Arc::clone(&d) as Arc<dyn Disk>);
    root.wrote(&s, 0x10, 400);
    assert!(turn_until(&s, 5_000, |_| (0..2).all(|g| root.newest(g).saved.is_some())), "a save");
    let before = [0, 1].map(|g| root.newest(g).saved.unwrap().index);
    let renames = d.pause(&[Op::Rename], "rows/rows-*.new");
    let last = root.wrote(&s, 0x20, 400);
    assert!(renames.arrived(), "a second save");
    let read = d.pause(&[Op::ReadAt], "rows/rows-*");
    let _ = s.call(Call::Close { resource: 1 });
    let orders = open(&s, "orders");
    assert!(turn_until(&s, 2_000, |_| read.try_arrived()), "the load reads");
    drop(renames);
    let later = |g: u16| root.newest(g).saved.unwrap().index > before[usize::from(g)];
    assert!(turn_until(&s, 5_000, |_| later(0) || later(1)), "the save ends");
    drop(read);
    assert!(turn_until(&s, 5_000, |s| s.is_open(orders) && leads(s)), "the table opens: {:?}", s.why("orders"));
    root.holds(&s, 0x20, &last);
    assert!(s.stop());
    assert!(halted(&root.halts).is_empty(), "{:?}", halted(&root.halts));
}

/// A table saved, then lost to another start's hold and taken again: its
/// groups hold their rows, so its log alone is read, its rows are saved
/// again under the new hold, and a restart reads those.
#[test]
fn a_table_lost_after_a_save_goes_on_from_its_log() {
    for threads in [Threads::One, Threads::Group] {
        let root = Root::new(threads, 512 << 10);
        let s = root.start(Arc::new(RealDisk));
        root.wrote(&s, 0x10, 400);
        let saved = || (0..2).all(|g| root.newest(g).saved.is_some_and(|f| f.hold == root.newest(g).hold));
        assert!(turn_until(&s, 5_000, |_| saved()), "both groups are saved");
        let hold = root.newest(0).hold + 1;
        std::fs::write(root.folder(0).join(format!("hold-{hold}")), hold_line(0xaa, 1)).unwrap();
        // A look comes with a flush, so with a write.
        root.wrote(&s, 0x20, 40);
        assert!(turn_until(&s, 10_000, |s| root.newest(0).hold > hold && leads(s)), "{:?}", s.why("orders"));
        let last = root.wrote(&s, 0x30, 400);
        root.holds(&s, 0x30, &last);
        assert!(turn_until(&s, 5_000, |_| saved()), "saved again");
        assert!(s.stop());
        let s = root.start(Arc::new(RealDisk));
        root.holds(&s, 0x30, &last);
        assert!(s.stop());
        assert!(halted(&root.halts).is_empty(), "{:?}", halted(&root.halts));
    }
}
