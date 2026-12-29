//! The grant a group's leader hands with each answer to a write
//! (`admission-credits.3`; spec/SURFACE.md 5.19 pick 11, V5-99): how many
//! writes a client may keep outstanding to the group. It is read from the
//! leader's Raft as it stands, with no clock and no tape byte, so a replay
//! hands the same grants.

impl super::Drive {
    /// The grant of `key`'s copy, none while it does not lead: the line's
    /// at its uncommitted bytes ([`grant_line`]). Off, the most under any
    /// load.
    pub(crate) fn grant(&self, key: super::Key) -> Option<u64> {
        let c = self.copies.get(&key).filter(|c| c.lt.is_some())?;
        let (most, cap) = (self.dials.grant, self.dials.uncommitted);
        Some(rule::rule!("admission-credits.3", grant_line(most, cap, c.node.uncommitted_size()), off = most.max(1)))
    }
}

/// The line: the grant at `used` bytes not yet committed, under Raft's cap
/// of `cap` (`Dials::uncommitted`) and a most of `most` (`Dials::grant`).
/// The most up to a quarter of the cap, then down in a line to 1 at the
/// cap and past it. A cap of 0 is none, as Raft reads it, and a most of 0
/// is read as 1, since a grant of 0 does not decode. Past the quarter the
/// most falls by its share of the rest of the cap, rounded up, so by at
/// most `most - 1`; that is worked in `u128`, since a most times a cap may
/// pass a `u64`, and only past the quarter, so a quiet group pays a
/// compare.
#[must_use]
pub fn grant_line(most: u64, cap: u64, used: u64) -> u64 {
    let (most, past) = (most.max(1), u128::from(used.min(cap).saturating_sub(cap / 4)));
    let fall = if past == 0 { 0 } else { (u128::from(most - 1) * past).div_ceil(u128::from(cap - cap / 4)) };
    most - u64::try_from(fall).expect("kernel: a grant falls by less than its most")
}
