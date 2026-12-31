//! The journal reader against a plain model (spec/SHELL.md 2.6): each read
//! of a group's log, a read-back's top part and a log read's lowest, is
//! what the group's rows leave when they are applied one by one. Rows with
//! cuts are drawn from a seed, in files of 1 KiB of one to several server
//! starts, one of which loses the table to another and takes it again; the
//! last file grows between reads.
//!
//! What it finds, each planted once: a file with a cut passed over by a
//! read past the cut's own index, and another start's rows numbered below
//! this one's.
#![cfg(target_os = "linux")]
mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::journal::{Dials as JDials, Journal, Start};
use ::io::reader::{BackRead, JournalReader, LogAsk};
use ::io::tables::Tables;
use common::jr::{batch, mark, send, Machine, Opened, GA, TABLES};
use kernel::flow::Ask;
use kernel::{Back, Feed, Row, RowBody};
use wire::start::Table;
use wire::tape::Group;

/// Segments of 1 KiB: a few rows each.
const TINY: JDials = JDials { segment: 1 << 10, margin: 384, cap: 256, row: 192, piece: 256 };
const SEEDS: u64 = 60;

/// A seed's draws.
struct Draws(u64);

impl Draws {
    /// A number below `n`.
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }

    /// A group of the table.
    fn group(&mut self) -> Group {
        Group { group: u16::from(self.below(2) == 1), ..GA }
    }
}

/// The model: the rows written so far by every start, and the term.
#[derive(Default)]
struct Model {
    rows: Vec<Row>,
    term: u64,
}

/// A group's entries by index, each its term and its batch.
type Entries = BTreeMap<u64, (u64, Vec<u8>)>;

impl Model {
    /// Group `g`'s entries as its rows leave them.
    fn log(&self, g: Group) -> Entries {
        let mut by = Entries::new();
        for r in self.rows.iter().filter(|r| r.group == g) {
            match &r.body {
                RowBody::Entry { index, term, batch } => drop(by.insert(*index, (*term, batch.clone()))),
                RowBody::Cut { from } => drop(by.split_off(from)),
                _ => {}
            }
        }
        by
    }
}

/// A server start that holds the table: its journal and its reader.
struct Life {
    _o: Opened,
    j: Journal,
    tables: Arc<Tables>,
    r: JournalReader,
    next: u64,
}

impl Life {
    fn new(m: &mut Machine) -> Life {
        let (_d, o) = m.life().unwrap();
        let j = Journal::start(o.files(), Start { next: o.next, ..Start::default() }, TINY).unwrap();
        let tables = Tables::new(o.takes.clone(), j.feed(), &[(TABLES[0].0.into(), GA.resource)]);
        let r = JournalReader::new(Arc::clone(&tables), TINY.piece);
        let l = Life { next: o.next, _o: o, j, tables, r };
        l.tables.want(TABLES[0].0).unwrap();
        l.held();
        l
    }

    fn held(&self) {
        let end = Instant::now() + Duration::from_secs(10);
        while self.tables.held(TABLES[0].0).is_none() {
            assert!(Instant::now() < end, "the take never ended: {:?}", self.tables.why(TABLES[0].0));
            thread::sleep(Duration::from_micros(200));
        }
    }

    /// Up to `n` rounds of rows, some followed by reads, then `reads` more.
    fn run(&mut self, d: &mut Draws, all: &mut Model, n: u64, reads: usize) {
        for _ in 0..d.below(n) {
            self.write(d, all);
            if d.below(3) == 0 {
                self.check(d, all, 2);
            }
        }
        self.check(d, all, reads);
    }

    /// A few rows, as Raft writes them: a cut first where they replace a
    /// tail.
    fn write(&mut self, d: &mut Draws, all: &mut Model) {
        let from = all.rows.len();
        for _ in 0..=d.below(4) {
            let group = d.group();
            let mut next = all.log(group).last_key_value().map_or(1, |(i, _)| i + 1);
            let mut bodies = Vec::new();
            if d.below(8) == 0 {
                bodies.push(RowBody::Hard { term: all.term, vote: 1, commit: 0 });
            }
            let mut more = 1 + d.below(3);
            if next > 1 && d.below(6) == 0 {
                next -= 1 + d.below((next - 1).min(11));
                all.term += 1;
                bodies.push(RowBody::Cut { from: next });
                more = d.below(4);
            }
            for index in next..next + more {
                let len = usize::try_from(56 + d.below(60)).unwrap();
                let fill = u8::try_from(d.below(250)).unwrap();
                let batch = batch(group, index * 3 - 2, 3, len, fill);
                bodies.push(RowBody::Entry { index, term: all.term, batch });
            }
            for body in bodies {
                all.rows.push(Row { chain: self.next, group, body });
                self.next += 1;
            }
        }
        send(&self.j, all.rows[from..].to_vec(), true).unwrap();
        mark(&self.j, self.next - 1).unwrap();
    }

    /// `n` reads of each kind, of ranges in the log and past its end.
    fn check(&self, d: &mut Draws, all: &Model, n: usize) {
        let to = self.next - 1;
        for _ in 0..n {
            let group = d.group();
            let log = all.log(group);
            let end = log.last_key_value().map_or(0, |(i, _)| *i);
            let first = 1 + d.below(end + 2);
            let last = first + d.below(end + 3 - first.min(end + 2));
            let held: Vec<u64> = (first..=last).take_while(|i| log.contains_key(i)).collect();
            let whole = last + 1 - first == held.len() as u64;
            let what = format!("group {}, {first} to {last} of {end}", group.group);
            let back = self.r.back(&Back { group, voter: 1, first, last }, to).unwrap().expect("held");
            same(&back, if whole { &held } else { &[] }, &log, &format!("a read-back of {what}"));
            let feed = Feed {
                link: 0,
                sub: 1,
                resource: 1,
                group: group.group,
                to: last + 1,
                next: Some(first),
                owed: false,
                ask: Ask::From(1),
            };
            let read = self.r.log(&LogAsk { feed, group }, to).unwrap().expect("held");
            same(&read, &held, &log, &format!("a log read of {what}"));
        }
    }
}

/// Whether `got` holds the entries `want` of `log`, each as its last row
/// has it, by numbers that rise.
fn same(got: &Option<BackRead>, want: &[u64], log: &Entries, what: &str) {
    let (entries, chains) = got.as_ref().map_or((&[][..], &[][..]), |r| (&r.entries, &r.chains));
    assert_eq!(entries.iter().map(|e| e.0).collect::<Vec<_>>(), want, "{what}");
    assert!(chains.is_sorted_by(|a, b| a < b), "{what}: numbered {chains:?}");
    for (i, term, batch) in entries {
        assert_eq!((term, batch), (&log[i].0, &log[i].1), "{what}: the entry at {i} is an old one");
    }
}

/// One seed: one to three server starts one after another, each losing the
/// table up to twice to one that then ends, and taking it again.
fn one(seed: u64) {
    let (mut d, mut m) = (Draws(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), Machine::new());
    {
        let (_d, o) = m.life().unwrap();
        let mut t = o.takes.take(TABLES[0].0, &|| o.own_from(), &|_| {}).unwrap();
        o.takes.mark(TABLES[0].0, &mut t.holds, Table::Kept(GA.resource)).unwrap();
    }
    let mut all = Model { term: 1, ..Model::default() };
    for _ in 0..=d.below(3) {
        let mut l = Life::new(&mut m);
        l.run(&mut d, &mut all, 14, 8);
        for _ in 0..d.below(3) {
            let mut b = Life::new(&mut m);
            b.run(&mut d, &mut all, 8, 3);
            b.j.stop();
            let _ = m.process();
            if d.below(2) == 0 {
                // A row it wrote late, which counts for nothing. Its journal
                // finds the loss, so no mark may come.
                let late = Row { chain: l.next, group: GA, body: RowBody::Cut { from: 1 } };
                l.next += 1;
                send(&l.j, vec![late], true).unwrap();
                let _ = mark(&l.j, l.next - 1);
            }
            let read = l.r.back(&Back { group: GA, voter: 1, first: 1, last: 1 }, l.next - 1);
            assert!(read.is_ok(), "a read at a loss stops the server: {read:?}");
            l.tables.retake(TABLES[0].0).unwrap();
            l.held();
            l.run(&mut d, &mut all, 8, 8);
        }
        l.j.stop();
    }
}

#[test]
fn each_read_of_the_log_is_what_its_rows_say() {
    thread::scope(|s| {
        for t in 0..4 {
            s.spawn(move || {
                for seed in (1 + t..=SEEDS).step_by(4) {
                    assert!(std::panic::catch_unwind(|| one(seed)).is_ok(), "seed {seed}");
                }
            });
        }
    });
}
