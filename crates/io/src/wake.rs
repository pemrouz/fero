//! The main thread's wake under a kernel thread a group (spec/SHELL.md
//! 2.15 item 3, "The wake", and as built at HT4, pick 11): the woken set
//! and the taken flag, atomics in a file of their own, so no kernel thread
//! waits on them and no kernel-thread file names a lock.
//!
//! A thread whose Node wakes marks itself woken. `io` wakes the main
//! thread when the woken set is not empty and the main thread has taken
//! since `io`'s last wake, and looks at both at each thread's wake and at
//! the end of each take (`main-wake.1`'s `io` site). So a thread that wakes
//! while a turn hands out an earlier gather is gathered by the next turn,
//! and no wake is owed while the main thread has not taken. Off, every
//! thread's wake wakes the main thread.
//!
//! The wake itself is called under a mutex, since the addon's is no
//! `Sync` function; only the thread that takes the taken flag calls it, so
//! while `main-wake.1` holds no two threads ever reach it at once.
//!
//! Four atomics are `SeqCst`: the add to the woken count and its load in
//! the look, the store to the taken flag and its swap in the look. Each
//! side writes one and then reads the other (a kernel thread adds to the count, then
//! swaps the flag; the main thread stores the flag, then loads the count).
//! With only release and acquire, a CPU may let each read run before its
//! own write is seen by the other side (on x86 too: a store may wait in a
//! buffer while a later load goes ahead), so both could miss and no wake
//! would be given while a thread is woken. One total order over the four
//! rules that out: whichever write comes second in it sees the first
//! (HT4's review, pick 4).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rule::rule;

use crate::kthread::{Stats, Wake};

/// The hook every kernel thread and the hub share.
pub struct Hook {
    /// How many threads are woken and not yet gathered.
    woken: AtomicU64,
    /// Whether the main thread has taken since the last wake.
    taken: AtomicBool,
    /// The main thread's wake.
    wake: Mutex<Option<Wake>>,
    /// The front's stats, whose wake count the main thread's wait reads.
    front: Arc<Stats>,
}

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hook")
            .field("woken", &self.woken.load(Ordering::Relaxed))
            .field("taken", &self.taken.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl Hook {
    /// A hook over the main thread's `wake`, counting wakes on `front`;
    /// the main thread counts as having taken.
    #[must_use]
    pub fn new(wake: Option<Wake>, front: Arc<Stats>) -> Hook {
        Hook { woken: AtomicU64::new(0), taken: AtomicBool::new(true), wake: Mutex::new(wake), front }
    }

    /// A kernel thread's Node woke: the thread marks itself in the set
    /// (`mine`, its own flag), then the hook looks.
    pub fn woke(&self, mine: &AtomicBool) {
        if !mine.swap(true, Ordering::AcqRel) {
            self.woken.fetch_add(1, Ordering::SeqCst);
        }
        rule!("main-wake.1", self.look(), off = self.give());
    }

    /// The hub gathers a woken thread: its mark is taken off. Whether it
    /// was woken.
    pub fn gather(&self, mine: &AtomicBool) -> bool {
        let was = mine.swap(false, Ordering::AcqRel);
        if was {
            self.woken.fetch_sub(1, Ordering::AcqRel);
        }
        was
    }

    /// A take ended: the main thread has taken, and the hook looks.
    pub fn took(&self) {
        self.taken.store(true, Ordering::SeqCst);
        self.look();
    }

    /// The wake, when a thread is woken and the main thread has taken
    /// since the last.
    fn look(&self) {
        // SeqCst, with the add in `woke` and the store in `took`: see the
        // file's head.
        if self.woken.load(Ordering::SeqCst) > 0 && self.taken.swap(false, Ordering::SeqCst) {
            self.give();
        }
    }

    /// One wake given: counted before the call, as the one kernel thread
    /// counts it (H6's review, bug 1).
    fn give(&self) {
        self.front.wakes.fetch_add(1, Ordering::Release);
        if let Some(w) = self.wake.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            w();
        }
    }

    /// How many threads are woken now, for tests.
    #[must_use]
    pub fn woken(&self) -> u64 {
        self.woken.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Row 17's half on the hook alone: one wake until a take, however many
    /// threads wake, and a thread that wakes during a turn wakes the main
    /// thread again at the take's end.
    #[test]
    fn one_wake_until_a_take() {
        let front = Arc::new(Stats::default());
        let hook = Hook::new(None, Arc::clone(&front));
        let (a, b) = (AtomicBool::new(false), AtomicBool::new(false));
        hook.woke(&a);
        hook.woke(&b);
        hook.woke(&a);
        assert_eq!(front.wakes.load(Ordering::Acquire), 1, "one wake until a take");
        assert!(hook.gather(&a) && hook.gather(&b) && !hook.gather(&a));
        // The turn hands the gather out; a thread wakes before its take ends.
        hook.woke(&a);
        assert_eq!(front.wakes.load(Ordering::Acquire), 1, "no wake while the main thread has not taken");
        hook.took();
        assert_eq!(front.wakes.load(Ordering::Acquire), 2, "the next turn gathers it");
        assert!(hook.gather(&a));
        hook.took();
        assert_eq!(front.wakes.load(Ordering::Acquire), 2, "one wake for one woken set");
    }
}
