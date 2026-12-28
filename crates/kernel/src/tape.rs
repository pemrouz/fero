//! The tape at Node's door (spec/RECORDER.md 2.1).
//!
//! Every input Node steps on goes on the tape whole, in SHAPES 10.4's
//! form, before Node's code runs (`input-recorder.1`, in `node.rs`). A
//! member frame whose batches the step wrote as journal rows is then put
//! again in its pointer form, in its place ([`Tape::point`];
//! `input-recorder.3`'s third site). After the step the effects are folded
//! into a running FNV-1a 64 digest, and every `every` steps the digest goes
//! on the tape too (event 17), so a replay can name the first input whose
//! effects differ (RECORDER 2.4).
//!
//! The tape is the caller's, not Node's: a panic in Node's code leaves the
//! input on a buffer outside Node (RECORDER 2.5). It is a buffer with no
//! file: the caller copies `buf` from where it last drained.
//!
//! Every event is written with `wire::tape::put_event` and the header with
//! `put_header`, so the kernel has no second writer of the tape's bytes.

use alloc::vec::Vec;

use rule::rule;
use wire::num::{ix64, len64, put_varint, varint_len};
use wire::tape::{put_cut, put_event, put_header, Event, Fnv, Header};

use crate::consensus::{Row, RowBody};
use crate::node::{LogRead, NodeOut};

/// A tape: its bytes, the steps so far and the running digest.
#[derive(Debug)]
pub struct Tape {
    /// The tape's bytes so far: the header, then the events. The caller
    /// copies them out and may clear them.
    pub buf: Vec<u8>,
    /// The steps so far.
    inputs: u64,
    /// Steps between two digest events.
    every: u32,
    /// The running digest of the effects.
    digest: Fnv,
    /// Whether the tape records; [`Tape::off`] does not.
    on: bool,
    /// Where the last frame put on whole, as one event, begins in `buf`
    /// ([`Tape::point`]).
    whole: Option<u64>,
    /// The pointer form's list and frame, kept between steps.
    list: Vec<u8>,
    left: Vec<u8>,
}

impl Tape {
    /// A tape that starts with its header, and puts the digest on after
    /// every `every` steps.
    ///
    /// # Panics
    /// When `every` is 0.
    #[must_use]
    pub fn new(header: &Header, every: u32) -> Tape {
        assert!(every > 0, "kernel: a tape puts its digest on every 1 step or more (spec/RECORDER.md 2.4)");
        let mut buf = Vec::new();
        put_header(&mut buf, header);
        Tape { buf, inputs: 0, every, digest: Fnv::new(), on: true, whole: None, list: Vec::new(), left: Vec::new() }
    }

    /// A tape that records nothing and folds nothing: a step's effects are
    /// the same with it as with a tape (wall 2's test), and RT1 times the
    /// two against each other.
    #[must_use]
    pub fn off() -> Tape {
        Tape {
            buf: Vec::new(),
            inputs: 0,
            every: 1,
            digest: Fnv::new(),
            on: false,
            whole: None,
            list: Vec::new(),
            left: Vec::new(),
        }
    }

    /// The steps recorded so far.
    #[must_use]
    pub const fn inputs(&self) -> u64 {
        self.inputs
    }

    /// The running digest so far.
    #[must_use]
    pub const fn digest(&self) -> u64 {
        self.digest.value()
    }

    /// A clean stop: the digest goes on once more, if a step came since the
    /// last time it went on.
    pub fn stop(&mut self) {
        if self.on && !self.inputs.is_multiple_of(u64::from(self.every)) {
            self.put_digest();
        }
    }

    /// Puts one input's event on the tape.
    pub(crate) fn put(&mut self, e: &Event<'_>) {
        if self.on {
            put_event(&mut self.buf, e);
        }
    }

    /// Puts a frame received on `link` on the tape.
    pub(crate) fn frame(&mut self, link: u32, bytes: &[u8]) {
        if !self.on {
            return;
        }
        // `input-recorder.2`: the frame whole, as one event. Off, its 12
        // header bytes go on as an event of their own, then the rest.
        let first = rule!("input-recorder.2", bytes, off = bytes.get(..12).unwrap_or(bytes));
        self.whole = (first.len() == bytes.len()).then_some(len64(&self.buf));
        put_event(&mut self.buf, &Event::Frame { link, frame: first });
        if let Some(rest) = bytes.get(first.len()..).filter(|r| !r.is_empty()) {
            put_event(&mut self.buf, &Event::Frame { link, frame: rest });
        }
    }

    /// Puts a frame received in part on `link` on the tape (kind 25): the
    /// places of the messages this thread takes, then the frame whole.
    pub(crate) fn part(&mut self, link: u32, list: &[u8], bytes: &[u8]) {
        if !self.on {
            return;
        }
        self.whole = None;
        // `input-recorder.2`, kind 25's site: the list beside the frame
        // whole. Off, the frame goes on as a whole frame's off form does,
        // with no list, so a replay takes every message of it.
        if rule!("input-recorder.2", true, off = false) {
            self.whole = Some(len64(&self.buf));
            put_event(&mut self.buf, &Event::Part { link, list, frame: bytes });
        } else {
            self.frame(link, bytes);
        }
    }

    /// R12's pointer form (SHAPES 10.4, kind 1; spec/SHELL.md 5.1): the
    /// frame `bytes` on member link `link`, put on whole at this step's
    /// start, goes in its pointer form in its place when the step handed
    /// out an entry row for each type 1 entry of its `APPEND`s, of that
    /// group, index, term and batch, in the frame's order, so with rising
    /// chain numbers. A frame with a batch the step did not write stays
    /// whole, so the list names only rows written.
    pub(crate) fn point(&mut self, link: u32, bytes: &[u8], rows: &[Row]) {
        let Some(at) = self.whole.take() else { return };
        if !self.on {
            return;
        }
        let mut list = core::mem::take(&mut self.list);
        list.clear();
        let count = crate::consensus::rows_of_frame(bytes, rows, None, &mut list);
        if count > 0 {
            let mut left = core::mem::take(&mut self.left);
            left.clear();
            wire::tape::leave_out(bytes, &mut left);
            self.buf.truncate(ix64(at));
            put_event(&mut self.buf, &Event::Pointed { link, count, rows: &list, frame: &left });
            self.left = left;
        }
        self.list = list;
    }

    /// Kind 25's pointer form (SHAPES 10.4; spec/SHELL.md 2.15): the frame
    /// `bytes` on member link `link`, taken in part by the places `places`
    /// and put on as kind 25 at this step's start, goes in its pointer form
    /// in its place when the step handed out a row for each type 1 entry of
    /// the `APPEND`s among the messages on its list, as [`Tape::point`]
    /// does for a whole frame. The rows are named by this thread's own
    /// numbers; the batches of the messages not on the list stay in the
    /// frame, unnamed.
    pub(crate) fn point_part(&mut self, link: u32, places: &[u8], bytes: &[u8], rows: &[Row]) {
        let Some(at) = self.whole.take() else { return };
        if !self.on {
            return;
        }
        let mut list = core::mem::take(&mut self.list);
        list.clear();
        let count = crate::consensus::rows_of_frame(bytes, rows, Some(places), &mut list);
        if count > 0 {
            let mut left = core::mem::take(&mut self.left);
            left.clear();
            wire::tape::leave_out_listed(bytes, places, &mut left);
            self.buf.truncate(ix64(at));
            let e = Event::PartPointed { link, list: places, count, rows: &list, frame: &left };
            put_event(&mut self.buf, &e);
            self.left = left;
        }
        self.list = list;
    }

    /// Puts a read of a group's log on the tape (kind 21): where the log
    /// starts, its cut's positions written out, or an entry, its batch by
    /// one pointer into the journal, none for an entry with no batch.
    pub(crate) fn log(&mut self, link: u32, sub: u64, read: &LogRead<'_>) {
        if !self.on {
            return;
        }
        match *read {
            LogRead::From { first, cut } => {
                let mut c = Vec::new();
                put_cut(&mut c, cut);
                put_event(&mut self.buf, &Event::LogFrom { link, sub, first, cut: &c });
            }
            LogRead::Past { index, batch, chain } => {
                let entry = if batch.is_empty() { (0, 0) } else { (chain, 1) };
                let e = Event::Past { link, sub, index, entry: entry.into() };
                // `input-recorder.3`, its second site: a log's entry by
                // reference, the pointer alone. Off, its bytes go whole
                // into the event, after its pointer.
                let whole: &[u8] = rule!("input-recorder.3", &[], off = batch);
                self.put_whole(&e, &[whole]);
            }
        }
    }

    /// Puts `e` on the tape, then `bytes` whole inside it, after its body:
    /// the off form of `input-recorder.3`; with none, `e` alone.
    fn put_whole(&mut self, e: &Event<'_>, bytes: &[&[u8]]) {
        let extra: u64 = bytes.iter().map(|b| len64(b)).sum();
        if extra == 0 {
            put_event(&mut self.buf, e);
            return;
        }
        let mut one = Vec::new();
        put_event(&mut one, e);
        let body = e.body_len();
        self.buf.push(e.kind());
        put_varint(&mut self.buf, body + extra);
        self.buf.extend_from_slice(&one[ix64(1 + u64::from(varint_len(body)))..]);
        for b in bytes {
            self.buf.extend_from_slice(b);
        }
    }

    /// Folds a step's effects into the digest, in RECORDER 2.4's order, and
    /// puts the digest on after every `every` steps. `filled` is the
    /// caller's buffer up to `out.line`, for a take or a read.
    pub(crate) fn seen(&mut self, out: &NodeOut, filled: &[u8]) {
        if !self.on {
            return;
        }
        let d = &mut self.digest;
        // A frame enters as its header, which holds its length and its
        // checksum.
        d.fold_u64(len64(&out.frames));
        for (link, frame) in &out.frames {
            d.fold(&link.to_le_bytes());
            d.fold(frame.get(..12).unwrap_or(frame));
        }
        d.fold_u64(len64(&out.closed));
        for (link, code) in &out.closed {
            d.fold(&link.to_le_bytes());
            d.fold(&[*code]);
        }
        // A batch enters as its length and its last 4 bytes, its checksum.
        d.fold_u64(len64(&out.proposals));
        for (resource, group, batch) in &out.proposals {
            d.fold(resource);
            d.fold(&group.to_le_bytes());
            d.fold_u64(len64(batch));
            d.fold(batch.get(batch.len().saturating_sub(4)..).unwrap_or(batch));
        }
        d.fold_u64(out.line);
        d.fold(&[u8::from(out.wake)]);
        d.fold(filled);
        // The read indexes asked, only when there are any, so a step with
        // none folds what it folded before (server/DESIGN.md 2.13).
        if !out.reads.is_empty() {
            d.fold_u64(len64(&out.reads));
            for (resource, group, point) in &out.reads {
                d.fold(resource);
                d.fold(&group.to_le_bytes());
                d.fold_u64(*point);
            }
        }
        // The rows handed out and whether one needs a
        // flush, only when there are any, as the read indexes.
        if !out.rows.is_empty() {
            d.fold_u64(len64(&out.rows));
            for r in &out.rows {
                d.fold_u64(r.chain);
                d.fold(&r.group.resource);
                d.fold(&r.group.group.to_le_bytes());
                match &r.body {
                    RowBody::Entry { index, term, batch } => {
                        d.fold(&[0]);
                        d.fold_u64(*index);
                        d.fold_u64(*term);
                        d.fold_u64(len64(batch));
                    }
                    RowBody::Cut { from } => {
                        d.fold(&[1]);
                        d.fold_u64(*from);
                    }
                    RowBody::Hard { term, vote, commit } => {
                        d.fold(&[2]);
                        d.fold_u64(*term);
                        d.fold_u64(*vote);
                        d.fold_u64(*commit);
                    }
                }
            }
            d.fold(&[u8::from(out.flush)]);
        }
        // And the read-backs asked, only when there are any.
        if !out.backs.is_empty() {
            d.fold_u64(len64(&out.backs));
            for b in &out.backs {
                d.fold(&b.group.resource);
                d.fold(&b.group.group.to_le_bytes());
                d.fold(&b.voter.to_le_bytes());
                d.fold_u64(b.first);
                d.fold_u64(b.last);
            }
        }
        // The restores asked, only when there are any.
        if !out.restores.is_empty() {
            d.fold_u64(len64(&out.restores));
            for r in &out.restores {
                d.fold(&r.resource);
                d.fold_u64(r.last);
                // Under `Threads::Group` alone, the group it names
                // (spec/SHELL.md 2.15).
                if let Some(g) = r.group {
                    d.fold(&g.to_le_bytes());
                }
            }
        }
        // The store asks, only when there are any (spec/HEAL.md 2.3).
        if !out.stores.is_empty() {
            d.fold_u64(len64(&out.stores));
            for s in &out.stores {
                d.fold_u64(s.resource);
                d.fold(&[s.form]);
                d.fold_u64(len64(s.name.as_bytes()));
                d.fold(s.name.as_bytes());
                d.fold(&s.id);
            }
        }
        self.inputs += 1;
        if self.inputs.is_multiple_of(u64::from(self.every)) {
            self.put_digest();
        }
    }

    /// Puts the digest so far on the tape (event 17).
    fn put_digest(&mut self) {
        put_event(&mut self.buf, &Event::Digest { inputs: self.inputs, digest: self.digest.value() });
    }
}
