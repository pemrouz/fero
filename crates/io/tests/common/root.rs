//! A computer's root under the tests of saved rows (spec/DISK.md 2.7, 2.15):
//! real servers on real sockets, with a small `save` dial, and a client that
//! writes over a few large rows and reads them back.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ::io::disk::{Disk, RealDisk};
use ::io::journal;
use ::io::line::TAKE_ROOM;
use ::io::load::{self, token, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::{Threads, Trace};
use wire::code;
use wire::frame::messages;
use wire::raft::MOST;
use wire::raft_heal::{self, Snapshot, Verb};
use wire::start::{read_start, Start, Table};
use wire::tape::Event;

use super::client::{fresh_read_of, hello};
use super::replay::{replay_dir, Replayed};
use super::server::{halted, leads, open, opts, ports, turn_all, turn_until, Halts};
use super::{Scratch, DIALS};

/// The rows written over, each in a partition of its own, over both groups.
pub const ROWS: u64 = 40;

/// The bytes of a value.
pub const BYTES: usize = 8000;

/// One computer's root, and the servers that start on it one after another:
/// what they are given, and what stopped them.
pub struct Root {
    pub dir: Scratch,
    /// The computers, this one's place among them, and which of them leads
    /// where that is set.
    pub hosts: Vec<String>,
    pub me: usize,
    pub lead: Option<u32>,
    pub halts: Halts,
    pub threads: Threads,
    /// The bytes logged between a group's saves.
    pub save: u64,
    /// The rows its client writes over.
    pub rows: u64,
    /// The most bytes of a group's log a leader keeps in memory for a copy
    /// behind, and of saved rows sent a second.
    pub memory: u64,
    pub bulk: u64,
}

impl Root {
    /// The root of a computer alone.
    pub fn new(threads: Threads, save: u64) -> Root {
        Root::cluster(1, threads, save).pop().unwrap()
    }

    /// The roots of `n` computers.
    pub fn cluster(n: usize, threads: Threads, save: u64) -> Vec<Root> {
        let (hosts, halts) = (ports(n), Halts::default());
        let root = |(me, dir)| Root {
            dir,
            hosts: hosts.clone(),
            me,
            lead: None,
            halts: Arc::clone(&halts),
            threads,
            save,
            rows: ROWS,
            memory: 64 << 20,
            bulk: 64 << 20,
        };
        (0..).zip(Scratch::cluster(n)).map(root).collect()
    }

    /// The next server, its table open and led.
    #[track_caller]
    pub fn start(&self, disk: Arc<dyn Disk>) -> Server {
        let s = self.began(disk).unwrap();
        assert!(turn_until(&s, 10_000, leads), "the server leads both groups: {:?}", s.why("orders"));
        s
    }

    pub fn began(&self, disk: Arc<dyn Disk>) -> Result<Server, String> {
        let shell = journal::Dials::SHELL;
        let small = journal::Dials { segment: 4 << 20, margin: (1 << 20) + 4096, cap: 1 << 20, ..shell };
        let journal = journal::Dials { piece: 64 << 10, save: self.save, ..small };
        let mut o = opts(&self.dir, &self.hosts, self.me, &self.halts);
        o.raft.transfer = self.lead.map(|to| (kernel::Dials::EVERY_GROUP, to));
        (o.raft.memory_cap, o.links.bulk) = (self.memory, self.bulk);
        let s = Server::start(Opts { disk, journal, lease: DIALS, threads: self.threads, ..o });
        let s = s.map_err(|e| e.to_string())?;
        open(&s, "orders");
        Ok(s)
    }

    /// `n` writes of a client under `stream`, over [`Root::rows`], each in a
    /// partition of its own, while this thread turns `s`; what was answered,
    /// by row: its last write.
    pub fn wrote(&self, s: &[&Server], stream: u64, n: u64) -> BTreeMap<u64, u64> {
        let o = load::Opts::new("shop", &self.hosts, "orders", stream);
        let mut l = Load::new(load::Opts { window: 64, rows: self.rows, bytes: BYTES, spread: true, ..o });
        let stop = Arc::new(AtomicBool::new(false));
        let over = Arc::clone(&stop);
        let writer = thread::spawn(move || {
            let _ = l.run(n, &over, false);
            l.done().to_vec()
        });
        let ended = || writer.is_finished() || !halted(&self.halts).is_empty();
        assert!(turn_all(s, &mut Room::new(TAKE_ROOM), 60_000, ended), "the writes end");
        stop.store(true, Ordering::Release);
        let mut last = BTreeMap::new();
        for (n, _) in writer.join().unwrap() {
            let l = last.entry(n % self.rows).or_default();
            *l = n.max(*l);
        }
        last
    }

    /// Group `g`'s newest `start`.
    pub fn newest(&self, g: u16) -> Start {
        let folder = self.folder(g);
        let starts = std::fs::read_dir(&folder).unwrap().filter_map(|e| {
            let name = e.unwrap().file_name().into_string().ok()?;
            let n: u64 = name.strip_prefix("start-")?.split_once('-')?.0.parse().ok()?;
            (!name.ends_with(".new")).then_some((n, name))
        });
        let (_, name) = starts.max().expect("a start");
        read_start(&std::fs::read(folder.join(name)).unwrap()).unwrap()
    }

    pub fn folder(&self, g: u16) -> PathBuf {
        self.dir.path().join("data/orders").join(g.to_string())
    }

    /// The names in group `g`'s `rows/`.
    pub fn files(&self, g: u16) -> Vec<String> {
        let Ok(names) = std::fs::read_dir(self.folder(g).join("rows")) else { return Vec::new() };
        names.map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
    }

    /// Each row read fresh from `s` holds its last
    /// answered write under `stream`, or a later one.
    pub fn holds(&self, s: &[&Server], stream: u64, last: &BTreeMap<u64, u64>) {
        let Table::Kept(id) = self.newest(0).table else { panic!("the table has no id") };
        let host = self.hosts[self.me].clone();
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
        assert!(turn_all(s, &mut Room::new(TAKE_ROOM), 20_000, || reader.is_finished()), "the reads end");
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
    pub fn replays(&self) {
        let trace = Trace::read(&RealDisk, self.dir.path()).unwrap();
        for ((life, r), t) in replay_dir(self.dir.path()).unwrap().iter().zip(&trace.lives) {
            assert!(matches!(r, Replayed::Same(_)), "life {life} thread {}: {r:?}", t.thread);
        }
    }

    /// How many files of saved rows came whole in life `life`, each given to
    /// Node by its head (spec/DISK.md 2.15).
    pub fn came(&self, life: u64) -> usize {
        let trace = Trace::read(&RealDisk, self.dir.path()).unwrap();
        let mut n = 0;
        for t in trace.lives.iter().filter(|t| t.epoch == life) {
            for e in wire::tape::read(&t.tape).unwrap().iter() {
                let Event::Frame { frame, .. } = e else { continue };
                let whole = |m: wire::frame::Message<'_>| {
                    let read = raft_heal::read(m.verb, m.flags, m.body, MOST);
                    matches!(read.map(|m| m.verb), Ok(Verb::Snapshot(Snapshot::Chunk { first: Some(_), .. })))
                };
                n += messages(frame).filter(|m| whole(*m)).count();
            }
        }
        n
    }

    /// What life `life`'s restores were given: the runs of saved rows, and
    /// the rows of the log.
    pub fn read(&self, life: u64) -> (usize, u64) {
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
