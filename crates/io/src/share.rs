//! Which server start of a root should hold each group (spec/DISK.md 2.14):
//! a pure function of the starts, and of who holds each group.

use std::collections::BTreeMap;

/// Where each free group goes: in the order of `groups`, to the start of
/// `starts`, which are words, that has the fewest so far, the lower first. A
/// group comes with the word of its holder; it is free with none, or one that
/// is not among `starts`. Nowhere, with no start.
pub fn share<K: Ord>(starts: &[u64], groups: impl IntoIterator<Item = (K, Option<u64>)>) -> BTreeMap<K, u64> {
    let mut has: Vec<(usize, u64)> = starts.iter().map(|&word| (0, word)).collect();
    let mut free = Vec::new();
    for (group, holder) in groups {
        match has.iter_mut().find(|(_, word)| Some(*word) == holder) {
            Some(held) => held.0 += 1,
            None => free.push(group),
        }
    }
    let least = |group| {
        let (count, word) = has.iter_mut().min()?;
        *count += 1;
        Some((group, *word))
    };
    free.into_iter().map_while(least).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the free ones of `holders`' groups go, in their order.
    fn goes(starts: &[u64], holders: &[u64]) -> Vec<u64> {
        share(starts, holders.iter().map(|&h| Some(h)).enumerate()).into_values().collect()
    }

    #[test]
    fn a_dead_start_s_groups_are_spread_over_those_left() {
        assert_eq!(goes(&[1], &[9, 9, 9]), [1, 1, 1]);
        assert_eq!(goes(&[1, 2, 3], &[9, 9, 9, 9, 9]), [1, 2, 3, 1, 2]);
        // Those held stay, and who has the fewest comes first.
        assert_eq!(goes(&[1, 2], &[9, 1, 9, 1, 9, 9]), [2, 2, 1, 2]);
        assert_eq!(goes(&[1, 2], &[1, 2, 2]), []);
    }

    #[test]
    fn a_group_goes_nowhere_with_no_start() {
        assert_eq!(goes(&[], &[9, 9]), []);
        assert_eq!(share(&[], [("orders", None)]), BTreeMap::new());
    }
}
