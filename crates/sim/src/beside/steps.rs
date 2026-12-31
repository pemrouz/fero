//! Methods that act alone (spec/STEPS.md): a stand-in for the main thread
//! that runs them, and what each must be to have acted alone.
//!
//! A step's handler here is a drawn program: it reads its row or its whole
//! partition, works out its writes from all it has heard, awaits some of
//! them, and returns or throws by what it heard. [`Lines`] runs them as a
//! server does: one after another in a partition, in the order their calls
//! were taken, each question a look or an end, a clash run again from the
//! start. The first question of the next step goes down behind the end of
//! the one before, before that end's answer is known: the leader skips it
//! when that end did not stand.
//!
//! [`Kept`] is a step the leader kept. [`Kept::check`] runs its program
//! again on the rows just before it in the committed log, with nothing else,
//! and holds it to the same writes and the same end.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::num::{ix, len64};
use crate::words::{slot_of, CallId, Change, ChangeKind, Guard, HandOutcome, Key, Val, Version};

use super::draws::Draw;
use super::plain::{tried, StepAsk, StepReads, StepRow, StepSaid};
use super::record::{Item, What};
use super::state::State;
use super::tree::{key_out, steps_of};

/// How many tries a call has (`method-steps.6`).
const TRIES: u32 = 8;

/// One thing a program does.
#[derive(Clone, Debug)]
enum Move {
    Read(StepReads),
    /// A write of the row, of its field "f" or not, a set of what was heard
    /// or a remove, with the version it read as its guard or none; and
    /// whether the handler waits for it.
    Write {
        row: Option<Vec<u8>>,
        field: bool,
        set: bool,
        guarded: bool,
        waits: bool,
    },
}

/// A handler: what it does, in order.
#[derive(Clone, Debug)]
pub struct Program {
    partition: Vec<u8>,
    moves: Vec<Move>,
}

impl Program {
    /// A program for a call on `key`'s partition. Most read first.
    pub fn draw(d: &mut Draw, key: &Key) -> Program {
        let row = |d: &mut Draw| d.pick(&[None, Some(b"a".as_slice()), Some(b"b")]).map(<[u8]>::to_vec);
        let moves = (0..1 + d.below(5))
            .map(|i| {
                if d.below(10) < if i == 0 { 8 } else { 3 } {
                    let one = d.one_in(2).then(|| row(d));
                    let (group, partition) = (1, key.partition.clone());
                    Move::Read(match one {
                        Some(row) => StepReads::Row(Key { group, partition, row }),
                        None => StepReads::Partition(partition),
                    })
                } else {
                    let (row, field, set) = (row(d), d.one_in(3), !d.one_in(4));
                    Move::Write { row, field, set, guarded: d.one_in(3), waits: d.one_in(3) }
                }
            })
            .collect();
        Program { partition: key.partition.clone(), moves }
    }
}

/// One try of a program: how far it is, and what it has heard.
#[derive(Clone, Debug, Default)]
struct Try {
    at: usize,
    looked: bool,
    /// A hash of all it has heard.
    heard: u64,
    versions: BTreeMap<Vec<u8>, Version>,
    changes: Vec<Change>,
    /// A write refused at the end: the call ends by it.
    refused: bool,
}

/// What a try's last question was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    changes: Vec<Change>,
    outcome: HandOutcome,
}

impl Try {
    fn hear(&mut self, n: u64) {
        self.heard = (self.heard ^ n).wrapping_mul(0x100_0000_01b3).rotate_left(23);
    }

    /// The next question: a look, or the end.
    fn asks(&mut self, p: &Program, call: CallId, behind: bool) -> StepAsk {
        let first = !self.looked;
        while let Some(m) = p.moves.get(self.at).filter(|_| !self.refused) {
            let (reads, waits) = match m {
                Move::Read(r) => (r.clone(), true),
                Move::Write { row, field, set, guarded, waits } => {
                    let key = Key { group: 1, partition: p.partition.clone(), row: row.clone() };
                    let known = self.versions.get(&key_out(&steps_of(&key))).copied();
                    let guard = known.filter(|_| *guarded).map_or(Guard::None, Guard::Version);
                    let value = Val::Int(i32::try_from(self.heard % 1000).expect("small"));
                    let whole = Val::Obj([(b"f".to_vec(), value.clone())].into());
                    let path = if *field { [b"f".to_vec()].into() } else { Vec::new() };
                    let kind = match set {
                        true => ChangeKind::Set(if *field { value } else { whole }),
                        false => ChangeKind::Remove,
                    };
                    self.changes.push(Change { key, path, kind, guard });
                    (StepReads::None, *waits)
                }
            };
            self.at += 1;
            if waits {
                self.looked = true;
                return StepAsk { call, first, behind, changes: self.changes.clone(), reads, ends: None };
            }
        }
        let throws = self.refused || self.heard % 5 == 4;
        let end = if throws {
            End { changes: Vec::new(), outcome: HandOutcome::Threw }
        } else {
            let value = Val::Int(i32::try_from(self.heard % 1_000_000).expect("small"));
            End { changes: self.changes.clone(), outcome: HandOutcome::Ends(value) }
        };
        StepAsk { call, first, behind, changes: end.changes, reads: StepReads::None, ends: Some(end.outcome) }
    }

    /// Hears that a look stands, with its rows.
    fn stands(&mut self, rows: &[StepRow]) {
        self.hear(len64(rows) + 1);
        for (key, version, value) in rows {
            self.hear(version.map_or(u64::MAX, |v| v.seq));
            for b in key.iter().chain(value) {
                self.hear(u64::from(*b));
            }
            match version {
                Some(v) => self.versions.insert(key.clone(), *v),
                None => self.versions.remove(key),
            };
        }
    }

    /// Hears that write `at` was refused. In a look it leaves the step, and
    /// the same is asked again; at the end the call ends by it.
    fn refused(&mut self, at: usize, code: u8, ended: bool) {
        // A refusal heard is a look: what it rests on may change before the
        // next question.
        self.looked = true;
        self.hear(u64::from(code) << 32);
        self.changes.remove(at);
        self.refused = ended;
        if !ended {
            self.at -= 1;
        }
    }
}

/// Whether the move a look was asked at made a write, so that asking again
/// must not make it twice.
fn again(p: &Program, t: &mut Try) {
    if let Some(Move::Write { waits: true, .. }) = p.moves.get(t.at) {
        t.at += 1;
    }
}

/// Runs `p` on `state` with nothing else, and gives its end.
fn alone(p: &Program, state: &State) -> End {
    let mut t = Try::default();
    loop {
        let q = t.asks(p, (0, 0), false);
        match tried(state, &q) {
            Err((at, code)) => {
                t.refused(at, code, q.ends.is_some());
                again(p, &mut t);
            }
            Ok((_, _, rows)) => match q.ends {
                Some(outcome) => return End { changes: q.changes, outcome },
                None => t.stands(&rows),
            },
        }
    }
}

/// A step the leader kept, until its answer leaves.
#[derive(Clone, Debug)]
pub struct Kept {
    program: Program,
    end: End,
    /// How many records the log end it was judged on held.
    before: u64,
    /// The call was refused after its tries, by no handler.
    gave_up: bool,
}

impl Kept {
    /// Its answer leaves: `records` are the committed log's, in order.
    ///
    /// # Panics
    /// When the step did not act alone, or its answer leaves too soon.
    pub fn check(&self, records: &[Item], at: &str) {
        let all = len64(&self.end.changes) + self.before;
        assert!(all <= len64(records), "an answer left before the log end it was judged on committed, {at}: {self:?}");
        if self.gave_up {
            return;
        }
        let (old, new) = records.split_at(crate::num::ix64(self.before));
        let mut state = State::default();
        for it in old {
            state.fold(it, 1);
        }
        assert_eq!(alone(&self.program, &state), self.end, "a step did not act alone, {at}: {self:?}");
        for (c, it) in self.end.changes.iter().zip(new) {
            let changes = matches!(&it.what, What::Change { path, .. } if *path == c.path) || it.what == What::Nothing;
            assert!(it.key == steps_of(&c.key) && changes, "a step's writes are not its own entry, {at}: {it:?}");
        }
    }
}

/// One step on its server.
#[derive(Debug)]
struct Step {
    call: CallId,
    program: Program,
    tries: u32,
    now: Try,
    /// What had joined its slot at its first look, by the run's own count.
    from: u64,
}

/// The steps one server's main thread holds, in the order taken.
#[derive(Debug, Default)]
pub struct Lines {
    steps: Vec<Step>,
}

/// What a turn of the lines did, for the run's counts.
pub type Did = Vec<&'static str>;

impl Lines {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Call `call` on `key` came up.
    pub fn taken(&mut self, d: &mut Draw, call: CallId, key: &Key) {
        self.steps.push(Step { call, program: Program::draw(d, key), tries: 0, now: Try::default(), from: 0 });
    }

    /// One turn of the line of a drawn step's partition: its first step's
    /// next question, by `ask`, and behind an end the next step's first.
    /// `moved` counts what has joined a slot's log end, or left it. Each
    /// step kept is told to `kept`.
    pub fn turn(
        &mut self,
        d: &mut Draw,
        moved: &dyn Fn(u32) -> u64,
        mut ask: impl FnMut(&StepAsk) -> (StepSaid, u64),
        mut kept: impl FnMut(CallId, Kept),
        at: &str,
    ) -> Did {
        let mut did = Did::new();
        let part = self.steps[ix(u32::try_from(d.below(len64(&self.steps))).expect("few"))].program.partition.clone();
        let line: Vec<usize> = (0..self.steps.len()).filter(|i| self.steps[*i].program.partition == part).collect();
        let slot = slot_of(&part);
        let mut asked = Vec::new();
        for i in line {
            let s = &mut self.steps[i];
            if s.tries == TRIES {
                // Refused `conflict`: an end that read nothing.
                s.now = Try { refused: true, ..Try::default() };
            }
            if !s.now.looked {
                s.from = moved(slot);
            }
            let q = s.now.asks(&s.program, s.call, !asked.is_empty());
            let ends = q.ends.is_some();
            let (said, before) = ask(&q);
            asked.push((i, q, said, before));
            if !ends {
                break;
            }
        }
        let mut gone = Vec::new();
        for (i, q, said, before) in asked {
            let s = &mut self.steps[i];
            match said {
                StepSaid::Stands(rows) => match q.ends {
                    None => s.now.stands(&rows),
                    Some(outcome) => {
                        did.push(if q.changes.is_empty() { "a step kept that wrote nothing" } else { "a step kept" });
                        did.extend((s.tries > 0).then_some("a step kept after a clash"));
                        let gave_up = s.tries == TRIES;
                        let end = End { changes: q.changes, outcome };
                        kept(s.call, Kept { program: s.program.clone(), end, before, gave_up });
                        gone.push(i);
                    }
                },
                StepSaid::Refused { at: n, code } => {
                    did.push("a step's write refused");
                    s.now.refused(n, code, q.ends.is_some());
                    if q.ends.is_none() {
                        again(&s.program, &mut s.now);
                    }
                }
                StepSaid::Clash => {
                    did.push("a clash");
                    assert_ne!(moved(slot), s.from, "a clash with nothing changed, {at}: {s:?}");
                    s.tries += 1;
                    did.extend((s.tries == TRIES).then_some("a step refused conflict"));
                    s.now = Try::default();
                }
                StepSaid::Late => {
                    did.push("a late question");
                    gone.push(i);
                }
                StepSaid::Skipped => {
                    did.push("a step let go behind one that did not end");
                    s.now = Try::default();
                }
            }
        }
        for i in gone.into_iter().rev() {
            self.steps.remove(i);
        }
        did
    }
}

/// The mistakes planted in the model (spec/STEPS.md 6), by their numbers
/// there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// 1. A call that has moved is not a clash.
    Unchecked,
    /// 2. A new row marks no call.
    NewRow,
    /// 3. A refusal is taken without the check.
    Refusal,
    /// 4. An answer leaves before its log end has committed.
    Early,
    /// 5. A step goes on, though the end of the one before it did not stand.
    GoesOn,
    /// 6. A look's writes stay.
    Stay,
    /// 7. An end of an earlier term is taken.
    Late,
    /// 8. A dropped batch marks no call.
    Dropped,
    /// 9. A try starts with the mark of the one before.
    Marked,
    /// 10. A read shows the log end without the step's writes.
    Behind,
}
