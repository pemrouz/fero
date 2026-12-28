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
    /// the most under any load.
    pub(crate) fn grant(&self, key: super::Key) -> Option<u64> {
        let c = self.copies.get(&key).filter(|c| c.lt.is_some())?;
        let (most, cap) =
            (self.dials.grant, if self.dials.uncommitted == 0 { u64::MAX } else { self.dials.uncommitted });
        let room = u128::from(cap - c.node.uncommitted_size().clamp(cap / 4, cap));
        let line = 1 + u128::from(most.saturating_sub(1)) * room / u128::from(cap - cap / 4);
        Some(rule::rule!("admission-credits.3", u64::try_from(line).unwrap_or(most), off = most))
    }
}
