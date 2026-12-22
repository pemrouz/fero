//! The lapse's `io` half (spec/SHELL.md 2.15 item 3, "A session's lapse";
//! as built at HT5, pick 4): under `group`, where each lapse stands
//! between its two phases, and the life's lapsed set.
//!
//! One lock holds it all: the lapsed set; each lapse between its phases,
//! with its `#sessions` open, the thread that waits to apply it, its
//! sessions, the threads told of it and those whose acknowledgement is
//! owed; and the line queue of every thread a lapse is told to, the
//! front's from the start and each group thread's from its first open on.
//! A `#sessions` thread's form 2 is kept and handed in one hold of the
//! lock, and an open's threads are joined and its form 4 read in one hold
//! too, so a lapse's form 2 either reaches a thread made at an open or
//! that thread's form 4 names the lapse's sessions as waiting (HT3's
//! review, item 10 (b)). The last acknowledgement hands the sender form
//! 3; form 7 with 1 puts the sessions in the lapsed set and goes to every
//! thread but the resource's two; a `#sessions` open closed between the
//! phases lets every thread told of it go with form 7 with 0.
//!
//! An open's two threads are handed nothing from the moment its form 4 is
//! read until its form 10 and form 4 are on their queues: what comes
//! meanwhile waits in the lapses and follows them, so no thread steps a
//! lapse's form 7 before the form 4 that names it waiting.
//!
//! The kernel threads reach it through its methods alone: their files
//! name no lock.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use wire::tape::{put_hand, sessions, Hand};

use crate::kthread::Lined;
use crate::port::Lane;

/// One lapse between its two phases.
#[derive(Debug)]
struct Lapsing {
    /// The `#sessions` open, and the thread that waits to apply the entry.
    resource: u64,
    sender: u64,
    /// The sessions, as form 2's list carries them.
    sessions: Vec<u8>,
    /// The threads told of it, by form 2 or by form 4, and those whose
    /// acknowledgement of form 2 is owed.
    told: BTreeSet<u64>,
    owed: BTreeSet<u64>,
}

#[derive(Debug, Default)]
struct Inner {
    lanes: BTreeMap<u64, Lane<Lined>>,
    lapsed: BTreeSet<u64>,
    lapsing: Vec<Lapsing>,
    /// An open's two threads, from its form 4's reading until its forms
    /// are on their queues, and what waits for them meanwhile.
    opening: Option<([u64; 2], Vec<Waits>)>,
}

/// A hand-off kept for one of an open's two threads: the thread and the
/// body.
type Waits = (u64, Vec<u8>);

impl Inner {
    /// `body` handed to thread `t`, behind an open's forms that are not
    /// on its queue yet.
    fn give(&mut self, t: u64, body: Vec<u8>) {
        if let Some((two, waits)) = self.opening.as_mut() {
            if two.contains(&t) {
                waits.push((t, body));
                return;
            }
        }
        if let Some(lane) = self.lanes.get(&t) {
            let _ = lane.give(Lined::Hand(body));
        }
    }
}

/// The lapses of a life under `group`.
#[derive(Debug, Default)]
pub struct Lapses {
    inner: Mutex<Inner>,
    /// A test's switch, never set in the product: a form 2 waits, inside
    /// the lock, until it is let go (HT3's review item 10 (b)'s row).
    hold: AtomicBool,
    /// Whether a form 2 waits at the switch now.
    holding: AtomicBool,
    /// Whether an open waits for the lock now, for the test's switch.
    opening: AtomicBool,
}

impl Lapses {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Thread `thread` is told of lapses from now on, by `lane`: the front
    /// at the start.
    pub fn join(&self, thread: u64, lane: Lane<Lined>) {
        self.inner().lanes.insert(thread, lane);
    }

    /// Form 2, `body`, from `sender`, a thread of `#sessions` open
    /// `resource`, whose two threads are `two`: kept, and handed to every
    /// thread told of lapses but the two.
    pub fn coming(&self, sender: u64, two: [u64; 2], resource: u64, list: &[u8], body: &[u8]) {
        let mut inner = self.inner();
        self.held_here();
        let others: BTreeSet<u64> = inner.lanes.keys().copied().filter(|t| !two.contains(t)).collect();
        for &t in &others {
            inner.give(t, body.to_vec());
        }
        inner.lapsing.push(Lapsing { resource, sender, sessions: list.to_vec(), told: others.clone(), owed: others });
    }

    /// Form 7 with 1, `body`, from `sender`: its sessions lapsed, handed
    /// to every thread told of lapses but the two.
    pub fn applied(&self, sender: u64, two: [u64; 2], resource: u64, list: &[u8], body: &[u8]) {
        let mut inner = self.inner();
        inner.lapsing.retain(|l| l.sender != sender || l.resource != resource);
        inner.lapsed.extend(sessions(list));
        let others: Vec<u64> = inner.lanes.keys().copied().filter(|t| !two.contains(t)).collect();
        for t in others {
            inner.give(t, body.to_vec());
        }
    }

    /// Thread `from` holds the lapse of `list` of open `resource` (its
    /// form 3, `body`): once every thread form 2 went to has said so, the
    /// sender is handed form 3.
    pub fn held(&self, from: u64, resource: u64, list: &[u8], body: &[u8]) {
        let mut inner = self.inner();
        let Some(l) = inner.lapsing.iter_mut().find(|l| l.resource == resource && l.sessions == list) else {
            return;
        };
        if l.owed.remove(&from) && l.owed.is_empty() {
            let sender = l.sender;
            inner.give(sender, body.to_vec());
        }
    }

    /// At an open whose threads are `two`, `made` the threads made for it:
    /// they are told of lapses from now on, the two are told of each lapse
    /// that waits, and form 4's lists, the lapsed sessions and those whose
    /// lapse waits, are read, in one hold. Until [`Lapses::forms_given`],
    /// what the two are handed waits.
    pub fn opened(&self, made: &[(u64, Lane<Lined>)], two: [u64; 2]) -> (Vec<u64>, Vec<u64>) {
        self.opening.store(true, Ordering::Release);
        let mut inner = self.inner();
        self.opening.store(false, Ordering::Release);
        for (t, lane) in made {
            inner.lanes.insert(*t, lane.clone());
        }
        inner.opening = Some((two, Vec::new()));
        let mut waiting = BTreeSet::new();
        for l in &mut inner.lapsing {
            waiting.extend(sessions(&l.sessions));
            l.told.extend(two);
        }
        (inner.lapsed.iter().copied().collect(), waiting.into_iter().collect())
    }

    /// The open's forms are on its two threads' queues: what waited for
    /// them is handed, in its order.
    pub fn forms_given(&self) {
        let mut inner = self.inner();
        let Some((_, waits)) = inner.opening.take() else { return };
        for (t, body) in waits {
            inner.give(t, body);
        }
    }

    /// After a close: each lapse of a `#sessions` open no longer `open`
    /// is never applied in this life, so every thread told of it is
    /// handed form 7 with 0, behind the form 2 it had.
    pub fn closed(&self, open: impl Fn(u64) -> bool) {
        let mut inner = self.inner();
        if inner.lapsing.iter().all(|l| open(l.resource)) {
            return;
        }
        let (kept, gone): (Vec<Lapsing>, Vec<Lapsing>) =
            std::mem::take(&mut inner.lapsing).into_iter().partition(|l| open(l.resource));
        inner.lapsing = kept;
        for l in gone {
            let mut body = Vec::new();
            put_hand(&mut body, &Hand::Applied { resource: l.resource, sessions: &l.sessions, applied: false });
            for &t in &l.told {
                inner.give(t, body.clone());
            }
        }
    }

    /// The test's switch: on, the next form 2 waits inside the lock until
    /// it is turned off.
    pub fn hold(&self, on: bool) {
        self.hold.store(on, Ordering::Release);
    }

    /// Whether a form 2 waits at the test's switch now.
    #[must_use]
    pub fn holding(&self) -> bool {
        self.holding.load(Ordering::Acquire)
    }

    /// Whether an open waits for the lock now: a test lets the switch go
    /// once one does.
    #[must_use]
    pub fn open_waits(&self) -> bool {
        self.opening.load(Ordering::Acquire)
    }

    /// The test's switch's wait.
    fn held_here(&self) {
        if !self.hold.load(Ordering::Acquire) {
            return;
        }
        self.holding.store(true, Ordering::Release);
        while self.hold.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(1));
        }
        self.holding.store(false, Ordering::Release);
    }
}
