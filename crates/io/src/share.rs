//! Which server start of a root should hold each group (spec/DISK.md 2.14):
//! a pure function of the starts, and of who holds each group.

use std::collections::BTreeMap;

use wire::num::len64;

/// A group: its table's name, and its number.
pub(crate) type Of = (String, u16);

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

/// Whom start `me` of `starts` asks for a group, and its turn to: the start
/// with the most, the higher word first, while that has at least two more
/// than `me`; and how many come before `me`, those with fewer and the lower
/// words of those with as few. `holders` has the word of each group's holder:
/// nobody asks while one is not among `starts`.
pub fn asks(starts: &[u64], holders: impl IntoIterator<Item = Option<u64>>, me: u64) -> Option<(u64, u64)> {
    let mut has: Vec<(usize, u64)> = starts.iter().map(|&word| (0, word)).collect();
    for holder in holders {
        has.iter_mut().find(|(_, word)| Some(*word) == holder)?.0 += 1;
    }
    has.sort_unstable();
    let turn = has.iter().position(|(_, word)| *word == me)?;
    let &(most, from) = has.last()?;
    (most >= has[turn].0 + 2).then_some((from, len64(&has[..turn])))
}

/// The ask for a group of another start's, which evens the share out (DISK
/// 2.14, the share's third step).
#[derive(Debug, Default)]
pub(crate) struct Evens {
    /// The starts, while one has at least two groups more than this one, and
    /// since when they are the same.
    uneven: Option<(Vec<u64>, u64)>,
    /// The group asked for last, until this start holds it; when; and
    /// whether the ask is over with nothing got.
    asked: Option<(Of, u64, bool)>,
}

impl Evens {
    /// This start asks for nothing now: no start has so many more.
    pub(crate) fn even(&mut self) {
        self.uneven = None;
    }

    /// The group whose ask is out.
    pub(crate) fn out(&self) -> Option<&Of> {
        self.asked.as_ref().filter(|(.., over)| !over).map(|(of, ..)| of)
    }

    /// This start's take met a live holder of `group` at `now`. An ask for it
    /// that was lost, or that its holder passed over, or whose group its last
    /// holder took back, is over then, once `settle` went by: while the take
    /// hangs, one more group would be let go for nobody.
    pub(crate) fn met(&mut self, group: &Of, now: u64, settle: u64) {
        if let Some((of, at, over)) = &mut self.asked {
            *over |= of == group && now >= at.saturating_add(settle);
        }
    }

    /// Whether a start whose turn is `turn` asks at `now`: once `starts` have
    /// been the same for `settle`, and for as long again for each before it,
    /// which may not have the table open.
    pub(crate) fn due(&mut self, starts: Vec<u64>, turn: u64, now: u64, settle: u64) -> bool {
        let (_, since) = match self.uneven.take() {
            Some(same) if same.0 == starts => self.uneven.insert(same),
            _ => self.uneven.insert((starts, now)),
        };
        now.saturating_sub(*since) >= settle.saturating_mul(turn + 1)
    }

    /// The one of `groups` that is asked for at `now`: the last by name, or,
    /// after one that was not given, the next before it, if any, so that one
    /// whose calls never end in time keeps no other from moving.
    pub(crate) fn ask(&mut self, groups: impl Iterator<Item = Of>, now: u64) -> Option<Of> {
        let last = self.asked.take().map(|(of, ..)| of);
        let group = groups.max_by_key(|of| (last.as_ref().is_some_and(|last| of < last), of.clone()))?;
        self.asked = Some((group.clone(), now, false));
        Some(group)
    }

    /// The take of `group` is done.
    pub(crate) fn taken(&mut self, group: &Of) {
        self.asked.take_if(|(of, ..)| of == group);
    }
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

    #[test]
    fn a_start_asks_the_one_with_the_most_in_its_turn() {
        let all = |starts: &[u64], holders: &[u64]| -> Vec<_> {
            starts.iter().map(|&me| asks(starts, holders.iter().map(|&h| Some(h)), me)).collect()
        };
        assert_eq!(all(&[1, 2], &[1, 1]), [None, Some((1, 0))]);
        assert_eq!(all(&[1, 2], &[1, 1, 2]), [None, None]);
        assert_eq!(all(&[1, 2, 3], &[2, 2, 2]), [Some((2, 0)), None, Some((2, 1))]);
        // The higher word of those with the most.
        assert_eq!(all(&[1, 2, 3], &[1, 1, 2, 2]), [None, None, Some((2, 0))]);
        // A group with no holder among them goes first.
        assert_eq!(all(&[1, 2], &[1, 1, 9]), [None, None]);
        assert_eq!(asks(&[1, 2], [Some(1), Some(1), None], 2), None);
        assert_eq!(asks(&[], [], 2), None);
    }

    #[test]
    fn an_ask_waits_for_the_starts_to_settle_and_for_those_before_it() {
        let mut e = Evens::default();
        assert!(!e.due(vec![1, 2], 0, 100, 30));
        assert!(!e.due(vec![1, 2], 0, 129, 30));
        assert!(e.due(vec![1, 2], 0, 130, 30));
        // One before it that never asks costs as long again.
        assert!(!e.due(vec![1, 2], 1, 159, 30));
        assert!(e.due(vec![1, 2], 1, 160, 30));
        // Another start, or even for a while, and it begins again.
        assert!(!e.due(vec![1, 2, 3], 0, 161, 30));
        e.even();
        assert!(!e.due(vec![1, 2, 3], 0, 200, 30));
        assert!(e.due(vec![1, 2, 3], 0, 230, 30));
        // One ask at a time, until it is held, or as long went by and its
        // take met who holds it.
        let of = |g: u16| (String::from("orders"), g);
        let all = || [1, 0, 2].into_iter().map(of);
        assert_eq!(e.ask(all(), 230), Some(of(2)));
        for (group, now, out) in [(2, 259, true), (1, 300, true), (2, 300, false)] {
            e.met(&of(group), now, 30);
            assert_eq!(e.out(), out.then_some(&of(2)), "group {group} met at {now}");
        }
        // After one not given the next before it, and after the first the last.
        assert_eq!([300, 330, 360].map(|now| e.ask(all(), now)), [Some(of(1)), Some(of(0)), Some(of(2))]);
        e.taken(&of(1));
        assert_eq!(e.out(), Some(&of(2)));
        e.taken(&of(2));
        assert_eq!(e.out(), None);
        assert_eq!(e.ask(all(), 361), Some(of(2)));
        assert_eq!(e.ask([].into_iter(), 391), None);
    }
}
