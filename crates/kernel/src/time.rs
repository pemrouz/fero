//! Writer time (DESIGN 2.2; SHAPES 5.3 field 7): the last batch time
//! applied, and the last at the log end.
//!
//! The apply raises the applied time from each batch's head. The log-end
//! time moves when a batch is sealed, stamped with the clock but never
//! below it (`writer-time.3`, step B6), and at a gain's fold (step B7).
//! Until then it stays where a new copy starts it, at 0.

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
