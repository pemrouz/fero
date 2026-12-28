//! Writer time (DESIGN 2.2; SHAPES 5.3 field 7): the last batch time
//! applied, and the last at the log end.
//!
//! The apply raises the applied time from each batch's head. The log-end
//! time moves when a batch is sealed, stamped with the clock but never
//! below it (`writer-time.3`), and at a gain's fold. Until then it stays
//! where a new copy starts it, at 0.
//!
//! The clock a leader stamps is its writer time from the
//! members' `PING`s (`writer-time.1`, `.2`): [`Readings`].

use alloc::vec;
use alloc::vec::Vec;

use wire::num::{ix, ix64, len64};

/// Each member's last clock reading, from its `PING`, and
/// this server's steady time when it came (spec/SHELL.md 2.6), by server
/// number; and the room the median sorts in, kept.
#[derive(Debug)]
pub(crate) struct Readings {
    by: Vec<Option<(u64, u64)>>,
    room: Vec<u64>,
    /// The last median given: the writer time as of the last step, which a
    /// park counts a wake's end and a lease's from.
    pub(crate) last: u64,
}

impl Readings {
    /// No reading yet, for a cluster of `servers`.
    pub(crate) fn new(servers: u32) -> Readings {
        Readings { by: vec![None; ix(servers)], room: Vec::with_capacity(ix(servers)), last: 0 }
    }

    /// Server `server`'s `PING` read `clock` at steady time `now`.
    pub(crate) fn came(&mut self, server: u32, clock: u64, now: u64) {
        if let Some(r) = self.by.get_mut(ix(server)) {
            *r = Some((clock, now));
        }
    }

    /// A leader's writer time at steady time `now`, its own wall clock
    /// `own`: the median of its own clock and each reading carried
    /// forward; with an even count, the lower of the two in the middle.
    pub(crate) fn median(&mut self, own: u64, now: u64) -> u64 {
        self.room.clear();
        self.room.push(own);
        // `writer-time.1` (no switch, server/DESIGN.md 4.4): a reading is
        // carried forward by this server's own steady clock since it came.
        for &(clock, at) in self.by.iter().flatten() {
            self.room.push(clock.saturating_add(now.saturating_sub(at)));
        }
        // `writer-time.2` (no switch): the median of the members' clocks,
        // the leader's own among them.
        self.room.sort_unstable();
        self.last = self.room[ix64((len64(&self.room) - 1) / 2)];
        self.last
    }
}

/// Writer time, applied and at the log end.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Time {
    pub(crate) applied: u64,
    pub(crate) end: u64,
}

impl Time {
    /// A batch stamped `time` was applied.
    pub(crate) fn apply(&mut self, time: u64) {
        self.applied = self.applied.max(time);
    }
}
