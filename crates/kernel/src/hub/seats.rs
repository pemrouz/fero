//! Which kernel thread each group of a life runs on (spec/SHARED.md picks
//! 1 to 4), pure: the hub asks it at an open and tells it a close.
//!
//! With no limit each group's first open makes a thread, which is `group`
//! (spec/SHELL.md 2.15). With a limit of T an open makes threads until
//! there are T, and from then on a group goes to one that is there: the
//! one with the fewest open groups of its own kind, the app's or the
//! system's (a name that starts with `#`), then the fewest in all, then,
//! for a group 0, the fewest groups 0, then the lowest number. A
//! resource's two groups are never on one thread, and a group keeps its
//! thread for the life: a close frees its place in the counts, and the
//! next open of the name goes back to the same threads.
//!
//! It reads no clock and no load, so the same opens and closes in the same
//! order give the same threads.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use wire::num::{ix64, len64};

/// The threads of one resource's two groups, and whether this open makes
/// each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    /// Group 0's thread, the home thread, and group 1's.
    pub threads: [u64; 2],
    /// Whether each is made by this open: no group ran on it before.
    pub made: [bool; 2],
}

/// What one thread holds, open groups alone.
#[derive(Clone, Copy, Debug, Default)]
struct Load {
    /// Of apps' resources, and of the system's.
    kinds: [u64; 2],
    /// Those that are a group 0.
    homes: u64,
}

/// One name's threads for the life, and whether it is open.
#[derive(Clone, Copy, Debug)]
struct Pin {
    threads: [u64; 2],
    open: bool,
}

/// The seats of one life's groups.
#[derive(Clone, Debug)]
pub struct Seats {
    /// The most threads that hold groups; none for a thread a group.
    most: Option<u64>,
    /// Each thread made, thread k at place k - 1.
    loads: Vec<Load>,
    pins: BTreeMap<String, Pin>,
}

impl Seats {
    /// No thread made yet. `most` is T, the most threads that hold groups,
    /// the front apart; none gives each group a thread of its own.
    ///
    /// # Panics
    /// A limit under 2, which has no two threads for a resource's two
    /// groups: the caller's fault.
    #[must_use]
    pub fn new(most: Option<u64>) -> Seats {
        assert!(most.is_none_or(|t| t >= 2), "kernel: groups share at least two threads (spec/SHARED.md pick 1)");
        Seats { most, loads: Vec::new(), pins: BTreeMap::new() }
    }

    /// The resource `name` opens: its groups' threads.
    ///
    /// # Panics
    /// A name open already: the caller's fault.
    pub fn open(&mut self, name: &str) -> Seat {
        let kind = kind(name);
        if let Some(pin) = self.pins.get_mut(name) {
            assert!(!pin.open, "kernel: a resource takes its seats once an open");
            pin.open = true;
            let threads = pin.threads;
            self.sit(threads, kind, true);
            return Seat { threads, made: [false; 2] };
        }
        let (home, first) = self.seat(kind, None);
        let (other, second) = self.seat(kind, Some(home));
        let threads = [home, other];
        self.pins.insert(String::from(name), Pin { threads, open: true });
        self.sit(threads, kind, true);
        Seat { threads, made: [first, second] }
    }

    /// The resource `name` closes: its groups count no more, and its
    /// threads stay its own. One not open changes nothing.
    pub fn close(&mut self, name: &str) {
        let Some(pin) = self.pins.get_mut(name).filter(|p| p.open) else { return };
        pin.open = false;
        let threads = pin.threads;
        self.sit(threads, kind(name), false);
    }

    /// How many threads are made, the front apart: they are numbered from 1.
    #[must_use]
    pub fn made(&self) -> u64 {
        len64(&self.loads)
    }

    /// How many open groups thread `thread` holds; none for the front.
    #[must_use]
    pub fn held(&self, thread: u64) -> u64 {
        thread.checked_sub(1).and_then(|t| self.loads.get(ix64(t))).map_or(0, |l| l.kinds.iter().sum())
    }

    /// A group's thread at its first open, and whether it is made for it.
    /// `home` is group 0's thread when the group is group 1.
    fn seat(&mut self, kind: u16, home: Option<u64>) -> (u64, bool) {
        if self.most.is_none_or(|t| self.made() < t) {
            self.loads.push(Load::default());
            return (self.made(), true);
        }
        let k = wire::num::ix(u32::from(kind));
        let to = (1u64..)
            .zip(&self.loads)
            .filter(|&(n, _)| Some(n) != home)
            .min_by_key(|&(n, l)| {
                let all: u64 = l.kinds.iter().sum();
                (l.kinds[k], all, if home.is_none() { l.homes } else { 0 }, n)
            })
            .map(|(n, _)| n);
        (to.expect("kernel: a limit of at least two threads leaves one for each group"), false)
    }

    /// Counts a resource's two groups in on their threads, or out.
    fn sit(&mut self, threads: [u64; 2], kind: u16, comes: bool) {
        for (group, thread) in (0u64..).zip(threads) {
            let l = &mut self.loads[ix64(thread - 1)];
            let k = wire::num::ix(u32::from(kind));
            let home = u64::from(group == 0);
            if comes {
                l.kinds[k] += 1;
                l.homes += home;
            } else {
                l.kinds[k] -= 1;
                l.homes -= home;
            }
        }
    }
}

/// 0 for an app's resource, 1 for a system one.
fn kind(name: &str) -> u16 {
    u16::from(name.starts_with('#'))
}
