//! What the journal and read tables share (spec/SHELL.md 2.5, spec/DISK.md
//! 2.3): a machine whose lives are processes of one `World`, each opening
//! the root, taking its three tables and running a journal over its
//! `FaultDisk`; Node's rows made by hand; and waits for the journal's
//! marks.

use std::fs;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::dir::Life;
use ::io::disk::Disk;
use ::io::hold::{Taken, Takes};
use ::io::journal::{Buffer, Dials, Journal, Mark, Said, Start, Stop};
use ::io::lease::Error;
use ::io::offsets::Offsets;
use ::io::reader::{Piece, Step};
use ::io::Refused;
use kernel::{Row, RowBody};
use wire::rows::Conf;
use wire::start::Table;
use wire::tape::Group;

use super::fault::{FaultDisk, World};
use super::{first_file, log_of, mark_table, named, open_as, take_table, who, Scratch, ADDRESS, DIALS};

/// The tables' dials: segments of 64 KiB, a margin of 16 KiB, rounds of
/// 4 KiB, rows of 8 KiB at most, pieces of 4 KiB.
pub const JD: Dials =
    Dials { segment: 64 << 10, margin: 16 << 10, cap: 4 << 10, row: 8 << 10, piece: 4 << 10, save: 64 << 20 };

/// Two groups of two resources.
pub const GA: Group = Group { resource: [0xa; 16], group: 0 };
pub const GB: Group = Group { resource: [0xb; 16], group: 1 };
pub const GC: Group = Group { resource: [0xc; 16], group: 0 };

/// The tables the groups are of: each its name and its id.
pub const TABLES: [(&str, [u8; 16]); 3] = [("a", [0xa; 16]), ("b", [0xb; 16]), ("c", [0xc; 16])];

/// Life `k`'s first chain number, from 1: each life's lines far above the
/// last one's, so the rows a take reads of lives one after another rise in
/// chain order as the old one-chain journal's did (a server's own lines
/// begin at 1 each start, DISK 2.3; here the journal is the tests').
#[must_use]
pub fn base(k: usize) -> u64 {
    (u64::try_from(k).unwrap() - 1) * (1 << 24) + 1
}

/// A segment's open file keeps the name it was made by: a pause or a fault
/// on the journal's own writes and flushes names the spare.
pub const SEG: &str = "*-spare-*";

/// A machine and its root: each life a process of it, which shares with
/// the ones before it what was flushed.
pub struct Machine {
    pub world: Arc<World>,
    pub dir: Arc<Scratch>,
    pids: Vec<u32>,
    disks: Vec<Arc<FaultDisk>>,
    /// Each life's word, in the order [`Machine::life`] opened them.
    pub words: Vec<u64>,
}

/// One life's root, opened: the start, how it takes tables, and its
/// journal's first chain number.
pub struct Opened {
    pub life: Life,
    pub takes: Takes,
    pub next: u64,
    taken: Mutex<Vec<Taken>>,
}

impl Deref for Opened {
    type Target = Life;

    fn deref(&self) -> &Life {
        &self.life
    }
}

impl Opened {
    /// The start on `life` over `disk`, its lines from `next`.
    pub fn new(life: Life, disk: Arc<dyn Disk>, root: PathBuf, next: u64) -> Opened {
        let me = life.lease().record().who.clone();
        let takes = Takes {
            disk,
            objects: Some(root.join("objects")),
            root,
            word: life.word(),
            member: life.member(),
            me,
            dials: DIALS,
            apart: true,
            held: Arc::default(),
            noted: Arc::default(),
            naps: Arc::default(),
        };
        Opened { life, takes, next, taken: Mutex::default() }
    }

    /// Where its takes' own lines begin, its first log file named first
    /// ([`first_file`]).
    pub fn own_from(&self) -> Option<u64> {
        first_file(&self.life.files(), self.next)
    }

    /// Lets each table it took go, its own lines to `upto`, then deletes
    /// the record (DISK 2.6): whether the record was its own.
    pub fn release_to(self, upto: u64) -> std::io::Result<bool> {
        for t in self.taken.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            self.takes.let_go(&t.holds, upto)?;
        }
        self.life.release()
    }

    /// A clean stop that wrote nothing: [`Opened::release_to`] at 0.
    pub fn release(self) -> std::io::Result<bool> {
        self.release_to(0)
    }
}

/// What a life's takes read: every table's rows, in chain order, and
/// where its journal starts.
#[derive(Debug)]
pub struct Booted {
    pub rows: Vec<Row>,
    pub start: Start,
}

impl Machine {
    pub fn new() -> Machine {
        let dir = Arc::new(Scratch::new());
        Machine { world: World::new(), dir, pids: Vec::new(), disks: Vec::new(), words: Vec::new() }
    }

    /// The next process of the machine, its disk following what is
    /// flushed. The processes before it are dead to the world, so their
    /// tables are taken at once (`dir-lease.4`); their threads may still run,
    /// as a paused holder's that wakes, but their touches land nowhere.
    pub fn process(&mut self) -> Arc<FaultDisk> {
        for &p in &self.pids {
            self.world.kill(p);
        }
        for d in &self.disks {
            d.touches(false);
        }
        self.next()
    }

    /// The next process of the machine, the ones before it left as they
    /// are.
    pub fn next(&mut self) -> Arc<FaultDisk> {
        let pid = 5000 + u32::try_from(self.pids.len()).unwrap();
        self.pids.push(pid);
        let d = match self.disks.last() {
            Some(before) => FaultDisk::after(before, who(pid)),
            None => FaultDisk::new(who(pid), &self.world),
        };
        d.track();
        self.disks.push(Arc::clone(&d));
        d
    }

    /// The next life: a process, the root opened.
    pub fn life(&mut self) -> Result<(Arc<FaultDisk>, Opened), String> {
        self.life_as(ADDRESS)
    }

    /// The same, at the address `address`.
    pub fn life_as(&mut self, address: &str) -> Result<(Arc<FaultDisk>, Opened), String> {
        let d = self.process();
        let (life, _) = open_as(&d, &self.dir, address).map_err(|e| format!("the open: {e}"))?;
        self.words.push(life.word());
        let disk: Arc<dyn Disk> = Arc::clone(&d) as Arc<dyn Disk>;
        Ok((d, Opened::new(life, disk, self.dir.path().to_path_buf(), base(self.words.len()))))
    }

    /// The root opened by the process `d` as the next life, its lines from
    /// [`base`] of it.
    pub fn opened(&mut self, d: &Arc<FaultDisk>) -> Result<Opened, Error> {
        let (life, _) = open_as(d, &self.dir, ADDRESS)?;
        self.words.push(life.word());
        let disk: Arc<dyn Disk> = Arc::clone(d) as Arc<dyn Disk>;
        Ok(Opened::new(life, disk, self.dir.path().to_path_buf(), base(self.words.len())))
    }

    /// A path in the root.
    pub fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    /// `data/#log/`.
    pub fn log(&self) -> PathBuf {
        log_of(self.dir.path())
    }

    /// The file `kind` of life `k`, from 1: `data/#log/<word>-<kind>`.
    pub fn file(&self, k: usize, kind: &str) -> PathBuf {
        self.log().join(named(self.words[k - 1], kind))
    }

    /// The segment of life `k` that begins at chain `chain`.
    pub fn seg(&self, k: usize, chain: u64) -> PathBuf {
        self.file(k, &chain.to_string())
    }
}

/// The takes of a life's three tables (DISK 2.3): each table's rows, in
/// chain order, its id kept at its first take; the journal from the life's
/// first chain number, with the offsets of the groups read.
///
/// # Errors
/// The first take's error.
pub fn boot_of(o: &Opened) -> Result<Booted, Error> {
    let mut taken = o.taken.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(taken.is_empty(), "a life takes its tables once");
    let mut rows = Vec::new();
    for (name, id) in TABLES {
        let mut t = take_table(&o.takes, name, &|| o.own_from(), &|_| {})?;
        if t.holds[0].start.table == Table::None {
            mark_table(&o.takes, name, &mut t.holds, Table::Kept(id))?;
        }
        rows.extend(taken_rows(&t));
        taken.push(t);
    }
    rows.sort_by_key(|r| r.chain);
    let mut offsets = Offsets::default();
    rows.iter().for_each(|r| _ = offsets.see(r));
    Ok(Booted { rows, start: Start { next: o.next, offsets } })
}

/// The rows a take read, group 0's first.
pub fn taken_rows(t: &Taken) -> Vec<Row> {
    t.logs.iter().filter_map(|l| l.rows.as_ref()).flatten().cloned().collect()
}

/// The pieces of the log's rows among a restore's steps, of a table with no
/// saved rows.
pub fn boots(steps: Vec<Step>) -> Vec<Piece> {
    let piece = |s| if let Step::Boot(_, p) = s { p } else { panic!("a step of saved rows: {s:?}") };
    steps.into_iter().map(piece).collect()
}

/// The takes, which must give rows.
pub fn booted(o: &Opened) -> Result<Booted, String> {
    boot_of(o).map_err(|e| format!("the takes: {e}"))
}

/// The takes, which must refuse; the refusal.
pub fn refused(o: &Opened) -> Result<Refused, String> {
    match boot_of(o) {
        Err(Error::Refused(r) | Error::Group(_, r)) => Ok(r),
        Err(Error::Disk(e)) => Err(format!("a take failed on the disk: {e}")),
        Ok(b) => Err(format!("the takes gave rows to chain {:?}", b.rows.last().map(|r| r.chain))),
    }
}

/// Each table taken on its own, a refusal not stopping the others (DISK
/// 2.3 judges a bad row for the table taken): each one's refusal, or
/// `None` for a take that read.
pub fn refusals(o: &Opened) -> Result<Vec<Option<Refused>>, String> {
    let mut out = Vec::new();
    for (name, _) in TABLES {
        match take_table(&o.takes, name, &|| o.own_from(), &|_| {}) {
            Ok(_) => out.push(None),
            Err(Error::Refused(r) | Error::Group(_, r)) => out.push(Some(r)),
            Err(Error::Disk(e)) => return Err(format!("the take of {name} failed on the disk: {e}")),
        }
    }
    Ok(out)
}

/// The three tables read as a reader with no server reads them (DISK
/// 2.11): their rows, in chain order.
///
/// # Errors
/// The read's: `InvalidData` for what a take refuses.
pub fn read_tables(root: &std::path::Path) -> std::io::Result<Vec<Row>> {
    let mut rows = Vec::new();
    for (name, _) in TABLES {
        rows.extend(::io::root::read(&::io::disk::RealDisk, root, name)?);
    }
    rows.sort_by_key(|r| r.chain);
    Ok(rows)
}

/// The highest chain number a life's takes read, or 0.
#[must_use]
pub fn read_to(b: &Booted) -> u64 {
    b.rows.last().map_or(0, |r| r.chain)
}

/// The journal of this life, from where its takes left it.
pub fn journal(o: &Opened, start: Start) -> Result<Journal, String> {
    Journal::start(o.files(), start, JD).map_err(|e| format!("the journal: {e}"))
}

/// Every row the takes read, in chain order.
pub fn rows_of(b: &Booted) -> Vec<Row> {
    b.rows.clone()
}

/// The stream's mark a journal mark gives, after the check every table
/// makes of it: for thread 0, which the kernel thread steps `Durable` with
/// the own number of, the own number is the chain number, so a reader of
/// the chain number only reads the thread's own too.
pub fn chain_of(m: &Mark) -> u64 {
    assert!(m.thread != 0 || m.own == m.chain, "thread 0's own number is its chain number: {m:?}");
    m.chain
}

/// What the journal gave until a mark reached `chain`, or it stopped, or
/// 3 s passed: the marks, and the stop if one came.
pub fn until(j: &Journal, chain: u64) -> (Vec<u64>, Option<Stop>) {
    until_up(j, chain, || true)
}

/// [`until`], but once `up` says the process is down, only what the
/// journal posted by 50 ms later: a power cut posts no mark after it.
pub fn until_up(j: &Journal, chain: u64, up: impl Fn() -> bool) -> (Vec<u64>, Option<Stop>) {
    let mut marks = Vec::new();
    let mut end = Instant::now() + Duration::from_secs(3);
    let mut down = false;
    while Instant::now() < end {
        match j.said() {
            Some(Said::Mark(m)) => {
                marks.push(chain_of(&m));
                if m.chain >= chain {
                    return (marks, None);
                }
            }
            Some(Said::Stop(s)) => return (marks, Some(s)),
            Some(Said::Free(_) | Said::Looked | Said::Save(_) | Said::Lost(..)) => {}
            None => {
                if !down && !up() {
                    down = true;
                    end = end.min(Instant::now() + Duration::from_millis(50));
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
    (marks, None)
}

/// Waits for a mark at `chain` or past it.
pub fn mark(j: &Journal, chain: u64) -> Result<Vec<u64>, String> {
    match until(j, chain) {
        (m, None) if m.last().is_some_and(|&l| l >= chain) => Ok(m),
        (m, None) => Err(format!("no mark reached chain {chain}: {m:?}")),
        (m, Some(s)) => Err(format!("the journal stopped before chain {chain} ({m:?}): {s:?}")),
    }
}

/// Waits for the journal to stop; the marks before, and the stop.
pub fn stopped(j: &Journal) -> Result<(Vec<u64>, Stop), String> {
    match until(j, u64::MAX) {
        (m, Some(s)) => Ok((m, s)),
        (m, None) => Err(format!("the journal never stopped ({m:?})")),
    }
}

/// Hands the journal one buffer.
pub fn send(j: &Journal, rows: Vec<Row>, flush: bool) -> Result<(), String> {
    j.send(Buffer { thread: 0, rows, flush, ..Buffer::default() }).map_err(|_| "the journal thread is gone".to_string())
}

/// A batch of `len` bytes (55 at least) of group `g`: SHAPES 5.3's head
/// with its base offset and count, a filler where its records would be, and
/// its own checksum, which boot checks. The journal reads no more.
pub fn batch(g: Group, base: u64, count: u32, len: usize, fill: u8) -> Vec<u8> {
    let mut b = Vec::new();
    wire::batch::begin(&mut b);
    b.resize(len.max(55) - 4, fill);
    let head = wire::batch::Head { resource: g.resource, group: g.group, term: 1, base, time: 1 };
    wire::batch::seal(&mut b, &head, count).unwrap();
    b
}

/// Node's rows of a life, made by hand: chain numbers from `next`, and
/// each group's next index and record offset.
pub struct Rows {
    pub next: u64,
    index: Vec<(Group, u64, u64)>,
}

impl Rows {
    pub fn from(next: u64) -> Rows {
        Rows { next, index: Vec::new() }
    }

    fn at(&mut self, g: Group) -> &mut (Group, u64, u64) {
        if !self.index.iter().any(|e| e.0 == g) {
            self.index.push((g, 1, 1));
        }
        self.index.iter_mut().find(|e| e.0 == g).unwrap()
    }

    fn chain(&mut self) -> u64 {
        self.next += 1;
        self.next - 1
    }

    /// `n` entries of group `g`, each a batch of `len` bytes holding three
    /// records.
    pub fn entries(&mut self, g: Group, n: usize, len: usize) -> Vec<Row> {
        (0..n)
            .map(|_| {
                let chain = self.chain();
                let e = self.at(g);
                let (index, base) = (e.1, e.2);
                e.1 += 1;
                e.2 += 3;
                let fill = u8::try_from(chain % 251).unwrap();
                Row { chain, group: g, body: RowBody::Entry { index, term: 1, batch: batch(g, base, 3, len, fill) } }
            })
            .collect()
    }

    /// Raft's own empty entry of group `g`.
    pub fn empty(&mut self, g: Group) -> Row {
        let chain = self.chain();
        let e = self.at(g);
        let index = e.1;
        e.1 += 1;
        Row { chain, group: g, body: RowBody::Entry { index, term: 2, batch: Vec::new() } }
    }

    /// A member change's entry of group `g`, the joint config's leave.
    pub fn member(&mut self, g: Group) -> Row {
        let mut row = self.empty(g);
        if let RowBody::Entry { index, term, .. } = row.body {
            row.body = RowBody::Member { index, term, change: Conf::Leave };
        }
        row
    }

    /// A hard state of group `g`.
    pub fn hard(&mut self, g: Group, commit: u64) -> Row {
        Row { chain: self.chain(), group: g, body: RowBody::Hard { term: 2, vote: 10, commit } }
    }

    /// A cut of group `g` from `from`: the entries after replace the tail.
    pub fn cut(&mut self, g: Group, from: u64) -> Row {
        let chain = self.chain();
        let e = self.at(g);
        e.1 = from;
        e.2 = from * 3 - 2;
        Row { chain, group: g, body: RowBody::Cut { from } }
    }
}

/// The rows of a list whose chain numbers run from `from` to `to`.
pub fn chains(rows: &[Row]) -> Vec<u64> {
    rows.iter().map(|r| r.chain).collect()
}

/// The size of a file now.
pub fn size(path: &std::path::Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// A group as a refusal names it: its resource's first four bytes in hex,
/// then its number.
pub fn group_name(g: Group) -> String {
    let head: String = g.resource.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("{head}../{}", g.group)
}

/// Whether `r` is `group-tainted` (130), naming exactly `groups`, in order.
pub fn tainted(r: &Refused, groups: &[Group]) -> bool {
    let names: Vec<String> = groups.iter().map(|g| group_name(*g)).collect();
    (r.name, r.code) == ("group-tainted", 130)
        && r.to_string().contains(&format!("the log of {} cannot", names.join(", ")))
}

/// Whether `r` is `group-tainted`, naming `g` among others.
pub fn taints(r: &Refused, g: Group) -> bool {
    r.name == "group-tainted" && r.to_string().contains(&group_name(g))
}
