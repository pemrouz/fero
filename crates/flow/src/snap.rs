//! The picture (SHAPES 7.6 `SNAP`): the rows of a selection and the place
//! they are good at (`subscribe.3`).
//!
//! After an [`crate::Effect::NeedPicture`], Node walks the group's rows
//! (the kernel's `Group::rows`) into the [`Picture`] that
//! [`crate::Links::picture`] gives. The picture is a cut at one position
//! (client DESIGN 2.10, "A picture across steps"): its place, each slot the
//! picture covers at the sequence flow knows the fold applied, and its
//! place in its group's ring, the ring's end, are taken at the
//! `NeedPicture`, the same numbers as the kernel's `Group::table` then,
//! and Node gives each row as it stood then. Every batch applied since is
//! in the ring from that place, so it goes as a run of a `DELTA` after
//! the last part; one the ring drops before then is kept for the
//! subscription, counted in its link's queue.
//!
//! A picture takes a row only while its link has room for it: what the
//! link holds, queued and framed but not yet taken, the parts its pictures
//! are writing, the row, two parts' heads and the place stay within half
//! the queue's cap (`subscribe.31`), so the rest is for what comes while it
//! is walked, or the link holds nothing at all, so a picture always moves. A row it has no room for is not taken
//! ([`Took::Wait`]), and Node gives it again at a later step; the picture
//! keeps the part being written meanwhile. [`Picture::row`] says too when
//! the subscription has gone ([`Took::Gone`]), and the walk can stop. A
//! walk Node stops for its own bound is paused ([`Picture::pause`]). A
//! picture is ended by [`Picture::end`], or when it is dropped: its last
//! part goes when it has room, else waits in flow and goes at a later
//! seal.
//!
//! Each row goes into the part being written, and a part holds at most the
//! part cap of bytes after its count, so a picture too big for one frame
//! goes in parts between a first and a last (`subscribe.37`). A row that
//! does not fit what is left of its part closes the part and goes whole
//! into the next one, when it fits a part. A row larger than a part is cut
//! (SHAPES question 27; client DESIGN 2.10): its key, its version, its
//! whole length and its first piece end a part flagged cut, starting in
//! the part being written when it has room for the head and a byte; its
//! next pieces each begin the next part, flagged piece, alone in a part
//! flagged both while the row goes on past it. So no message passes the
//! frame cap, a row's pieces come in order with nothing between them, and
//! the last part never ends inside a row. A cut row's walk may stop
//! between its parts, for room or for the writer's budget
//! ([`Picture::limit`]): Node gives the row again and the picture goes on
//! from the piece it reached.
//!
//! A partition's link (selector kind 2) and a one-time read (kind 3) keep
//! only the rows of their partition, a key whose first step is the
//! partition's, and cover only its slot; a log reader below a row keeps
//! that row alone (`reader.rs`). A one-time read ends `END end` after its
//! picture (`subscribe.28`). Any other subscription then gets each batch
//! from its place in its group's ring, and a reader still looking for its
//! start, or reading the log, goes on with that.
//!
//! Both of those rules are held by the event table with no switch (client
//! DESIGN 4.2: "none").

use alloc::vec::Vec;

use rule::rule;
use wire::change::put_step;
use wire::code;
use wire::cursor::put_slots;
use wire::flow::{begin_snap, end_snap, put_cut_row, put_piece, put_row, CUT, FIRST, LAST, ONE_READ, PIECE, WHOLE};
use wire::num::{ix64, len64, varint_len, Reader};
use wire::Version;

use crate::queue::{Item, Link};
use crate::{Group, GroupNo, LinkId, Links, State, EPOCH};

/// The room a part's head is given beside its rows: its message head, its
/// sub number, its two bytes of row-key list and its count take 22 bytes
/// at most. The last part's place is counted apart.
pub const PART_HEAD: u64 = 32;

/// What a row given to a picture came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Took {
    /// The row went in whole, or is not of the picture's partition: give
    /// the next.
    Row,
    /// The row went in part of the way or not at all: its link has no room
    /// for it, or, a cut row, the writer's budget is spent. Give the same
    /// row again at a later step.
    Wait,
    /// The subscription no longer waits for this picture: stop the walk.
    Gone,
}

/// A picture while it is held across steps: what it was given at the
/// start, and where its walk stands (client DESIGN 2.10, "A picture across
/// steps").
#[derive(Debug, Default)]
pub(crate) struct Pic {
    /// The place, taken at the `NeedPicture`: a whole resource's entry,
    /// and the slots; and its bytes in the last part.
    at: Option<Version>,
    place: Vec<(u16, Version)>,
    place_len: u64,
    /// The part being written: its rows' bytes and its count of rows.
    rows: Vec<u8>,
    count: u32,
    /// Whether a part has gone yet.
    started: bool,
    /// Whether the part being written begins with a piece of a row cut
    /// before.
    piece: bool,
    /// A cut row whose walk stopped between its parts: the bytes of its
    /// value written.
    cut: Option<u64>,
    /// The walk is done: the last part waits for room.
    pub(crate) walked: bool,
    /// It waited for room once, and was counted.
    waited: bool,
    /// The runs of the batches its group's ring dropped since the start
    /// before the last part went, in order: counted in the link's queue,
    /// they go after the last part.
    pub(crate) owed: Vec<Item>,
    /// The bytes Node's hold of the picture keeps in copies of rows
    /// changed since the start, as Node counts them: counted in the link's
    /// queue, apart as not on their way, like the runs it owes.
    pub(crate) copies: u64,
}

impl Pic {
    /// A picture whose rows are good at `at`, a whole resource's, and
    /// `place`.
    pub(crate) fn new((at, place): (Option<Version>, Vec<(u16, Version)>)) -> Pic {
        let mut bytes = Vec::new();
        put_slots(&mut bytes, &place);
        Pic { at, place, place_len: len64(&bytes) + at.map_or(0, position_len), ..Pic::default() }
    }

    /// The bytes its owed runs take in the link's queue.
    pub(crate) fn owed_cost(&self) -> u64 {
        self.owed.iter().map(Item::cost).sum()
    }

    /// The bytes it keeps in the link's queue that are not on their way:
    /// its owed runs and its hold's copies.
    pub(crate) fn kept(&self) -> u64 {
        self.owed_cost().saturating_add(self.copies)
    }

    /// The bytes of rows in the part being written.
    pub(crate) fn writing(&self) -> u64 {
        len64(&self.rows)
    }
}

/// A picture being written, from Node's walk of a group's rows.
#[derive(Debug)]
pub struct Picture<'l> {
    links: &'l mut Links,
    link: LinkId,
    sub: u64,
    group: GroupNo,
    /// The picture's state, out of its subscription while the writer
    /// holds it.
    pic: Pic,
    /// The bytes of rows this writer wrote, and the most it may write
    /// before it stops a cut row between its parts.
    spent: u64,
    budget: u64,
    /// Paused: its state goes back to the subscription, and it does not
    /// end.
    paused: bool,
    /// Scratch: a row key's first step, as bytes.
    step: Vec<u8>,
}

impl Links {
    /// The picture writer for a subscription that waits for one, or `None`.
    /// Node feeds it each row of the group, then calls [`Picture::end`];
    /// one whose walk stopped is given again from where it stopped.
    pub fn picture(&mut self, link: LinkId, sub: u64) -> Option<Picture<'_>> {
        self.writer(link, sub, false)
    }

    /// Node's hold of a picture that waits keeps `bytes` of copies of rows
    /// changed since its start, as Node counts them (client DESIGN 2.10,
    /// "A picture across steps", pick 2): they count in its
    /// link's held bytes against the cap, apart as not on their way.
    /// Copies that would take the link past its cap cut it, as any item
    /// does (`subscribe.31`). It gives whether the subscription still waits
    /// for its picture; when it does not, Node lets the hold go.
    pub fn copies(&mut self, link: LinkId, sub: u64, bytes: u64) -> bool {
        let old = self.subs.get(&(link, sub)).filter(|s| s.state == State::Picture).and_then(|s| s.pic.as_ref());
        let Some(old) = old.map(|p| p.copies) else { return false };
        if !self.recount(link, old, bytes) {
            return false;
        }
        if let Some(p) = self.subs.get_mut(&(link, sub)).and_then(|s| s.pic.as_mut()) {
            p.copies = bytes;
        }
        true
    }

    /// Moves a link's count of a hold's copies from `old` bytes to `new`:
    /// more are charged under the cap, fewer let go. It gives whether they
    /// were counted: past the cap, the link is cut.
    pub(crate) fn recount(&mut self, link: LinkId, old: u64, new: u64) -> bool {
        if new > old {
            if !self.charge(link, new - old) {
                return false;
            }
            if let Some(l) = self.links.get_mut(&link) {
                l.kept = l.kept.saturating_add(new - old);
            }
        } else if let Some(l) = self.links.get_mut(&link) {
            l.queued = l.queued.saturating_sub(old - new);
            l.kept = l.kept.saturating_sub(old - new);
        }
        true
    }

    /// Whether a subscription waits for Node's walk of its picture: it has
    /// not ended, and its walk is not done.
    #[must_use]
    pub fn walking(&self, link: LinkId, sub: u64) -> bool {
        self.subs
            .get(&(link, sub))
            .is_some_and(|s| s.state == State::Picture && s.pic.as_ref().is_some_and(|p| !p.walked))
    }

    /// The key of the partition a picture is of, one step, as a row-key
    /// list's bytes (SHAPES 5.1, its count first): of a partition's link or
    /// a one-time read, none for the whole group's. Where every key is one
    /// step, it is the only row the picture takes.
    #[must_use]
    pub fn one(&self, link: LinkId, sub: u64) -> Option<Vec<u8>> {
        self.subs.get(&(link, sub)).filter(|s| s.selector != WHOLE).map(|s| [&[1], s.key.as_slice()].concat())
    }

    /// The writer of a picture that waits, its state taken out of its
    /// subscription; with `walked`, of one whose last part waits too.
    fn writer(&mut self, link: LinkId, sub: u64, walked: bool) -> Option<Picture<'_>> {
        let s = self.subs.get_mut(&(link, sub))?;
        if s.state != State::Picture || s.pic.as_ref().is_none_or(|p| p.walked != walked) {
            return None;
        }
        let pic = s.pic.take()?;
        let group = s.group;
        // The writer counts its own part itself.
        if let Some(l) = self.links.get_mut(&link) {
            l.writing = l.writing.saturating_sub(pic.writing());
        }
        Some(Picture {
            links: self,
            link,
            sub,
            group,
            pic,
            spent: 0,
            budget: u64::MAX,
            paused: false,
            step: Vec::new(),
        })
    }

    /// Sends the part that one of `link`'s walking pictures is writing, as
    /// it is; one whose walk is done sends its last at a seal.
    fn other_part(&mut self, link: LinkId) {
        let writes = |s: &crate::Sub| s.pic.as_ref().is_some_and(|p| !p.walked && p.writing() > 0);
        let sub = self.subs.range((link, 0)..=(link, u64::MAX)).find(|(_, s)| writes(s)).map(|(at, _)| at.1);
        if let Some(mut p) = sub.and_then(|sub| self.writer(link, sub, false)) {
            p.part(false, false);
            p.paused = true;
        }
    }

    /// At a seal: each picture whose last part waits for room sends it, if
    /// its link has room now, in the subscriptions' order. One that still
    /// waits lists itself again.
    pub(crate) fn finish_waiting(&mut self) {
        let mut waiting = core::mem::take(&mut self.ends);
        waiting.sort_unstable();
        waiting.dedup();
        for (link, sub) in waiting {
            if let Some(mut p) = self.writer(link, sub, true) {
                p.finish();
                p.paused = true;
            }
        }
    }
}

impl Picture<'_> {
    /// The most bytes of rows this writer may write: past it, a cut row's
    /// walk stops between its parts, and the row that reaches it is
    /// written whole, so a writer writes at most this and one part.
    pub fn limit(&mut self, budget: u64) {
        self.budget = budget;
    }

    /// The bytes the hold's copies take now, as Node counts them, when
    /// they change during the walk: fewer, as the walk passes their places
    /// ([`Links::copies`]).
    pub fn copies(&mut self, bytes: u64) {
        if self.links.recount(self.link, self.pic.copies, bytes) {
            self.pic.copies = bytes;
        }
    }

    /// The bytes of rows this writer wrote: each row's key, version and
    /// value as a part holds them, and a cut row's pieces.
    #[must_use]
    pub fn spent(&self) -> u64 {
        self.spent
    }

    /// One row: its key's bytes (SHAPES 5.1's row-key list, its count
    /// first), its version and its value's bytes, as `Group::rows` gives
    /// them, as they stood at the picture's start. It gives what came of
    /// it: taken, to give again later, or the subscription gone.
    pub fn row(&mut self, key: &[u8], version: Version, value: &[u8]) -> Took {
        if !self.open() {
            return Took::Gone;
        }
        let Some(s) = self.links.subs.get(&(self.link, self.sub)) else { return Took::Gone };
        if s.selector != WHOLE {
            // Only the partition's rows: a key whose first step is the
            // one the link or the read names.
            let mut r = Reader::new(key);
            let first = r.steps().ok().and_then(|mut k| k.next());
            self.step.clear();
            if let Some(step) = first {
                put_step(&mut self.step, step);
            }
            if first.is_none() || self.step != s.key || s.read.as_ref().is_some_and(|r| r.rows[..] != *key) {
                return Took::Row;
            }
        }
        let len = len64(key) + position_len(version) + bytes_len(len64(value));
        // A big picture goes in parts under the part cap, and a row larger
        // than a part is cut across parts. Off, one part whatever its size,
        // and no row is cut.
        if !rule!("subscribe.37", true, off = false) {
            put_row(&mut self.pic.rows, key, version, value);
            self.pic.count += 1;
            self.spent += len;
            return self.took();
        }
        let cap = self.links.dials.part_cap;
        // A row larger than a part is cut, if its bytes are two or more; a
        // shorter one is a long key, which a record bounds.
        if self.pic.cut.is_some() || (len > cap && len64(value) >= 2) {
            return self.cut(key, version, value);
        }
        if !self.room(len, false) {
            return self.wait();
        }
        // A row that does not fit what is left goes whole into the next part.
        let used = len64(&self.pic.rows);
        if used > 0 && used.saturating_add(len) > cap {
            self.part(false, false);
            if !self.open() {
                return Took::Gone;
            }
        }
        put_row(&mut self.pic.rows, key, version, value);
        self.pic.count += 1;
        self.spent += len;
        self.full();
        self.took()
    }

    /// Cuts a row larger than a part: its head and as much of its bytes as
    /// the part has room for, a byte at least, then each next piece at the
    /// start of the next part, until the rest fits a part; that last piece
    /// begins the part that takes the next rows. Before each part it
    /// writes, the link must have room, and before each next piece the
    /// writer's budget must be left, else the row waits where it stands.
    fn cut(&mut self, key: &[u8], version: Version, value: &[u8]) -> Took {
        let cap = self.links.dials.part_cap;
        let whole = len64(value);
        let mut at = match self.pic.cut {
            Some(at) => at,
            None => {
                let head = len64(key) + position_len(version) + u64::from(varint_len(whole));
                // The head and one byte of piece need room: else the part
                // goes as it is, and the row starts the next.
                if !self.pic.rows.is_empty() && len64(&self.pic.rows) + head + 2 > cap {
                    if !self.room(0, false) {
                        return self.wait();
                    }
                    self.part(false, false);
                    if !self.open() {
                        return Took::Gone;
                    }
                }
                let room = cap.saturating_sub(len64(&self.pic.rows) + head);
                let n = piece_room(room).clamp(1, whole - 1);
                let first = head + bytes_len(n);
                if !self.room(first, false) {
                    return self.wait();
                }
                put_cut_row(&mut self.pic.rows, key, version, whole, &value[..ix64(n)]);
                self.pic.count += 1;
                self.spent += first;
                self.part(false, true);
                self.pic.cut = Some(n);
                n
            }
        };
        while self.open() {
            let left = whole.saturating_sub(at);
            let rest = &value[ix64(at)..];
            self.pic.piece = true;
            // The rest fits a part, or is one byte, which a part cap below
            // 2 bytes cannot hold either way.
            let last = bytes_len(left) <= cap || left < 2;
            let m = if last { left } else { piece_room(cap).clamp(1, left - 1) };
            if self.spent >= self.budget {
                return Took::Wait;
            }
            if !self.room(bytes_len(m), false) {
                return self.wait();
            }
            put_piece(&mut self.pic.rows, &rest[..ix64(m)]);
            self.spent += bytes_len(m);
            if last {
                self.pic.cut = None;
                self.full();
                return self.took();
            }
            self.part(false, true);
            at += m;
            self.pic.cut = Some(at);
        }
        Took::Gone
    }

    /// Whether the link has room for `more` bytes of rows beside the part
    /// being written: what it holds, queued and framed but not yet taken,
    /// the parts its other pictures are writing, the part, them, the heads
    /// of the part and of one more and the place stay within half its cap,
    /// whose rest is for the copies and the batches that come while the
    /// picture is walked; the last part's (`last`) within all of it. A link with nothing on its way has
    /// room for the last part, and for a row when no picture of it is
    /// writing a part either, so a picture always moves:
    /// the bytes kept for pictures that wait count against the cap, but no
    /// seal frames them, so they would never make room.
    fn room(&self, more: u64, last: bool) -> bool {
        let l = self.links.links.get(&self.link);
        let (held, going, others) = l.map_or((0, 0, 0), |l| (l.held(), l.going(), l.writing));
        let rows = others.saturating_add(self.pic.writing());
        let free = going == 0 && (last || rows == 0);
        let heads = if last { PART_HEAD } else { 2 * PART_HEAD };
        let cap = self.links.dials.queue_cap / if last { 1 } else { 2 };
        let past =
            held.saturating_add(rows).saturating_add(more).saturating_add(heads).saturating_add(self.pic.place_len)
                > cap;
        // A picture takes a row, and its last part goes, only while its
        // link has room for them. Off, whatever its link holds.
        !rule!("subscribe.31", !free && past, off = false)
    }

    /// The link has no room for what comes next: when nothing is on its
    /// way, the part being written goes as it is, or, when this picture has
    /// none, another's of the link, since nothing else would make room. The
    /// first wait of a picture is counted.
    fn wait(&mut self) -> Took {
        if self.links.links.get(&self.link).map_or(0, Link::going) == 0 {
            if self.pic.rows.is_empty() {
                self.links.other_part(self.link);
            } else {
                self.part(false, false);
            }
        }
        if !self.pic.waited {
            self.pic.waited = true;
            self.links.counts.waited += 1;
        }
        if self.open() {
            Took::Wait
        } else {
            Took::Gone
        }
    }

    /// What a row came to once taken: the next, or the subscription gone.
    fn took(&self) -> Took {
        if self.open() {
            Took::Row
        } else {
            Took::Gone
        }
    }

    /// Writes the part being written once it is full: its bytes reach the
    /// part cap, or its count is a `u32`'s last.
    fn full(&mut self) {
        if len64(&self.pic.rows) >= self.links.dials.part_cap || self.pic.count == u32::MAX {
            self.part(false, false);
        }
    }

    /// Stops the walk where it stands, to go on at a later step: the
    /// picture keeps its part being written and does not end.
    pub fn pause(mut self) {
        self.paused = true;
    }

    /// Ends the picture: [`Drop`] writes its last part, with its place,
    /// when its link has room, else at a later seal. A whole resource's
    /// subscription or a partition's link then gets each later batch; a
    /// one-time read ends.
    pub fn end(self) {
        drop(self);
    }

    /// Whether the subscription still waits for this picture.
    fn open(&self) -> bool {
        self.links.subs.get(&(self.link, self.sub)).is_some_and(|s| s.state == State::Picture)
    }

    /// The last part, when its link has room, then the subscription goes
    /// live or, a one-time read, ends; else the last part waits.
    fn finish(&mut self) {
        if !self.open() {
            return;
        }
        if !self.room(0, true) {
            self.wait();
            self.pic.walked = true;
            self.links.ends.push((self.link, self.sub));
            return;
        }
        let (link, sub) = (self.link, self.sub);
        // The hold's copies are let go with the walk, as they are passed;
        // any left go now.
        let copies = core::mem::take(&mut self.pic.copies);
        self.links.recount(link, copies, 0);
        self.part(true, false);
        let owed = core::mem::take(&mut self.pic.owed);
        let Some(s) = self.links.subs.get_mut(&(link, sub)) else { return };
        if s.selector == ONE_READ {
            s.state = State::Ending;
            if let Some(g) = self.links.groups.get_mut(&self.group) {
                g.leave((link, sub), s.part().map(|p| p.0));
            }
            self.links.queue_end(link, sub, code::END, None, None);
        } else if s.state == State::Picture {
            // The runs kept since the start go after the last part; their
            // bytes are counted in the link's queue already, and are on
            // their way now.
            let cost: u64 = owed.iter().map(Item::cost).sum();
            // The last part, just queued, lists it for the next seal.
            s.state = if crate::reader::seeks(s) { State::Log } else { State::Live };
            s.queue.extend(owed);
            if let Some(l) = self.links.links.get_mut(&link) {
                l.kept = l.kept.saturating_sub(cost);
            }
        }
    }

    /// Writes the part being written into the subscription's queue: its
    /// leading piece and its rows, and with the last part the place. `cut`
    /// says it ends inside a row.
    fn part(&mut self, last: bool, cut: bool) {
        let (link, sub) = (self.link, self.sub);
        let place: &[(u16, Version)] = if last { &self.pic.place } else { &[] };
        let mut msg = Vec::with_capacity(self.pic.rows.len() + 64);
        let bits = [(FIRST, !self.pic.started), (LAST, last), (CUT, cut), (PIECE, self.pic.piece)];
        let part = bits.iter().map(|&(bit, on)| if on { bit } else { 0 }).sum();
        let at = begin_snap(&mut msg, sub, part, self.pic.at, place);
        msg.extend_from_slice(&self.pic.rows);
        // A part holds fewer rows than a `u32` counts: it is cut first.
        let _ = end_snap(&mut msg, at, self.pic.count);
        self.pic.rows.clear();
        self.pic.count = 0;
        self.pic.started = true;
        self.pic.piece = false;
        self.links.enqueue(link, sub, Item::Msg(msg));
    }
}

impl Drop for Picture<'_> {
    /// A picture Node lets go ends as [`Picture::end`] ends it, unless it
    /// was paused; a picture whose subscription still waits for it keeps
    /// its state.
    fn drop(&mut self) {
        if !self.paused {
            self.finish();
        }
        if self.open() {
            if let Some(l) = self.links.links.get_mut(&self.link) {
                l.writing = l.writing.saturating_add(self.pic.writing());
            }
            // A part sent leaves its buffer's room, up to a part cap, which
            // no count holds: a picture that waits keeps room for twice its
            // rows at the most, as they grow, so many cannot keep far more
            // than their link's cap (`subscribe.31`).
            let keep = self.pic.rows.len().saturating_mul(2);
            self.pic.rows.shrink_to(keep);
            if let Some(s) = self.links.subs.get_mut(&(self.link, self.sub)) {
                s.pic = Some(core::mem::take(&mut self.pic));
            }
        }
    }
}

/// The place a picture's rows are good at, now: a whole resource's, the last
/// entry flow knows the fold applied, then each slot something was written
/// to at its sequence; a partition's, its slot at its sequence.
pub(crate) fn place_now(g: &Group, whole: bool, key_slot: u16) -> (Option<Version>, Vec<(u16, Version)>) {
    let at = |&slot: &u16| Version::new(EPOCH, g.seen(slot)).ok().map(|v| (slot, v));
    if whole {
        (g.entry(), g.slots.iter().filter_map(at).filter(|p| p.1.seq() > 0).collect())
    } else {
        (None, at(&key_slot).into_iter().collect())
    }
}

/// A position's bytes: its epoch and its sequence, each a `varint`.
fn position_len(v: Version) -> u64 {
    u64::from(varint_len(u64::from(v.epoch())) + varint_len(v.seq()))
}

/// The bytes of `bytes` holding `n` bytes: their length, then them.
fn bytes_len(n: u64) -> u64 {
    u64::from(varint_len(n)) + n
}

/// The most bytes a piece may hold in `room` bytes, its length among them.
/// It may fall one short of the most, where the length's own size steps.
fn piece_room(room: u64) -> u64 {
    room.saturating_sub(u64::from(varint_len(room)))
}
