//! The tape at Node's door (spec/RECORDER.md 2.1).
//!
//! Every input Node steps on goes on the tape in SHAPES 10.4's form,
//! before Node's code runs (`input-recorder.1`, in `node.rs`). A member
//! frame whose batches the step wrote as journal rows is then put again in
//! its pointer form, in its place ([`Tape::point`]; `input-recorder.3`'s
//! third site). After the step the effects are folded into a running FNV-1a
//! 64 digest, and every `every` steps the digest goes on the tape too (event
//! 17), so a replay can name the first input whose effects differ (RECORDER
//! 2.4).
//!
//! The tape is the caller's, not Node's: a panic in Node's code leaves the
//! input on a buffer outside Node (RECORDER 2.5). It is a buffer with no
//! file: the caller copies `buf` from where it last drained.
//!
//! Every event is written with `wire::tape`'s `put_event`, or `put_part`
//! for a frame taken in part, and the header with `put_header`, so the
//! kernel has no second writer of the tape's bytes.

use alloc::vec::Vec;

use rule::rule;
use wire::num::{ix64, len64, put_varint, varint_len};
use wire::rows::Conf;
use wire::tape::{put_cut, put_event, put_header, Event, Fnv, Header};

use crate::consensus::{Fill, Row, RowBody};
use crate::node::{LogRead, NodeIn, NodeOut};
use crate::saves::Save;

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
    /// Where the last input's event begins in `buf`, when one event holds
    /// it ([`Tape::point`]).
    last: Option<u64>,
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
        Tape { buf, inputs: 0, every, digest: Fnv::new(), on: true, last: None, list: Vec::new(), left: Vec::new() }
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
            last: None,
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

    /// Puts an input on the tape.
    pub(crate) fn record(&mut self, input: &NodeIn<'_>) {
        self.last = Some(len64(&self.buf));
        match input {
            NodeIn::LinkUp { link, hello } => self.put(&Event::LinkUp { link: *link, hello }),
            NodeIn::LinkDown { link } => self.put(&Event::LinkDown { link: *link }),
            NodeIn::Frame { link, bytes } => self.frame(*link, bytes),
            NodeIn::Sent { link, count } => self.put(&Event::Sent { link: *link, count: *count }),
            NodeIn::Tick { steady_ns, wall_ms } => self.put(&Event::Tick { steady_ns: *steady_ns, wall_ms: *wall_ms }),
            NodeIn::Durable { chain } => self.put(&Event::Fsync { durable: *chain }),
            &NodeIn::Free { free, written, reserve, threads, room } => {
                self.put(&Event::Free { free, written, reserve, threads, room });
            }
            NodeIn::Boot { group, first, last, end, .. } => {
                self.put(&Event::Boot { group: *group, first: *first, last: *last, end: *end });
            }
            &NodeIn::Store { resource, form, id } => self.put(&Event::Store { resource, form, id }),
            NodeIn::Back { group, rows } => {
                let mut list = Vec::new();
                wire::tape::put_chains(&mut list, rows.iter().map(|r| r.chain));
                let first = rows.first().and_then(Row::entry).map_or(0, |e| e.0);
                self.put(&Event::Back { group: *group, first, count: len64(rows), rows: &list });
            }
            &NodeIn::Save { group, begins } => self.put(&Event::Save { group, begins }),
            &NodeIn::Load { group, file, part, at, bytes } => {
                self.put(&Event::Load { group, file, part, at, len: len64(bytes) });
            }
            &NodeIn::Saved { group, index, term } => self.put(&Event::Saved { group, index, term }),
            // `input-recorder.6`: a call over the line is recorded like a
            // frame. Off, it is not recorded.
            NodeIn::Line(call) => rule!("input-recorder.6", {
                self.put(&call.event());
            }),
            NodeIn::Log { link, sub, read } => self.log(*link, *sub, read),
            NodeIn::Hand(h) => self.put(&Event::Hand(*h)),
            // And the front's record of one, under a thread a group (its parts
            // are the arm above, on the threads it reached).
            NodeIn::Called { call, input, threads } => rule!("input-recorder.6", {
                self.put(&Event::Called { call: *call, input, threads });
            }),
            NodeIn::Part { link, list, bytes } => self.part(*link, list, bytes),
            &NodeIn::Taken { link, list, of, part } => self.put(&Event::Part { link, list, of, part }),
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
        put_event(&mut self.buf, &Event::Frame { link, frame: first });
        if let Some(rest) = bytes.get(first.len()..).filter(|r| !r.is_empty()) {
            self.last = None;
            put_event(&mut self.buf, &Event::Frame { link, frame: rest });
        }
    }

    /// Puts a frame received in part on `link` on the tape (kind 25): the
    /// places of the messages this thread takes, then the frame's header and
    /// those messages, copied straight from the frame. `bytes` is a frame
    /// that read whole, so its messages walk.
    pub(crate) fn part(&mut self, link: u32, list: &[u8], bytes: &[u8]) {
        if !self.on {
            return;
        }
        // `input-recorder.2`, kind 25's site: the messages taken, each
        // whole, beside their list. Off, the frame goes on as a whole
        // frame's off form does, with no list, so a replay takes every
        // message of it.
        if rule!("input-recorder.2", true, off = false) {
            assert!(
                wire::tape::put_part(&mut self.buf, link, list, bytes),
                "kernel: a frame in part with a place past its messages is the caller's fault (SHAPES 10.4, kind 25)"
            );
        } else {
            self.frame(link, bytes);
        }
    }

    /// R12's pointer form (SHAPES 10.4, kinds 1 and 25; spec/SHELL.md 3.3):
    /// the member frame put on at this step's start, or its part with the
    /// places `places`, goes in its pointer form in its place when the step
    /// handed out an entry row for each type 1 entry of its `APPEND`s, of
    /// that group, index, term and batch, in the frame's order, so with
    /// rising numbers. One with a batch the step did not write stays as it
    /// is, so the list names only rows written.
    pub(crate) fn point(&mut self, places: &[u8], rows: &[Row]) {
        let Some(at) = self.last.take() else { return };
        // Read off the tape, a part handed whole or already cut is the same.
        let (link, of, frame) = match wire::Reader::new(&self.buf[ix64(at)..]).tape_event() {
            Ok(Event::Frame { link, frame }) => (link, None, frame),
            Ok(Event::Part { link, of, part, .. }) => (link, Some(of), part),
            _ => return,
        };
        self.list.clear();
        let count = crate::consensus::rows_of_frame(frame, rows, &mut self.list);
        if count == 0 {
            return;
        }
        self.left.clear();
        wire::tape::leave_out(frame, &mut self.left);
        self.buf.truncate(ix64(at));
        let (rows, left) = (&self.list[..], &self.left[..]);
        let e = match of {
            None => Event::Pointed { link, count, rows, frame: left },
            Some(of) => Event::PartPointed { link, list: places, of, count, rows, part: left },
        };
        put_event(&mut self.buf, &e);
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
        // What a save's step gave, only when it is one.
        if let Some(save) = &out.save {
            fold_save(d, save);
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
                    RowBody::Member { index, term, change } => {
                        // A simple change folds as it always did; a joint
                        // one, or Raft's leave, by its own first byte, the
                        // count of its changes, then each peer.
                        let (first, code, peers): (u8, u8, &[u64]) = match change {
                            Conf::Simple(m) => (3, m.change.code(), core::slice::from_ref(&m.peer)),
                            Conf::Enter(two) => (4, 2, two),
                            Conf::Leave => (4, 0, &[]),
                        };
                        d.fold(&[first, code]);
                        d.fold_u64(*index);
                        d.fold_u64(*term);
                        for &p in peers {
                            d.fold_u64(p);
                        }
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
        // What is done with saved rows, only when any is.
        if !out.fills.is_empty() {
            d.fold_u64(len64(&out.fills));
            for f in &out.fills {
                let (code, group, n) = match f {
                    Fill::Send { link, head } => (0, head.group, [u64::from(*link), head.term, 0]),
                    Fill::Drop { group } => (1, *group, [0; 3]),
                    Fill::Take { group, index, hard } => (2, *group, [*index, hard.0, hard.1]),
                };
                d.fold(&[code]);
                d.fold(&group.resource);
                d.fold(&group.group.to_le_bytes());
                n.iter().for_each(|&n| d.fold_u64(n));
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
        // The looks asked, only when there are any.
        if !out.looks.is_empty() {
            d.fold_u64(len64(&out.looks));
            for g in &out.looks {
                d.fold(&g.resource);
                d.fold(&g.group.to_le_bytes());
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

/// Folds what a save's step gave (RECORDER 2.4): of a piece, each row by
/// its version and lengths, since its bytes are the group's.
fn fold_save(d: &mut Fnv, save: &Save) {
    match save {
        Save::Waits => d.fold(&[0]),
        Save::Gone => d.fold(&[1]),
        Save::Head(h) => {
            d.fold(&[2]);
            for n in [h.index, h.term, h.hard.0, h.hard.1, h.config.at, len64(&h.cursor)] {
                d.fold_u64(n);
            }
        }
        Save::Rows(p) => {
            d.fold(&[3]);
            d.fold_u64(u64::from(p.len()));
            for (r, _) in p.rows() {
                d.fold_u64(r.version.seq());
                d.fold_u64(len64(r.key) + len64(r.bytes));
            }
        }
        Save::Tables(t) => {
            d.fold(&[4]);
            for n in t.counts() {
                d.fold_u64(n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use wire::rows::{Change, MemberChange};
    use wire::tape::Group;

    /// A simple change's row folds as it always did: 3, its code, its index,
    /// term and peer; a joint change's and Raft's leave by 4, the count of
    /// their changes, the index and term, then each peer. FNV-1a 64 written
    /// here apart from `wire`'s, over the bytes the step's effects make.
    #[test]
    fn config_rows_fold_by_their_kind() {
        let group = Group { resource: [7; 16], group: 1 };
        let row = |chain, index, change| Row { chain, group, body: RowBody::Member { index, term: 2, change } };
        let simple = Conf::Simple(MemberChange { change: Change::Voter, peer: 5 });
        let rows = vec![row(1, 8, simple), row(2, 9, Conf::Enter([5, 6])), row(3, 10, Conf::Leave)];
        let mut tape = Tape::new(&Header { epoch: 1, member: [0; 16] }, 1 << 20);
        tape.seen(&NodeOut { rows, ..NodeOut::default() }, &[]);
        let mut want: Vec<u8> = [0u64, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        want.extend_from_slice(&[0]);
        want.extend_from_slice(&3u64.to_le_bytes());
        for (chain, index, head, peers) in
            [(1u64, 8u64, [3, Change::Voter.code()], &[5u64][..]), (2, 9, [4, 2], &[5, 6]), (3, 10, [4, 0], &[])]
        {
            want.extend_from_slice(&chain.to_le_bytes());
            want.extend_from_slice(&[7; 16]);
            want.extend_from_slice(&1u16.to_le_bytes());
            want.extend_from_slice(&head);
            want.extend_from_slice(&index.to_le_bytes());
            want.extend_from_slice(&2u64.to_le_bytes());
            for p in peers {
                want.extend_from_slice(&p.to_le_bytes());
            }
        }
        want.push(0);
        let fnv = want.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        assert_eq!(tape.digest(), fnv);
    }
}
