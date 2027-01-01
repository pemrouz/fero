//! Raft's messages to and from SHAPES 7.4's verbs (spec/SHELL.md 2.6 and
//! 3.2), and the read of a member's verb under `links.7`'s bound.
//!
//! Each message Raft sends a peer has one verb: a vote or a pre-vote is a
//! `VOTE` (flag bit 1 for a transfer's, etcd's `CampaignTransfer` context),
//! their answers `VOTED`; entries, a heartbeat and a read index asked of
//! the leader are an `APPEND`, their answers an `APPENDED`; a transfer's
//! last step is `TIMEOUT-NOW`. A field etcd leaves at zero is written as
//! zero and read back as absent, as protobuf reads it. A message with no
//! verb is never sent: the storage never gives a snapshot in slice 1, so
//! Raft sends no `MsgSnap`; proposals are not forwarded; and a follower's
//! `MsgTransferLeader` to its leader is dropped (only a test starts a
//! transfer, on the leader, 2.6).
//!
//! Slice 2's fields on these verbs (spec/HEAL.md 6, "Owed to Node"): the
//! incarnation is written as 0 and not judged, and `APPENDED`'s bit 5 and
//! `TIMEOUT-NOW`'s bit 0 are written clear and stepped as if clear. A
//! config entry is an entry of type 2, a member change (spec/HEAL.md 2.4).

use alloc::vec::Vec;

use raft::raftpb as pb;
use rule::rule;
use wire::batch::Checked;
use wire::frame;
use wire::raft::{self as verbs, AppendHead, Appended, Data, Head, Kind, Raft as Verb, TimeoutNow, Vote, Voted};
use wire::raft_heal::{self, Snapshot};
use wire::tape::Group;
use wire::{Keys, Refused};

/// etcd's context on a vote a transfer starts (`campaignTransfer`).
const TRANSFER: &[u8] = b"CampaignTransfer";

/// A field that is zero, as protobuf reads it: absent.
fn some(v: u64) -> Option<u64> {
    (v != 0).then_some(v)
}

/// A context's bytes, if any: present and not empty.
fn context(c: Option<&Vec<u8>>) -> Option<&[u8]> {
    c.map(Vec::as_slice).filter(|c| !c.is_empty())
}

/// The read index's context, the data of its one entry.
fn read_context(m: &pb::Message) -> Option<&[u8]> {
    m.entries.first().and_then(|e| e.data.as_deref()).filter(|c| !c.is_empty())
}

/// Writes `m`, a message to a peer about `group`, as its verb at the end of
/// `out`. Gives whether it had one: a message with no verb writes nothing.
///
/// # Panics
/// On an entry of a type other than etcd's normal one: slice 1 proposes no
/// member change (2.6).
pub(crate) fn put(out: &mut Vec<u8>, group: Group, m: &pb::Message) -> bool {
    let head = Head { group, incarnation: 0, from: m.get_from(), to: m.get_to(), term: m.get_term() };
    let t = m.get_type();
    let done = match t {
        pb::MsgVote | pb::MsgPreVote => verbs::put_vote(
            out,
            &Vote {
                head,
                last_term: m.get_log_term(),
                last_index: m.get_index(),
                pre: t == pb::MsgPreVote,
                transfer: m.context.as_deref() == Some(TRANSFER),
            },
        ),
        pb::MsgVoteResp | pb::MsgPreVoteResp => {
            verbs::put_voted(out, &Voted { head, pre: t == pb::MsgPreVoteResp, refused: m.get_reject() })
        }
        pb::MsgApp | pb::MsgHeartbeat | pb::MsgReadIndex => {
            let (kind, ctx) = match t {
                pb::MsgApp => (Kind::Entries, None),
                pb::MsgHeartbeat => (Kind::Heartbeat, context(m.context.as_ref())),
                _ => (Kind::ReadIndex, read_context(m)),
            };
            let a = AppendHead {
                head,
                prev_term: m.get_log_term(),
                prev_index: m.get_index(),
                commit: m.get_commit(),
                kind,
                context: ctx,
            };
            let entries: &[pb::Entry] = if kind == Kind::Entries { &m.entries } else { &[] };
            let at = verbs::begin_append(out, &a, wire::num::len64(entries));
            for e in entries {
                let data = match super::config::change_of(e) {
                    Some(m) => Data::Member(m),
                    None => e.data.as_deref().filter(|d| !d.is_empty()).map_or(Data::Empty, Data::Batch),
                };
                verbs::put_entry(out, e.get_term(), data);
            }
            verbs::end_append(out, at, &a)
        }
        pb::MsgAppResp | pb::MsgHeartbeatResp | pb::MsgReadIndexResp => {
            let (kind, ctx) = match t {
                pb::MsgAppResp => (Kind::Entries, None),
                pb::MsgHeartbeatResp => (Kind::Heartbeat, context(m.context.as_ref())),
                _ => (Kind::ReadIndex, read_context(m)),
            };
            verbs::put_appended(
                out,
                &Appended {
                    head,
                    index: m.get_index(),
                    hint_index: m.get_reject_hint(),
                    hint_term: m.get_log_term(),
                    kind,
                    refused: kind == Kind::Entries && m.get_reject(),
                    context: ctx,
                    unhealthy: false,
                },
            )
        }
        pb::MsgTimeoutNow => verbs::put_timeout_now(out, &TimeoutNow { head, hand_back: false }),
        _ => return false,
    };
    done.expect("kernel: a Raft message's body fits a message (2^32 bytes)");
    true
}

/// The bound `links.7` gives a peer's terms and indexes: 2^62 - 1. Off,
/// the reader is given none.
pub(crate) fn bound() -> u64 {
    rule!("links.7", verbs::MOST, off = u64::MAX)
}

/// Whether `verb` is one of Raft's (SHAPES 7.4), or one that goes to its
/// group's copy as they do ([`is_heal`]).
pub(crate) const fn is_verb(verb: u8) -> bool {
    verbs::is_raft(verb) || is_heal(verb)
}

/// Whether `verb` is `QUIET` (spec/HEAL.md 2.9), `TRANSFER` (spec/DISK.md
/// 2.14) or `SNAPSHOT` (2.15).
const fn is_heal(verb: u8) -> bool {
    matches!(verb, frame::QUIET | frame::TRANSFER | frame::SNAPSHOT)
}

/// Whether a message of `verb` with `flags` is one that two starts of one
/// root send each other (spec/DISK.md 2.13, 2.14): a read index asked or
/// given, or the ask for a group.
pub(crate) const fn beside(verb: u8, flags: u8) -> bool {
    let reads = flags & verbs::READ_INDEX != 0 && matches!(verb, frame::APPEND | frame::APPENDED);
    reads || verb == frame::TRANSFER
}

/// A member's batch, copied out of its frame into an entry's data, with
/// the mark of the strict read the link's read made of it (spec/SHELL.md
/// 2.6): the mark rides through Raft, its log, its rows and its applies
/// with the bytes, and Raft never reads it. The apply opens the batch by
/// it (`Input::Opened`), so a follower runs the checksum and the strict
/// read once (`batch-checksum.1`).
#[derive(Debug)]
pub(crate) struct Marked {
    bytes: Vec<u8>,
    mark: Checked,
}

impl pb::Payload for Marked {
    fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// The mark of the link's strict read that an entry's data carries, if
/// one was made.
pub(crate) fn mark(data: &pb::Data) -> Option<Checked> {
    data.payload::<Marked>().map(|m| m.mark)
}

/// Whether a member's Raft verb reads under `links.7`'s bound, sent by
/// `from` to `to`, by peer id; and, for an `APPEND` of entries, whether
/// each entry's batch reads strictly (`batch-checksum.1`; spec/SHELL.md
/// 2.6): its length, its checksum, its head and every record. The frame's
/// checksum leaves batches out, so a bad one is caught here, at the link's
/// read, before Raft takes it, never a row, an answer or a count toward a
/// commit. Of a `SNAPSHOT` only one with no rows of its own reads: `io` takes
/// the chunks, and the word of how much is kept. Each read's mark goes on `marks`, in the order the batches
/// came, for [`read`]. Off, no batch is read here and none is marked: the
/// apply reads each strictly.
pub(crate) fn check(
    verb: u8,
    flags: u8,
    body: &[u8],
    (from, to): (u64, u64),
    keys: &mut Keys,
    marks: &mut Vec<Option<Checked>>,
) -> bool {
    if is_heal(verb) {
        let Ok(m) = raft_heal::read(verb, flags, body, bound()) else { return false };
        let of_io = match m.verb {
            raft_heal::Verb::Snapshot(Snapshot::Chunk { bytes, .. }) => !bytes.is_empty(),
            raft_heal::Verb::Snapshot(Snapshot::Kept(_)) => true,
            _ => false,
        };
        return m.head.from == from && m.head.to == to && !of_io;
    }
    let Ok(v) = verbs::read(verb, flags, body, bound()) else { return false };
    if v.head().from != from || v.head().to != to {
        return false;
    }
    if let Verb::Append(x) = v {
        if x.fields.kind == Kind::Entries {
            // One walk of the entries. A verb that reads false leaves the
            // marks as they were, so no later verb's batch takes one of its.
            let at = marks.len();
            let read = x.entries().all(|e| match e.data {
                Data::Empty | Data::Member(_) => true,
                Data::Batch(b) => {
                    let read = rule!(
                        "batch-checksum.1",
                        wire::batch::read(b, keys).map(|r| Some(r.checked())),
                        off = Ok(None)
                    );
                    read.map(|mark| marks.push(mark)).is_ok()
                }
            });
            if !read {
                marks.truncate(at);
            }
            return read;
        }
    }
    true
}

/// Reads a member's Raft verb under `links.7`'s bound: its group and the
/// message Raft steps. A term or an index at or past 2^62 is refused
/// (`RaftTooBig`), so it closes the link and never reaches Raft. Each
/// entry's batch is copied out of the frame into its data, with the mark
/// [`check`] made of it, the next of `marks`, in order.
///
/// # Errors
/// The refusal of `wire`'s reader.
pub(crate) fn read(
    verb: u8,
    flags: u8,
    body: &[u8],
    marks: &mut core::slice::Iter<'_, Option<Checked>>,
) -> Result<(Group, pb::Message), Refused> {
    let v = verbs::read(verb, flags, body, bound())?;
    let h = v.head();
    let mut m = pb::Message { to: some(h.to), from: some(h.from), term: some(h.term), ..Default::default() };
    let text = |c: Option<&[u8]>| c.map(<[u8]>::to_vec);
    match v {
        Verb::Vote(x) => {
            m.r#type = Some(if x.pre { pb::MsgPreVote } else { pb::MsgVote });
            m.log_term = some(x.last_term);
            m.index = some(x.last_index);
            m.context = x.transfer.then(|| TRANSFER.to_vec());
        }
        Verb::Voted(x) => {
            m.r#type = Some(if x.pre { pb::MsgPreVoteResp } else { pb::MsgVoteResp });
            m.reject = x.refused.then_some(true);
        }
        Verb::Append(x) => {
            let f = x.fields;
            m.log_term = some(f.prev_term);
            m.index = some(f.prev_index);
            m.commit = some(f.commit);
            match f.kind {
                Kind::Entries => {
                    m.r#type = Some(pb::MsgApp);
                    m.entries = x
                        .entries()
                        .map(|e| match e.data {
                            Data::Member(c) => super::config::entry(e.index, e.term, c),
                            _ => pb::Entry {
                                term: some(e.term),
                                index: some(e.index),
                                r#type: None,
                                // Copied out of the frame, whose buffer the link
                                // reuses, into the entry's handle, with its mark.
                                data: e.data.batch().map(|b| {
                                    let mark = marks.next().copied().flatten();
                                    let bytes = b.to_vec();
                                    match mark {
                                        Some(mark) => pb::Data::new(Marked { bytes, mark }),
                                        None => pb::Data::from(bytes),
                                    }
                                }),
                            },
                        })
                        .collect();
                }
                Kind::Heartbeat => {
                    m.r#type = Some(pb::MsgHeartbeat);
                    m.context = text(f.context);
                }
                Kind::ReadIndex => {
                    m.r#type = Some(pb::MsgReadIndex);
                    m.entries =
                        alloc::vec![pb::Entry { data: text(f.context).map(pb::Data::from), ..Default::default() }];
                }
            }
        }
        Verb::Appended(x) => {
            m.index = some(x.index);
            m.reject_hint = some(x.hint_index);
            m.log_term = some(x.hint_term);
            match x.kind {
                Kind::Entries => {
                    m.r#type = Some(pb::MsgAppResp);
                    m.reject = x.refused.then_some(true);
                }
                Kind::Heartbeat => {
                    m.r#type = Some(pb::MsgHeartbeatResp);
                    m.context = text(x.context);
                }
                Kind::ReadIndex => {
                    m.r#type = Some(pb::MsgReadIndexResp);
                    m.entries =
                        alloc::vec![pb::Entry { data: text(x.context).map(pb::Data::from), ..Default::default() }];
                }
            }
        }
        Verb::TimeoutNow(_) => m.r#type = Some(pb::MsgTimeoutNow),
    }
    Ok((h.group, m))
}

#[cfg(test)]
mod tests {
    use super::{check, mark, put, read, TRANSFER};
    use alloc::vec;
    use alloc::vec::Vec;
    use raft::raftpb as pb;
    use wire::num::Reader;
    use wire::tape::Group;

    const G: Group = Group { resource: [7; 16], group: 1 };

    fn msg(t: pb::MessageType) -> pb::Message {
        pb::Message { r#type: Some(t), from: Some(11), to: Some(22), term: Some(5), ..Default::default() }
    }

    fn entry(term: u64, index: u64, data: Option<&[u8]>) -> pb::Entry {
        pb::Entry { term: Some(term), index: Some(index), r#type: None, data: data.map(|d| d.to_vec().into()) }
    }

    /// Writes `m` as its verb, reads it back, and gives what Raft steps.
    fn again(m: &pb::Message) -> pb::Message {
        let mut out = Vec::new();
        assert!(put(&mut out, G, m), "{m:?} has a verb");
        let mut r = Reader::new(&out);
        let w = r.message().unwrap();
        assert!(r.is_done());
        let (g, back) = read(w.verb, w.flags, w.body, &mut [].iter()).unwrap();
        assert_eq!(g, G);
        back
    }

    #[test]
    fn each_message_raft_sends_a_peer_reads_back_as_it_was_sent() {
        let ctx = b"0123456789abcdef".to_vec();
        let mut cases = Vec::new();
        for t in [pb::MsgVote, pb::MsgPreVote] {
            cases.push(pb::Message { log_term: Some(4), index: Some(300), ..msg(t) });
            cases.push(pb::Message { log_term: Some(4), index: Some(300), context: Some(TRANSFER.to_vec()), ..msg(t) });
        }
        for t in [pb::MsgVoteResp, pb::MsgPreVoteResp] {
            cases.push(msg(t));
            cases.push(pb::Message { reject: Some(true), ..msg(t) });
        }
        // Entries: a batch, Raft's own empty entry, a batch; and a probe.
        // A batch's first field is its length (SHAPES 5.3), which the walk
        // reads; the rest is carried as it comes.
        let batch = |n: u8, fill: u8| {
            let mut b = vec![fill; usize::from(n)];
            b[..4].copy_from_slice(&u32::from(n).to_le_bytes());
            b
        };
        let (one, two) = (batch(60, 9), batch(55, 1));
        let entries = vec![entry(5, 71, Some(&one)), entry(6, 72, None), entry(6, 73, Some(&two))];
        cases.push(pb::Message { log_term: Some(5), index: Some(70), commit: Some(69), entries, ..msg(pb::MsgApp) });
        cases.push(pb::Message { log_term: Some(5), index: Some(70), commit: Some(69), ..msg(pb::MsgApp) });
        cases.push(pb::Message { commit: Some(69), ..msg(pb::MsgHeartbeat) });
        cases.push(pb::Message { commit: Some(69), context: Some(ctx.clone()), ..msg(pb::MsgHeartbeat) });
        let asked = vec![pb::Entry { data: Some(ctx.clone().into()), ..Default::default() }];
        cases.push(pb::Message { term: None, entries: asked.clone(), ..msg(pb::MsgReadIndex) });
        cases.push(pb::Message { index: Some(73), ..msg(pb::MsgAppResp) });
        cases.push(pb::Message {
            index: Some(70),
            reject: Some(true),
            reject_hint: Some(65),
            log_term: Some(4),
            ..msg(pb::MsgAppResp)
        });
        cases.push(msg(pb::MsgHeartbeatResp));
        cases.push(pb::Message { context: Some(ctx.clone()), ..msg(pb::MsgHeartbeatResp) });
        cases.push(pb::Message { index: Some(69), entries: asked, ..msg(pb::MsgReadIndexResp) });
        cases.push(msg(pb::MsgTimeoutNow));
        for m in &cases {
            assert_eq!(&again(m), m);
        }
    }

    /// One empty batch whose time is `time`: the same length as any other,
    /// its own checksum.
    fn batch(time: u64) -> Vec<u8> {
        let mut b = Vec::new();
        wire::batch::begin(&mut b);
        let h = wire::batch::Head { resource: [7; 16], group: 1, term: 5, base: 1, time };
        wire::batch::seal(&mut b, &h, 0).unwrap();
        b
    }

    /// An `APPEND` frame that carries two different batches, with Raft's
    /// own empty entry between them: each entry takes the mark of its own
    /// bytes, in the order the batches came (`batch-checksum.1`).
    #[test]
    fn an_append_of_two_batches_gives_each_entry_the_mark_of_its_own_bytes() {
        let (one, two) = (batch(1), batch(2));
        let want = |b: &[u8]| wire::batch::read(b, &mut wire::Keys::new()).unwrap().checked();
        assert_ne!(want(&one), want(&two), "the two marks differ");
        let entries = vec![entry(5, 71, Some(&one)), entry(5, 72, None), entry(5, 73, Some(&two))];
        let m = pb::Message { log_term: Some(5), index: Some(70), commit: Some(69), entries, ..msg(pb::MsgApp) };
        let mut out = Vec::new();
        assert!(put(&mut out, G, &m));
        let w = Reader::new(&out).message().unwrap();
        let mut marks = Vec::new();
        assert!(check(w.verb, w.flags, w.body, (11, 22), &mut wire::Keys::new(), &mut marks));
        assert_eq!(marks, [Some(want(&one)), Some(want(&two))]);
        let (_, back) = read(w.verb, w.flags, w.body, &mut marks.iter()).unwrap();
        let got: Vec<_> = back.entries.iter().map(|e| e.data.as_ref().and_then(mark)).collect();
        assert_eq!(got, [Some(want(&one)), None, Some(want(&two))]);
        assert_eq!(back.entries[0].data.as_deref(), Some(&one[..]));
        assert_eq!(back.entries[2].data.as_deref(), Some(&two[..]));
    }

    #[test]
    fn a_message_with_no_verb_writes_nothing() {
        for t in [pb::MsgSnap, pb::MsgProp, pb::MsgTransferLeader, pb::MsgStorageAppend, pb::MsgHup] {
            let mut out = Vec::new();
            assert!(!put(&mut out, G, &msg(t)));
            assert!(out.is_empty());
        }
    }

    #[test]
    fn a_term_or_an_index_at_2_62_is_refused() {
        let past = 1 << 62;
        let mut out = Vec::new();
        assert!(put(&mut out, G, &pb::Message { term: Some(past), ..msg(pb::MsgTimeoutNow) }));
        let w = Reader::new(&out).message().unwrap();
        assert_eq!(read(w.verb, w.flags, w.body, &mut [].iter()).map(|_| ()), Err(wire::Refused::RaftTooBig));
        let at = pb::Message { term: Some(past - 1), ..msg(pb::MsgTimeoutNow) };
        assert_eq!(again(&at), at);
    }
}
