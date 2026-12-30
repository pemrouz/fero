//! The log over a link (spec/LOG.md picks 2, 3 and 6 to 8): a log reader
//! on a remote link, a `SUB` of selector 4 in mode 2, its lens, start and
//! end in field 7.
//!
//! - **At once** it gets a `SNAP` of no row, one part, its place now; then
//!   `DELTA`s as a partition's link gets them (its lens's partition's
//!   part of each batch, `log-reader.6`), or whole batches for the root.
//!   Below a row that `SNAP` holds the row, as a one-time read's picture
//!   (`log-reader.7`). Node walks it, and the start is looked for
//!   meanwhile: the reader stays in its picture's state till the last part
//!   (`Sub::set`), its second `SNAP` and the runs it is owed go after that
//!   part, and its asks of the log wait for it (`takes_log`).
//! - **Its start**: a place or `'earliest'` joins as the local reader
//!   does (`join`, `log.rs`). A count back, a version or a time is looked
//!   for (pick 6): the ring is walked back from now, then the log a top
//!   part at a time ([`Ask::Top`]); a time is first found by a halving
//!   search, one entry a probe ([`Ask::From`] of one), then walked back to,
//!   so the walk has met every entry from the start on; a search that ends
//!   at the log's first kept entry past a cut where the reader reads ends
//!   `expired`, since the cut's times are not known (`subscribe.8`); one
//!   past every batch waits at now for the first stamped after it. A
//!   second `SNAP` of no row tells the place before the start: each lens
//!   slot's lowest sequence the walk met from now to the start, less one,
//!   or its sequence now. Below a row, from a place before now, the walk
//!   goes on to the last record before the start that gives the lens's
//!   whole value, or to the log's start, and the feed begins there (pick
//!   6): the client folds the lens's value before the start.
//! - **Its end** (`log-reader.5`): the first batch past its place, after
//!   its version's commit, or stamped past its time is not sent, and
//!   `END` `end` follows the last that is; at a place or a version, it
//!   follows at once once every end slot's place in the group has reached
//!   the end's, and the reader has had every batch up to there.
//! - **Its credit** (pick 8): its own window and the bytes framed since,
//!   counted at each seal, where a reader is framed alone; past its window
//!   it is framed nothing, but a message alone at 0. It never skips: a
//!   batch the ring drops that it is owed is read from the log again, from
//!   there, once it takes more (`subscribe.34`'s log half).

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::{vec, vec::Vec};
use core::cell::{Cell, RefCell};

use rule::rule;
use wire::batch::read;
use wire::change::Steps;
use wire::code::END;
use wire::edit::{leaf_at, Leaf};
use wire::flow::{begin_snap, end_snap, Start, Until, BAD_CURSOR};
use wire::num::len64;
use wire::record::{Body, Record};
use wire::value::{by_value, put_value, Value, BYTES, OBJECT, UNDEFINED};
use wire::{Reader, Refused, Version};

use crate::delta::{is_system, slot_of};
use crate::effect::{Ask, Effect, Effects};
use crate::log::Feed;
use crate::part::{partition_of, Part, Run};
use crate::queue::Item;
use crate::ring::{Entry, Touched};
use crate::{GroupNo, LinkId, Links, State, Sub, EPOCH};

/// A log reader on a remote link.
#[derive(Debug)]
pub(crate) struct Read {
    /// The lens's row key and field path, each a list of steps.
    pub(crate) rows: Vec<u8>,
    path: Vec<u8>,
    /// Whether the lens is below a row: a field path.
    below: bool,
    /// The lens's slots: its partition's, or every slot of the group.
    slots: Vec<u16>,
    /// Where it ends.
    end: Until<Vec<(u16, u64)>>,
    /// Its window, from its first `CREDIT`, and the bytes framed since
    /// that it has not freed.
    window: Option<u64>,
    out: u64,
    /// Its start, while it is looked for.
    seek: Option<Box<Seek>>,
}

/// A start being looked for.
#[derive(Debug)]
struct Seek {
    find: Find,
    /// For a count back from a place: each slot's sequence there. An
    /// entry past it is walked but not counted.
    from: Vec<(u16, u64)>,
    /// Each lens slot's lowest sequence the walk met, at most one past its
    /// place at the call.
    firsts: Vec<(u16, u64)>,
    /// A commit whose first record on a field lens's path is from above and
    /// leaves the lens no object: its index, the lens's value after that
    /// record ([`after`]) and the firsts to it. It counts when the commit
    /// before it left the lens another value (`log-reader.8`).
    pending: Option<Pending>,
    /// The index the top part asked is below, and the part as fed.
    below: u64,
    part: Vec<(u64, Vec<u8>)>,
    started: bool,
    /// A time's search: the first index it may be, and the first it is
    /// not past.
    lo: u64,
    hi: u64,
    /// The log's first kept index, once a probe met a cut where the
    /// reader reads; 0 before.
    gone: u64,
    /// The index from which the search knows of no entry past the time:
    /// the log's end as the search began, lowered to a probe whose entries
    /// up to it are all empty. An `hi` there is not known to be past it.
    end: u64,
    /// The log's end as the search began.
    top: u64,
}

/// A commit from above a field lens, while the commit before it on the
/// lens's path is looked for: its index, the lens's value after it, and
/// the firsts the walk had met to it.
type Pending = (u64, Option<Vec<u8>>, Vec<(u16, u64)>);

/// What a walk looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Find {
    /// This many commits more that reached the lens.
    Back(u64),
    /// The commit that holds this slot's sequence.
    Version(u16, u64),
    /// The entry at this index.
    Index(u64),
    /// The first batch stamped after this time, by a search.
    Time(u64),
    /// That batch, past every one at the search: waited for at now.
    Wait(u64),
    /// Below a row, the last record before the start that gives the lens's
    /// whole value: of a found start, or, past none, at or below a place's
    /// sequence.
    Whole(Option<u64>),
}

/// What a walk found: the index its start is at, or a version whose
/// record is of another partition.
enum Found {
    At(u64),
    Other,
}

/// How a record stands to a lens.
enum Reach {
    /// At it.
    At,
    /// Below it.
    In,
    /// Above it.
    Above,
}

/// The steps of a list as kept.
fn steps(list: &[u8]) -> Option<Steps<'_>> {
    Reader::new(list).steps().ok()
}

/// How `rec` stands to the lens `rows` and `path`: none beside it.
fn reach(rows: &[u8], path: &[u8], rec: &Record<'_>) -> Option<Reach> {
    let Body::Change { change, .. } = rec.body else { return None };
    let mut lens = steps(rows)?.chain(steps(path)?);
    let mut key = change.rows().chain(change.path());
    loop {
        match (lens.next(), key.next()) {
            (None, b) => return Some(if b.is_none() { Reach::At } else { Reach::In }),
            (Some(_), None) => return Some(Reach::Above),
            (Some(a), Some(b)) if a == b => {}
            _ => return None,
        }
    }
}

/// The steps of the lens's `path` past those of a record's `on`, which
/// lies on it: a row key is whole, so the record's row is the lens's.
fn rest<'a>(path: &'a [u8], on: Steps<'_>) -> Option<Steps<'a>> {
    let mut rest = steps(path)?;
    on.for_each(|_| _ = rest.next());
    Some(rest)
}

/// The lens's value after a record that wrote `v`, at the steps `rest` in
/// it, as the client reads it: none for a remove, undefined, or a value
/// that holds nothing there, else its bytes, as `Object.is` and the
/// client's byte compare see them, but a lone [`OBJECT`] for a value new
/// each time: an object, an array, or one the walk cannot read alone (an
/// ordered insert, or a step JavaScript reads from a prototype).
fn after(v: Option<&[u8]>, rest: Option<Steps<'_>>) -> Option<Vec<u8>> {
    let v = v?;
    let value = match rest.map(|rest| leaf_at(v, rest)) {
        Some(Ok(Leaf::Undefined)) => return None,
        Some(Ok(Leaf::Value(v))) if by_value(v) || v.first() == Some(&BYTES) => {
            return (v != [UNDEFINED]).then(|| v.to_vec())
        }
        Some(Ok(Leaf::Number(n))) => i32::try_from(n).ok().map(Value::Int),
        Some(Ok(Leaf::Unit(u))) => char::from_u32(u.into()).map(|c| Value::Text(c.into())),
        _ => None,
    };
    let mut out = vec![OBJECT];
    if let Some(v) = value {
        out.clear();
        put_value(&mut out, &v);
    }
    Some(out)
}

impl Read {
    /// Whether its credit holds it: past its window, with bytes not freed.
    pub(crate) fn held(&self) -> bool {
        self.window.is_some_and(|w| self.out >= w && self.out > 0)
    }

    /// Whether the batch `b` of `time` is past its end.
    fn past_end(&self, b: &wire::batch::Batch<'_>, mask: u16) -> bool {
        match &self.end {
            Until::Never => false,
            Until::Time(t) => b.head().time > *t,
            Until::Place(p) => b
                .records()
                .any(|r| slot_of(&r, mask).is_some_and(|s| p.iter().any(|&(slot, q)| slot == s && r.seq > q))),
            Until::Version(v) => {
                let (slot, q) = (self.slots.first().copied().unwrap_or(0), v.seq());
                let mut of = b.records().filter(|r| slot_of(r, mask) == Some(slot)).peekable();
                of.peek().is_some() && of.all(|r| r.seq > q)
            }
        }
    }

    /// Whether the place `at` gives each slot has reached the end there,
    /// as `past_end` reads it, so no batch before the end is still owed:
    /// at a place that names every lens slot, or a version. A time is
    /// never known so: no node knows a later batch's stamp.
    fn reached(&self, at: impl Fn(u16) -> u64) -> bool {
        match &self.end {
            Until::Place(p) => self.slots.iter().all(|&s| p.iter().any(|&(e, q)| e == s && at(s) >= q)),
            Until::Version(v) => self.slots.first().is_some_and(|&s| at(s) >= v.seq()),
            Until::Never | Until::Time(_) => false,
        }
    }
}

impl Links {
    /// A log reader's `SUB` that passed `sub`'s checks: its first `SNAP`,
    /// then its start (module head). A version of another partition ends
    /// `bad-cursor`, and one past its slot in the fold `retry` (pick 3).
    pub(crate) fn read_start(
        &mut self,
        link: LinkId,
        sub: u64,
        no: GroupNo,
        s: &wire::flow::Sub<'_>,
        fx: &mut Effects,
    ) {
        let Some(body) = s.log.and_then(|b| b.read().ok()) else { return };
        let Some(g) = self.groups.get(&no) else { return };
        let Some(me) = self.subs.get(&(link, sub)) else { return };
        let slots: Vec<u16> = if me.key.is_empty() { g.slots.clone() } else { alloc::vec![me.key_slot] };
        let now: Vec<(u16, u64)> = slots.iter().map(|&s| (s, g.seen(s))).collect();
        let (me_slot, seen) = (me.key_slot, g.seen(me.key_slot));
        match body.start {
            Start::Version(v) if v.epoch() != EPOCH => return self.bad_cursor(link, sub, no, fx),
            // Past the fold, a commit it has not applied yet may hold it:
            // it waits, as a cursor past the fold does (`subscribe.2`).
            Start::Version(v) if v.seq() > seen => return self.retry(link, sub, no, fx),
            _ => {}
        }
        let end = match body.end {
            Until::Place(p) if p.left() == 0 => Until::Place(now.clone()),
            Until::Place(p) => Until::Place(p.into_iter().map(|(s, v)| (s, v.seq())).collect()),
            Until::Never => Until::Never,
            Until::Version(v) => Until::Version(v),
            Until::Time(t) => Until::Time(t),
        };
        // Below a row its first `SNAP` holds the row, as a one-time read's
        // picture gives it, and the feed from a start before now begins at
        // the lens's whole value. Off, the `SNAP` holds none, and the feed
        // begins at the start.
        let below = rule!("log-reader.7", body.path.left() > 0, off = false);
        let read = Read {
            rows: body.rows.bytes().to_vec(),
            path: body.path.bytes().to_vec(),
            below,
            slots,
            end,
            window: None,
            out: 0,
            seek: None,
        };
        if let Some(me) = self.subs.get_mut(&(link, sub)) {
            me.read = Some(Box::new(read));
            self.readers += 1;
        }
        if below {
            self.need_picture(link, sub, fx);
        } else {
            self.read_snap(link, sub, &now);
        }
        // A place before now, below a row: the walk looks for the lens's
        // whole value at or before it. At now, the picture's place is it.
        let placed = s.cursor.into_iter().find(|c| c.0 == me_slot).map(|c| c.1.seq()).filter(|&q| q < seen);
        let find = match body.start {
            Start::Place if below && placed.is_some() => Find::Whole(placed),
            Start::Place if below => return,
            Start::Place => return self.join(link, sub, no, s.cursor, fx),
            Start::Earliest => return self.need_log(link, sub, no, s.cursor, true, fx),
            Start::Back(n) => Find::Back(n),
            Start::Version(v) => Find::Version(me_slot, v.seq()),
            Start::Time(t) => Find::Time(t),
        };
        let from = s.cursor.into_iter().map(|(slot, v)| (slot, v.seq())).collect();
        self.seek(link, sub, find, from, fx);
    }

    /// A `SNAP` of no row, one part, at `place`, last on the reader's
    /// queue.
    fn read_snap(&mut self, link: LinkId, sub: u64, place: &[(u16, u64)]) {
        let place: Vec<(u16, Version)> =
            place.iter().filter_map(|&(s, q)| Version::new(EPOCH, q).ok().map(|v| (s, v))).collect();
        let mut msg = Vec::new();
        let at = begin_snap(&mut msg, sub, true, true, &place);
        if end_snap(&mut msg, at, 0).is_ok() {
            // While its first `SNAP` is written, after its last part.
            if self.subs.get(&(link, sub)).is_some_and(|s| s.state == State::Picture) {
                self.owe(link, sub, Item::Msg(msg));
            } else {
                self.enqueue(link, sub, Item::Msg(msg));
            }
        }
    }

    /// The walk begins: the ring back from now, then the log below it; a
    /// time is searched for first.
    fn seek(&mut self, link: LinkId, sub: u64, find: Find, from: Vec<(u16, u64)>, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let no = s.group;
        let Some(g) = self.groups.get_mut(&no) else { return };
        let Some(r) = s.read.as_mut() else { return };
        // Each slot's place where the walk counts from, at the call, plus
        // one: a record past it came after, and leaves the place as it is.
        let at = |s: u16| from.iter().find(|f| f.0 == s).map_or_else(|| g.seen(s), |f| f.1).saturating_add(1);
        let firsts = r.slots.iter().map(|&s| (s, at(s))).collect();
        let below = g.log_to();
        let (lo, hi, gone, end, top, part, started) = (1, below, 0, below, below, vec![], false);
        let seek = Seek { find, from, firsts, pending: None, below, part, started, lo, hi, gone, end, top };
        r.seek = Some(Box::new(seek));
        s.set(State::Log);
        g.join((link, sub), s.part());
        if let Find::Time(t) = find {
            // The ring's first batch stamped after the time, past its first;
            // past every batch in it, none yet, and it waits; else searched
            // for in the log below it, then the ring.
            let at = g.ring.from(g.ring.first()).find(|e| e.time > t).map(|e| (e.index, e.n == g.ring.first()));
            match at {
                Some((index, false)) => self.seek_to(link, sub, Find::Index(index), fx),
                None if g.ring.len() > 0 => self.time_at(link, sub, below, fx),
                _ => self.probe(link, sub, fx),
            }
            return;
        }
        self.walk_ring(link, sub, fx);
    }

    /// The walk, given what it now looks for.
    fn seek_to(&mut self, link: LinkId, sub: u64, find: Find, fx: &mut Effects) {
        if let Some(k) = self.subs.get_mut(&(link, sub)).and_then(|s| s.read.as_mut()).and_then(|r| r.seek.as_mut()) {
            k.find = find;
        }
        self.walk_ring(link, sub, fx);
    }

    /// The ring's entries, back from now: the start, or the log's top part
    /// below the ring.
    fn walk_ring(&mut self, link: LinkId, sub: u64, fx: &mut Effects) {
        let Some(no) = self.subs.get(&(link, sub)).map(|s| s.group) else { return };
        let Some(g) = self.groups.get(&no) else { return };
        let entries: Vec<Rc<Entry>> = g.ring.from(g.ring.first()).cloned().collect();
        for e in entries.iter().rev() {
            if let Some(found) = self.walk_one(link, sub, e.index, &e.batch) {
                return self.found(link, sub, found, fx);
            }
        }
        let to = self.groups.get(&no).map_or(0, crate::Group::log_to);
        self.ask_log(link, sub, to, Ask::Top, fx);
    }

    /// Asks the log below `to`: its top part, or the entries from an index.
    fn ask_log(&mut self, link: LinkId, sub: u64, to: u64, ask: Ask, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(k) = s.read.as_mut().and_then(|r| r.seek.as_mut()) else { return };
        (k.below, k.started) = (to, false);
        k.part.clear();
        fx.list.push(Effect::NeedLog { link, sub, group: s.group, to, ask });
    }

    /// A time's next probe, or the walk to the index it found.
    fn probe(&mut self, link: LinkId, sub: u64, fx: &mut Effects) {
        let Some(s) = self.subs.get(&(link, sub)) else { return };
        let Some(k) = s.read.as_ref().and_then(|r| r.seek.as_ref()) else { return };
        match k.lo {
            lo if lo < k.hi => self.ask_log(link, sub, lo + (k.hi - lo) / 2 + 1, Ask::From(lo + (k.hi - lo) / 2), fx),
            // At the log's first kept index past a cut, what the cut took
            // may have been stamped after the time: the start is gone, as a
            // count back too far is (`log-reader.3`), and never skipped past.
            lo if lo == k.gone => self.log_expired(link, sub, s.group, fx),
            lo => self.time_at(link, sub, lo, fx),
        }
    }

    /// A time's search ends at index `lo`: the walk goes back to it, where
    /// a probe met it past the time. At the search's end, the log grown
    /// since is searched on; past it, the start is the ring's first batch
    /// stamped after the time, or, with none yet, the reader waits at now
    /// for one (`log-reader.4`).
    fn time_at(&mut self, link: LinkId, sub: u64, lo: u64, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(g) = self.groups.get(&s.group) else { return };
        let Some(k) = s.read.as_mut().and_then(|r| r.seek.as_mut()) else { return };
        let Find::Time(t) = k.find else { return };
        if lo >= k.end && g.log_to() > k.top {
            (k.lo, k.hi, k.end, k.top) = (k.top, g.log_to(), g.log_to(), g.log_to());
            return self.probe(link, sub, fx);
        }
        let at = if lo < k.end { Some(lo) } else { g.ring.from(g.ring.first()).find(|e| e.time > t).map(|e| e.index) };
        let Some(at) = at else {
            // An end the group has reached ends it at the seal.
            k.find = Find::Wait(t);
            return s.note((link, sub), &mut self.due);
        };
        self.time_came_at(link, sub, at, fx);
    }

    /// A batch the group applied while a reader waits for its time: the
    /// first stamped after it is the start.
    #[cold]
    #[inline(never)]
    pub(crate) fn time_came(&mut self, link: LinkId, sub: u64, e: &Entry, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let k = s.read.as_ref().and_then(|r| r.seek.as_ref());
        if k.is_some_and(|k| matches!(k.find, Find::Wait(t) if e.time > t)) {
            return self.time_came_at(link, sub, e.index, fx);
        }
        s.note((link, sub), &mut self.due);
    }

    /// A time's start found at index `at`: walked back to from now, each
    /// lens slot's place taken from now as the walk lowers it, since
    /// batches may have come since the call.
    fn time_came_at(&mut self, link: LinkId, sub: u64, at: u64, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(g) = self.groups.get(&s.group) else { return };
        let Some(k) = s.read.as_mut().and_then(|r| r.seek.as_mut()) else { return };
        k.firsts.iter_mut().for_each(|f| f.1 = g.seen(f.0).saturating_add(1));
        self.seek_to(link, sub, Find::Index(at), fx);
    }

    /// One entry the walk meets, newest first: the index the reader
    /// starts at, once found. Below a row, a start found is the walk's
    /// next end: the last record before it that gives the lens's whole
    /// value (pick 6).
    fn walk_one(&mut self, link: LinkId, sub: u64, index: u64, batch: &[u8]) -> Option<Found> {
        let found = self.look(link, sub, index, batch)?;
        let k = self.subs.get_mut(&(link, sub)).and_then(|s| s.read.as_mut()).filter(|r| r.below);
        let Some(k) = k.and_then(|r| r.seek.as_mut()).filter(|k| !matches!(k.find, Find::Whole(_))) else {
            return Some(found);
        };
        let Found::At(at) = found else { return Some(found) };
        // The client folds the value before the start, so it can tell
        // whether the start's own record moved the lens's value: a remove
        // or a value from above may leave it as it was.
        k.find = Find::Whole(None);
        (at > index).then(|| self.look(link, sub, index, batch)).flatten()
    }

    /// What one entry is to the walk: the index the reader starts at, once
    /// found. Each lens slot's lowest sequence is taken from the entries
    /// from now to the start.
    fn look(&mut self, link: LinkId, sub: u64, index: u64, batch: &[u8]) -> Option<Found> {
        let s = self.subs.get_mut(&(link, sub))?;
        let mask = self.groups.get(&s.group)?.mask;
        let (key, r) = (&s.key, s.read.as_mut()?);
        let k = r.seek.as_mut()?;
        let b = read(batch, &mut self.keys).ok()?;
        if let Find::Whole(most) = k.find {
            // A whole row, a remove, or a write at or above the lens.
            let whole = |rec: &Record<'_>| matches!(reach(&r.rows, &r.path, rec), Some(Reach::At | Reach::Above));
            return b.records().any(|rec| most.is_none_or(|q| rec.seq <= q) && whole(&rec)).then_some(Found::At(index));
        }
        let (mut reached, mut holds, mut past) = (false, None, false);
        // On a field, the lens's value after the entry's first record on its
        // path, when that one gives no entry before the value ahead of it is
        // met, and after its last.
        let (mut open, mut last) = (None, None);
        // An entry before a time's start, past it, is not met.
        let before = matches!(k.find, Find::Index(at) if index < at);
        for rec in b.records().filter(|rec| !is_system(rec)) {
            let slot = slot_of(&rec, mask);
            if let Some(f) = k.firsts.iter_mut().find(|f| !before && Some(f.0) == slot) {
                f.1 = f.1.min(rec.seq);
            }
            past |= k.from.iter().any(|&(s, q)| Some(s) == slot && rec.seq > q);
            if matches!(k.find, Find::Version(s, q) if Some(s) == slot && rec.seq == q) {
                // The version's record is the lens's partition's. Off, any
                // partition's is taken.
                holds = Some(rule!("positions.7", partition_of(&rec) == Some(&key[..]), off = true));
            }
            let (Some(on), Body::Change { change, .. }) = (reach(&r.rows, &r.path, &rec), rec.body) else { continue };
            if r.path.is_empty() {
                reached = true;
                continue;
            }
            let now = match on {
                Reach::In => Some(vec![OBJECT]),
                _ => after(change.value(), change.at().is_none().then(|| rest(&r.path, change.path())).flatten()),
            };
            // On a field, a record at or below it gives an entry, as does one
            // from above that leaves it an object or a value not the one
            // before. Off, any record from above does.
            let gives = !matches!(on, Reach::Above)
                || now.as_deref() == Some(&[OBJECT])
                || last.as_ref().is_some_and(|was| *was != now)
                || !rule!("log-reader.8", true, off = false);
            if last.is_none() && !gives {
                open = Some(now.clone());
            }
            reached |= gives;
            last = Some(now);
        }
        match k.find {
            Find::Index(at) => return (index <= at).then_some(Found::At(at)),
            // A reader that starts from a version starts at the commit that
            // holds it. Off, after it.
            Find::Version(..) => {
                return holds.map(|mine| {
                    if mine {
                        Found::At(rule!("positions.5", index, off = index + 1))
                    } else {
                        Found::Other
                    }
                });
            }
            Find::Back(_) | Find::Time(_) if past => return None,
            _ => {}
        }
        // The commit before a pending one, on the lens's path: the pending
        // one gave an entry if it left the lens another value. The start is
        // the pending one, and the walk met the entries to it.
        if let Some((at, value, met)) = k.pending.take_if(|_| last.is_some()) {
            if last.as_ref() != Some(&value) && count(k) {
                k.firsts = met;
                return Some(Found::At(at));
            }
        }
        // A count back counts the commits that reached the lens. Off, every
        // commit counts.
        if rule!("log-reader.1", reached, off = true) && count(k) {
            return Some(Found::At(index));
        }
        if let Some(value) = open.filter(|_| !reached) {
            k.pending = Some((index, value, k.firsts.clone()));
        }
        None
    }

    /// What the walk found: the start, or a version of another partition,
    /// which ends `bad-cursor` (`positions.7`).
    fn found(&mut self, link: LinkId, sub: u64, found: Found, fx: &mut Effects) {
        match found {
            Found::At(at) => self.started_at(link, sub, at, fx),
            Found::Other => {
                let Some(no) = self.subs.get(&(link, sub)).map(|s| s.group) else { return };
                self.bad_cursor(link, sub, no, fx);
            }
        }
    }

    /// Ends a reader `bad-cursor`.
    fn bad_cursor(&mut self, link: LinkId, sub: u64, no: GroupNo, fx: &mut Effects) {
        self.drop_sub(link, sub);
        self.end_new(link, sub, no, BAD_CURSOR, None, fx);
    }

    /// The feed begins at the entry at `index`: the second `SNAP`, then
    /// from the ring, or from the log below it. A place's start, below a
    /// row, has no second `SNAP`: the client's own place is it.
    fn started_at(&mut self, link: LinkId, sub: u64, index: u64, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let no = s.group;
        let Some(g) = self.groups.get(&no) else { return };
        let Some(k) = s.read.as_mut().and_then(|r| r.seek.take()) else { return };
        let place: Vec<(u16, u64)> = k.firsts.iter().map(|&(slot, q)| (slot, q - 1)).collect();
        let (below, from) = (g.log_to(), g.ring.at_index(index));
        if !matches!(k.find, Find::Whole(Some(_))) {
            self.read_snap(link, sub, &place);
        }
        if index >= below {
            if let Some(s) = self.subs.get_mut(&(link, sub)) {
                s.set(State::Live);
            }
            return self.catch_up(link, sub, no, from, fx);
        }
        self.feed_from(link, sub, index, place, fx);
    }

    /// The reader is fed the log from `index` up to the ring: each batch
    /// from there goes up, from the place before it.
    fn feed_from(&mut self, link: LinkId, sub: u64, index: u64, mut cursor: Vec<(u16, u64)>, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(g) = self.groups.get(&s.group) else { return };
        let to = g.log_to();
        s.set(State::Log);
        cursor.sort_unstable();
        s.feed = Some(Feed { to, next: None, started: true, cursor, from: index.max(1), earliest: false });
        fx.list.push(Effect::NeedLog { link, sub, group: s.group, to, ask: Ask::From(index.max(1)) });
    }

    /// Node's `LogFrom` for a reader whose start is looked for: the first
    /// index of the part asked. A top part from the log's start is the
    /// end of the walk: a count back too far, or a walk below a row for
    /// the lens's whole value, starts there if the log was never cut where
    /// the reader reads (`cut` false), and ends `expired` if it was
    /// (`log-reader.3`); a version it did not meet ends `expired`.
    #[inline(never)]
    pub(crate) fn seek_from(&mut self, link: LinkId, sub: u64, first: u64, cut: bool, fx: &mut Effects) -> bool {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return false };
        let no = s.group;
        let Some(k) = s.read.as_mut().and_then(|r| r.seek.as_mut()) else { return false };
        k.started = true;
        if first < k.below {
            return true;
        }
        match k.find {
            // The entries below the log's first kept index are gone: the
            // start is at it or above it.
            Find::Time(_) => {
                (k.lo, k.gone) = (k.lo.max(first), if cut { first } else { k.gone });
                self.probe(link, sub, fx);
            }
            Find::Version(..) => self.log_expired(link, sub, no, fx),
            // Below a row, the walk met the log's start first: the lens's
            // whole value is there if the log was never cut where the reader
            // reads, else it is gone, as for a count back too far.
            Find::Whole(_) if !cut => self.started_at(link, sub, first, fx),
            Find::Whole(_) => self.log_expired(link, sub, no, fx),
            _ => {
                // The commit the walk met last gave an entry if it left the
                // lens a value: the client folds the feed from none there.
                if let Some((at, value, met)) = k.pending.take() {
                    if value.is_some() && count(k) {
                        k.firsts = met;
                        self.started_at(link, sub, at, fx);
                        return true;
                    }
                }
                // Too few commits start at the log's start when it was never
                // cut. Off, they do when it was.
                if rule!("log-reader.3", !cut, off = true) {
                    self.started_at(link, sub, first, fx);
                } else {
                    self.log_expired(link, sub, no, fx);
                }
            }
        }
        true
    }

    /// Node's `Past` for a reader whose start is looked for: a probe's
    /// entry, or one of the top part, walked back once all of it came.
    #[inline(never)]
    pub(crate) fn seek_past(&mut self, link: LinkId, sub: u64, batch: &[u8], applied: u64, fx: &mut Effects) -> bool {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return false };
        let Some(k) = s.read.as_mut().and_then(|r| r.seek.as_mut()) else { return false };
        if !k.started || applied >= k.below {
            return true;
        }
        if let Find::Time(t) = k.find {
            // An entry of Raft's own has no time: it reads as the entry after
            // it, so the search stays in order; at its top, as the top does.
            if batch.is_empty() && applied + 1 < k.hi {
                self.ask_log(link, sub, applied + 2, Ask::From(applied + 1), fx);
                return true;
            }
            let past = read(batch, &mut self.keys).map_or(true, |b| b.head().time > t);
            // The search keeps the first batch stamped after the time within
            // its bounds. Off, it takes the batch after it.
            let after = rule!("log-reader.4", past, off = false);
            let mid = k.lo + (k.hi - k.lo) / 2;
            match (after, batch.is_empty() && k.hi == k.end) {
                // From the probe to the top every entry is empty, and what the
                // top reads as is not known: nor is what the probe reads as.
                (true, true) => (k.hi, k.end) = (mid, mid),
                (true, false) => k.hi = applied,
                (false, _) => k.lo = applied + 1,
            }
            self.probe(link, sub, fx);
            return true;
        }
        k.part.push((applied, batch.to_vec()));
        if applied + 1 < k.below {
            return true;
        }
        let part = core::mem::take(&mut k.part);
        let first = part.first().map_or(k.below, |e| e.0);
        for (index, batch) in part.iter().rev() {
            if let Some(found) = self.walk_one(link, sub, *index, batch) {
                self.found(link, sub, found, fx);
                return true;
            }
        }
        self.ask_log(link, sub, first, Ask::Top, fx);
        true
    }

    /// A batch fed from the log for a remote reader: its run, last on its
    /// queue, or its end.
    #[inline(never)]
    pub(crate) fn read_past(&mut self, link: LinkId, sub: u64, batch: &[u8], index: u64) -> Result<(), Refused> {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return Ok(()) };
        let Some(g) = self.groups.get(&s.group) else { return Ok(()) };
        let mask = g.mask;
        let b = read(batch, &mut self.keys)?;
        if s.read.as_ref().is_some_and(|r| r.past_end(&b, mask)) {
            self.read_end(link, sub);
            return Ok(());
        }
        self.scratch.clear();
        for rec in b.records() {
            if let Some(slot) = slot_of(&rec, mask) {
                self.scratch.push((slot, rec.seq, matches!(rec.body, Body::Change { .. })));
            }
        }
        self.scratch.sort_unstable();
        let mut touched: Vec<Touched> = Vec::new();
        for &(slot, seq, change) in &self.scratch {
            match touched.last_mut() {
                Some(t) if t.slot == slot => t.take(seq, change),
                _ => touched.push(Touched::new(slot, seq, change)),
            }
        }
        // Fed up to its end in every slot, with nothing past it owed, it
        // ends at once after this batch.
        let mut ends = false;
        if let (Some(r), Some(f)) = (s.read.as_ref(), s.feed.as_mut()) {
            touched.iter().for_each(|t| f.raise(t.slot, t.seq));
            ends = r.reached(|slot| f.at(slot));
        }
        let time = b.head().time;
        let run = if let Some((key, slot)) = s.part() {
            let (mut bytes, mut count) = (Vec::new(), 0u32);
            for rec in b.records().filter(|r| partition_of(r) == Some(key)) {
                bytes.extend_from_slice(rec.bytes);
                count += 1;
            }
            Part::new(key, bytes, count, slot, &touched, time).map(Run::Part)
        } else {
            (!touched.is_empty()).then(|| {
                Run::Whole(Rc::new(Entry {
                    n: u64::MAX,
                    index,
                    batch: batch.to_vec(),
                    checked: b.checked(),
                    records_at: u64::from(wire::batch::HEAD),
                    records_len: len64(b.records_bytes()),
                    count: b.count(),
                    time,
                    touched,
                    crc: Cell::new(None),
                    parts: RefCell::new(Vec::new()),
                    walked: Cell::new(0),
                    cost: Cell::new(len64(batch)),
                }))
            })
        };
        if let Some(run) = run {
            self.enqueue(link, sub, Item::Run(run));
        }
        if ends {
            self.read_end(link, sub);
        }
        Ok(())
    }

    /// The reader's end: `END` `end` after what waits for it.
    fn read_end(&mut self, link: LinkId, sub: u64) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        self.readers -= u32::from(s.read.take().is_some());
        // Its feed of the log ends with it: no join to the ring comes after.
        (s.state, s.feed) = (State::Ending, None);
        let (no, part) = (s.group, s.part().map(|p| p.0.to_vec()));
        if let Some(g) = self.groups.get_mut(&no) {
            g.leave((link, sub), part.as_deref());
        }
        // Its end is fixed at the call and stops it there. Off, it reads on.
        if rule!("log-reader.5", true, off = false) {
            self.queue_end(link, sub, END, None);
        }
    }

    /// A remote reader's own `CREDIT` (pick 8): its first is its window,
    /// each later one frees bytes.
    #[inline(never)]
    pub(crate) fn credit(&mut self, link: LinkId, sub: u64, bytes: u64) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(r) = s.read.as_mut() else { return };
        match r.window {
            None => r.window = Some(bytes),
            Some(_) => r.out = r.out.saturating_sub(bytes),
        }
        s.note((link, sub), &mut self.due);
    }

    /// Whether a reader's feed of the log takes its next piece: always on
    /// the local link; on a remote one while its queue holds no batch, its
    /// first `SNAP` is written, and neither its credit nor its link holds
    /// it.
    #[must_use]
    pub fn takes_log(&self, link: LinkId, sub: u64) -> bool {
        let Some(s) = self.subs.get(&(link, sub)) else { return true };
        let paused = self.links.get(&link).is_some_and(|l| l.paused);
        link.local
            || !(paused
                || s.state == State::Picture
                || s.read.as_ref().is_some_and(|r| r.held())
                || s.queue.iter().any(|i| matches!(i, Item::Run(_))))
    }

    /// The seal's readers: each one's end once the ring holds a batch past
    /// it, then each framed alone, within what its credit leaves, and its
    /// bytes counted. One its credit or its link holds is framed nothing.
    #[cold]
    #[inline(never)]
    pub(crate) fn seal_readers(&mut self, due: &mut Vec<(LinkId, u64)>, fx: &mut Effects) {
        let (readers, rest): (Vec<_>, Vec<_>) =
            core::mem::take(due).into_iter().partition(|at| self.subs.get(at).is_some_and(|s| s.read.is_some()));
        *due = rest;
        for (link, sub) in readers {
            self.ends_in_ring(link, sub);
            let Some(s) = self.subs.get_mut(&(link, sub)) else { continue };
            let room = s.read.as_ref().map(|r| r.window.map_or(u64::MAX, |w| w.saturating_sub(r.out)));
            if s.read.as_ref().is_some_and(|r| r.held()) {
                s.due = false;
                continue;
            }
            if self.links.get(&link).is_some_and(|l| l.paused && !l.closing) {
                self.due.push((link, sub));
                continue;
            }
            let (budget, before) = (self.dials.frame_budget, self.links.get(&link).map_or(0, |l| l.sent));
            self.dials.frame_budget = budget.min(room.unwrap_or(u64::MAX));
            self.frame(link, &[(link, sub)], fx);
            self.dials.frame_budget = budget;
            let sent = self.links.get(&link).map_or(0, |l| l.sent).saturating_sub(before);
            // Counted from its first `CREDIT` on, as a link's credit is.
            if let Some(r) =
                self.subs.get_mut(&(link, sub)).and_then(|s| s.read.as_mut()).filter(|r| r.window.is_some())
            {
                r.out = r.out.saturating_add(sent);
            }
        }
    }

    /// A live reader whose end lies in the ring, or that the group has
    /// reached in every end slot: the batches before it go to its queue,
    /// then `END` `end`. One that waits for its time is owed none.
    fn ends_in_ring(&mut self, link: LinkId, sub: u64) {
        let Some(s) = self.subs.get(&(link, sub)) else { return };
        let (Some(r), Some(g)) = (s.read.as_ref(), self.groups.get(&s.group)) else { return };
        let live = s.state == State::Live;
        if !(live || (s.state == State::Log && waits(s))) || matches!(r.end, Until::Never) {
            return;
        }
        let mut runs = Vec::new();
        let mut ends = r.reached(|slot| g.seen(slot));
        for e in g.ring.from(s.next).filter(|_| live) {
            let Ok(b) = read(&e.batch, &mut self.keys) else { return };
            if r.past_end(&b, g.mask) {
                ends = true;
                break;
            }
            runs.extend(Run::of(s, e, g));
        }
        if ends {
            for run in runs {
                self.enqueue(link, sub, Item::Run(run));
            }
            self.read_end(link, sub);
        }
    }
}

/// One commit more counted back: whether it is the start.
fn count(k: &mut Seek) -> bool {
    match &mut k.find {
        Find::Back(n) => {
            *n = n.saturating_sub(1);
            *n == 0
        }
        _ => false,
    }
}

/// Whether a reader waits at now for its time's first batch.
pub(crate) fn waits(s: &Sub) -> bool {
    s.read.as_ref().and_then(|r| r.seek.as_ref()).is_some_and(|k| matches!(k.find, Find::Wait(_)))
}

/// Whether a reader reads the log or looks for its start: the state its
/// first `SNAP`'s end moves it to is `Log`, else `Live`.
pub(crate) fn seeks(s: &Sub) -> bool {
    s.feed.is_some() || s.read.as_ref().is_some_and(|r| r.seek.is_some())
}

/// Whether a ring's drop of the entry at `index`, which a live sub `s` is
/// owed, is a reader's: it is read from the log again from there, so the
/// reader never skips and its queue holds no copy (`subscribe.34`'s log
/// half). Off, it is kept as a state link's run is.
#[inline]
pub(crate) fn dropped(s: &mut Sub, index: u64) -> bool {
    s.read.is_some() && read_dropped(s, index)
}

#[cold]
#[inline(never)]
fn read_dropped(s: &mut Sub, index: u64) -> bool {
    if !rule!("subscribe.34", true, off = false) {
        return false;
    }
    // `log_dropped`, next, asks the log up to the ring's new first entry.
    s.set(State::Log);
    s.feed = Some(Feed { to: 0, next: None, started: true, cursor: Vec::new(), from: index.max(1), earliest: false });
    true
}
