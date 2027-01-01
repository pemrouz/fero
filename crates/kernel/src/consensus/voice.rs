//! A fresh read's looks (spec/DISK.md 2.5). A copy speaks for its folder
//! when it answers a fresh read, its own or a leader's, and by then
//! another server may have taken the folder: so the read waits for a look
//! the journal thread makes after it began, as an answer to a write waits
//! for the durable mark.
//!
//! A step's reads ask one look for each of their groups, in one buffer,
//! which the journal thread answers with the thread's mark once more, equal
//! to its last: every look asked before it, in the order asked, passed. A
//! look that fails closes the table first ([`Drive::close`]), and what
//! waited for it goes with its copies.
//!
//! **Another start of this root** has no copy of a table it follows from
//! this one's files (DISK 2.13): it asks this server for the read index, as
//! a Raft follower asks its leader, and this server asks its own copy, the
//! link and the asker's context in the context it gives, and answers with
//! them once the look passed.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use raft::raftpb as pb;
use rule::rule;
use wire::tape::Group;

use super::{joined, Drive, Key, Said};

/// What waits for a look.
#[derive(Debug)]
enum Voice {
    /// A read index Raft gave this server's own fresh point, or one it
    /// asked for another start of its root.
    Read(Said),
    /// An answer about a read to a peer: a leader's read index, or a
    /// follower's word that the leader still leads. Boxed, since a server's
    /// own reads are the most.
    Peer(Box<pb::Message>),
}

/// The looks asked, and what waits for them.
#[derive(Debug, Default)]
pub(super) struct Voices {
    /// The groups whose looks go out at the step's end.
    owed: Vec<Key>,
    /// How many times looks were asked, and how many of those passed.
    asked: u64,
    passed: u64,
    /// Each voice, with the count of looks it waits for.
    waits: VecDeque<(u64, Key, Voice)>,
}

impl Voices {
    /// The room of its lists, for [`Drive::room`].
    #[cfg(feature = "tally")]
    pub(super) fn room(&self) -> u64 {
        crate::tally::cap(&self.owed) + crate::tally::cap(&self.waits)
    }

    /// A resource closed: nothing of it is said. A look it owed goes out all
    /// the same, since another's voice may wait for the same one.
    pub(super) fn close(&mut self, resource: [u8; 16]) {
        self.waits.retain(|w| w.1 .0 != resource);
    }
}

impl Drive {
    /// A fresh read of `key`'s group began here: its look goes out at the
    /// step's end.
    pub(super) fn look(&mut self, key: Key) {
        if !self.voices.owed.contains(&key) {
            self.voices.owed.push(key);
        }
    }

    /// `voice` goes once every look asked so far passed, the one its read
    /// asked among them (`dir-lease.8`). Off, at once.
    fn voice(&mut self, key: Key, voice: Voice) {
        let v = &mut self.voices;
        let upto = v.asked + u64::from(!v.owed.is_empty());
        if rule!("dir-lease.8/read", upto > v.passed, off = false) {
            v.waits.push_back((upto, key, voice));
        } else {
            self.speak(key, voice);
        }
    }

    pub(super) fn voice_read(&mut self, key: Key, said: Said) {
        self.voice(key, Voice::Read(said));
    }

    pub(super) fn voice_peer(&mut self, key: Key, m: pb::Message) {
        self.voice(key, Voice::Peer(Box::new(m)));
    }

    fn speak(&mut self, key: Key, voice: Voice) {
        match voice {
            Voice::Read(said) => self.said.push((key, said)),
            Voice::Peer(m) => self.send(key, &m, true),
        }
    }

    /// What the read index `index` of context `ctx` is for
    /// ([`Drive::read_index`]); `None` for one of another life.
    pub(super) fn read_said(&self, ctx: &[u8], index: u64) -> Option<Said> {
        let of = ctx.strip_prefix(&self.life)?;
        if let Ok(point) = of.try_into() {
            return Some(Said::Read { index, point: u64::from_le_bytes(point) });
        }
        let (link, context) = of.split_first_chunk()?;
        Some(Said::Lent { link: u32::from_le_bytes(*link), index, context: context.to_vec() })
    }

    /// Writes into `out` the read index asked of the server whose log
    /// `key`'s group follows, for this server's fresh point `point`.
    pub(crate) fn ask_read(&self, key: Key, point: u64, out: &mut Vec<u8>) {
        self.put_read(key, pb::MsgReadIndex, 0, joined(&self.life, &point.to_le_bytes()), out);
    }

    /// Writes into `out` the answer to such an ask, its `context` as it
    /// came.
    pub(crate) fn lend_read(&self, key: Key, index: u64, context: &[u8], out: &mut Vec<u8>) {
        self.put_read(key, pb::MsgReadIndexResp, index, context.to_vec(), out);
    }

    /// Writes into `out` the ask of the server whose log `key`'s group
    /// follows for the group itself (DISK 2.14).
    pub(crate) fn ask_lead(&self, key: Key, out: &mut Vec<u8>) {
        let (id, group) = (self.id(), Group { resource: key.0, group: key.1 });
        let head = wire::raft::Head { group, incarnation: 0, from: id, to: id, term: 0 };
        wire::raft_heal::put(out, &wire::raft_heal::Message { head, verb: wire::raft_heal::Verb::Transfer })
            .expect("kernel: a TRANSFER is shorter than 4 GiB");
    }

    /// Both ends are of one root, so of one Raft id.
    fn put_read(&self, key: Key, t: pb::MessageType, index: u64, context: Vec<u8>, out: &mut Vec<u8>) {
        let entry = pb::Entry { data: Some(context.into()), ..Default::default() };
        let id = Some(self.id());
        let m = pb::Message {
            r#type: Some(t),
            from: id,
            to: id,
            index: Some(index),
            entries: vec![entry],
            ..Default::default()
        };
        super::verbs::put(out, Group { resource: key.0, group: key.1 }, &m);
    }

    /// A read index another start of this root asked on `link`, or gave.
    pub(crate) fn read_of(&mut self, key: Key, link: u32, m: &pb::Message) {
        let context = m.get_entries().first().map_or(&[][..], pb::Entry::get_data);
        if m.get_type() == pb::MsgReadIndex {
            self.read_index(key, &joined(&link.to_le_bytes(), context));
        } else if let Some(said) = self.read_said(context, m.get_index()) {
            self.said.push((key, said));
        }
    }

    /// The step's end: the groups to look at, if any, asked as one.
    pub(crate) fn looks_out(&mut self, out: &mut Vec<Group>) {
        if !self.voices.owed.is_empty() {
            self.voices.asked += 1;
            out.extend(self.voices.owed.drain(..).map(|(resource, group)| Group { resource, group }));
        }
    }

    /// The oldest looks asked passed: what waited for them goes. With none
    /// asked, a mark given twice says nothing.
    pub(super) fn looked(&mut self) {
        let v = &mut self.voices;
        v.passed = v.asked.min(v.passed + 1);
        let passed = v.passed;
        while let Some((_, key, voice)) = self.voices.waits.pop_front_if(|w| w.0 <= passed) {
            self.speak(key, voice);
        }
    }
}
