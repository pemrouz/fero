//! The grant a group's leader hands with each answer to a write
//! (`admission-credits.3`; spec/SURFACE.md 5.19 pick 11, V5-95): how many
//! writes a client may keep outstanding to the group. It is read from the
//! leader's Raft as it stands, with no clock and no tape byte, so a replay
//! hands the same grants.

impl super::Drive {
    /// The grant of `key`'s copy, none while it does not lead: the most
    /// (`Dials::grant`) while its uncommitted bytes are at most a quarter
    /// of Raft's cap (none for a cap of 0, as Raft reads it), then down in
    /// a line to 1 at the cap, and back up as the commit catches up. Off,
    /// the most under any load. A most of 0 is read as 1, since a grant of
    /// 0 does not decode. The line's division is worked only past the
    /// quarter, so a quiet group pays a compare.
    pub(crate) fn grant(&self, key: super::Key) -> Option<u64> {
        let c = self.copies.get(&key).filter(|c| c.lt.is_some())?;
        let (most, cap) =
            (self.dials.grant.max(1), if self.dials.uncommitted == 0 { u64::MAX } else { self.dials.uncommitted });
        let (past, span) = (c.node.uncommitted_size().clamp(cap / 4, cap) - cap / 4, cap - cap / 4);
        let line = (past > 0).then(|| 1 + u128::from(most - 1) * u128::from(span - past) / u128::from(span));
        Some(rule::rule!("admission-credits.3", line.map_or(most, |l| u64::try_from(l).unwrap_or(most)), off = most))
    }
}
