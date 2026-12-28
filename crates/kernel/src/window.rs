//! The window of notices, the take and what a read as of the last take
//! reads (DESIGN 2.2, 2.3, 2.4; ROWSTORE part 2; the leader-path page's
//! E13; `row-store.3`, `row-store.4`).
//!
//! **The window.** A row whose version a record moves since the last take
//! has one notice in the window (`apply.rs`; SHAPES 10.6; spec/SURFACE.md
//! 5.15): its flags, its row's number and its version, which each later
//! record on the row folds into: the version after the row's last record,
//! the last record's change type, bit 3 while every record left the row as
//! it was, and bit 5 when the row was there as the last take left it and a
//! record took it out. A row neither there as the last take left it nor
//! after its last record has its notice let go (bit 7, which no notice
//! hands up), and a record that makes it again takes it back. The notices
//! come in the order of each row's first. A saved copy keeps the place of
//! its row's notice, and a place made in the window keeps it in its words
//! (`place.rs`), so a record that is its row's first in the window pushes
//! its notice with no look, and any other finds it by that place, checked
//! by the row it names, out of line. A take hands the notices on by swap:
//! the window's buffers and the caller's emptied ones change places, so
//! two blocks of each go back and forth, and steady takes make no heap call
//! (CP1); only a window that let a notice go walks its notices once to drop
//! it. Then the next window opens. Windows are numbered from 1 in 64 bits,
//! so a number never wraps.
//!
//! **Listening** (`row-store.4`; SHAPES 10.1 call 7). While something
//! listens, a take writes each notice's row's bytes as the take leaves
//! them into the window's arena, unless its flags say the row is as it was
//! (bit 3) or a record took it out (bit 5), so the apply copies no row. While nothing listens a notice is
//! its flags, its row and its version, and the arena stays empty (CP5).
//! `Listen` asks for a switch, and the switch takes effect at the next
//! take, so every notice of one window is of one kind. A take says whether
//! its notices carry bytes.
//!
//! **The row before** (SHAPES 10.6 field 5, bit 2; DESIGN 6). While
//! something listens, each notice also carries the row as the last take
//! left it, which the take writes too: its saved copy's bytes, or no row, a
//! span of length 0, for a place made in the window or saved while not
//! there.
//!
//! **Read again** (SHAPES 10.3 kind 8; the same section, picks 1 and 2).
//! A take something listens to, whose window had nothing listening at
//! some moment since the take before, gives each row its notices named,
//! once, in row number order, with the row as the last take left it, in
//! place of the notices: the take that turns listening on, and one after
//! listening went off and came back. The window keeps a flag beside the
//! switch for the second: call 7 turned listening off since the last take.
//!
//! **The count** (SHAPES 10.1 call 6, form 4). The window keeps how many
//! rows are there as applied, which the apply moves as a row comes or
//! goes, and how many were there at the last take, which a take copies.
//!
//! **Reads as of the last take** (`row-store.3`). The world reads between
//! takes, and a read must show each row as the last take left it, not as
//! the apply has made it since. So before the apply first edits a found
//! place in the open window, it saves a copy of the place's applied
//! version, its presence and its value's bytes, read through
//! [`Place::copy_value`], never the place's words; then it marks the place
//! with the window's number and the copy's (DESIGN 2.3, words 2 and 3). A
//! place made in the open window gets the mark and no copy: as of the last
//! take it was not there. The key is not saved: a place keeps its key.
//! Later edits in the same window save nothing, so a row saves one copy a
//! window: with a take each batch and each record's row new to its window,
//! one a record (CP9's second frame, DESIGN 5.5). A read finds the copy
//! when the mark names the open window, and reads the place as it is
//! otherwise. The judge's writes of the log-end facts, and a loss's or a
//! drop's, are not edits: no read as of a take reads them. A take made
//! ahead (spec/ROWSTORE.md part 2) keeps the window it closes, copies and
//! count, until `Taken`: a place first edited in the open window that the
//! closed one also edited or made notes its closed copy in `older`, so a
//! read is as of the take before until then. A plain take is taken in its
//! own step, so at most one window waits closed. A lean take made ahead
//! keeps its rows until `Taken`: a listener that came across it finds them
//! joined to the open window, read again at the next take.

use alloc::vec::Vec;

use rule::rule;
use wire::num::{ix, len32};
use wire::Version;

use crate::big::Big;
use crate::chunks::Chunks;
use crate::effect::{Again, Effects, Notice, Span};
use crate::place::{Place, COPIES};
#[cfg(feature = "tally")]
use crate::tally::{size, Touched};

/// A place as the last take left it: its applied version and presence,
/// and where its value's bytes are in the window's saved bytes; and where
/// the window's notice of its row is, or would go when it was saved (a
/// place in the notices checked by the row it names).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    pub(crate) version: Version,
    pub(crate) here: bool,
    /// Whether it is the closed window's, its bytes there.
    closed: bool,
    notice: u32,
    value: Span,
}

/// Flag bit 7 of a notice in the open window: its row was let go, neither
/// there as the last take left it nor now. A take drops such a notice, so
/// no notice hands it up (SHAPES 10.6: bits 6 and 7 are 0).
const LET_GO: u8 = 1 << 7;

/// Where a read as of the last take finds a place's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    /// In the place as it is: the open window has not edited it.
    Now,
    /// In this copy, saved before the open window's first edit of it.
    Saved(Saved),
    /// Nowhere: the place was made in the open window.
    Not,
}

/// The open window: its notices and their bytes, the listener's switch,
/// and the copies saved since the last take.
#[derive(Debug)]
pub(crate) struct Window {
    /// The open window's number, from 1.
    number: u64,
    /// Its notices, in the order made.
    pub(crate) notices: Vec<Notice>,
    /// The bytes its notices' spans point into.
    arena: Vec<u8>,
    /// The bytes before of its notices with bit 2, in their order, in the
    /// arena.
    before: Vec<Span>,
    /// Whether something listens in the open window.
    listening: bool,
    /// The switch `Listen` asked for, which the next take makes.
    next: Option<bool>,
    /// Whether `Listen` turned listening off since the last take.
    off: bool,
    /// How many of its notices are let go.
    dropped: u32,
    /// The rows there as applied, and as the last take left them.
    rows: u64,
    rows_taken: u64,
    /// The copies saved in the open window, by their number.
    saved: Vec<Saved>,
    /// Their values' bytes.
    bytes: Vec<u8>,
    /// The closed window's number while its take waits for `Taken`, else
    /// 0; its copies and their bytes; and for each open window's copy of
    /// a place the closed window edited or made too, rising by the copy's
    /// number, that window's copy, or none for a place made there.
    closed: u64,
    closed_saved: Vec<Saved>,
    closed_bytes: Vec<u8>,
    older: Vec<(u32, Option<u32>)>,
    /// The rows there as the take before the closed one left them.
    rows_closed: u64,
    /// The rows a lean take made ahead named, until `Taken`.
    lean: Vec<u32>,
    /// The touches of the window and of the saved copies, when the tally is
    /// built (CP9, CP5).
    #[cfg(feature = "tally")]
    pub(crate) touched: Touched,
    /// The notices let go at its takes, when the tally is built.
    #[cfg(feature = "tally")]
    pub(crate) let_go: u64,
}

impl Window {
    /// The first window, open, with nothing listening.
    pub(crate) fn new() -> Window {
        Window {
            number: 1,
            notices: Vec::new(),
            arena: Vec::new(),
            before: Vec::new(),
            listening: false,
            next: None,
            off: false,
            dropped: 0,
            rows: 0,
            rows_taken: 0,
            saved: Vec::new(),
            bytes: Vec::new(),
            closed: 0,
            closed_saved: Vec::new(),
            closed_bytes: Vec::new(),
            older: Vec::new(),
            rows_closed: 0,
            lean: Vec::new(),
            #[cfg(feature = "tally")]
            touched: Touched::default(),
            #[cfg(feature = "tally")]
            let_go: 0,
        }
    }

    /// Its buffers' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.notices)
            + cap(&self.arena)
            + cap(&self.before)
            + cap(&self.saved)
            + cap(&self.bytes)
            + cap(&self.closed_saved)
            + cap(&self.closed_bytes)
            + cap(&self.older)
            + cap(&self.lean)
    }

    /// Saves `p` as the last take left it, before the open window's first
    /// edit of it, and marks it; gives whether it saved it now. A place the
    /// open window already edited, or made, is marked already and saves
    /// nothing. The copy notes where the row's notice would go next, which
    /// a notice of the record that saved it takes (spec/SURFACE.md 5.15).
    /// Always inline: built in several codegen units the compiler took it
    /// out of line, at a cost to every apply (spec/SURFACE.md 5.13, 5.14).
    #[inline(always)]
    pub(crate) fn save(&mut self, p: &mut Place, big: &Big) -> bool {
        if p.mark() == self.number {
            return false;
        }
        let at = len32(&self.bytes).expect("row-store.3: a window's saved bytes are under 4 GiB");
        p.copy_value(big, &mut self.bytes);
        let value = Span { at, len: p.value_len() };
        // One test bounds the copy's number, for the place's mark too
        // (`Place::set_mark`).
        let k = len32(&self.saved).filter(|&k| k < COPIES).expect("row-store.3: a window saves fewer than 2^31 copies");
        let notice = self.next_notice();
        self.saved.push(Saved { version: p.applied(), here: p.here_applied(), closed: false, notice, value });
        // A place the closed window edited or made too: a read reads it
        // as that window would, until `Taken` (spec/ROWSTORE.md part 2).
        if self.closed != 0 && p.mark() == self.closed {
            self.older.push((k, p.saved()));
        }
        p.set_mark(self.number, k);
        touch!(self, saved, size::<Saved>() + u64::from(value.len));
        true
    }

    /// Marks `p`, made in the open window: as of the last take it was not
    /// there. It is there now. Its notice would go next, which the notice
    /// of the record that made it takes.
    pub(crate) fn made(&mut self, p: &mut Place) {
        p.set_made(self.number, self.next_notice());
        self.rows += 1;
    }

    /// The place in the notices the next notice takes: the low 32 bits of
    /// their count, with no test, since a window of 2^31 notices would
    /// hold 80 GiB of them. A place read back from a saved copy or a made
    /// place is used only once the notice there names its row (`fold`).
    #[inline(always)]
    fn next_notice(&self) -> u32 {
        u32::try_from(self.notices.len() & 0xFFFF_FFFF).unwrap_or(u32::MAX)
    }

    /// A found place's record took its row out (`here` false) or made it
    /// there again (`here` true).
    pub(crate) fn moved(&mut self, here: bool) {
        if here {
            self.rows += 1;
        } else {
            self.rows -= 1;
        }
    }

    /// The rows there as the take just made left them: the count its own
    /// items carry (kind 10).
    pub(crate) fn at_take(&self) -> u64 {
        self.rows_taken
    }

    /// The rows there as the main thread's last take left them (SHAPES
    /// 10.1 call 6, form 4).
    pub(crate) fn count(&self) -> u64 {
        if self.closed == 0 {
            self.rows_taken
        } else {
            self.rows_closed
        }
    }

    /// The notice of a record that moved `p`'s version, `row` its number
    /// and `flags` SHAPES 10.6's for the record alone (its change type, and
    /// bits 3 and 5), folded into the row's notice in the open window
    /// (spec/SURFACE.md 5.15). `fresh` says the open window saved or
    /// made `p` in this record, so the row has no notice yet and its notice
    /// goes where the copy or the mark noted: it is pushed with no look.
    /// Any other record finds the row's notice out of line. Gives where the
    /// row's notice is in the window's notices. Always inline, as
    /// [`Window::save`] is.
    #[inline(always)]
    pub(crate) fn notice(&mut self, p: &mut Place, row: u32, flags: u8, fresh: bool) -> u32 {
        let version = p.applied();
        if fresh {
            let at = self.next_notice();
            self.notices.push(Notice { flags, row, version, bytes: None });
            touch!(self, window, size::<Notice>());
            return at;
        }
        self.fold(p, row, flags, version)
    }

    /// The notice of a later record of a run (spec/SURFACE.md 5.14), a
    /// field set on a row there, whose run's notice [`Window::notice`] gave
    /// as `at`: folded into it with no look but that it names the row (its
    /// version, its change type, bit 3 while every record left the row as
    /// it was; no such record takes the row out), else as `notice` folds
    /// it. Gives where the row's notice is.
    #[inline]
    pub(crate) fn notice_at(&mut self, p: &mut Place, at: u32, row: u32, flags: u8) -> u32 {
        let version = p.applied();
        match self.notices.get_mut(ix(at)) {
            Some(n) if n.row == row => {
                touch!(self, window, size::<Notice>());
                n.version = version;
                n.flags = (flags & Notice::TYPE) | (n.flags & flags & Notice::SAME);
                at
            }
            _ => self.fold(p, row, flags, version),
        }
    }

    /// The notice of a record on a row that may have its notice in the open
    /// window already: found by the place its saved copy or its mark noted,
    /// and taken only when it names the row (a place noted when no notice
    /// followed, as for an edit the fold refused, names another row or
    /// none). Found, the record folds into it: its version, its change type,
    /// bit 3 while every record left the row as it was, bit 5 when the row
    /// was there as the last take left it and is not now, and let go when it
    /// was not there then and is not now. Not found, a notice is pushed and
    /// its place noted. Gives where the row's notice is.
    ///
    /// # Panics
    /// When the open window neither saved nor made `p`: the apply saves a
    /// found place before any record that can move it (`apply.rs`).
    #[cold]
    #[inline(never)]
    fn fold(&mut self, p: &mut Place, row: u32, flags: u8, version: Version) -> u32 {
        assert!(p.mark() == self.number, "row-store.4: a notice of a row the open window neither saved nor made");
        // Whether the row was there as the last take left it, and where its
        // notice is.
        let (was, at) = match p.saved() {
            Some(k) => {
                let s = &self.saved[ix(k)];
                (s.here, s.notice)
            }
            None => (false, p.made_notice().unwrap_or(u32::MAX)),
        };
        touch!(self, window, size::<Notice>());
        match self.notices.get_mut(ix(at)) {
            Some(n) if n.row == row => {
                let ty = flags & Notice::TYPE;
                let gone = flags & Notice::GONE != 0;
                let back = n.flags & LET_GO != 0;
                n.version = version;
                n.flags = if gone && !was {
                    self.dropped += 1;
                    ty | LET_GO
                } else {
                    let same = n.flags & flags & Notice::SAME;
                    ty | same | (flags & Notice::GONE)
                };
                if back {
                    self.dropped -= 1;
                }
                at
            }
            _ => {
                let at = self.next_notice();
                // A row a snapshot's load made in the window has no notice
                // yet (`snap.rs`): a record that takes it out lets it go.
                let flags = if flags & Notice::GONE != 0 && !was {
                    self.dropped += 1;
                    (flags & Notice::TYPE) | LET_GO
                } else {
                    flags
                };
                self.notices.push(Notice { flags, row, version, bytes: None });
                match p.saved() {
                    Some(k) => self.saved[ix(k)].notice = at,
                    None => p.set_made_notice(at),
                }
                at
            }
        }
    }

    /// Whether the next take hands up an item of the window's rows: a
    /// notice not let go, or, at a take that reads again, any row the
    /// window's records moved. A window whose rows were all made and
    /// removed owes none, so Node wakes the main thread for none
    /// (spec/SURFACE.md 5.15).
    pub(crate) fn owes(&self) -> bool {
        let again = self.next.unwrap_or(self.listening) && (self.off || !self.listening);
        len32(&self.notices).is_none_or(|n| n > self.dropped) || (again && !self.notices.is_empty())
    }

    /// E13: the take. Hands the open window's notices to `fx` by swap, or,
    /// at a take something listens to whose window had nothing listening
    /// at some moment since the take before, the rows they named to read
    /// again in their place; while something listens, first writes each
    /// notice's bytes and bytes before (`big` holds the long rows); drops
    /// the notices let go; says whether something listened in the window;
    /// makes the switch `Listen` asked for; frees the window's saved
    /// copies, keeps the count of rows there and opens the next window.
    pub(crate) fn take(&mut self, c: &Chunks, big: &Big, fx: &mut Effects) {
        assert!(self.closed == 0, "row-store.3: a take while the last one waits for Taken");
        let on = self.next.unwrap_or(self.listening);
        // Off, the take gives the window's notices.
        if rule!("row-store.4", on && (self.off || !self.listening), off = false) {
            self.again(c, fx);
        } else {
            if self.listening {
                // Off, a take something listens to hands up no notice.
                rule!("row-store.4", self.carry(c, big), off = self.notices.clear());
            } else if self.dropped != 0 {
                self.notices.retain(|n| n.flags & LET_GO == 0);
            }
            core::mem::swap(&mut self.notices, &mut fx.notices);
            core::mem::swap(&mut self.arena, &mut fx.arena);
            core::mem::swap(&mut self.before, &mut fx.before);
        }
        self.notices.clear();
        self.arena.clear();
        self.before.clear();
        #[cfg(feature = "tally")]
        {
            self.let_go += u64::from(self.dropped);
        }
        self.dropped = 0;
        fx.listened = self.listening;
        if let Some(on) = self.next.take() {
            self.listening = on;
        }
        self.off = false;
        // The window closes; its copies stay until `Taken`.
        core::mem::swap(&mut self.saved, &mut self.closed_saved);
        core::mem::swap(&mut self.bytes, &mut self.closed_bytes);
        self.closed = self.number;
        self.rows_closed = self.rows_taken;
        self.rows_taken = self.rows;
        self.number += 1;
    }

    /// After a take made ahead: a lean take's rows, kept until `Taken`, for
    /// a listener that comes before it (spec/ROWSTORE.md part 2).
    pub(crate) fn ahead(&mut self, fx: &Effects) {
        if !fx.listened && fx.again.is_empty() {
            self.lean.extend(fx.notices.iter().map(|n| n.row));
        }
    }

    /// E13: the main thread has the last take's items: reads are as of it,
    /// and the closed window's copies go. When a listener came across a
    /// lean take made ahead, its rows join the open window first.
    pub(crate) fn taken(&mut self, c: &mut Chunks) {
        if self.next == Some(true) && !self.lean.is_empty() {
            // Off, data never hears of the lean take's rows.
            rule!("row-store.3", self.adopt(c), off = ());
        }
        self.lean.clear();
        self.closed = 0;
        self.closed_saved.clear();
        self.closed_bytes.clear();
        self.older.clear();
    }

    /// `row-store.3` across a take made ahead (spec/ROWSTORE.md part 2):
    /// `data` began to listen while a lean take waited, and its reads since
    /// were as of the take before. Each row of that take joins the open
    /// window as the take before left it: with the closed window's copy as
    /// its own, or as made there for a place the closed window made, and a
    /// notice, so the next take reads it again. The count stays as of the
    /// take before.
    fn adopt(&mut self, c: &mut Chunks) {
        for i in 0..self.lean.len() {
            let row = self.lean[i];
            let p = c.place_mut(row);
            let m = p.mark();
            // The closed window's copy, none for a place it made; and the
            // open window's own copy, when it edited the place too.
            let (old, mine) = if m == self.closed {
                (p.saved(), None)
            } else if m == self.number {
                let Some(k) = p.saved() else { continue };
                let Ok(j) = self.older.binary_search_by_key(&k, |o| o.0) else { continue };
                (self.older[j].1, Some(k))
            } else {
                continue;
            };
            let copy = old.map(|k| self.closed_saved[ix(k)]);
            let was = copy.is_some_and(|s| s.here);
            if !was && !p.here_applied() {
                continue;
            }
            let value = copy.map(|s| {
                let at = len32(&self.bytes).expect("row-store.3: a window's saved bytes are under 4 GiB");
                let from = ix(s.value.at);
                self.bytes.extend_from_slice(&self.closed_bytes[from..from + ix(s.value.len)]);
                Saved { closed: false, value: Span { at, len: s.value.len }, ..s }
            });
            let notice = match mine {
                Some(k) => {
                    let s = &mut self.saved[ix(k)];
                    *s = value.map_or(Saved { here: false, ..*s }, |v| Saved { notice: s.notice, ..v });
                    let n = s.notice;
                    if self.notices.get(ix(n)).is_some_and(|x| x.row == row) {
                        continue;
                    }
                    let at = self.next_notice();
                    self.saved[ix(k)].notice = at;
                    at
                }
                None => {
                    let at = self.next_notice();
                    match value {
                        Some(v) => {
                            let k = len32(&self.saved)
                                .filter(|&k| k < COPIES)
                                .expect("row-store.3: a window saves fewer than 2^31 copies");
                            self.saved.push(Saved { notice: at, ..v });
                            p.set_mark(self.number, k);
                        }
                        None => p.set_made(self.number, at),
                    }
                    at
                }
            };
            debug_assert_eq!(ix(notice), self.notices.len());
            let flags = if p.here_applied() { 0 } else { 2 | Notice::GONE };
            self.notices.push(Notice { flags, row, version: p.applied(), bytes: None });
        }
        self.rows_taken = self.rows_closed;
    }

    /// Whether a take waits for `Taken`.
    pub(crate) fn closed(&self) -> bool {
        self.closed != 0
    }

    /// While something listens, at the take: each notice not let go gets
    /// bit 2, its row's bytes as the take leaves them unless bit 3 or 5 is
    /// set, and the row as the last take left it, its saved copy's bytes or
    /// no row, a span of length 0, all copied into the arena in the
    /// notices' order (SHAPES 10.6 fields 4 and 5); the notices let go are
    /// dropped in the same pass.
    ///
    /// # Panics
    /// When a notice names a row the open window neither saved nor made,
    /// or the take's bytes pass 4 GiB (spec/SURFACE.md 7.2 item 30).
    fn carry(&mut self, c: &Chunks, big: &Big) {
        let mut kept = 0;
        for i in 0..self.notices.len() {
            let mut n = self.notices[i];
            if n.flags & LET_GO != 0 {
                continue;
            }
            let p = c.place(n.row);
            assert!(p.mark() == self.number, "row-store.4: a notice of a row the open window neither saved nor made");
            if n.flags & (Notice::SAME | Notice::GONE) == 0 {
                let at = len32(&self.arena).expect("row-store.4: a window's bytes are under 4 GiB");
                p.copy_value(big, &mut self.arena);
                n.bytes = Some(Span { at, len: p.value_len() });
            }
            let at = len32(&self.arena).expect("row-store.4: a window's bytes are under 4 GiB");
            let len = match p.saved().map(|k| self.saved[ix(k)]) {
                Some(s) if s.here => {
                    let from = ix(s.value.at);
                    self.arena.extend_from_slice(&self.bytes[from..from + ix(s.value.len)]);
                    s.value.len
                }
                _ => 0,
            };
            self.before.push(Span { at, len });
            n.flags |= Notice::BEFORE;
            // Its bytes, its span and its bytes before.
            touch!(self, window, n.bytes.map_or(0, |b| u64::from(b.len)) + size::<Span>() + u64::from(len));
            self.notices[kept] = n;
            kept += 1;
        }
        self.notices.truncate(kept);
    }

    /// Each row the open window's notices named, once, in row number
    /// order, into `fx.again`, with the row as the last take left it: its
    /// saved copy, its bytes copied into `fx.arena`, or none when it was
    /// not there (SHAPES 10.3 kind 8). The notices are sorted in place, and
    /// the take lets them go.
    fn again(&mut self, c: &Chunks, fx: &mut Effects) {
        self.notices.sort_unstable_by_key(|n| n.row);
        self.notices.dedup_by_key(|n| n.row);
        for n in &self.notices {
            let before = match self.then(c.place(n.row)) {
                Then::Saved(s) if s.here => {
                    let at = len32(&fx.arena).expect("row-store.4: a take's bytes are under 4 GiB");
                    let from = ix(s.value.at);
                    fx.arena.extend_from_slice(&self.bytes[from..from + ix(s.value.len)]);
                    Some((s.version, Span { at, len: s.value.len }))
                }
                Then::Saved(_) | Then::Not => None,
                Then::Now => panic!("row-store.4: a row the open window named was neither saved nor made in it"),
            };
            fx.again.push(Again { row: n.row, before });
        }
    }

    /// E13: a listener comes or goes, from the next take. A switch off is
    /// noted until the next take, whatever comes after it.
    pub(crate) fn listen(&mut self, on: bool) {
        self.next = Some(on);
        if !on {
            self.off = true;
        }
    }

    /// Whether a switch `Listen` asked for waits for the next take, for
    /// Node's own check that a gather missed no group.
    #[cfg(feature = "tally")]
    pub(crate) fn asked(&self) -> bool {
        self.next.is_some()
    }

    /// Where a read as of the main thread's last take finds `p`'s row: the
    /// place as it is, unless the open window edited it or made it, or a
    /// closed window waiting for `Taken` did (spec/ROWSTORE.md part 2).
    pub(crate) fn then(&self, p: &Place) -> Then {
        let m = p.mark();
        if m == self.number {
            let Some(k) = p.saved() else { return Then::Not };
            if self.closed != 0 {
                if let Ok(i) = self.older.binary_search_by_key(&k, |o| o.0) {
                    return self.closed_then(self.older[i].1);
                }
            }
            return Then::Saved(self.saved[ix(k)]);
        }
        if self.closed != 0 && m == self.closed {
            return self.closed_then(p.saved());
        }
        Then::Now
    }

    /// The closed window's copy `k`, or no row for a place made there.
    fn closed_then(&self, k: Option<u32>) -> Then {
        k.map_or(Then::Not, |k| Then::Saved(Saved { closed: true, ..self.closed_saved[ix(k)] }))
    }

    /// Where the read by key finds `p`'s row: as of the last take. Off, as
    /// applied now.
    pub(crate) fn then_by_key(&self, p: &Place) -> Then {
        rule!("row-store.3", self.then(p), off = Then::Now)
    }

    /// A saved copy's value's bytes.
    pub(crate) fn bytes_of(&self, s: &Saved) -> &[u8] {
        let at = ix(s.value.at);
        let bytes = if s.closed { &self.closed_bytes } else { &self.bytes };
        &bytes[at..at + ix(s.value.len)]
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use wire::num::ix;
    use wire::Version;

    use super::{Then, Window, LET_GO};
    use crate::big::Big;
    use crate::chunks::{Chunks, Share};
    use crate::effect::{Effects, Notice, Span};

    fn v(seq: u64) -> Version {
        Version::new(0, seq).unwrap()
    }

    /// A place in `c` given to `key`, a whole-row set of `value` at `v`:
    /// its row number.
    fn place(c: &mut Chunks, share: &mut Share, big: &mut Big, key: &[u8], value: &[u8], v: Version) -> u32 {
        let row = share.give(c);
        c.place_mut(row).make(big, key, value, v, (v, true));
        row
    }

    /// CP5 (DESIGN 5.5): while nothing listens a notice is its flags, its
    /// row and its version. Its bytes are none, the arena stays empty, and
    /// the window's touches write one notice's size a notice; a notice is
    /// 40 bytes in memory.
    #[test]
    fn while_nothing_listens_a_notice_is_its_flags_row_and_version() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let rows: Vec<u32> = (0..3u8).map(|k| place(&mut c, &mut share, &mut big, &[k], b"a value", v(1))).collect();
        let mut w = Window::new();
        for (&row, flags) in rows.iter().zip([1, 1 | Notice::SAME, 2 | Notice::GONE]) {
            let p = c.place_mut(row);
            assert!(w.save(p, &big), "saved now");
            w.notice(p, row, flags, true);
        }
        assert!(w.arena.is_empty());
        let got: Vec<_> = w.notices.iter().map(|n| (n.flags, n.row, n.version, n.bytes)).collect();
        assert_eq!(got, [(1, 0, v(1), None), (1 | Notice::SAME, 1, v(1), None), (2 | Notice::GONE, 2, v(1), None)]);
        assert_eq!(size_of::<Notice>(), 40);
        #[cfg(feature = "tally")]
        {
            let t = w.touched;
            assert_eq!((t.window, t.saved, t.bytes), (3, 3, 3 * 40 + 3 * (32 + 7)));
        }
        let mut fx = Effects::new();
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        assert_eq!((fx.notices.len(), fx.arena.len(), fx.listened), (3, 0, false));
        assert!(fx.notices.iter().all(|n| n.bytes.is_none()));
        assert!(fx.before.is_empty() && fx.again.is_empty(), "no row before and nothing to read again");
    }

    /// A row's records fold into its one notice in the window
    /// (spec/SURFACE.md 5.15): the version after its last record,
    /// the last record's change type, bit 3 while every record left the
    /// row as it was, bit 5 when it was there as the last take left it and
    /// is not now; a row made in the window and taken out is let go, and a
    /// record that makes it again takes it back, at its first place. The
    /// notices come in the order of each row's first record.
    #[test]
    fn a_rows_records_fold_into_its_one_notice() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let a = place(&mut c, &mut share, &mut big, b"a", b"one", v(1));
        let b = place(&mut c, &mut share, &mut big, b"b", b"two", v(2));
        let m = place(&mut c, &mut share, &mut big, b"m", b"new", v(3));
        let (same, gone) = (Notice::SAME, Notice::GONE);
        let mut w = Window::new();
        // As the apply does: a found place saved before its first edit, a
        // made one marked; each record moves the version, then notices.
        let record = |w: &mut Window, c: &mut Chunks, row: u32, seq: u64, flags: u8, fresh: bool| {
            let p = c.place_mut(row);
            p.set_applied(v(seq), flags & gone == 0);
            w.notice(p, row, flags, fresh);
        };
        assert!(w.save(c.place_mut(a), &big));
        record(&mut w, &mut c, a, 10, 1 | same, true);
        assert!(w.save(c.place_mut(b), &big));
        record(&mut w, &mut c, b, 11, 0, true);
        w.made(c.place_mut(m));
        record(&mut w, &mut c, m, 12, 0, true);
        assert!(!w.save(c.place_mut(a), &big), "saved once a window");
        record(&mut w, &mut c, a, 13, 1 | same, false);
        record(&mut w, &mut c, b, 14, 2 | gone, false);
        record(&mut w, &mut c, m, 15, 2 | gone, false);
        let got: Vec<_> = w.notices.iter().map(|n| (n.flags, n.row, n.version)).collect();
        assert_eq!(got, [(1 | same, a, v(13)), (2 | gone, b, v(14)), (2 | LET_GO, m, v(15))]);
        assert_eq!(w.dropped, 1);
        // The made row made again comes back, at its first place; the row
        // removed and made again is a change, no longer gone.
        record(&mut w, &mut c, m, 16, 0, false);
        record(&mut w, &mut c, b, 17, 0, false);
        record(&mut w, &mut c, a, 18, 0, false);
        let got: Vec<_> = w.notices.iter().map(|n| (n.flags, n.row, n.version)).collect();
        assert_eq!(got, [(0, a, v(18)), (0, b, v(17)), (0, m, v(16))]);
        assert_eq!(w.dropped, 0);
        #[cfg(feature = "tally")]
        assert_eq!(w.touched.window, 9, "a notice's touch a record, folded or not");
        // Let go again, it is dropped at the take, and a lean take hands up
        // the rest.
        record(&mut w, &mut c, m, 19, 2 | gone, false);
        let mut fx = Effects::new();
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        let got: Vec<_> = fx.notices.iter().map(|n| (n.flags, n.row, n.version)).collect();
        assert_eq!(got, [(0, a, v(18)), (0, b, v(17))]);
        assert_eq!(w.dropped, 0);
    }

    /// A notice whose place its copy noted names another row, as when the
    /// record that saved the row made no notice (an edit the fold
    /// refused): the row's first notice is pushed then, and its place
    /// noted for the next.
    #[test]
    fn a_noted_place_is_taken_only_when_it_names_the_row() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let a = place(&mut c, &mut share, &mut big, b"a", b"one", v(1));
        let b = place(&mut c, &mut share, &mut big, b"b", b"two", v(2));
        let mut w = Window::new();
        // `a` saved by a record that made no notice; then `b`'s notice takes
        // the place `a` noted.
        assert!(w.save(c.place_mut(a), &big));
        assert!(w.save(c.place_mut(b), &big));
        w.notice(c.place_mut(b), b, 0, false);
        w.notice(c.place_mut(a), a, 0, false);
        w.notice(c.place_mut(a), a, 1, false);
        w.notice(c.place_mut(b), b, 1, false);
        let got: Vec<_> = w.notices.iter().map(|n| (n.flags, n.row)).collect();
        assert_eq!(got, [(1, b), (1, a)]);
    }

    /// While something listens the take writes each notice's row as the
    /// take leaves it, unless every record left it as it was or one took
    /// it out, and on every notice bit 2 and the row as the last take left
    /// it: a found place's saved copy, or no row, a span of length 0, for a
    /// place made in the window. The arena holds exactly those bytes, and a
    /// notice let go is dropped. The switch waits for the next take, so
    /// every notice of one window is of one kind.
    #[test]
    fn while_something_listens_the_take_writes_each_rows_bytes() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let short = place(&mut c, &mut share, &mut big, b"s", b"short", v(1));
        let long = place(&mut c, &mut share, &mut big, b"l", &[7; 120], v(2));
        let made = place(&mut c, &mut share, &mut big, b"m", b"new", v(3));
        let gone_made = place(&mut c, &mut share, &mut big, b"g", b"gone", v(4));
        let mut w = Window::new();
        let mut fx = Effects::new();
        w.listen(true);
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        assert!(!fx.listened && fx.notices.is_empty() && fx.again.is_empty(), "an empty window gives nothing");
        fx.clear();
        let (b, same, gone) = (Notice::BEFORE, Notice::SAME, Notice::GONE);
        // As the apply does: each record's notice right after its row is
        // saved or made, so it takes the place its copy or its mark noted.
        assert!(w.save(c.place_mut(short), &big));
        c.place_mut(short).set_value(&mut big, b"Short");
        w.notice(c.place_mut(short), short, 1, true);
        assert!(w.save(c.place_mut(long), &big));
        w.notice(c.place_mut(long), long, 1, true);
        w.made(c.place_mut(made));
        w.notice(c.place_mut(made), made, 1, true);
        w.made(c.place_mut(gone_made));
        w.notice(c.place_mut(gone_made), gone_made, 1, true);
        for (row, flags) in [(short, 1 | same), (long, 2 | gone), (gone_made, 2 | gone)] {
            w.notice(c.place_mut(row), row, flags, false);
        }
        assert!(w.arena.is_empty() && w.before.is_empty(), "the apply copies no row");
        w.listen(false);
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        assert!(fx.listened, "something listened in the window taken");
        let got: Vec<_> = fx.notices.iter().map(|n| (n.flags, n.row, n.bytes)).collect();
        let span = |at, len| Span { at, len };
        assert_eq!(
            got,
            [(1 | b, short, Some(span(0, 5))), (2 | gone | b, long, None), (1 | b, made, Some(span(130, 3)))]
        );
        assert_eq!(fx.before, [span(5, 5), span(10, 120), span(133, 0)], "one row before a notice");
        assert_eq!(fx.arena.len(), 133, "exactly each changed row's bytes and each row's bytes before");
        assert_eq!((&fx.arena[..5], &fx.arena[5..10]), (&b"Short"[..], &b"short"[..]));
        assert_eq!(&fx.arena[10..130], &[7; 120][..]);
        assert_eq!(&fx.arena[130..], b"new");
        assert!(fx.again.is_empty());
        #[cfg(feature = "tally")]
        assert_eq!(
            (w.touched.window, w.touched.bytes),
            (10, 7 * 40 + (5 + 8 + 5) + (8 + 120) + (3 + 8) + 2 * 32 + (5 + 120)),
            "seven records' notices, three notices' bytes, spans and bytes before, and the two copies saved"
        );
        fx.clear();
        assert!(w.save(c.place_mut(long), &big));
        w.notice(c.place_mut(long), long, 1, true);
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        assert_eq!((fx.notices[0].bytes, fx.arena.len()), (None, 0), "the listener left at the take");
        assert!(fx.before.is_empty() && fx.notices[0].flags == 1, "no row before while nothing listens");
    }

    /// A take that turns listening on names each row a record of the
    /// window moved, once, in row number order, a row let go among them
    /// (SHAPES 10.3 kind 8, as before one notice a row).
    #[test]
    fn a_take_that_reads_again_names_a_row_let_go() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let a = place(&mut c, &mut share, &mut big, b"a", b"one", v(1));
        let m = place(&mut c, &mut share, &mut big, b"m", b"new", v(2));
        let mut w = Window::new();
        w.made(c.place_mut(m));
        w.notice(c.place_mut(m), m, 0, true);
        assert!(w.save(c.place_mut(a), &big));
        w.notice(c.place_mut(a), a, 0, true);
        w.notice(c.place_mut(m), m, 2 | Notice::GONE, false);
        w.listen(true);
        let mut fx = Effects::new();
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        let got: Vec<_> = fx.again.iter().map(|x| (x.row, x.before.map(|(v, _)| v))).collect();
        assert_eq!(got, [(a, Some(v(1))), (m, None)]);
        assert!(fx.notices.is_empty());
    }

    /// A place saves one copy a window, as the last take left it: its
    /// version, its presence and its value's bytes, long or inline. A
    /// place made in the open window saves none and was not there; the
    /// next window saves again.
    #[test]
    fn a_place_saves_one_copy_a_window() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let short = place(&mut c, &mut share, &mut big, b"s", b"short", v(1));
        let long = place(&mut c, &mut share, &mut big, b"l", &[7; 120], v(2));
        let made = place(&mut c, &mut share, &mut big, b"m", b"new", v(3));
        let mut w = Window::new();
        assert_eq!((w.then(c.place(short)), w.then(c.place(long))), (Then::Now, Then::Now));
        assert!(w.save(c.place_mut(short), &big));
        assert!(w.save(c.place_mut(long), &big));
        w.made(c.place_mut(made));
        c.place_mut(short).set_value(&mut big, b"edited");
        c.place_mut(short).set_applied(v(4), true);
        assert!(!w.save(c.place_mut(short), &big));
        assert_eq!(w.saved.len(), 2, "the second edit in the window saves nothing");
        let Then::Saved(s) = w.then(c.place(short)) else { panic!("a saved copy") };
        assert_eq!((s.version, s.here, w.bytes_of(&s)), (v(1), true, &b"short"[..]));
        let Then::Saved(l) = w.then_by_key(c.place(long)) else { panic!("a saved copy") };
        assert_eq!((l.version, w.bytes_of(&l)), (v(2), &[7; 120][..]));
        assert_eq!(w.then(c.place(made)), Then::Not);
        #[cfg(feature = "tally")]
        assert_eq!((w.touched.saved, w.touched.bytes), (2, 2 * 32 + 5 + 120), "a copy is 32 bytes and its value's");
        let mut fx = Effects::new();
        w.take(&c, &big, &mut fx);
        // Until `Taken` a read is as of the take before (ROWSTORE part 2).
        assert!(w.saved.is_empty() && w.bytes.is_empty());
        let Then::Saved(s) = w.then(c.place(short)) else { panic!("the closed window's copy") };
        assert_eq!((s.version, w.bytes_of(&s)), (v(1), &b"short"[..]));
        assert_eq!(w.then(c.place(made)), Then::Not);
        assert_eq!(w.count(), 0, "the rows as the take before left them");
        w.taken(&mut c);
        assert_eq!((w.then(c.place(short)), w.then(c.place(made))), (Then::Now, Then::Now));
        assert!(w.save(c.place_mut(short), &big));
        let Then::Saved(s) = w.then(c.place(short)) else { panic!("a saved copy") };
        assert_eq!((s.version, w.bytes_of(&s)), (v(4), &b"edited"[..]));
    }

    /// A take made ahead (spec/ROWSTORE.md part 2): until `Taken` a read
    /// is as of the take before, through either window's copy. A place the
    /// closed window edited and the open one edits again reads the closed
    /// window's copy; one made in the closed window reads no row; one only
    /// the open window edits reads the open window's copy. After `Taken`
    /// each reads as of the take made ahead.
    #[test]
    fn a_take_made_ahead_keeps_reads_as_of_the_take_before() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let twice = place(&mut c, &mut share, &mut big, b"t", b"one", v(1));
        let late = place(&mut c, &mut share, &mut big, b"l", b"old", v(2));
        let made = place(&mut c, &mut share, &mut big, b"m", b"new", v(3));
        let mut w = Window::new();
        let mut fx = Effects::new();
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        // The closed window edits `twice` and makes `made`.
        assert!(w.save(c.place_mut(twice), &big));
        c.place_mut(twice).set_value(&mut big, b"two");
        c.place_mut(twice).set_applied(v(4), true);
        w.made(c.place_mut(made));
        w.take(&c, &big, &mut fx);
        assert!(w.closed());
        // The open window edits all three.
        assert!(w.save(c.place_mut(twice), &big));
        c.place_mut(twice).set_value(&mut big, b"three");
        c.place_mut(twice).set_applied(v(5), true);
        assert!(w.save(c.place_mut(late), &big));
        c.place_mut(late).set_value(&mut big, b"later");
        c.place_mut(late).set_applied(v(6), true);
        assert!(w.save(c.place_mut(made), &big));
        c.place_mut(made).set_applied(v(7), true);
        let read = |w: &Window, c: &Chunks, r: u32| match w.then(c.place(r)) {
            Then::Saved(s) => Some((s.version, w.bytes_of(&s).to_vec())),
            Then::Not => None,
            Then::Now => Some((c.place(r).applied(), c.place(r).value(&big, &mut Vec::new()).to_vec())),
        };
        assert_eq!(read(&w, &c, twice), Some((v(1), b"one".to_vec())), "as the take before left it");
        assert_eq!(read(&w, &c, late), Some((v(2), b"old".to_vec())));
        assert_eq!(read(&w, &c, made), None, "not there at the take before");
        w.taken(&mut c);
        assert!(!w.closed());
        assert_eq!(read(&w, &c, twice), Some((v(4), b"two".to_vec())), "as the take made ahead left it");
        assert_eq!(read(&w, &c, late), Some((v(2), b"old".to_vec())));
        assert_eq!(read(&w, &c, made).map(|r| r.0), Some(v(3)));
    }

    /// A listener that comes across a lean take made ahead
    /// (spec/ROWSTORE.md part 2, `row-store.3`): at `Taken` each row the
    /// lean take named joins the open window as the take before left it,
    /// so reads and the count stay as `data` was last told, and the window
    /// owes the next take, which reads each again with that row before: a
    /// row only the closed window edited, one the open window edited too,
    /// one the closed window made and one it took out.
    #[test]
    fn a_listener_that_comes_across_a_lean_take_made_ahead_reads_its_rows_again() {
        let (mut c, mut share, mut big) = (Chunks::new(), Share::new(), Big::new());
        let once = place(&mut c, &mut share, &mut big, b"o", b"one", v(1));
        let twice = place(&mut c, &mut share, &mut big, b"t", b"old", v(2));
        let gone = place(&mut c, &mut share, &mut big, b"g", b"here", v(3));
        let made = place(&mut c, &mut share, &mut big, b"m", b"new", v(4));
        let more = place(&mut c, &mut share, &mut big, b"n", b"newer", v(9));
        let mut w = Window::new();
        let mut fx = Effects::new();
        for r in [once, twice, gone] {
            w.made(c.place_mut(r));
        }
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        assert_eq!(w.count(), 3);
        // The closed window, with nothing listening: edits `once` and
        // `twice`, takes `gone` out and makes `made`.
        let edit = |w: &mut Window, c: &mut Chunks, big: &mut Big, row: u32, value: &[u8], seq: u64, here: bool| {
            let fresh = w.save(c.place_mut(row), big);
            let p = c.place_mut(row);
            p.set_value(big, value);
            p.set_applied(v(seq), here);
            w.notice(p, row, if here { 1 } else { 2 | Notice::GONE }, fresh);
        };
        edit(&mut w, &mut c, &mut big, once, b"two", 5, true);
        edit(&mut w, &mut c, &mut big, twice, b"mid", 6, true);
        edit(&mut w, &mut c, &mut big, gone, b"here", 7, false);
        w.moved(false);
        for r in [made, more] {
            w.made(c.place_mut(r));
            w.notice(c.place_mut(r), r, 0, true);
        }
        fx.clear();
        w.take(&c, &big, &mut fx);
        w.ahead(&fx);
        assert!(!fx.listened && fx.again.is_empty() && fx.notices.len() == 5, "a lean take made ahead");
        // `data` listens, and reads as of the take before; the open window
        // edits `twice` again.
        w.listen(true);
        edit(&mut w, &mut c, &mut big, twice, b"new", 8, true);
        let read = |w: &Window, c: &Chunks, r: u32| match w.then(c.place(r)) {
            Then::Saved(s) if s.here => Some((s.version, w.bytes_of(&s).to_vec())),
            Then::Saved(_) | Then::Not => None,
            Then::Now => c
                .place(r)
                .here_applied()
                .then(|| (c.place(r).applied(), c.place(r).value(&big, &mut Vec::new()).to_vec())),
        };
        let before =
            [Some((v(1), b"one".to_vec())), Some((v(2), b"old".to_vec())), Some((v(3), b"here".to_vec())), None, None];
        let rows = [once, twice, gone, made, more];
        assert_eq!(rows.map(|r| read(&w, &c, r)), before, "before form 25: as of the take before");
        w.taken(&mut c);
        assert_eq!(rows.map(|r| read(&w, &c, r)), before, "after it too: as data was last told");
        assert_eq!(w.count(), 3, "the count as of the take before");
        assert!(w.owes(), "the next take is owed");
        fx.clear();
        w.take(&c, &big, &mut fx);
        w.taken(&mut c);
        assert!(fx.notices.is_empty(), "read again, in place of notices");
        let got: Vec<_> = fx
            .again
            .iter()
            .map(|a| (a.row, a.before.map(|(v, s)| (v, fx.arena[ix(s.at)..ix(s.at + s.len)].to_vec()))))
            .collect();
        let mut want: Vec<_> = rows.iter().copied().zip(before).collect();
        want.sort_by_key(|x| x.0);
        assert_eq!(got, want, "each row once, with the row before as data was last told it");
        assert_eq!(w.count(), 4, "as the take made ahead left them: gone out, two made");
        assert_eq!(read(&w, &c, twice), Some((v(8), b"new".to_vec())));
    }
}
