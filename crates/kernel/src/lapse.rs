//! A session's lapse in a group (DESIGN 6, stage L; V5-54; the server
//! page's 2.12 item 5).
//!
//! Once `#sessions` has committed a session's lapse, Node feeds every
//! other group it holds the session's id ([`Input::Lapsed`]). The group
//! keeps the sessions fed, on every copy. The first time its leader meets
//! an attempt of a fed session that is not a repeat, while its log holds
//! no end of that session, it ends the session in its own log: it refuses
//! that attempt `lapsed` and logs the refusal, a first send's too. Every
//! copy that applies, folds or replays that record knows the session
//! ended, and its judge refuses each later attempt of the session `lapsed`
//! (`client-sessions.5`), an answer that never goes before the end has
//! committed (`client-sessions.9`).
//!
//! **Two layers, as the streams' are.** The ended sessions
//! this copy applied, and those at the log end only: ends the judge took
//! and ends a gain's or a drop's fold met in the tail. The log end's layer
//! is emptied wherever the streams' log end goes back to the applied state.
//!
//! **The end raises no mark.** Its record carries the
//! attempt's numbers, but no one notes it in the stream table, so an
//! attempt of the session below its number that was never taken meets the
//! check, and is told `lapsed`, never `done`.
//!
//! [`Input::Lapsed`]: crate::Input::Lapsed
use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use wire::answer::LAPSED;
use wire::record::{Body, Outcome, MARK_STREAM};

use crate::streams::OWN;

/// The sessions a group was fed and the sessions it ended.
#[derive(Debug, Default)]
pub(crate) struct Lapses {
    /// Whether any session was ever fed or ended here: the judge's one load
    /// while none was. Once one was, the check looks a session up in two
    /// sets and in the short list of ends not yet applied.
    on: bool,
    /// The sessions whose lapse `#sessions` has committed, as Node fed them.
    fed: BTreeSet<u64>,
    /// The sessions whose end this copy has applied.
    applied: BTreeSet<u64>,
    /// The sessions ended at the log end only, past the applied state: an
    /// end leaves it when this copy applies it, so it holds only the ends
    /// not yet applied.
    end: Vec<u64>,
}

/// What the check finds of an attempt's session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lapse {
    /// Not fed and not ended, or a stream no lease binds: on to the gap check.
    No,
    /// Fed, and not ended at the log end: this attempt ends it.
    Fed,
    /// Ended at the log end: `lapsed`, with no record.
    Ended,
}

impl Lapses {
    /// What a group that begins again has of these: the sessions fed, which
    /// Node feeds once.
    pub(crate) fn again(self) -> Lapses {
        Lapses { applied: BTreeSet::default(), end: Vec::default(), ..self }
    }

    /// Node fed `session`: `#sessions` committed its lapse. Whether it was
    /// not fed before.
    ///
    /// # Panics
    /// On a stream with bit 63 set, a deriver reader's, or on the slot
    /// leader's own stream, 0, neither of which a lease binds:
    /// Node's fault.
    pub(crate) fn feed(&mut self, session: u64) -> bool {
        assert!(
            session & MARK_STREAM == 0,
            "kernel: a lapse fed for stream {session:#x}, a deriver reader's, which has no lease"
        );
        assert!(session != OWN, "kernel: a lapse fed for stream 0, the slot leader's own, which has no lease");
        self.on = true;
        self.fed.insert(session)
    }

    /// What the check finds of `stream`'s session at the log end. A stream
    /// with bit 63 set has no lease and passes by.
    #[inline]
    pub(crate) fn of(&self, stream: u64) -> Lapse {
        if !self.on || stream & MARK_STREAM != 0 {
            return Lapse::No;
        }
        if self.applied.contains(&stream) || self.end.contains(&stream) {
            Lapse::Ended
        } else if self.fed.contains(&stream) {
            Lapse::Fed
        } else {
            Lapse::No
        }
    }

    /// The judge ended `session` at the log end, or a fold met its end in
    /// the tail.
    pub(crate) fn ended_at_end(&mut self, session: u64) {
        self.on = true;
        if !self.end.contains(&session) {
            self.end.push(session);
        }
    }

    /// This copy applied `session`'s end: it moves to the applied layer.
    pub(crate) fn ended_applied(&mut self, session: u64) {
        self.on = true;
        self.applied.insert(session);
        if let Some(at) = self.end.iter().position(|&s| s == session) {
            self.end.swap_remove(at);
        }
    }

    /// The log end goes back to the applied state.
    pub(crate) fn reset_end(&mut self) {
        self.end.clear();
    }

    /// The sessions whose end this copy has applied, rising: a snapshot's
    /// table of them (`snap.rs`; `client-sessions.5`'s need, SHAPES 9
    /// field 8 table 5).
    pub(crate) fn applied(&self) -> impl Iterator<Item = u64> + '_ {
        self.applied.iter().copied()
    }

    /// Whether `session` was fed: a new leader removes its tied rows
    /// (`ties.rs`).
    pub(crate) fn is_fed(&self, session: u64) -> bool {
        self.fed.contains(&session)
    }
}

/// The session a record ends, if it is a session's end: a refusal outcome
/// with code 60.
#[must_use]
pub(crate) fn ends(body: &Body<'_>) -> Option<u64> {
    match *body {
        Body::Outcome { outcome: Outcome::Refusal(LAPSED), numbers, .. } => Some(numbers.stream),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Lapse, Lapses};

    /// An end leaves the log end's list once applied, so the list holds
    /// only the ends not yet applied and the check's walk of it stays short
    /// over a term.
    #[test]
    fn an_applied_end_leaves_the_log_end_s_list() {
        let mut l = Lapses::default();
        for s in 1..=100 {
            l.feed(s);
            l.ended_at_end(s);
            l.ended_applied(s);
        }
        assert!(l.end.is_empty(), "{} ends left at the log end", l.end.len());
        assert_eq!((l.of(1), l.of(100), l.of(101)), (Lapse::Ended, Lapse::Ended, Lapse::No));
        // One not yet applied stays, and goes at a reset.
        l.feed(101);
        l.ended_at_end(101);
        assert_eq!((l.end.len(), l.of(101)), (1, Lapse::Ended));
        l.reset_end();
        assert_eq!(l.of(101), Lapse::Fed);
    }
}
