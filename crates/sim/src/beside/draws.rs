//! What a seeded run draws: the writers' asks and the values, keys, paths
//! and guards in them.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use crate::num::{ix, ix64, len64};
use crate::rng::Rng;
use crate::words::{slot_of, Ask, AskBody, Change, ChangeKind, EndItem, Guard, Key, Val, Version};

use super::plain::INHERITED;
use super::tree::{key_out, steps_of};

/// A seeded source of draws.
#[derive(Debug)]
pub struct Draw(Rng);

impl Draw {
    pub fn new(seed: u64) -> Draw {
        Draw(Rng::new(seed))
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.0.next_u64() % n
    }

    /// Yes, one time in `n`.
    pub fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    /// One of the group's two copies.
    pub fn either(&mut self) -> u32 {
        u32::from(self.below(2) == 1)
    }

    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[ix64(self.below(len64(of)))]
    }
}

/// How a run draws its asks.
#[derive(Clone, Copy, Debug)]
pub struct How {
    /// The rows of each of three partitions. None: the partition's own row
    /// and two more, so that writes meet often. Some hundreds fill the key
    /// index's tables past what they start with.
    pub rows: Option<u64>,
    /// The most asks a leader judges in one step.
    pub most: u64,
    /// A leader loses in one of this many of the steps that would end it.
    pub stays: u64,
    /// Calls come among the writes.
    pub calls: bool,
    /// The calls handed up run as steps.
    pub steps: bool,
    /// How many writers send, each on a stream of its own. A group's stream
    /// table starts with room for 8.
    pub writers: u32,
}

/// One writer's stream as the test's client keeps it.
#[derive(Debug, Default)]
struct Stream {
    /// Its high mark in each slot.
    mark: [u64; 2],
    floor: [u64; 2],
    /// Each ask it sent, to send again.
    sent: Vec<Ask>,
}

/// The writers, and what they know of the rows.
#[derive(Debug)]
pub struct Writers {
    pub how: How,
    streams: Vec<Stream>,
    /// The version each key had when it was last taken.
    pub versions: BTreeMap<Key, Version>,
    /// The change drawn last.
    last: Option<Change>,
    link: u64,
}

impl Writers {
    pub fn new(how: How) -> Writers {
        Writers {
            streams: (0..how.writers).map(|_| Stream::default()).collect(),
            how,
            versions: BTreeMap::new(),
            last: None,
            link: 0,
        }
    }

    /// The writers know the version of each of `changes`' keys from this log
    /// end on.
    pub fn knows(&mut self, end: &[EndItem], changes: &[Change]) {
        for key in changes.iter().map(|c| &c.key) {
            let bytes = key_out(&steps_of(key));
            let row = |i: &EndItem| match i {
                EndItem::Row { key, version, .. } if *key == bytes => Some(*version),
                _ => None,
            };
            if let Some(v) = end.iter().rev().find_map(row) {
                self.versions.insert(key.clone(), v);
            }
        }
    }

    /// The writers number their next asks from the marks of this log end.
    pub fn marks(&mut self, end: &[EndItem]) {
        for w in &mut self.streams {
            w.mark = [0; 2];
        }
        for i in end {
            if let EndItem::Mark { slot, stream: stream @ 1.., mark } = i {
                self.streams[ix64(stream - 1)].mark[ix(*slot)] = *mark;
            }
        }
    }

    /// Its writers number on from `asks` too, which no log end holds yet.
    pub fn sent<'a>(&mut self, asks: impl Iterator<Item = &'a Ask>) {
        for a in asks {
            let mark = &mut self.streams[ix64(a.stream - 1)].mark[ix(slot_of(&a.body.key().partition))];
            *mark = a.number.max(*mark);
        }
    }

    /// The next ask: most often a new write right after its stream's mark;
    /// else a write past a gap, or a copy of one sent before. Now and then
    /// the writer raises its floor, so a copy of an old one is answered
    /// `skipped`. With calls, one new ask in five is a call.
    pub fn ask(&mut self, d: &mut Draw) -> Ask {
        let s = d.below(len64(&self.streams));
        let r = d.below(100);
        let sent = &mut self.streams[ix64(s)].sent;
        if r < 20 && !sent.is_empty() {
            // Half the copies are of the last ask, so that a copy often
            // meets a record not yet appended or committed.
            let i = if d.one_in(2) { len64(sent) - 1 } else { d.below(len64(sent)) };
            let a = &mut sent[ix64(i)];
            a.copy += 1;
            return a.clone();
        }
        let body = if self.how.calls && d.one_in(5) {
            AskBody::Call(self.change(d).key)
        } else {
            AskBody::Write(self.change(d))
        };
        let slot = ix(slot_of(&body.key().partition));
        let w = &mut self.streams[ix64(s)];
        let before = w.mark[slot] + u64::from(r >= 95);
        if d.one_in(7) {
            w.floor[slot] = w.floor[slot].max(d.below(w.mark[slot] + 1));
        }
        self.link += 1;
        let origin = u32::try_from(s + 1).expect("few writers");
        let stream = u64::from(origin);
        let a = Ask {
            group: 1,
            origin,
            reply: origin,
            session: stream,
            link_ask: self.link,
            copy: 0,
            stream,
            number: before + 1,
            before,
            floor: w.floor[slot].min(before),
            body,
        };
        w.sent.push(a.clone());
        // The writer sends on as if this ask were taken.
        if before == w.mark[slot] {
            w.mark[slot] = a.number;
        }
        a
    }

    /// A key, one of the run's.
    pub fn key(&self, d: &mut Draw) -> Key {
        let partition = d.pick(&[b"p".as_slice(), b"q", b"r"]).to_vec();
        let row = match self.how.rows {
            None => d.pick(&[None, Some(b"a".as_slice()), Some(b"b")]).map(<[u8]>::to_vec),
            Some(rows) => Some(format!("r{}", d.below(rows)).into_bytes()),
        };
        Key { group: 1, partition, row }
    }

    /// A write: a key, a path or none, a set or a remove, and a guard: none,
    /// the version the key had when it was last taken, or another. One in
    /// eight is the last one again, and one in three of the others is on its
    /// row, a field write: a copy that applies field sets that follow each
    /// other on one row from bytes folds them in one pass (spec/SURFACE.md
    /// 5.14), and so does the judge after a gain or a drop.
    pub fn change(&mut self, d: &mut Draw) -> Change {
        let (key, near) = match &self.last {
            Some(c) if d.one_in(8) => return c.clone(),
            Some(c) if d.one_in(3) => (c.key.clone(), true),
            _ => (self.key(d), false),
        };
        let known = self.versions.get(&key).copied();
        // An ask refused at its first send makes each later ask of its
        // stream in the step a gap. So a field write goes mostly to a key
        // taken before. On many keys most are new: there it always does, by
        // the names most rows hold, and no guard is made up, or few asks
        // would be taken.
        let many = self.how.rows.is_some();
        let path = match if near { 10 } else { d.below(20) } {
            0..=9 => Vec::new(),
            _ if known.is_none() && (many || !d.one_in(4)) => Vec::new(),
            10..=17 if many => vec![b"f".to_vec()],
            _ if many => vec![b"f".to_vec(), b"g".to_vec()],
            10..=15 => vec![step(d)],
            16..=18 => vec![step(d), step(d)],
            _ => vec![step(d), step(d), step(d)],
        };
        // Most changes are sets, or few rows would stay for a field write.
        let (set, sets) = if path.is_empty() || near { (value(d, 2), 8) } else { (field(d, 2), 6) };
        let kind = if d.below(10) < sets { ChangeKind::Set(set) } else { ChangeKind::Remove };
        let version = known.unwrap_or_default();
        let guard = match d.below(8) {
            0..=4 => Guard::None,
            5 | 6 => Guard::Version(version),
            _ if many => Guard::None,
            _ => Guard::Version(Version { epoch: 0, seq: d.below(version.seq + 2) }),
        };
        let change = Change { key, path, kind, guard };
        self.last = Some(change.clone());
        change
    }
}

/// A small number.
fn small(d: &mut Draw) -> Val {
    Val::Int(i32::try_from(d.below(5)).expect("below 5"))
}

/// The names the drawn objects hold, the first the most often: two plain
/// ones, and two that name something of an array or of bytes too.
const NAMES: [&[u8]; 4] = [b"f", b"g", b"0", b"length"];

/// A step of a field path: most often a name the objects hold, else an
/// index, and now and then a name every JavaScript value inherits, which no
/// path may hold.
fn step(d: &mut Draw) -> Vec<u8> {
    match d.below(40) {
        0..=15 => NAMES[0],
        16..=21 => NAMES[1],
        22..=28 => NAMES[2],
        29..=31 => b"1",
        32 | 33 => b"2",
        34..=37 => NAMES[3],
        38 => b"__proto__",
        _ => {
            let names: Vec<&str> = INHERITED.split(' ').collect();
            d.pick(&names).as_bytes()
        }
    }
    .to_vec()
}

/// A value to write as a whole row, objects and arrays at most `deep` deep:
/// an object with a field `f` most often, so that field writes find one.
fn value(d: &mut Draw, deep: u32) -> Val {
    match d.below(24) {
        0 => small(d),
        1 => Val::Text(b"t".to_vec()),
        2 => Val::Null,
        3 => Val::Bool(d.one_in(2)),
        4 | 5 => Val::Bytes(vec![7, 8]),
        // Longer than the store keeps in a row's place.
        6 => Val::Text(vec![b'l'; ix64(100 + d.below(60))]),
        _ if deep == 0 => small(d),
        // Never as long as an array an append made longer.
        7..=11 => Val::Array((0..d.below(2)).map(|_| field(d, deep - 1)).collect()),
        _ => {
            let mut fields = vec![(NAMES[0].to_vec(), field(d, deep - 1))];
            for name in &NAMES[1..] {
                if d.one_in(4) {
                    fields.push((name.to_vec(), field(d, deep - 1)));
                }
            }
            Val::Obj(fields)
        }
    }
}

/// A value to write in a field, or that a handler returns: now and then
/// `undefined`, which no whole row is.
pub fn field(d: &mut Draw, deep: u32) -> Val {
    if d.one_in(16) {
        return Val::Undef;
    }
    value(d, deep)
}
