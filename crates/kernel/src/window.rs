//! The window of notices, the take and what a read as of the last take
//! reads (DESIGN 2.2, 2.3, 2.4; ROWSTORE part 2; the leader-path page's
//! E13; `row-store.3`, `row-store.4`).
//!
//! **The window.** Each record that moves a row's version makes one notice
//! (`apply.rs`; SHAPES 10.6): its flags, its row's number and its version.
//! The notices made since the last take are the open window. A take hands
//! them on by swap: the window's buffers and the caller's emptied ones
//! change places, so two blocks of each go back and forth, and steady takes
//! make no heap call (CP1). Then the next window opens. Windows are
//! numbered from 1 in 64 bits, so a number never wraps.
//!
//! **Listening** (`row-store.4`; SHAPES 10.1 call 7). While something
//! listens, a notice also carries its row's bytes after the record, copied
//! into the window's arena, unless its flags say the row is as it was (bit
//! 3) or the record took it out (bit 5). While nothing listens a notice is
//! its flags, its row and its version, and the arena stays empty (CP5).
//! `Listen` asks for a switch, and the switch takes effect at the next
//! take, so every notice of one window is of one kind. A take says whether
//! its notices carry bytes.
//!
//! **The row before** (SHAPES 10.6 field 5, bit 2; DESIGN 6, "The
//! server's S6, its kernel half", pick 3). While something listens, a
//! row's first notice in the window also carries the row as the last take
//! left it: its saved copy's bytes, or no row, a span of length 0, for a
//! place made in the window or saved while not there. A place made in the
//! window has its first notice at the record that makes it; a found
//! place's saved copy notes its first notice, since a place can be saved
//! and get no notice (a field edit the fold refuses).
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
//! take it was not there. The key is not saved: in slice 1 a place keeps
//! its key. Later edits in the same window save nothing, so a row saves
//! one copy a window: with a take each batch and each record's row new to
//! its window, one a record (CP9's second frame, DESIGN 5.5). A read finds
//! the copy when the mark names the open window, and reads the place as it
//! is otherwise. The
//! judge's writes of the log-end facts, and a loss's or a drop's, are not
//! edits: no read as of a take reads them. In slice 1a the take is a step,
//! so no window waits closed: a take frees the open window's copies, and
//! only those are kept. Slice 1b keeps a closed window's too, for its
//! reader on another thread (ROWSTORE part 2).

use alloc::vec::Vec;

use rule::rule;
use wire::num::{ix, len32};
use wire::Version;

use crate::big::Big;
use crate::chunks::Chunks;
use crate::effect::{Again, Effects, Notice, Span};
use crate::place::Place;
#[cfg(feature = "tally")]
use crate::tally::{size, Touched};

/// A place as the last take left it: its applied version and presence,
/// and where its value's bytes are in the window's saved bytes; and
/// whether the window's first notice of it came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    pub(crate) version: Version,
    pub(crate) here: bool,
    noticed: bool,
    value: Span,
}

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
    /// The rows there as applied, and as the last take left them.
    rows: u64,
    rows_taken: u64,
    /// The copies saved in the open window, by their number.
    saved: Vec<Saved>,
    /// Their values' bytes.
    bytes: Vec<u8>,
    /// The touches of the window and of the saved copies, when the tally is
    /// built (CP9, CP5).
    #[cfg(feature = "tally")]
    pub(crate) touched: Touched,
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
            rows: 0,
            rows_taken: 0,
            saved: Vec::new(),
            bytes: Vec::new(),
            #[cfg(feature = "tally")]
            touched: Touched::default(),
        }
    }

    /// Its buffers' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.notices) + cap(&self.arena) + cap(&self.before) + cap(&self.saved) + cap(&self.bytes)
    }

    /// Saves `p` as the last take left it, before the open window's first
    /// edit of it, and marks it. A place the open window already edited, or
    /// made, is marked already and saves nothing. Always inline: built in
    /// several codegen units the compiler took it out of line, at a cost to
    /// every apply (spec/SURFACE.md 5.13, "Fixed at ttl's review"; 5.14).
    #[inline(always)]
    pub(crate) fn save(&mut self, p: &mut Place, big: &Big) {
        if p.mark() == self.number {
            return;
        }
        let at = len32(&self.bytes).expect("row-store.3: a window's saved bytes are under 4 GiB");
        p.copy_value(big, &mut self.bytes);
        let value = Span { at, len: p.value_len() };
        let k = len32(&self.saved).expect("row-store.3: a window saves fewer copies than a region has places");
        self.saved.push(Saved { version: p.applied(), here: p.here_applied(), noticed: false, value });
        p.set_mark(self.number, Some(k));
        touch!(self, saved, size::<Saved>() + u64::from(value.len));
    }

    /// Marks `p`, made in the open window: as of the last take it was not
    /// there. It is there now.
    pub(crate) fn made(&mut self, p: &mut Place) {
        p.set_mark(self.number, None);
        self.rows += 1;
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

    /// The rows there as the last take left them (SHAPES 10.1 call 6,
    /// form 4).
    pub(crate) fn count(&self) -> u64 {
        self.rows_taken
    }

    /// Whether this notice of `p`, a place the open window saved or made,
    /// is its first in the window; it notes that it came. A place made in
    /// the window had its first at the record that made it.
    ///
    /// # Panics
    /// When the open window neither saved nor made `p`: the apply saves a
    /// found place before any record that can move it (`apply.rs`).
    fn first(&mut self, p: &Place) -> bool {
        assert!(p.mark() == self.number, "row-store.4: a notice of a row the open window neither saved nor made");
        let Some(k) = p.saved() else { return false };
        let s = &mut self.saved[ix(k)];
        let first = !s.noticed;
        s.noticed = true;
        first
    }

    /// The notice of a record that moved `p`'s version, `row` its number,
    /// `flags` SHAPES 10.6's and `made` whether the record made the place.
    /// While something listens it carries the row's bytes, unless bit 3 or
    /// bit 5 is set, and on the row's first notice in the window bit 2 and
    /// the row as the last take left it. Gives whether it made one. Always
    /// inline, as [`Window::save`] is.
    #[inline(always)]
    pub(crate) fn notice(&mut self, p: &Place, big: &Big, row: u32, flags: u8, made: bool) -> bool {
        let version = p.applied();
        if !self.listening {
            self.notices.push(Notice { flags, row, version, bytes: None });
            touch!(self, window, size::<Notice>());
            return true;
        }
        let before = self.notices.len();
        // A notice while something listens, with the row's bytes when the
        // record changed the row and left it there, and on the row's first
        // notice in the window the row as the last take left it. Off, no
        // notice is made while something listens (the leader-path page's
        // plant M7, in the kernel's form, DESIGN 4.1).
        rule!("row-store.4", {
            let bytes = (flags & (Notice::SAME | Notice::GONE) == 0).then(|| {
                let at = len32(&self.arena).expect("row-store.4: a window's bytes are under 4 GiB");
                p.copy_value(big, &mut self.arena);
                Span { at, len: p.value_len() }
            });
            let first = made || self.first(p);
            if first {
                let at = len32(&self.arena).expect("row-store.4: a window's bytes are under 4 GiB");
                let len = match self.then(p) {
                    Then::Saved(s) if s.here => {
                        let from = ix(s.value.at);
                        self.arena.extend_from_slice(&self.bytes[from..from + ix(s.value.len)]);
                        s.value.len
                    }
                    Then::Saved(_) | Then::Not | Then::Now => 0,
                };
                self.before.push(Span { at, len });
            }
            let flags = if first { flags | Notice::BEFORE } else { flags };
            self.notices.push(Notice { flags, row, version, bytes });
            // A first notice writes its span and its bytes before too.
            touch!(
                self,
                window,
                size::<Notice>()
                    + bytes.map_or(0, |b| u64::from(b.len))
                    + if first { size::<Span>() + self.before.last().map_or(0, |b| u64::from(b.len)) } else { 0 }
            );
        });
        self.notices.len() > before
    }

    /// E13: the take. Hands the open window's notices, their bytes and
    /// their bytes before to `fx` by swap, or, at a take something listens
    /// to whose window had nothing listening at some moment since the take
    /// before, the rows they named to read again in their place; says
    /// whether something listened in the window; makes the switch `Listen`
    /// asked for; frees the window's saved copies, keeps the count of rows
    /// there and opens the next window.
    pub(crate) fn take(&mut self, c: &Chunks, fx: &mut Effects) {
        let on = self.next.unwrap_or(self.listening);
        // Off, the take gives the window's notices, as before S6.
        if rule!("row-store.4", on && (self.off || !self.listening), off = false) {
            self.again(c, fx);
        } else {
            core::mem::swap(&mut self.notices, &mut fx.notices);
            core::mem::swap(&mut self.arena, &mut fx.arena);
            core::mem::swap(&mut self.before, &mut fx.before);
        }
        self.notices.clear();
        self.arena.clear();
        self.before.clear();
        fx.listened = self.listening;
        if let Some(on) = self.next.take() {
            self.listening = on;
        }
        self.off = false;
        self.saved.clear();
        self.bytes.clear();
        self.rows_taken = self.rows;
        self.number += 1;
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

    /// Whether something listens in the open window: then each notice
    /// carries its row after its record, so the apply folds no run in one
    /// pass (spec/SURFACE.md 5.14).
    pub(crate) fn listening(&self) -> bool {
        self.listening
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

    /// Where a read as of the last take finds `p`'s row: the place as it
    /// is, unless the open window edited it or made it.
    pub(crate) fn then(&self, p: &Place) -> Then {
        if p.mark() != self.number {
            return Then::Now;
        }
        match p.saved() {
            Some(k) => Then::Saved(self.saved[ix(k)]),
            None => Then::Not,
        }
    }

    /// Where the read by key finds `p`'s row: as of the last take. Off, as
    /// applied now (the leader-path page's plant M6, DESIGN 4.1).
    pub(crate) fn then_by_key(&self, p: &Place) -> Then {
        rule!("row-store.3", self.then(p), off = Then::Now)
    }

    /// A saved copy's value's bytes.
    pub(crate) fn bytes_of(&self, s: &Saved) -> &[u8] {
        let at = ix(s.value.at);
        &self.bytes[at..at + ix(s.value.len)]
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use wire::Version;

    use super::{Then, Window};
    use crate::big::Big;
    use crate::chunks::Chunks;
    use crate::effect::{Effects, Notice, Span};
    use crate::place::Place;

    fn v(seq: u64) -> Version {
        Version::new(0, seq).unwrap()
    }

    /// A place given `key`, a whole-row set of `value` at `v`.
    fn place(big: &mut Big, key: &[u8], value: &[u8], v: Version) -> Place {
        #[cfg(feature = "switch")]
        rule::switch_all_on();
        let mut p = Place::EMPTY;
        p.make(big, key, value, v, (v, true));
        p
    }

    /// CP5 (DESIGN 5.5): while nothing listens a notice is its flags, its
    /// row and its version. Its bytes are none, the arena stays empty, and
    /// the window's touches write one notice's size a notice; a notice is
    /// 40 bytes in memory.
    #[test]
    fn while_nothing_listens_a_notice_is_its_flags_row_and_version() {
        let mut big = Big::new();
        let p = place(&mut big, b"key", b"a value", v(1));
        let mut w = Window::new();
        for (row, flags) in [(0, 1), (1, 1 | Notice::SAME), (2, 2 | Notice::GONE)] {
            assert!(w.notice(&p, &big, row, flags, false));
        }
        assert!(w.arena.is_empty());
        let got: Vec<_> = w.notices.iter().map(|n| (n.flags, n.row, n.version, n.bytes)).collect();
        assert_eq!(got, [(1, 0, v(1), None), (1 | Notice::SAME, 1, v(1), None), (2 | Notice::GONE, 2, v(1), None)]);
        assert_eq!(size_of::<Notice>(), 40);
        #[cfg(feature = "tally")]
        {
            let t = w.touched;
            assert_eq!((t.window, t.saved, t.bytes), (3, 0, 3 * 40));
        }
        let mut fx = Effects::new();
        w.take(&Chunks::new(), &mut fx);
        assert_eq!((fx.notices.len(), fx.arena.len(), fx.listened), (3, 0, false));
        assert!(fx.notices.iter().all(|n| n.bytes.is_none()));
        assert!(fx.before.is_empty() && fx.again.is_empty(), "no row before and nothing to read again");
    }

    /// While something listens a notice carries its row's bytes, unless
    /// the record left the row as it was or took it out, and a row's first
    /// notice in the window carries bit 2 and the row as the last take left
    /// it: a found place's saved copy, or no row, a span of length 0, for a
    /// place made in the window. The arena holds exactly those bytes. The
    /// switch waits for the next take, so every notice of one window is of
    /// one kind.
    #[test]
    fn while_something_listens_a_notice_carries_its_rows_bytes() {
        let mut big = Big::new();
        let mut short = place(&mut big, b"s", b"short", v(1));
        let mut long = place(&mut big, b"l", &[7; 120], v(2));
        let mut made = place(&mut big, b"m", b"new", v(3));
        let (c, mut w, mut fx) = (Chunks::new(), Window::new(), Effects::new());
        w.listen(true);
        w.take(&c, &mut fx);
        assert!(!fx.listened && fx.notices.is_empty() && fx.again.is_empty(), "an empty window gives nothing");
        fx.clear();
        // As the apply does: a found place saved before its first edit, a
        // made one marked.
        w.save(&mut short, &big);
        w.save(&mut long, &big);
        w.made(&mut made);
        short.set_value(&mut big, b"Short");
        let (b, same, gone) = (Notice::BEFORE, Notice::SAME, Notice::GONE);
        for (p, row, flags, made) in [
            (&short, 0, 1, false),
            (&long, 1, 1, false),
            (&made, 2, 1, true),
            (&short, 0, 1 | same, false),
            (&long, 1, 2 | gone, false),
        ] {
            assert!(w.notice(p, &big, row, flags, made));
        }
        let got: Vec<_> = w.notices.iter().map(|n| (n.flags, n.bytes)).collect();
        let span = |at, len| Span { at, len };
        let want = [
            (1 | b, Some(span(0, 5))),
            (1 | b, Some(span(10, 120))),
            (1 | b, Some(span(250, 3))),
            (1 | same, None),
            (2 | gone, None),
        ];
        assert_eq!(got, want);
        assert_eq!(w.before, [span(5, 5), span(130, 120), span(253, 0)], "the first notice of each row alone");
        assert_eq!(w.arena.len(), 253, "exactly each changed row's bytes and each first notice's bytes before");
        #[cfg(feature = "tally")]
        assert_eq!(
            (w.touched.window, w.touched.bytes),
            (5, 5 * 40 + (5 + 120 + 3) + 3 * 8 + (5 + 120) + 2 * 32 + (5 + 120)),
            "five notices, their bytes, three spans and bytes before, and the two copies saved"
        );
        w.listen(false);
        w.take(&c, &mut fx);
        assert!(fx.listened, "something listened in the window taken");
        assert_eq!((&fx.arena[..5], &fx.arena[5..10]), (&b"Short"[..], &b"short"[..]));
        assert_eq!((&fx.arena[10..130], &fx.arena[130..250]), (&[7; 120][..], &[7; 120][..]));
        assert_eq!(&fx.arena[250..], b"new");
        assert_eq!((fx.before.len(), fx.again.len()), (3, 0));
        fx.clear();
        assert!(w.notice(&long, &big, 1, 1, false));
        assert_eq!((w.notices[0].bytes, w.arena.len()), (None, 0), "the listener left at the take");
        assert!(w.before.is_empty() && w.notices[0].flags == 1, "no row before while nothing listens");
    }

    /// A place saves one copy a window, as the last take left it: its
    /// version, its presence and its value's bytes, long or inline. A
    /// place made in the open window saves none and was not there; the
    /// next window saves again.
    #[test]
    fn a_place_saves_one_copy_a_window() {
        let mut big = Big::new();
        let mut short = place(&mut big, b"s", b"short", v(1));
        let mut long = place(&mut big, b"l", &[7; 120], v(2));
        let mut made = place(&mut big, b"m", b"new", v(3));
        let mut w = Window::new();
        assert_eq!((w.then(&short), w.then(&long)), (Then::Now, Then::Now));
        w.save(&mut short, &big);
        w.save(&mut long, &big);
        w.made(&mut made);
        short.set_value(&mut big, b"edited");
        short.set_applied(v(4), true);
        w.save(&mut short, &big);
        assert_eq!(w.saved.len(), 2, "the second edit in the window saves nothing");
        let Then::Saved(s) = w.then(&short) else { panic!("a saved copy") };
        assert_eq!((s.version, s.here, w.bytes_of(&s)), (v(1), true, &b"short"[..]));
        let Then::Saved(l) = w.then_by_key(&long) else { panic!("a saved copy") };
        assert_eq!((l.version, w.bytes_of(&l)), (v(2), &[7; 120][..]));
        assert_eq!(w.then(&made), Then::Not);
        #[cfg(feature = "tally")]
        assert_eq!((w.touched.saved, w.touched.bytes), (2, 2 * 32 + 5 + 120), "a copy is 32 bytes and its value's");
        let mut fx = Effects::new();
        w.take(&Chunks::new(), &mut fx);
        assert!(w.saved.is_empty() && w.bytes.is_empty());
        assert_eq!((w.then(&short), w.then(&made)), (Then::Now, Then::Now));
        w.save(&mut short, &big);
        let Then::Saved(s) = w.then(&short) else { panic!("a saved copy") };
        assert_eq!((s.version, w.bytes_of(&s)), (v(4), &b"edited"[..]));
    }
}
