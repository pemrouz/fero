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

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use raft::raftpb as pb;
use rule::rule;
use wire::tape::Group;

use super::{Drive, Key, Said};

/// What waits for a look.
#[derive(Debug)]
enum Voice {
    /// A read index Raft gave this server's own fresh point.
    Read { index: u64, point: u64 },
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

    pub(super) fn voice_read(&mut self, key: Key, index: u64, point: u64) {
        self.voice(key, Voice::Read { index, point });
    }

    pub(super) fn voice_peer(&mut self, key: Key, m: pb::Message) {
        self.voice(key, Voice::Peer(Box::new(m)));
    }

    fn speak(&mut self, key: Key, voice: Voice) {
        match voice {
            Voice::Read { index, point } => self.said.push((key, Said::Read { index, point })),
            Voice::Peer(m) => self.send(key, &m, true),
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
