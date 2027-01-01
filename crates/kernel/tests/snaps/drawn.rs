//! Drawn runs of a cut and a load beside a plain copy: writes, calls, a
//! deriver's bare marks, repeats, asks out of order, lapses, and rows with
//! ends, ties and fences, on groups
//! that hold every slot, half of them or a few of sixteen. The cut is read
//! in pieces of a drawn size while the leader goes on applying. Then a copy
//! loaded from it and a follower that applied the log to its index take the
//! rest of the log, lead, and must answer and log the same.

use kernel::effect::Notice;
use wire::ask::{AskParts, Item};
use wire::record::Body;

use super::*;
use crate::common::draw::Seeded;

/// One thing the leader is asked, or told.
#[derive(Clone, Debug)]
enum Do {
    Write(W),
    Call { part: String, row: String, stream: u64, number: u64, copy: u64 },
    Mark { slot: u16, stream: u64, number: u64, before: u64 },
    Lapse(u64),
}

/// Gives `x` what `a` says: the answers that went at once.
fn act(x: &mut Copy, a: &Do) -> Vec<Answer> {
    match a {
        Do::Write(w) => x.judge(core::slice::from_ref(w)),
        Do::Call { part, row, stream, number, copy } => x.call(part, row, *stream, *number, *copy),
        &Do::Mark { slot, stream, number, before } => {
            let parts = AskParts { stream, number, floor: 0, copy: 0, before, count: 1, item: Item::Mark(slot) };
            x.step(Input::Asks(&[Ask { reply: Reply { link: 3, tag: 4, ask: number, session: stream }, parts }]));
            x.fx.answers.clone()
        }
        &Do::Lapse(session) => {
            x.feed(session);
            Vec::new()
        }
    }
}

/// What the runs draw from.
struct Run {
    d: Seeded,
    slots: u32,
    /// Each stream's last number in each slot, and the last number given.
    last: BTreeMap<(u64, u16), u64>,
    number: u64,
    clock: u64,
}

impl Run {
    fn small(&mut self, n: u64) -> u32 {
        u32::try_from(self.d.below(n)).unwrap()
    }

    fn value(&mut self) -> Value {
        match self.d.below(5) {
            0 => Value::Int(3),
            1 => Value::Bytes(vec![7; ix(1 + self.small(40))]),
            2 => Value::Text("x".repeat(ix(self.small(300)))),
            _ => {
                let n = i32::try_from(self.d.below(9)).unwrap();
                Value::Object(vec![("f".into(), Value::Int(n)), ("b".into(), Value::Bytes(vec![1]))])
            }
        }
    }

    /// The next thing to ask: one time in four a number asked before.
    fn draw(&mut self) -> Do {
        match self.d.below(20) {
            0 => return Do::Lapse(1 + self.d.below(5)),
            1 | 2 => {
                // A deriver's stream has its top bit set (SHAPES 5.2).
                let stream = 1 << 63 | self.d.below(3) << 12 | self.d.below(4);
                let slot = u16::try_from(self.d.below(u64::from(self.slots))).unwrap();
                let before = self.last.get(&(stream, slot)).copied().unwrap_or(0);
                let number = if self.d.one_in(5) { before.max(1) } else { before + 1 + self.d.below(300) };
                self.last.insert((stream, slot), number);
                return Do::Mark { slot, stream, number, before };
            }
            _ => {}
        }
        let part = (*self.d.pick(&["a", "b", "c", "d", "e", "f", "g"])).to_string();
        let row = format!("r{}", self.d.below(6));
        let at = (1 + self.d.below(5), slot(&key(&part, &row)) & u16::try_from(self.slots - 1).unwrap());
        let last = self.last.get(&at).copied().unwrap_or(0);
        let number = if last > 0 && self.d.one_in(4) {
            last.saturating_sub(self.d.below(3)).max(1)
        } else {
            self.number += 1;
            self.number
        };
        self.last.insert(at, number.max(last));
        let (stream, copy) = (at.0, self.d.below(2));
        if self.d.one_in(8) {
            return Do::Call { part, row, stream, number, copy };
        }
        let op = match self.d.below(10) {
            0 | 1 => Op::Remove,
            2 => Op::Field("f", self.value()),
            3 => Op::Deep("b", "x", self.value()),
            4 => Op::Ttl(self.value(), 1 + self.d.below(200)),
            5 => Op::Touch(self.d.below(200)),
            6 => Op::Tied(self.value()),
            7 => Op::Under(self.value(), self.d.pick(&["l", "m", "n"]), 1 + self.d.below(30)),
            _ => Op::Set(self.value()),
        };
        let before = if self.d.one_in(20) { last + 5 } else { last };
        Do::Write(W { part, row, op, stream, number, before, copy })
    }

    /// Up to `most` batches on the leader `l`, each handed to the open cut
    /// if there is one, and up to two pieces of the cut read after it.
    fn batches(&mut self, l: &mut Copy, most: u64, mut cut: Option<(&mut Cut, &mut Vec<Owned>, Size)>) {
        for _ in 0..self.d.below(most) {
            for _ in 0..=self.d.below(4) {
                let a = self.draw();
                act(l, &a);
            }
            self.clock += self.d.below(9);
            l.log_batch(self.clock, cut.as_mut().map(|c| &mut *c.0));
            if let Some((cut, rows, size)) = &mut cut {
                for _ in 0..self.d.below(3) {
                    read_piece(l, cut, *size, rows);
                }
            }
        }
    }
}

/// One piece of `cut` more, if it is not done.
fn read_piece(l: &Copy, cut: &mut Cut, size: Size, rows: &mut Vec<Owned>) {
    if !cut.done() {
        piece(cut, &l.g, &l.c, size, rows);
    }
}

fn same_state(what: &str, x: &Copy, y: &Copy) -> Result<(), String> {
    same(&format!("{what}: the rows"), x.rows(), y.rows())?;
    same(&format!("{what}: the tables"), x.table(), y.table())?;
    same(&format!("{what}: the fences"), x.fences(), y.fences())?;
    same(&format!("{what}: the ends' and ties' tables"), (x.g.expiry(), x.g.tied()), (y.g.expiry(), y.g.tied()))
}

/// `judging-state.1`: a copy loaded from a cut answers and logs as one that
/// applied the log, on 300 drawn runs, most of them to their end.
pub fn runs() -> Result<(), String> {
    let mut whole = 0;
    for seed in 1..=300 {
        whole += u32::from(run(seed).map_err(|e| format!("seed {seed}: {e}"))?);
    }
    hold(whole >= 200, &format!("{whole} runs of 300 went to their end; the row wants 200"))
}

/// `x`, a copy behind the snapshot `bytes`, which loads over its rows: who
/// was told those, and then what the next take tells, knows the new ones, and
/// until that take reads the old.
fn loaded_over(mut x: Copy, bytes: &[u8], size: Size) -> Result<Copy, String> {
    type Told = BTreeMap<u32, (Version, Vec<u8>)>;
    let told = |x: &Copy| {
        let mut all = Told::new();
        x.g.read_pass(&x.c, &mut |row, _, version, bytes| {
            all.insert(row, (version, bytes.to_vec()));
        });
        all
    };
    x.step(Input::Listen(true));
    x.step(Input::Take);
    let (mut knows, count) = (told(&x), x.g.count());
    load(&mut x.g, &mut x.c, bytes, size, true)?;
    same("the rows read before the take", (told(&x), x.g.count()), (knows.clone(), count))?;
    x.step(Input::Take);
    for n in &x.fx.notices {
        match n.bytes {
            _ if n.flags & Notice::GONE != 0 => hold(knows.remove(&n.row).is_some(), "a row gone was there")?,
            Some(at) => drop(knows.insert(n.row, (n.version, x.fx.arena[ix(at.at)..][..ix(at.len)].to_vec()))),
            None => return Err(format!("a changed row with no bytes: {n:?}")),
        }
    }
    same("the rows told", &knows, &told(&x))?;
    same("the rows counted", x.g.count(), u64::try_from(knows.len()).unwrap_or(0))?;
    let s = read(bytes).map_err(|e| format!("the snapshot does not read: {e:?}"))?;
    x.base = (s.head.index, s.head.term);
    x.log.clear();
    Ok(x)
}

/// The records of a batch, in an order of their own, the group's own
/// (stream 0) without the numbers their order gives them.
fn records(e: Option<&(u64, u64, Vec<u8>)>) -> Vec<String> {
    let mut keys = Keys::new();
    let batch = wire::batch::read(&e.expect("a batch was logged").2, &mut keys).expect("a leader's batch reads");
    let mut all: Vec<String> = batch
        .records()
        .map(|r| match r.body {
            Body::Change { numbers, change } if numbers.stream == 0 => format!("the group's {change:?}"),
            body => format!("{body:?}"),
        })
        .collect();
    all.sort();
    all
}

/// One drawn run: whether it went to its end. A leader removes the rows
/// whose end passed at one seal, and a session's tied rows, in the order of
/// their places, and a load gives places in the file's order, so the two
/// leaders may log the same removes in another order. From there each copy's
/// versions are its own, and the run ends.
fn run(seed: u64) -> Result<bool, String> {
    let mut d = Seeded(seed);
    let o = match d.below(4) {
        0 => GroupOpts { held: (0, 2048), ..OPTS },
        1 => GroupOpts { slots: 16, held: (0, 16), ..OPTS },
        2 => GroupOpts { slots: 16, held: (4, 12), ..OPTS },
        _ => OPTS,
    };
    let mut r = Run { d, slots: o.slots, last: BTreeMap::new(), number: 0, clock: 1_000 };
    let mut l = Copy::leader(&o);
    r.batches(&mut l, 40, None);
    let size = Size { rows: 1 + r.small(5), bytes: 1 + r.small(200), places: 1 + r.small(9), keys: 1 + r.small(60) };

    // The cut, its pieces read while the leader applies.
    let at = l.last();
    let mut y = follower(&o, &l.log, at);
    let (mut cut, mut rows) = (Cut::open(&l.g), Vec::new());
    r.batches(&mut l, 30, Some((&mut cut, &mut rows, size)));
    while !cut.done() {
        read_piece(&l, &mut cut, size, &mut rows);
    }
    let bytes = file(&o, cut, y.term_at(at), &rows);
    same_bytes("the cut and a still copy's", &bytes, &snapshot(&y, size))?;

    // The load, then the rest of the log: some as a follower, the tail
    // folded at the gain. In one run of two it is over a copy that is behind.
    let mut x = match r.d.below(2) {
        0 => loaded(&o, &bytes, size)?,
        _ => loaded_over(follower(&o, &l.log, r.d.below(at.max(1))), &bytes, size)?,
    };
    same_state("loaded", &x, &y)?;
    let mid = at + r.d.below(l.last() - at + 1);
    let tail: Log = l.log.iter().filter(|e| e.0 > mid).cloned().collect();
    for z in [&mut x, &mut y] {
        z.follow(&l.log, at + 1, mid);
        let t: Vec<Entry<'_>> = tail.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        z.step(Input::Committed { index: mid });
        z.step(Input::Gained { term: 2, tail: &t });
        z.term = Some(2);
        for e in &tail {
            z.step(Input::Committed { index: e.0 });
            z.apply_entry(e, None);
        }
    }
    same_state("caught up", &x, &y)?;

    // Both lead: the same asks get the same answers and make the same log.
    for k in 0..40 {
        let a = r.draw();
        same(&format!("the answers to {a:?}"), act(&mut x, &a), act(&mut y, &a))?;
        if k % 3 == 0 {
            let clock = r.clock + 100 + k;
            let made = x.log_batch(clock, None);
            same("a batch's index", made, y.log_batch(clock, None))?;
            if made.is_some() && x.log.last() != y.log.last() {
                same("a batch's records", records(x.log.last()), records(y.log.last()))?;
                return Ok(false);
            }
        }
    }
    same_state("at the end", &x, &y)?;
    Ok(true)
}
