//! N-flow (server/DESIGN.md 2.11): subscriptions through Node.
//!
//! - A client's `SUB` before the fold is loaded ends `retry`, then gets its
//!   picture or its `DELTA`s, in frames of their own after Node's own
//!   answers' (spec/SURFACE.md 5.19 pick 3); a
//!   partition's picture and a one-time read; a link down, a queue past its
//!   cap closing its link `backpressure`, and `Sent` giving `flow` its share;
//!   a local reader's batches as kind 1 items and its end as kind 11, each
//!   batch though the ring dropped it; a reader below the ring fed the log;
//!   and a call 3 on a local link other than 0, the caller's fault.
//! - The glue between Node and `flow`: `Sent` over frames and steps, two
//!   links' frames in one seal, `Loaded`'s slots, sequences and moment, a
//!   group with nothing committed, an `expired` item's places, group 1's
//!   items and picture, the feeds at an `END`, a `SUB`, a close, a second
//!   `NeedLog` and a later `LogFrom`, Node's own close, the cap between
//!   Node's bytes and `flow`'s, the take's order and wake with local items,
//!   call 3's two faults of form, and a leader's applied bytes that `flow`
//!   cannot read.

use super::*;

/// What a subscriber's link got: each message of a frame Node sent on it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum F {
    /// Node's own answer.
    Answer,
    /// A picture's part: its sub number, its rows' first steps, whether
    /// it is the last part.
    Snap { sub: u64, rows: Vec<String>, last: bool },
    /// A `DELTA`: its sub number, and each record's sequence.
    Delta { sub: u64, seqs: Vec<u64> },
    /// An `END`: its sub number and its code.
    End { sub: u64, code: u8 },
}

/// Two partitions whose slots fall in group 0's half.
pub(super) fn parts0() -> (String, String) {
    let mut p = (b'a'..=b'z').map(|c| String::from(char::from(c))).filter(|p| slot(p) < 2048);
    (p.next().unwrap(), p.next().unwrap())
}

/// A `SUB` message: `sub`, of `resource`, the selector, the mode, group
/// `g`, a cursor of `(slot, sequence)`, and a partition's key.
pub(super) fn sub_msg(
    sub: u64,
    resource: [u8; 16],
    selector: u8,
    mode: u8,
    g: u16,
    cursor: &[(u16, u64)],
    key: Option<&str>,
) -> Vec<u8> {
    let cursor: Vec<(u16, Version)> = cursor.iter().map(|&(s, q)| (s, Version::new(0, q).unwrap())).collect();
    let step = key.map(|k| [Step::Text(k)]);
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, sub, &resource, selector, mode, g, &cursor, step.as_ref().map(|s| &s[..])).unwrap();
    m
}

/// A whole resource's `SUB` in state mode, from now, of group `g`.
pub(super) fn whole(sub: u64, g: u16) -> Vec<u8> {
    sub_msg(sub, id(), wire::flow::WHOLE, wire::flow::STATE, g, &[], None)
}

/// As [`whole`], from the entry at `index` on.
fn whole_from(sub: u64, g: u16, index: u64) -> Vec<u8> {
    let mut m = Vec::new();
    let at = wire::cursor::Place { at: Version::new(0, index).unwrap(), count: 0 };
    wire::flow::put_whole(&mut m, sub, &id(), g, at).unwrap();
    m
}

/// A local reader's `SUB`: log mode, the whole resource, group 0.
pub(super) fn reader(sub: u64, cursor: &[(u16, u64)]) -> Vec<u8> {
    sub_msg(sub, id(), wire::flow::WHOLE, wire::flow::LOG, 0, cursor, None)
}

/// A subscriber's `END`.
pub(super) fn end_msg(sub: u64) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_end(&mut m, sub, code::END, None, None).unwrap();
    m
}

impl T {
    /// A Node with `dials`, `NAME` open as resource 1.
    pub(super) fn dialed(dials: Dials) -> T {
        T::dialed_as(dials, IN_GROUPS)
    }

    /// The same, `NAME` opened with `options`.
    pub(super) fn dialed_as(dials: Dials, options: &[u8]) -> T {
        let mut t = T::made(&NodeOpts { dials, ..OPTS });
        assert_eq!(t.open_as(NAME, options), 1);
        t
    }

    /// `NAME`, its rows written and marked durable, closed and opened
    /// again in this life, as resource 2: its copies wait for the restore
    /// the open asked of the journal, so neither group's fold is loaded
    /// (spec/SHELL.md 2.6). This is the one way a group's fold is
    /// not loaded: an open with no restore holds both groups, applied at
    /// 0, in its step.
    fn reopen(&mut self) {
        self.durable();
        self.step(NodeIn::Line(LineCall::Close { resource: 1 }));
        assert_eq!(self.open(NAME), 2);
        assert_eq!(self.out.restores.len(), 1);
    }

    /// `NAME` led and its items taken, then reopened ([`T::reopen`]).
    pub(super) fn reopened() -> T {
        let mut t = T::cluster();
        t.gain(0, 1);
        t.take(1 << 16);
        t.reopen();
        t
    }

    /// The journal's answer to the restore the last open asked: every row
    /// handed out, in one piece.
    pub(super) fn restore(&mut self) {
        let rows: Vec<Row> = self.peers.journal.values().cloned().collect();
        let (first, last) = (rows[0].chain, rows[rows.len() - 1].chain);
        let group = tape::Group { group: 0, ..rows[0].group };
        self.step(NodeIn::Boot { group, first, last, end: Ends::Last, rows: &rows });
    }

    /// Client link `link`'s write `n` to `[p, "r"]` of group 0, which this
    /// copy leads, committed and applied: its batch.
    pub(super) fn commit(&mut self, link: u32, p: &str, n: u64) -> Vec<u8> {
        self.commit_at(link, p, n)
    }

    /// As [`T::commit`], the write number `number` in its stream.
    fn commit_at(&mut self, link: u32, p: &str, number: u64) -> Vec<u8> {
        self.commit_w(link, &W { part: p.into(), ..w(number, 0, number).plain() })
    }

    /// As [`T::commit`], the write `w`, in the group its partition's slot
    /// names, which this copy leads.
    fn commit_w(&mut self, link: u32, w: &W) -> Vec<u8> {
        let g = u16::from(slot(&w.part) >= 2048);
        assert_eq!(self.frame(link, &framed(&w.bytes(), 1)), []);
        let batch = self.proposed().remove(0).1;
        self.ack(T::key(g));
        batch
    }

    /// Call 3 on local link 0.
    pub(super) fn call3(&mut self, message: &[u8]) {
        self.step(NodeIn::Line(LineCall::Sub { link: 0, message }));
        assert_eq!(self.out.line, 0);
    }

    /// A read of the log for local reader `sub`.
    fn log(&mut self, sub: u64, read: LogRead<'_>) {
        self.step(NodeIn::Log { link: 0, sub, read });
    }

    /// The last step's frames on `link`, each its messages read, each
    /// frame read whole: its checksum over `flow`'s shared parts in place,
    /// and version 1.
    fn flows(&self, link: u32) -> Vec<Vec<F>> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (l, f) in &self.out.frames {
            if *l != link {
                continue;
            }
            let read = frame::read(f, frame::CAP).unwrap();
            assert_eq!(read.head.version, 1, "every frame carries version 1");
            let mut got = Vec::new();
            for m in read.messages() {
                got.push(match m.verb {
                    ANSWER => F::Answer,
                    SNAP => {
                        let s = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                        let rows = s
                            .rows
                            .map(|r| match r.key.into_iter().next().unwrap() {
                                Step::Text(t) => t.to_string(),
                                s => panic!("a row key's first step {s:?}"),
                            })
                            .collect();
                        F::Snap { sub: s.sub, rows, last: s.last }
                    }
                    DELTA => {
                        let d = wire::flow::delta(m.flags, m.body, &mut keys).unwrap();
                        F::Delta { sub: d.sub, seqs: d.runs.flat_map(|r| r.records()).map(|r| r.seq).collect() }
                    }
                    END => {
                        let e = wire::flow::end(m.flags, m.body).unwrap();
                        F::End { sub: e.sub, code: e.code }
                    }
                    v => panic!("Node sent verb {v:#x}"),
                });
            }
            out.push(got);
        }
        out
    }

    /// A take's local items: each kind 1 item's sub number and batch, and
    /// each kind 11 item's sub number and `END` code.
    pub(super) fn local(&mut self) -> Vec<(u8, u64, Vec<u8>)> {
        items(&self.take(1 << 20))
            .into_iter()
            .filter(|i| i.0 == 1 || i.0 == 11)
            .map(|(kind, body)| {
                let mut r = wire::num::Reader::new(&body);
                let sub = r.varint().unwrap();
                let rest = r.rest();
                if kind == 1 {
                    assert_eq!(rest[..18], group_bytes(0), "a batch's group");
                    (1, sub, rest[18..].to_vec())
                } else {
                    let e = wire::flow::end(0, rest).unwrap();
                    assert_eq!(e.sub, sub);
                    (11, sub, vec![e.code])
                }
            })
            .collect()
    }

    fn feeds(&self) -> Vec<Feed> {
        self.node.feeds().copied().collect()
    }

    /// The kinds of a take's items, in order.
    fn kinds(&mut self) -> Vec<u8> {
        items(&self.take(1 << 20)).into_iter().map(|i| i.0).collect()
    }
}

/// N17 (`subscribe.4`'s Node half): a client's `SUB` before the group has
/// applied what was committed at the open ends `retry` (a
/// reopen's before its restore); then a picture, then each batch as a
/// `DELTA` whose shared records sit in place under the frame's checksum,
/// in a frame of its own after Node's own answer's; an `END` stops them; a
/// resource not open ends `retry`.
#[test]
fn n_flow_a_sub_waits_for_the_fold_then_gets_its_picture_and_its_deltas() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.reopen();
    t.client(3);
    let p = part(0);
    // Before the restore, the fold is not loaded. Off (N17), its picture
    // goes.
    t.frame(3, &framed(&whole(1, 0), 1));
    assert_eq!(t.flows(3), [vec![F::End { sub: 1, code: RETRY }]], "a SUB before the fold is loaded ends retry");
    t.restore();
    t.gain(0, 2);
    t.commit(3, &p, 1);
    t.commit(3, &p, 2);
    // A hint and a `SUB` from sequence 1's entry in one frame: the hint's answer,
    // then the batch at sequence 2 out of the ring, in a frame of its own.
    let mut both = hint(10).bytes();
    both.extend(whole_from(2, 0, 3));
    t.frame(3, &framed(&both, 1));
    assert_eq!(t.flows(3), [vec![F::Answer], vec![F::Delta { sub: 2, seqs: vec![2] }]]);
    // Each later batch, at its apply, in a frame after the write's
    // answer's: the commit and the apply come in one step.
    t.commit(3, &p, 3);
    assert_eq!(t.flows(3), [vec![F::Answer], vec![F::Delta { sub: 2, seqs: vec![3] }]]);
    // From now: a picture of the one row, in one part.
    t.frame(3, &framed(&whole(4, 0), 1));
    assert_eq!(t.flows(3), [vec![F::Snap { sub: 4, rows: vec![p.clone()], last: true }]]);
    // An `END` stops them.
    t.frame(3, &framed(&[end_msg(2), end_msg(4)].concat(), 1));
    t.commit(3, &p, 4);
    assert_eq!(t.flows(3), [vec![F::Answer]], "the write's answer alone");
    // A resource not open, and a group past the resource's two.
    // Group 1 is loaded, so a group 2 `SUB` sent to group 1 would get a
    // picture, not `retry`.
    let other = sub_msg(5, [5; 16], wire::flow::WHOLE, wire::flow::STATE, 0, &[], None);
    t.frame(3, &framed(&[other, whole(6, 2)].concat(), 1));
    assert_eq!(t.flows(3), [vec![F::End { sub: 6, code: RETRY }]]);
    let word = t.store_says(false, |t| t.flows(3));
    assert_eq!(word, [vec![F::End { sub: 5, code: RETRY }]], "not dropped, by the store's word");
    t.done();
}

/// A partition's picture holds its partition's rows alone; a one-time
/// read ends `ended` after its picture.
#[test]
fn n_flow_a_partition_s_picture_and_a_one_time_read() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let (p, q) = parts0();
    t.commit(3, &p, 1);
    // A stream's numbers are a slot's: `q`'s write is the first of its own.
    t.commit_w(3, &W { part: q.clone(), stream: 7, ..w(2, 0, 1).plain() });
    let a = sub_msg(1, id(), wire::flow::PARTITION, wire::flow::STATE, 0, &[], Some(&p));
    t.frame(3, &framed(&a, 1));
    assert_eq!(t.flows(3), [vec![F::Snap { sub: 1, rows: vec![p.clone()], last: true }]]);
    let b = sub_msg(2, id(), wire::flow::ONE_READ, wire::flow::STATE, 0, &[], Some(&q));
    t.frame(3, &framed(&b, 1));
    assert_eq!(
        t.flows(3),
        [vec![F::Snap { sub: 2, rows: vec![q.clone()], last: true }, F::End { sub: 2, code: code::END }]]
    );
    t.done();
}

/// A link down drops its subscriptions; a queue past its cap closes its
/// link `backpressure` after the frame of its `END` (`subscribe.31`'s Node
/// half, with no switch); `Sent` gives `flow` its share of the bytes alone.
#[test]
fn n_flow_links_down_closes_and_bytes_sent() {
    let mut t = T::cluster();
    t.client(4);
    t.frame(4, &framed(&whole(1, 1), 1));
    let four = LinkId { no: 4, local: false };
    assert!(t.node.flow().has(four, 1));
    t.step(NodeIn::LinkDown { link: 4 });
    assert!(!t.node.flow().has(four, 1), "a link down drops its subscriptions");
    // The picture of group 1, empty, is 16 bytes: past a queue cap of 8.
    let mut t = T::dialed(Dials { queue_cap: 8, ..DIALS });
    t.client(3);
    let closed = t.frame(3, &framed(&whole(1, 1), 1));
    assert_eq!(t.flows(3), [vec![F::End { sub: 1, code: code::BACKPRESSURE }]]);
    assert_eq!(closed, [(3, code::BACKPRESSURE)], "flow's Close closes the link backpressure");
    assert!(!t.was_up(3));
    // A hint and a `SUB` in one frame: the answer's frame and the
    // picture's header are Node's, the picture `flow`'s.
    let mut t = T::cluster();
    t.client(3);
    t.frame(3, &framed(&[hint(10).bytes(), whole(1, 1)].concat(), 1));
    assert_eq!(t.out.frames.len(), 2);
    let size = |k: usize| u64::try_from(t.out.frames[k].1.len()).unwrap();
    let (ours, len) = (size(0) + u64::from(frame::HEAD), size(0) + size(1));
    let three = LinkId { no: 3, local: false };
    let theirs = t.node.flow().waiting(three);
    assert_eq!(ours + theirs, len, "{ours} of Node's, {theirs} of flow's");
    assert!(theirs == 16 && ours > 24, "{ours} of Node's, {theirs} of flow's");
    t.step(NodeIn::Sent { link: 3, count: ours - 1 });
    assert_eq!(t.node.flow().waiting(three), theirs);
    t.step(NodeIn::Sent { link: 3, count: 6 });
    assert_eq!(t.node.flow().waiting(three), theirs - 5);
    t.step(NodeIn::Sent { link: 3, count: len });
    assert_eq!(t.node.flow().waiting(three), 0, "a count past what was handed is passed over");
    t.done();
}

/// A local reader (call 3): from now, each later batch as a kind 1 item,
/// whole and in order, none for Raft's own empty entry; before the fold
/// is loaded (a reopen's, before its restore), `retry` as a kind 11 item;
/// an `END` stops them; a call 3 that does not read panics after its
/// record.
#[test]
fn n_flow_a_local_reader_gets_each_batch_as_a_kind_1_item() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.reopen();
    t.client(3);
    let p = part(0);
    t.call3(&reader(3, &[]));
    assert_eq!(t.local(), [(11, 3, vec![RETRY])]);
    t.restore();
    t.gain(0, 2);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    let b2 = t.commit(3, &p, 2);
    // Raft's own entry, empty, at a gain in a later term.
    t.lose(0);
    t.gain(0, 4);
    let b4 = t.commit_at(3, &p, 3);
    assert_eq!(t.local(), [(1, 3, b2), (1, 3, b4)]);
    t.call3(&end_msg(3));
    t.commit_at(3, &p, 4);
    assert_eq!(t.local(), []);
    // A body cut short, its length right: the caller's fault.
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 0, message: &[0x30, 0, 1, 0, 0, 0, 0x80] }));
    assert!(said.contains("call 3 whose message does not read"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 0, message: &[0x30, 0, 1, 0, 0, 0, 0x80] });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    t.done();
}

/// A call 3 that names a link other than local link 0 is the caller's
/// fault, a panic after its record, before `flow` takes it: items of kinds
/// 1 and 11 name no link, so a second local link's could not be told
/// apart (server/DESIGN.md 2.11).
#[test]
fn n_flow_a_call_3_on_another_local_link_panics_after_its_record() {
    let mut t = T::cluster();
    let m = reader(3, &[]);
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 1, message: &m }));
    assert!(said.contains("not local link 0"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 1, message: &m });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    assert!(!t.node.flow().has(LinkId { no: 1, local: true }, 3), "flow never took it");
    t.done();
}

/// The same for a local `END`: a call 3 on local link 1 is the caller's
/// fault whatever its message, so an `END` there never reaches `flow`.
#[test]
fn n_flow_a_call_3_end_on_another_local_link_panics_after_its_record() {
    let mut t = T::cluster();
    let m = end_msg(3);
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 1, message: &m }));
    assert!(said.contains("not local link 0"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 1, message: &m });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    t.done();
}

/// N18 (`subscribe.6`'s Node half): a reader gets every batch, though a
/// ring of one batch drops each before the take. The reader is its group's
/// first member, so `flow`'s own half of the id, off in the same copy,
/// skips the second reader, not it.
#[test]
fn n_flow_a_reader_gets_every_batch_though_the_ring_drops_it() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    t.call3(&reader(4, &[]));
    let batches: Vec<Vec<u8>> = (2..5).map(|n| t.commit(3, &p, n)).collect();
    assert_eq!(t.node.flow().ring(GroupNo { res: 1, group: 0 }).0, 1, "the ring holds one batch");
    let got: Vec<Vec<u8>> = t.local().into_iter().filter(|i| i.1 == 3).map(|i| i.2).collect();
    assert_eq!(got, batches, "the first member gets every batch");
    t.done();
}

/// A reader below the ring is fed the log: `Node::feeds()` says what to
/// give, `LogFrom` then each `Past`; its batches come up as kind 1 items,
/// then it joins the ring. A log cut past its place ends it `expired`, a
/// `Past` past the next index `retry`, a `Past` that does not read is a
/// fault of the log, and a read for no feed is passed over.
#[test]
fn n_flow_a_reader_below_the_ring_is_fed_the_log() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    let b: Vec<Vec<u8>> = (1..4).map(|n| t.commit(3, &p, n)).collect();
    let s = slot(&p);
    t.call3(&reader(3, &[(s, 0)]));
    let feed = |sub, next, owed| Feed { link: 0, sub, resource: 1, group: 0, to: 4, next, owed, ask: Ask::From(0) };
    assert_eq!(t.feeds(), [feed(3, None, true)]);
    t.log(3, LogRead::From { first: 2, cut: &[] });
    assert_eq!(t.feeds(), [feed(3, Some(2), false)]);
    t.log(3, LogRead::Past { index: 2, batch: &b[0], chain: 1 });
    assert_eq!(t.feeds(), [feed(3, Some(3), false)]);
    t.log(3, LogRead::Past { index: 3, batch: &b[1], chain: 2 });
    assert_eq!(t.feeds(), [], "every index below the ring fed, the reader joins it");
    assert_eq!(t.local(), [(1, 3, b[0].clone()), (1, 3, b[1].clone()), (1, 3, b[2].clone())]);
    // The log cut past the reader's place.
    t.call3(&reader(4, &[(s, 0)]));
    t.log(4, LogRead::From { first: 3, cut: &[(s, 1)] });
    assert_eq!(t.feeds(), []);
    assert_eq!(t.local(), [(11, 4, vec![code::EXPIRED])]);
    // A `Past` past the next index.
    t.call3(&reader(5, &[(s, 0)]));
    t.log(5, LogRead::From { first: 2, cut: &[] });
    t.log(5, LogRead::Past { index: 3, batch: &b[1], chain: 2 });
    assert_eq!(t.local(), [(11, 5, vec![RETRY])]);
    // A `Past` that does not read.
    t.call3(&reader(6, &[(s, 0)]));
    t.log(6, LogRead::From { first: 2, cut: &[] });
    t.log(6, LogRead::Past { index: 2, batch: &[1, 2, 3], chain: 9 });
    assert_eq!(t.local(), [(11, 6, vec![RETRY])]);
    let [f] = t.node.faults() else { panic!("{:?}", t.node.faults()) };
    assert!(matches!(f, FlowFault { resource: 1, group: 0, why: Cause::Bytes(_), log: true }), "{f:?}");
    // A read for no feed.
    t.log(9, LogRead::From { first: 2, cut: &[] });
    assert_eq!((t.feeds(), t.local()), (vec![], vec![]));
    t.done();
}

/// `Sent` shares out the bytes of more than one frame, over more than one
/// step: a frame of Node's alone, then one of Node's and one of `flow`'s; a count
/// that ends in Node's bytes gives `flow` nothing, bytes taken before are
/// not counted again, and the part of a count past what was handed is
/// passed over, so the next frame is counted from its own start.
#[test]
fn n_flow_sent_shares_out_the_bytes_of_frames_over_steps() {
    let mut t = T::cluster();
    t.client(3);
    let three = LinkId { no: 3, local: false };
    t.frame(3, &framed(&hint(10).bytes(), 1));
    let first = u64::try_from(t.out.frames[0].1.len()).unwrap();
    t.frame(3, &framed(&[hint(11).bytes(), whole(1, 1)].concat(), 1));
    assert_eq!(t.out.frames.len(), 2);
    let size = |k: usize| u64::try_from(t.out.frames[k].1.len()).unwrap();
    let (ours, len) = (size(0) + u64::from(frame::HEAD), size(0) + size(1));
    let theirs = t.node.flow().waiting(three);
    assert_eq!(ours + theirs, len);
    t.step(NodeIn::Sent { link: 3, count: first + ours - 1 });
    assert_eq!(t.node.flow().waiting(three), theirs, "Node's bytes of two frames are Node's");
    t.step(NodeIn::Sent { link: 3, count: 6 });
    assert_eq!(t.node.flow().waiting(three), theirs - 5);
    t.step(NodeIn::Sent { link: 3, count: 5 });
    assert_eq!(t.node.flow().waiting(three), theirs - 10, "bytes taken before are not counted again");
    t.step(NodeIn::Sent { link: 3, count: 2 * len });
    assert_eq!(t.node.flow().waiting(three), 0);
    // A picture again: its frame's 12 header bytes are Node's.
    t.frame(3, &framed(&whole(2, 1), 1));
    let next = t.node.flow().waiting(three);
    assert!(next > 0);
    t.step(NodeIn::Sent { link: 3, count: 13 });
    assert_eq!(t.node.flow().waiting(three), next - 1, "a frame after an over-count is counted from its start");
    t.done();
}

/// Two links each get a `DELTA` in one step: each frame is sealed over its
/// own shared parts alone, so each reads.
#[test]
fn n_flow_two_links_get_their_deltas_in_one_step() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    t.client(4);
    let p = part(0);
    t.commit(3, &p, 1);
    t.frame(3, &framed(&whole(1, 0), 1));
    t.frame(4, &framed(&whole(1, 0), 1));
    t.commit(3, &p, 2);
    // The apply's step: one frame of `flow`'s a link, both sealed in one
    // flush, link 3's after its write's answer's, at the same commit.
    assert_eq!(t.flows(4), [vec![F::Delta { sub: 1, seqs: vec![2] }]]);
    assert_eq!(t.flows(3), [vec![F::Answer], vec![F::Delta { sub: 1, seqs: vec![2] }]]);
    t.done();
}

/// A group is loaded with its own half of the slots alone: a cursor of
/// group 0 that names a slot of group 1's half ends `bad-cursor`.
#[test]
fn n_flow_a_cursor_of_the_other_group_s_slot_ends_bad_cursor() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    t.commit(3, &part(0), 1);
    t.local();
    t.call3(&reader(1, &[(2048, 0)]));
    assert_eq!(t.local(), [(11, 1, vec![wire::flow::BAD_CURSOR])]);
    t.done();
}

/// `Loaded` comes after the `Applied` of the index the first `Committed`
/// named, with each slot's sequence: a whole link from the entry before
/// catches up from the ring, and one at the fold's entry waits for the
/// next batch, as a partition's does at its slot's sequence.
#[test]
fn n_flow_loaded_comes_after_its_apply_with_each_slot_s_sequence() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    let s = slot(&p);
    t.frame(3, &framed(&whole_from(1, 0, 1), 1));
    assert_eq!(t.flows(3), [vec![F::Delta { sub: 1, seqs: vec![1] }]], "the ring holds the batch at 1");
    let mine = sub_msg(3, id(), wire::flow::PARTITION, wire::flow::STATE, 0, &[(s, 1)], Some(&p));
    t.frame(3, &framed(&[whole_from(2, 0, 2), mine].concat(), 2));
    assert_eq!(t.flows(3), Vec::<Vec<F>>::new(), "the fold is at both places");
    t.done();
}

/// A group's fold is not loaded only while a reopen's
/// restore runs: a `SUB` then ends `retry`. At the restore's last piece
/// each copy commits what the journal held and applies it, and its fold
/// is loaded: group 0's with its row, and group 1's, with nothing
/// committed, at its commit of 0.
#[test]
fn n_flow_a_reopened_group_loads_once_its_restore_is_applied() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.reopen();
    t.frame(3, &framed(&[whole(1, 0), whole(2, 1)].concat(), 1));
    let retry = [F::End { sub: 1, code: RETRY }, F::End { sub: 2, code: RETRY }];
    assert_eq!(t.flows(3), [retry.to_vec()]);
    t.restore();
    t.frame(3, &framed(&[whole(3, 0), whole(4, 1)].concat(), 1));
    let pictures =
        [F::Snap { sub: 3, rows: vec![p.clone()], last: true }, F::Snap { sub: 4, rows: vec![], last: true }];
    assert_eq!(t.flows(3), [pictures.to_vec()]);
    t.done();
}

/// An `expired` kind 11 item carries the cut's places.
#[test]
fn n_flow_an_expired_item_carries_the_cut_s_places() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    for n in 1..4 {
        t.commit(3, &p, n);
    }
    let s = slot(&p);
    t.call3(&reader(4, &[(s, 0)]));
    t.log(4, LogRead::From { first: 2, cut: &[(s, 1)] });
    let got = items(&t.take(1 << 20));
    let (_, body) = got.iter().find(|i| i.0 == 11).unwrap();
    let mut r = wire::num::Reader::new(body);
    assert_eq!(r.varint().unwrap(), 4);
    let e = wire::flow::end(0, r.rest()).unwrap();
    assert_eq!(e.code, code::EXPIRED);
    let places: Vec<(u16, u64)> = e.earliest.unwrap().into_iter().map(|(sl, v)| (sl, v.seq())).collect();
    assert_eq!(places, [(s, 1)]);
    t.done();
}

/// A local reader of group 1 gets kind 1 items whose 18 group bytes name
/// group 1, low byte first.
#[test]
fn n_flow_a_reader_of_group_1_gets_items_naming_group_1() {
    let mut t = T::cluster();
    t.gain(1, 1);
    t.client(3);
    t.commit_w(3, &w(1, 1, 1).plain());
    t.call3(&sub_msg(3, id(), wire::flow::WHOLE, wire::flow::LOG, 1, &[], None));
    let b = t.commit_w(3, &w(2, 1, 2).plain());
    let got = items(&t.take(1 << 20));
    let (_, body) = got.iter().find(|i| i.0 == 1).unwrap();
    let mut r = wire::num::Reader::new(body);
    assert_eq!(r.varint().unwrap(), 3);
    let rest = r.rest();
    assert_eq!(rest[..18], group_bytes(1), "a batch's group");
    assert_eq!(rest[18..], b[..]);
    t.done();
}

/// A feed ends at its reader's `END`, and a `SUB` that uses its number
/// again starts a fresh one, not the old feed's next index.
#[test]
fn n_flow_a_feed_ends_at_an_end_and_starts_fresh_at_a_sub() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    let b: Vec<Vec<u8>> = (1..4).map(|n| t.commit(3, &p, n)).collect();
    let s = slot(&p);
    let feed = |next, owed| Feed { link: 0, sub: 3, resource: 1, group: 0, to: 4, next, owed, ask: Ask::From(0) };
    t.call3(&reader(3, &[(s, 0)]));
    t.call3(&end_msg(3));
    assert_eq!(t.feeds(), [], "an END ends the feed");
    t.call3(&reader(3, &[(s, 0)]));
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.log(3, LogRead::Past { index: 2, batch: &b[0], chain: 1 });
    assert_eq!(t.feeds(), [feed(Some(3), false)]);
    t.call3(&reader(3, &[(s, 0)]));
    assert_eq!(t.feeds(), [feed(None, true)], "a SUB of the same number starts a fresh feed");
    t.done();
}

/// A feed ends at its resource's close, and a read of the log for it
/// after the close is passed over.
#[test]
fn n_flow_a_feed_ends_at_its_resource_s_close() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    let b: Vec<Vec<u8>> = (1..4).map(|n| t.commit(3, &p, n)).collect();
    t.call3(&reader(3, &[(slot(&p), 0)]));
    assert_eq!(t.feeds().len(), 1);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.feeds(), [], "a close ends its resource's feeds");
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.log(3, LogRead::Past { index: 2, batch: &b[0], chain: 1 });
    assert_eq!((t.feeds(), t.local()), (vec![], vec![]), "a read for a feed that ended is passed over");
    t.done();
}

/// A client's reader of a table that closes here, live or with its picture
/// still to come, ends `retry`, as it may be open elsewhere, and the
/// table's rings are let go.
#[test]
fn n_flow_a_close_ends_each_client_s_reader_and_lets_the_rings_go() {
    let mut t = T::dialed(DIALS);
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(3);
    t.commit(3, &part(0), 1);
    let ring = |t: &T| [0, 1].map(|group| t.node.flow().ring(GroupNo { res: 1, group }).0);
    assert!(ring(&t)[0] > 0);
    t.frame(3, &framed(&[whole(1, 0), whole(2, 1)].concat(), 1));
    t.take(1 << 16);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(lost::ends(&t, 3), [(1, RETRY, None), (2, RETRY, None)]);
    assert_eq!(ring(&t), [0, 0]);
    t.done();
}

/// A ring that drops a batch while a reader is fed the log moves the
/// feed's end to the ring's new first, and owes a `LogFrom` again.
#[test]
fn n_flow_a_second_need_log_moves_the_feed_and_owes_a_log_from() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    for n in 1..4 {
        t.commit(3, &p, n);
    }
    t.call3(&reader(3, &[(slot(&p), 0)]));
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.commit(3, &p, 4);
    assert_eq!(
        t.feeds(),
        [Feed { link: 0, sub: 3, resource: 1, group: 0, to: 5, next: Some(2), owed: true, ask: Ask::From(0) }]
    );
    t.done();
}

/// A `LogFrom` again whose first kept index is past the feed's next (the
/// log was cut meanwhile) moves the feed's next to it, as `flow`'s.
#[test]
fn n_flow_a_log_from_past_the_next_index_moves_the_feed() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    for n in 1..4 {
        t.commit(3, &p, n);
    }
    let s = slot(&p);
    t.call3(&reader(3, &[(s, 1)]));
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.commit(3, &p, 4);
    t.log(3, LogRead::From { first: 3, cut: &[(s, 1)] });
    assert_eq!(
        t.feeds(),
        [Feed { link: 0, sub: 3, resource: 1, group: 0, to: 5, next: Some(3), owed: false, ask: Ask::From(0) }]
    );
    t.done();
}

/// A link Node closes itself drops its subscriptions in `flow`.
#[test]
fn n_flow_node_s_own_close_drops_the_link_s_subscriptions() {
    let mut t = T::cluster();
    t.client(3);
    t.frame(3, &framed(&whole(1, 1), 1));
    let three = LinkId { no: 3, local: false };
    assert!(t.node.flow().has(three, 1));
    assert!(t.was_up(3), "a SNAP from a client closes its link bad-shape");
    assert!(!t.node.flow().has(three, 1), "Node's own close drops the link's subscriptions");
    t.done();
}

/// Node's answers near the cap and a picture of `flow`'s go in two frames,
/// each under the cap, the second the picture alone.
#[test]
fn n_flow_node_s_and_flow_s_bytes_past_the_cap_go_in_two_frames() {
    let mut t = T::cluster();
    t.client(3);
    let base = 1u64 << 15;
    t.frame(3, &framed(&hint(base).bytes(), 1));
    let one = u64::try_from(t.out.frames[0].1.len()).unwrap() - u64::from(frame::HEAD);
    let n = (u64::from(frame::CAP) - 64) / one;
    let mut bytes: Vec<u8> = (0..n).flat_map(|k| hint(base + 1 + k).bytes()).collect();
    bytes.extend(whole(1, 1));
    t.frame(3, &framed(&bytes, 1));
    for (_, f) in &t.out.frames {
        assert_eq!(frame::read(f, frame::CAP).err(), None, "a frame past the cap");
    }
    let got = t.flows(3);
    assert_eq!(got.len(), 2, "two frames");
    assert!(matches!(got[1][..], [F::Snap { sub: 1, last: true, .. }]), "{:?}", got[1]);
    t.done();
}

/// A picture of group 1 holds group 1's rows.
#[test]
fn n_flow_a_picture_of_group_1_holds_its_rows() {
    let mut t = T::cluster();
    t.gain(1, 1);
    t.client(3);
    t.commit_w(3, &w(1, 1, 1).plain());
    t.frame(3, &framed(&whole(1, 1), 1));
    assert_eq!(t.flows(3), [vec![F::Snap { sub: 1, rows: vec![part(1)], last: true }]]);
    t.done();
}

/// A take gives a local reader's items after the notices and before an
/// open's item: a leadership event (kind 3), a notice (7), a batch (1),
/// then the resource held and applied (10).
#[test]
fn n_flow_a_take_gives_local_items_after_notices_and_before_an_open() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    t.commit(3, &p, 2);
    assert_eq!(t.kinds(), [3, 7, 1, 10]);
    t.done();
}

/// A local item alone wakes the main thread: a kind 11 from a call 3 makes
/// no notice.
#[test]
fn n_flow_a_local_item_alone_wakes_the_main_thread() {
    // A fold not loaded is a reopen's, before its restore.
    let mut t = T::reopened();
    t.call3(&reader(3, &[]));
    assert!(t.out.wake, "a kind 11 item waits");
    assert_eq!(t.local(), [(11, 3, vec![RETRY])]);
    t.done();
}

/// A call 3 whose message carries a flag does not read: the caller's
/// fault, a panic after its record.
#[test]
fn n_flow_a_call_3_with_a_flag_panics_after_its_record() {
    let mut t = T::cluster();
    let mut m = reader(3, &[]);
    m[1] = 1;
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 0, message: &m }));
    assert!(said.contains("call 3 whose message does not read"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 0, message: &m });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    t.done();
}

/// A call 3 that is not one message by its length panics before its
/// record, since the tape could not read it.
#[test]
fn n_flow_a_call_3_not_one_message_by_its_length_panics_before_its_record() {
    let mut t = T::cluster();
    let mut m = reader(3, &[]);
    m.push(0);
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 0, message: &m }));
    assert!(said.contains("not one SUB or END message by its length"), "{said}");
    assert_eq!(grew, Vec::<u8>::new(), "nothing on the tape");
    t.done();
}

/// N17: `Loaded` at the open serves a `SUB` from a fold not loaded.
#[cfg(feature = "switch")]
#[test]
fn n17_subscribe_4_node_s_half_off_bites() {
    bites_saying(
        "subscribe.4",
        "nodes::subs::n_flow_a_sub_waits_for_the_fold_then_gets_its_picture_and_its_deltas",
        "a SUB before the fold is loaded ends retry",
    );
}

/// N18: a batch copied at the take is lost when the ring dropped it.
#[cfg(feature = "switch")]
#[test]
fn n18_subscribe_6_node_s_half_off_bites() {
    bites_saying(
        "subscribe.6",
        "nodes::subs::n_flow_a_reader_gets_every_batch_though_the_ring_drops_it",
        "the first member gets every batch",
    );
}
