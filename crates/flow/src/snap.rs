//! The picture (SHAPES 7.6 `SNAP`): the rows of a selection and the place
//! they are good at (`subscribe.3`).
//!
//! After an [`crate::Effect::NeedPicture`], Node walks the group's rows
//! (the kernel's `Group::rows`) into the [`Picture`] that
//! [`crate::Links::picture`] gives, in the same step, so no batch is applied
//! inside a picture. [`Picture::row`] says whether the picture still takes
//! rows: once its link passes its cap it does not, and the walk can stop.
//! A picture is ended by [`Picture::end`], or when it is dropped.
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
//! the last part never ends inside a row. The last part names the
//! place: each slot the picture covers at the sequence flow knows the fold
//! applied, the same numbers as the kernel's `Group::table`, since flow
//! took them from `Loaded` and from each batch applied since.
//!
//! A partition's link (selector kind 2) and a one-time read (kind 3) keep
//! only the rows of their partition, a key whose first step is the
//! partition's, and cover only its slot. A one-time read ends `END end`
//! after its picture (`subscribe.28`). Any other subscription then takes
//! its place in its group's ring at the ring's end, since the picture holds
//! every batch applied so far.
//!
//! Both of those rules are held by the event table with no switch (client
//! DESIGN 4.2: "none").

use alloc::vec::Vec;

use rule::rule;
use wire::change::put_step;
use wire::flow::{begin_part, end_snap, put_cut_row, put_piece, put_row, SnapPart, ENDED, ONE_READ, WHOLE};
use wire::num::{ix64, len64, varint_len, Reader};
use wire::Version;

use crate::queue::Item;
use crate::{GroupNo, LinkId, Links, State, EPOCH};

/// A picture being written, from Node's walk of a group's rows.
#[derive(Debug)]
pub struct Picture<'l> {
    links: &'l mut Links,
    link: LinkId,
    sub: u64,
    group: GroupNo,
    /// Rows in the part being written.
    rows: u32,
    /// Whether no part has gone yet.
    first: bool,
    /// Whether the part being written begins with a piece of a row cut
    /// before.
    piece: bool,
    /// Scratch: a row key's first step, as bytes.
    step: Vec<u8>,
}

impl Links {
    /// The picture writer for a subscription that waits for one, or `None`.
    /// Node feeds it each row of the group, then calls [`Picture::end`].
    pub fn picture(&mut self, link: LinkId, sub: u64) -> Option<Picture<'_>> {
        let s = self.subs.get(&(link, sub))?;
        if s.state != State::Picture {
            return None;
        }
        let group = s.group;
        self.rows.clear();
        Some(Picture { links: self, link, sub, group, rows: 0, first: true, piece: false, step: Vec::new() })
    }
}

impl Picture<'_> {
    /// One row: its key's bytes (SHAPES 5.1's row-key list, its count
    /// first), its version and its value's bytes, as `Group::rows` gives
    /// them. It gives whether the picture still takes rows: false once the
    /// subscription has gone (its link passed its cap), and the walk can
    /// stop.
    pub fn row(&mut self, key: &[u8], version: Version, value: &[u8]) -> bool {
        if !self.open() {
            return false;
        }
        let Some(s) = self.links.subs.get(&(self.link, self.sub)) else { return false };
        if s.selector != WHOLE {
            // Only the partition's rows: a key whose first step is the
            // one the link or the read names.
            let mut r = Reader::new(key);
            let first = r.steps().ok().and_then(|mut k| k.next());
            self.step.clear();
            if let Some(step) = first {
                put_step(&mut self.step, step);
            }
            if first.is_none() || self.step != s.key {
                return true;
            }
        }
        // A big picture goes in parts under the part cap, and a row larger
        // than a part is cut across parts. Off, one part whatever its size,
        // and no row is cut.
        if !rule!("subscribe.37", true, off = false) {
            put_row(&mut self.links.rows, key, version, value);
            self.rows += 1;
            return self.open();
        }
        let cap = self.links.dials.part_cap;
        let len = len64(key) + position_len(version) + bytes_len(len64(value));
        let used = len64(&self.links.rows);
        // A row larger than a part is cut, if its bytes are two or more; a
        // shorter one is a long key, which a record bounds.
        if len > cap && len64(value) >= 2 {
            return self.cut(key, version, value);
        }
        // A row that does not fit what is left goes whole into the next part.
        if used > 0 && used.saturating_add(len) > cap {
            self.part(false, false);
            if !self.open() {
                return false;
            }
        }
        put_row(&mut self.links.rows, key, version, value);
        self.rows += 1;
        self.full();
        self.open()
    }

    /// Cuts a row larger than a part: its head and as much of its bytes as
    /// the part has room for, a byte at least, then each next piece at the
    /// start of the next part, until the rest fits a part; that last piece
    /// begins the part that takes the next rows. It gives whether the
    /// picture still takes rows.
    fn cut(&mut self, key: &[u8], version: Version, value: &[u8]) -> bool {
        let cap = self.links.dials.part_cap;
        let whole = len64(value);
        let head = len64(key) + position_len(version) + u64::from(varint_len(whole));
        // The head and one byte of piece need room: else the part goes as
        // it is, and the row starts the next.
        if len64(&self.links.rows) > 0 && len64(&self.links.rows) + head + 2 > cap {
            self.part(false, false);
            if !self.open() {
                return false;
            }
        }
        let room = cap.saturating_sub(len64(&self.links.rows) + head);
        let n = piece_room(room).clamp(1, whole - 1);
        put_cut_row(&mut self.links.rows, key, version, whole, &value[..ix64(n)]);
        self.rows += 1;
        self.part(false, true);
        let mut at = n;
        while self.open() {
            let left = whole - at;
            let rest = &value[ix64(at)..];
            self.piece = true;
            // The rest fits a part, or is one byte, which a part cap below
            // 2 bytes cannot hold either way.
            if bytes_len(left) <= cap || left < 2 {
                put_piece(&mut self.links.rows, rest);
                self.full();
                return self.open();
            }
            let m = piece_room(cap).clamp(1, left - 1);
            put_piece(&mut self.links.rows, &rest[..ix64(m)]);
            self.part(false, true);
            at += m;
        }
        false
    }

    /// Writes the part being written once it is full: its bytes reach the
    /// part cap, or its count is a `u32`'s last.
    fn full(&mut self) {
        if len64(&self.links.rows) >= self.links.dials.part_cap || self.rows == u32::MAX {
            self.part(false, false);
        }
    }

    /// Ends the picture: [`Drop`] writes its last part, with its place. A
    /// whole resource's subscription or a partition's link then gets each
    /// later batch; a one-time read ends.
    pub fn end(self) {
        drop(self);
    }

    /// Whether the subscription still waits for this picture.
    fn open(&self) -> bool {
        self.links.subs.get(&(self.link, self.sub)).is_some_and(|s| s.state == State::Picture)
    }

    /// The last part, then the subscription goes live or, a one-time read,
    /// ends.
    fn finish(&mut self) {
        if !self.open() {
            return;
        }
        let (link, sub) = (self.link, self.sub);
        self.part(true, false);
        let end = self.links.groups.get(&self.group).map_or(0, |g| g.ring.end());
        let Some(s) = self.links.subs.get_mut(&(link, sub)) else { return };
        if s.selector == ONE_READ {
            s.state = State::Ending;
            if let Some(g) = self.links.groups.get_mut(&self.group) {
                g.leave((link, sub), s.part().map(|p| p.0));
            }
            self.links.queue_end(link, sub, ENDED, None);
        } else if s.state == State::Picture {
            s.state = State::Live;
            s.next = end;
        }
    }

    /// Writes the part being written into the subscription's queue: its
    /// leading piece and its rows, and with the last part the place. `cut`
    /// says it ends inside a row.
    fn part(&mut self, last: bool, cut: bool) {
        let (link, sub) = (self.link, self.sub);
        let Some(s) = self.links.subs.get(&(link, sub)) else { return };
        let Some(g) = self.links.groups.get(&self.group) else { return };
        let mut place: Vec<(u16, Version)> = Vec::new();
        if last {
            let mut add = |slot: u16| {
                if let Ok(v) = Version::new(EPOCH, g.seen(slot)) {
                    place.push((slot, v));
                }
            };
            if s.selector == WHOLE {
                g.slots.iter().for_each(|&slot| add(slot));
            } else {
                add(s.key_slot);
            }
        }
        let mut msg = Vec::with_capacity(self.links.rows.len() + 64);
        let part = SnapPart { first: self.first, last, cut, piece: self.piece };
        let at = begin_part(&mut msg, sub, part, &place);
        msg.extend_from_slice(&self.links.rows);
        // A part holds fewer rows than a `u32` counts: it is cut first.
        let _ = end_snap(&mut msg, at, self.rows);
        self.links.rows.clear();
        self.rows = 0;
        self.first = false;
        self.piece = false;
        self.links.enqueue(link, sub, Item::Msg(msg));
    }
}

impl Drop for Picture<'_> {
    /// A picture Node lets go ends as [`Picture::end`] ends it.
    fn drop(&mut self) {
        self.finish();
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
