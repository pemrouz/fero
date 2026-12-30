//! What the journal and boot tables share (spec/SHELL.md 2.5): a machine
//! whose lives are processes of one `World`, each opening the dir, booting
//! and running a journal over its `FaultDisk`; Node's rows made by hand;
//! and waits for the journal's marks.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::boot::{self, Booted, Error as BootError, Refusal};
use ::io::dir::Opened;
use ::io::journal::{Buffer, Dials, Journal, Mark, Said, Start, Stop};
use kernel::{Row, RowBody};
use wire::tape::Group;

use super::fault::{FaultDisk, World};
use super::{log_of, named, open_as, who, Scratch, ADDRESS};

/// The tables' dials: segments of 64 KiB, a margin of 16 KiB, rounds of
/// 4 KiB, rows of 8 KiB at most, pieces of 4 KiB.
pub const JD: Dials = Dials { segment: 64 << 10, margin: 16 << 10, cap: 4 << 10, row: 8 << 10, piece: 4 << 10 };

/// Two groups of two resources.
pub const GA: Group = Group { resource: [0xa; 16], group: 0 };
pub const GB: Group = Group { resource: [0xb; 16], group: 1 };
pub const GC: Group = Group { resource: [0xc; 16], group: 0 };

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

impl Machine {
    pub fn new() -> Machine {
        let dir = Arc::new(Scratch::new());
        Machine { world: World::new(), dir, pids: Vec::new(), disks: Vec::new(), words: Vec::new() }
    }

    /// The next process of the machine, its disk following what is
    /// flushed. The processes before it are dead to the world, so the dir
    /// is taken over at once (`dir-lease.4`); their threads may still run,
    /// as a paused holder's that wakes, but their touches land nowhere.
    pub fn process(&mut self) -> Arc<FaultDisk> {
        for &p in &self.pids {
            self.world.kill(p);
        }
        for d in &self.disks {
            d.quiet_touches();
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
        let (o, _) = open_as(&d, &self.dir, address).map_err(|e| format!("the open: {e}"))?;
        self.words.push(o.life.word());
        Ok((d, o))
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

/// Boot over an open dir.
pub fn boot_of(o: &Opened) -> Result<Booted, BootError> {
    boot::boot(&o.retired, o.life.member(), JD.piece)
}

/// Boot that must give rows.
pub fn booted(o: &Opened) -> Result<Booted, String> {
    boot_of(o).map_err(|e| format!("boot: {e:?}"))
}

/// Boot that must refuse; the refusal.
pub fn refused(o: &Opened) -> Result<Refusal, String> {
    match boot_of(o) {
        Err(BootError::Refused(r)) => Ok(r),
        Err(BootError::Disk(e) | BootError::Flush(e)) => Err(format!("boot failed on the disk: {e}")),
        Ok(b) => Err(format!("boot gave rows to chain {}", b.start.next - 1)),
    }
}

/// The journal of this life, from where boot left it.
pub fn journal(o: &Opened, start: Start) -> Result<Journal, String> {
    Journal::start(o.life.files(), o.life.look(), start, JD).map_err(|e| format!("the journal: {e}"))
}

/// Every row boot handed out, in order.
pub fn rows_of(b: &Booted) -> Vec<Row> {
    b.pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect()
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
    let mut marks = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        match j.said() {
            Some(Said::Mark(m)) => {
                marks.push(chain_of(&m));
                if m.chain >= chain {
                    return (marks, None);
                }
            }
            Some(Said::Stop(s)) => return (marks, Some(s)),
            Some(Said::Free(_)) => {}
            None => thread::sleep(Duration::from_millis(1)),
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
    j.send(Buffer { thread: 0, rows, flush, room: 0 }).map_err(|_| "the journal thread is gone".to_string())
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
