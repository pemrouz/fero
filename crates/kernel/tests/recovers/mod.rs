//! The recover command's rows (spec/HEAL.md 2.15): each row a few inputs
//! to `kernel::recover` and what it must give, and rows that draw small
//! groups under a plain Raft stand-in, lose copies and recover them
//! (`world.rs`). A row returns `Err` naming what it found when the code
//! gives something else, so a planted mistake can be told by the rows it
//! turns red (`tests/recover.rs`).

#![allow(dead_code)]

pub mod rows;
pub mod world;

use kernel::recover::{Fx, Log, Outcome, Recover, Run, Taken, NEVER};
pub use rule::plants::{same, Table};

/// `election.ms`, in milliseconds: the shell's 10 ticks of 50 ms.
pub const E: u64 = 500;
/// The steady clock when the operator asks.
pub const T0: u64 = 7_000_000;
/// The group every row recovers, and its incarnation before.
pub const GROUP: u16 = 3;
pub const INC: u64 = 2;
/// Peer ids, rising.
pub const P1: u64 = 11;
pub const P2: u64 = 22;
pub const P3: u64 = 33;
pub const P4: u64 = 44;
pub const P5: u64 = 55;

/// A copy's log as a row writes it: its peer id, term and commit, and the
/// term of each entry from index `first` on. A `first` above 1 is a
/// snapshot's index, whose term is the first one listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub peer: u64,
    pub term: u64,
    pub commit: u64,
    pub first: u64,
    pub terms: Vec<u64>,
}

/// A copy with no snapshot.
pub fn copy(peer: u64, term: u64, commit: u64, terms: &[u64]) -> Copy {
    Copy { peer, term, commit, first: 1, terms: terms.to_vec() }
}

/// A copy whose log starts at a snapshot of index `first`.
pub fn snapped(peer: u64, term: u64, commit: u64, first: u64, terms: &[u64]) -> Copy {
    Copy { peer, term, commit, first, terms: terms.to_vec() }
}

impl Copy {
    /// The last index, 0 for an empty log.
    pub fn last(&self) -> u64 {
        if self.terms.is_empty() {
            0
        } else {
            self.first + self.terms.len() as u64 - 1
        }
    }

    /// The term runs the answer carries.
    pub fn runs(&self) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        for (k, &t) in self.terms.iter().enumerate() {
            if runs.last().is_none_or(|r| r.term != t) {
                runs.push(Run { first: self.first + k as u64, term: t });
            }
        }
        runs
    }

    /// Its answer to the listing's ask.
    pub fn answer(&self, from: &mut Recover) -> Taken {
        let runs = self.runs();
        from.answered(self.peer, &Log { term: self.term, commit: self.commit, last: self.last(), runs: &runs })
    }
}

/// A recovery asked at `T0` of `voters`, each of `copies` answering, looked
/// at once `election.ms` has passed, with `heard` each voter's last ping
/// ([`NEVER`] for none, the default when `heard` is empty).
pub fn recover(voters: &[u64], copies: &[&Copy], heard: &[u64], list: bool) -> (Outcome, Fx) {
    recover_of(voters, &[], copies, heard, list)
}

/// [`recover`] of a config with `learners` too.
pub fn recover_of(voters: &[u64], learners: &[u64], copies: &[&Copy], heard: &[u64], list: bool) -> (Outcome, Fx) {
    let mut r = Recover::new(GROUP, INC, voters, learners, E, list, T0);
    for c in copies {
        c.answer(&mut r);
    }
    let heard = if heard.is_empty() { vec![NEVER; voters.len()] } else { heard.to_vec() };
    let mut fx = Fx::new();
    let out = r.look(T0 + E, &heard, &mut fx);
    (out, fx)
}

/// A recovery that must restart: its `Fx`, or why not.
pub fn restart(voters: &[u64], copies: &[&Copy]) -> Result<Fx, String> {
    restart_of(voters, &[], copies)
}

/// [`restart`] of a config with `learners` too.
pub fn restart_of(voters: &[u64], learners: &[u64], copies: &[&Copy]) -> Result<Fx, String> {
    match recover_of(voters, learners, copies, &[], false) {
        (Outcome::Restart, fx) => Ok(fx),
        (other, _) => Err(format!("the outcome is {other:?}, not a restart")),
    }
}
