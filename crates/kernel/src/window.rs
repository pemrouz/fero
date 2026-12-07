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
use crate::effect::{Effects, Notice, Span};
use crate::place::Place;
#[cfg(feature = "tally")]
use crate::tally::{size, Touched};

/// A place as the last take left it: its applied version and presence,
/// and where its value's bytes are in the window's saved bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    pub(crate) version: Version,
    pub(crate) here: bool,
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
    /// Whether something listens in the open window.
    listening: bool,
    /// The switch `Listen` asked for, which the next take makes.
    next: Option<bool>,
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
            listening: false,
            next: None,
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
        cap(&self.notices) + cap(&self.arena) + cap(&self.saved) + cap(&self.bytes)
    }

    /// Saves `p` as the last take left it, before the open window's first
    /// edit of it, and marks it. A place the open window already edited, or
    /// made, is marked already and saves nothing.
    ///
    /// Inlined by hint since stage M's review: M2's code made the compiler
    /// stop inlining it on its own (the kernel's design 6).
    #[inline]
    pub(crate) fn save(&mut self, p: &mut Place, big: &Big) {
        if p.mark() == self.number {
            return;
        }
        let at = len32(&self.bytes).expect("row-store.3: a window's saved bytes are under 4 GiB");
        p.copy_value(big, &mut self.bytes);
        let value = Span { at, len: p.value_len() };
        let k = len32(&self.saved).expect("row-store.3: a window saves fewer copies than a region has places");
        self.saved.push(Saved { version: p.applied(), here: p.here_applied(), value });
        p.set_mark(self.number, Some(k));
        touch!(self, saved, size::<Saved>() + u64::from(value.len));
    }

    /// Marks `p`, made in the open window: as of the last take it was not
    /// there.
    pub(crate) fn made(&self, p: &mut Place) {
        p.set_mark(self.number, None);
    }

    /// The notice of a record that moved `p`'s version, `row` its number
    /// and `flags` SHAPES 10.6's. While something listens it carries the
    /// row's bytes, unless bit 3 or bit 5 is set. Gives whether it made
    /// one.
    ///
    /// Inlined by hint since stage M's review: M2's code made the compiler
    /// stop inlining it on its own (the kernel's design 6).
    #[inline]
    pub(crate) fn notice(&mut self, p: &Place, big: &Big, row: u32, flags: u8) -> bool {
        let version = p.applied();
        if !self.listening {
            self.notices.push(Notice { flags, row, version, bytes: None });
            touch!(self, window, size::<Notice>());
            return true;
        }
        let before = self.notices.len();
        // A notice while something listens, with the row's bytes when the
        // record changed the row and left it there. Off, no notice is made
        // while something listens (the leader-path page's plant M7, in the
        // kernel's form, DESIGN 4.1).
        rule!("row-store.4", {
            let bytes = (flags & (Notice::SAME | Notice::GONE) == 0).then(|| {
                let at = len32(&self.arena).expect("row-store.4: a window's bytes are under 4 GiB");
                p.copy_value(big, &mut self.arena);
                Span { at, len: p.value_len() }
            });
            self.notices.push(Notice { flags, row, version, bytes });
            touch!(self, window, size::<Notice>() + bytes.map_or(0, |b| u64::from(b.len)));
        });
        self.notices.len() > before
    }

    /// E13: the take. Hands the open window's notices and their bytes to
    /// `fx` by swap, says whether something listened in it, makes the
    /// switch `Listen` asked for, frees the window's saved copies and opens
    /// the next window.
    pub(crate) fn take(&mut self, fx: &mut Effects) {
        core::mem::swap(&mut self.notices, &mut fx.notices);
        core::mem::swap(&mut self.arena, &mut fx.arena);
        self.notices.clear();
        self.arena.clear();
        fx.listened = self.listening;
        if let Some(on) = self.next.take() {
            self.listening = on;
        }
        self.saved.clear();
        self.bytes.clear();
        self.number += 1;
    }

    /// E13: a listener comes or goes, from the next take.
    pub(crate) fn listen(&mut self, on: bool) {
        self.next = Some(on);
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
            assert!(w.notice(&p, &big, row, flags));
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
        w.take(&mut fx);
        assert_eq!((fx.notices.len(), fx.arena.len(), fx.listened), (3, 0, false));
        assert!(fx.notices.iter().all(|n| n.bytes.is_none()));
    }

    /// While something listens a notice carries its row's bytes, unless
    /// the record left the row as it was or took it out; the arena holds
    /// exactly each changed row's bytes. The switch waits for the next
    /// take, so every notice of one window is of one kind.
    #[test]
    fn while_something_listens_a_notice_carries_its_rows_bytes() {
        let mut big = Big::new();
        let short = place(&mut big, b"s", b"short", v(1));
        let long = place(&mut big, b"l", &[7; 120], v(2));
        let mut w = Window::new();
        let mut fx = Effects::new();
        w.listen(true);
        assert!(w.notice(&short, &big, 0, 1));
        assert_eq!(w.notices[0].bytes, None, "the switch waits for the take");
        w.take(&mut fx);
        assert!(!fx.listened);
        fx.clear();
        for (p, row, flags) in
            [(&short, 0, 1), (&long, 1, 1), (&short, 0, 1 | Notice::SAME), (&long, 1, 2 | Notice::GONE)]
        {
            assert!(w.notice(p, &big, row, flags));
        }
        let spans: Vec<_> = w.notices.iter().map(|n| n.bytes).collect();
        assert_eq!(spans, [Some(Span { at: 0, len: 5 }), Some(Span { at: 5, len: 120 }), None, None]);
        assert_eq!(w.arena.len(), 125, "exactly each changed row's bytes");
        #[cfg(feature = "tally")]
        assert_eq!((w.touched.window, w.touched.bytes), (5, 5 * 40 + 125));
        w.listen(false);
        w.take(&mut fx);
        assert!(fx.listened, "something listened in the window taken");
        assert_eq!(&fx.arena[..5], b"short");
        assert_eq!(&fx.arena[5..], &[7; 120][..]);
        fx.clear();
        assert!(w.notice(&long, &big, 1, 1));
        assert_eq!((w.notices[0].bytes, w.arena.len()), (None, 0), "the listener left at the take");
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
        w.take(&mut fx);
        assert!(w.saved.is_empty() && w.bytes.is_empty());
        assert_eq!((w.then(&short), w.then(&made)), (Then::Now, Then::Now));
        w.save(&mut short, &big);
        let Then::Saved(s) = w.then(&short) else { panic!("a saved copy") };
        assert_eq!((s.version, w.bytes_of(&s)), (v(4), &b"edited"[..]));
    }
}
