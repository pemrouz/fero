//! The tied rows' tests and the harness of their group-level half: a
//! leader and a follower that applies the leader's batches from their
//! bytes, as `tests/ttl.rs` runs them.

pub mod known;
pub mod named;
pub mod seeded;
pub mod time;

use alloc::collections::BTreeMap;

use kernel::Input;
use wire::change::Step;
use wire::record::{Body, Reason};
use wire::Keys;

use crate::common::ask::Ask;
use crate::common::bench::{Bench, Said};

/// The key of row `["p", row]`.
pub fn key(row: &str) -> Vec<u8> {
    crate::common::ask::key(crate::common::ask::P, row)
}

/// One change record of a batch, as a test reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    pub stream: u64,
    pub key: Vec<u8>,
    pub path: Vec<String>,
    pub end: Option<u64>,
    pub reason: Option<Reason>,
    /// More-flags bit 1: the record ties its row to its stream.
    pub tie: bool,
}

/// A batch's change records, read strictly.
pub fn records(data: &[u8]) -> Vec<Rec> {
    let mut keys = Keys::new();
    let batch = wire::batch::read(data, &mut keys).expect("a sealed batch reads strictly");
    let mut out = Vec::new();
    for rec in batch.records() {
        if let Body::Change { numbers, change } = rec.body {
            let path = change
                .path()
                .map(|s| match s {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => n.to_string(),
                })
                .collect();
            out.push(Rec {
                stream: numbers.stream,
                key: change.rows().bytes().to_vec(),
                path,
                end: rec.ending().map(|e| e.end),
                reason: rec.reason(),
                tie: rec.tied(),
            });
        }
    }
    out
}

/// A leader and a follower; their roles swap at a switch.
pub struct Two {
    pub on: [Bench; 2],
    /// Which copy leads.
    pub lead: usize,
}

impl Two {
    pub fn new() -> Two {
        Two { on: [Bench::lead(1), Bench::follower()], lead: 0 }
    }

    pub fn leader(&mut self) -> &mut Bench {
        &mut self.on[self.lead]
    }

    pub fn asks(&mut self, asks: &[Ask]) -> Vec<u64> {
        self.leader().asks(asks)
    }

    pub fn ask(&mut self, a: Ask) -> u64 {
        self.leader().ask(a)
    }

    pub fn answer(&self, number: u64) -> Said {
        self.on[self.lead].answer(number)
    }

    pub fn code(&self, number: u64) -> u8 {
        self.answer(number).code
    }

    /// A seal at `clock`, the batch given its place at once and sent to
    /// the follower's log: its bytes, if it held records.
    pub fn seal(&mut self, clock: u64) -> Option<Vec<u8>> {
        let l = self.leader();
        let data = l.at(clock).seal();
        if data.is_empty() {
            return None;
        }
        l.place();
        let entry = l.log.last()?.clone();
        self.on[1 - self.lead].log.push(entry);
        Some(data)
    }

    /// A seal at `clock` that Raft drops before it has a place: its bytes,
    /// if it held records.
    pub fn seal_dropped(&mut self, clock: u64) -> Option<Vec<u8>> {
        let l = self.leader();
        let data = l.at(clock).seal();
        if data.is_empty() {
            return None;
        }
        l.drop_batch(None);
        Some(data)
    }

    /// The oldest `k` batches not yet applied, committed and applied on
    /// both copies.
    pub fn apply(&mut self, k: usize) {
        let due: Vec<u64> = self.leader().unapplied().iter().take(k).map(|e| e.0).collect();
        for index in due {
            self.leader().commit(index);
            for j in &mut self.on {
                j.apply(index);
            }
        }
    }

    pub fn apply_all(&mut self) {
        self.apply(usize::MAX);
    }

    /// A seal at `clock` and every batch applied: the batch's records.
    pub fn through(&mut self, clock: u64) -> Vec<Rec> {
        let data = self.seal(clock);
        self.apply_all();
        data.map(|d| records(&d)).unwrap_or_default()
    }

    /// The leader loses its term and the other copy gains the next, with
    /// every batch not yet applied as its tail.
    pub fn switch(&mut self) {
        let l = self.leader();
        let (term, next) = (l.term.unwrap() + 1, l.next);
        l.lose();
        self.lead = 1 - self.lead;
        let n = self.leader();
        n.next = next;
        n.gain(term);
    }

    /// `#sessions` committed `session`'s lapse, fed to copy `i`.
    pub fn lapse(&mut self, i: usize, session: u64) {
        self.on[i].step(Input::Lapsed { session });
    }

    /// Copy `i`'s ties of `row`, applied and at the log end; none for a
    /// key it does not hold.
    pub fn ties(&self, i: usize, row: &str) -> Option<(u64, u64)> {
        self.on[i].g.ties(&self.on[i].c, &key(row))
    }

    /// Copy `i`'s ties tables: the places tied in either layer, the
    /// entries by overlay id, the rows the index holds, the sessions queued.
    pub fn tied(&self, i: usize) -> [u64; 4] {
        self.on[i].g.tied()
    }

    /// The entries of copy `i`'s table of the log end's own ties (`side.rs`).
    pub fn moved(&self, i: usize) -> u64 {
        self.on[i].g.moved()[1]
    }

    /// Copy `i`'s applied rows, by key.
    pub fn rows(&self, i: usize) -> BTreeMap<Vec<u8>, Vec<u8>> {
        self.on[i].rows().into_iter().map(|(k, _, v)| (k, v)).collect()
    }
}
