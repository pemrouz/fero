//! A session's lapse across the kernel threads (spec/SHELL.md 2.15, "A
//! session's lapse"): what `io` keeps between the two phases, in a file of
//! its own, so no kernel-thread file names a lock.
//!
//! A `#sessions` thread that comes to an entry that removes leases hands
//! form 2 to every other thread but its resource's other group's, and
//! waits. Each says it holds the sessions (form 3, to `io`); when the last
//! has, `io` hands form 3 to the thread that waits, which applies the
//! entry and hands form 7 to every thread alive then but the same one. The
//! sessions are then in the life's lapsed set, which a thread learns with
//! its first open (form 4), beside those whose lapse still waits.
//!
//! The [`Relay`] is one value under one lock: every kernel thread's line
//! queue, the lapsed set and each lapse between its phases. The kernel
//! threads and the line's hub call it; the lock is held only to queue
//! items, never over a wait, so a thread that finds it held goes on in the
//! time another's queueing takes. Under it an open's form 4 is read, its
//! threads noted as told and its hand-offs queued as one ([`Relay::open`]):
//! a lapse's form 2 reaches a new thread or its form 4 names the lapse's
//! sessions as waiting, and no form 7 falls between the reading of form 4
//! and its queueing.
//!
//! The relay carries registers too (`presence-rows.5`; spec/SHELL.md 2.15,
//! "A session's lapse"; spec/SURFACE.md 5.17 pick 3): a session a
//! `#sessions` thread's apply made known goes, as form 24, to every other
//! thread but the front, which holds no group, in one phase
//! ([`Relay::registered`]), and the life's known set, kept here, to a
//! thread's first open beside form 4, under the same hold, so no register
//! falls between.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use wire::tape::{put_hand, put_sessions, read_hand, sessions, Hand};
use wire::Keys;

use crate::kthread::Lined;
use crate::port::Lane;

/// A lapse between its two phases.
#[derive(Debug)]
struct Lapsing {
    /// The `#sessions` open's resource number.
    resource: u64,
    /// The thread that waits to apply the entry.
    sender: u64,
    /// The sessions it lapses.
    sessions: Vec<u64>,
    /// The threads told it is coming, by form 2 or by form 4.
    told: BTreeSet<u64>,
    /// Those form 2 went to that have not said yet that they hold it.
    owed: BTreeSet<u64>,
}

/// What the lock covers.
#[derive(Debug)]
struct Lapses {
    /// Each kernel thread's line queue, by its number.
    lanes: Vec<Lane<Lined>>,
    /// The sessions whose lapse this life applied.
    lapsed: BTreeSet<u64>,
    /// The sessions known: registered on a `#sessions` thread, and not
    /// lapsed since.
    known: BTreeSet<u64>,
    /// The lapses between their phases.
    waiting: Vec<Lapsing>,
}

/// A server's lapses, which its kernel threads and its line's hub share.
#[derive(Debug)]
pub struct Relay(Mutex<Lapses>);

/// An open under the relay's lock: form 4's lists read, its threads noted
/// as told; the caller queues the open's hand-offs and lets it go.
#[derive(Debug)]
pub struct Opening<'a> {
    held: MutexGuard<'a, Lapses>,
    /// Form 4's sessions whose lapse waits.
    waiting: Vec<u64>,
}

impl Opening<'_> {
    /// Form 4's two lists: the life's lapsed sessions, and those whose
    /// lapse waits, each rising.
    #[must_use]
    pub fn lists(&self) -> (Vec<u64>, Vec<u64>) {
        (self.held.lapsed.iter().copied().collect(), self.waiting.clone())
    }

    /// Form 24's list: the life's known sessions, rising.
    #[must_use]
    pub fn known(&self) -> Vec<u64> {
        self.held.known.iter().copied().collect()
    }
}

impl Lapses {
    /// `body`, a hand-off, on the line queue of each thread of `to`. A
    /// thread that has ended takes none: the process is stopping.
    fn hand(&self, to: &BTreeSet<u64>, body: &[u8]) {
        for lane in to.iter().filter_map(|&t| self.lanes.get(ix(t))) {
            let _ = lane.give(Lined::Hand(body.to_vec()));
        }
    }

    /// Every thread but `sender` and `other`.
    fn others(&self, sender: u64, other: Option<u64>) -> BTreeSet<u64> {
        (0u64..).zip(&self.lanes).map(|(t, _)| t).filter(|&t| t != sender && Some(t) != other).collect()
    }
}

impl Relay {
    /// A life's relay, over the front thread's line queue.
    #[must_use]
    pub fn new(front: Lane<Lined>) -> Relay {
        let lanes = vec![front];
        Relay(Mutex::new(Lapses { lanes, lapsed: BTreeSet::new(), known: BTreeSet::new(), waiting: Vec::new() }))
    }

    /// The lock; a holder that panicked left nothing half done that the
    /// halt which follows reads.
    fn held(&self) -> MutexGuard<'_, Lapses> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An open of a resource whose groups run on `threads`: the threads
    /// `made` for it, in their numbers' order, join, form 4's lists are
    /// read, and `threads` are noted as told of each lapse that waits, so
    /// one never applied lets them go too; the thread that waits among them,
    /// when groups share threads and one opens there.
    pub fn open(&self, made: Vec<Lane<Lined>>, threads: [u64; 2]) -> Opening<'_> {
        let mut held = self.held();
        held.lanes.extend(made);
        let mut waiting = BTreeSet::new();
        for l in &mut held.waiting {
            waiting.extend(l.sessions.iter().copied());
            l.told.extend(threads);
        }
        Opening { held, waiting: waiting.into_iter().collect() }
    }

    /// A step of thread `sender` handed `body` to every other thread but
    /// `other`, its resource's other group's: form 2, a lapse coming, or
    /// form 7, one applied. `other` is none where groups share threads:
    /// that thread may hold another resource's group (spec/SHELL.md 2.15).
    ///
    /// # Panics
    /// Another form: no step hands one so.
    pub fn others(&self, sender: u64, other: Option<u64>, body: &[u8]) {
        let mut keys = Keys::new();
        let h = read_hand(body, &mut keys).expect("io: a hand-off that does not read");
        let mut held = self.held();
        let to = held.others(sender, other);
        held.hand(&to, body);
        match h {
            Hand::Coming { resource, sessions: list } => {
                let sessions = sessions(list).collect();
                let l = Lapsing { resource, sender, sessions, told: to.clone(), owed: to };
                held.waiting.push(l);
            }
            Hand::Applied { resource, sessions: list, applied: true } => {
                // By its sessions, as `holds` finds it: a thread that held
                // both of the resource's groups may have two between their
                // phases.
                let its = |l: &Lapsing| {
                    l.sender == sender && l.resource == resource && sessions(list).eq(l.sessions.iter().copied())
                };
                // Form 4 may have named them to the sender itself as
                // waiting: a shared thread whose `#sessions` closes while
                // its last form 3 waits on its queue, and that opens
                // another resource behind the close. It lets go.
                if held.waiting.iter().any(|l| its(l) && l.told.contains(&sender)) {
                    let mut body = Vec::new();
                    put_hand(&mut body, &Hand::Applied { resource, sessions: list, applied: false });
                    held.hand(&BTreeSet::from([sender]), &body);
                }
                held.waiting.retain(|l| !its(l));
                held.lapsed.extend(sessions(list));
                for s in sessions(list) {
                    held.known.remove(&s);
                }
            }
            h => panic!("io: a step hands form {} to every other thread", h.form()),
        }
    }

    /// A step of thread `sender` made `registers` known, its `#sessions`
    /// applies' registers: they join the life's known set and go, as form
    /// 24, to every other thread alive now that may hold a group, in one
    /// phase (`presence-rows.5`). The front, thread 0, holds none, so it
    /// judges no tied write and is sent none. A thread made later is
    /// handed the set at its open.
    pub fn registered(&self, sender: u64, registers: &[u64]) {
        let mut list = Vec::new();
        put_sessions(&mut list, registers);
        let mut body = Vec::new();
        put_hand(&mut body, &Hand::Known { sessions: &list });
        let mut held = self.held();
        let Lapses { known, lapsed, .. } = &mut *held;
        known.extend(registers.iter().copied().filter(|s| !lapsed.contains(s)));
        let mut to = held.others(sender, None);
        to.remove(&0);
        held.hand(&to, &body);
    }

    /// Thread `from` holds a lapse's sessions, as `body`, its form 3, says.
    /// When the last thread told has said so, the thread that waits is
    /// handed form 3 and applies the entry. One of a lapse no more waiting
    /// is dropped.
    pub fn holds(&self, from: u64, resource: u64, list: &[u8], body: &[u8]) {
        let mut held = self.held();
        let its = |l: &&mut Lapsing| l.resource == resource && sessions(list).eq(l.sessions.iter().copied());
        let Some(l) = held.waiting.iter_mut().find(its) else { return };
        if l.owed.remove(&from) && l.owed.is_empty() {
            let sender = BTreeSet::from([l.sender]);
            held.hand(&sender, body);
        }
    }

    /// Thread `sender` has stepped its close of resource `resource`: a
    /// lapse of it that still waits is never applied in this life, so every
    /// thread told of it lets go (form 7 with 0).
    pub fn closed(&self, sender: u64, resource: u64) {
        let mut held = self.held();
        let its = |l: &Lapsing| l.sender == sender && l.resource == resource;
        while let Some(at) = held.waiting.iter().position(its) {
            let l = held.waiting.remove(at);
            let mut list = Vec::new();
            put_sessions(&mut list, &l.sessions);
            let mut body = Vec::new();
            put_hand(&mut body, &Hand::Applied { resource, sessions: &list, applied: false });
            held.hand(&l.told, &body);
        }
    }
}

fn ix(t: u64) -> usize {
    usize::try_from(t).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{channel, Receiver};

    use super::*;
    use crate::port::Bell;

    /// A thread's queue as the test reads it.
    fn lane() -> (Lane<Lined>, Receiver<Lined>) {
        let (tx, rx) = channel();
        (Lane::new(tx, Bell::new()), rx)
    }

    fn list(s: &[u64]) -> Vec<u8> {
        let mut b = Vec::new();
        put_sessions(&mut b, s);
        b
    }

    fn body(h: &Hand<'_>) -> Vec<u8> {
        let mut b = Vec::new();
        put_hand(&mut b, h);
        b
    }

    /// What waits on a thread's queue: each hand-off's form, its sessions,
    /// and for form 7 whether it applied.
    fn got(rx: &Receiver<Lined>) -> Vec<(u8, Vec<u64>, bool)> {
        let mut out = Vec::new();
        while let Ok(Lined::Hand(b)) = rx.try_recv() {
            out.push(match read_hand(&b, &mut Keys::new()).unwrap() {
                Hand::Coming { sessions: s, .. } => (2, sessions(s).collect(), false),
                Hand::Held { sessions: s, .. } => (3, sessions(s).collect(), false),
                Hand::Applied { sessions: s, applied, .. } => (7, sessions(s).collect(), applied),
                Hand::Known { sessions: s } => (24, sessions(s).collect(), false),
                h => (h.form(), Vec::new(), false),
            });
        }
        out
    }

    /// Threads 0 (the front), 1 and 2 (`#sessions`' two, open as 1), 3 and
    /// 4 (`orders`', open as 2).
    fn five() -> (Relay, Vec<Receiver<Lined>>) {
        let (front, rx) = lane();
        let relay = Relay::new(front);
        let mut rxs = vec![rx];
        for two in [[1, 2], [3, 4]] {
            let (lanes, more): (Vec<_>, Vec<_>) = [lane(), lane()].into_iter().unzip();
            assert_eq!(relay.open(lanes, two).lists(), (vec![], vec![]));
            rxs.extend(more);
        }
        (relay, rxs)
    }

    /// Form 2 goes to every thread but the two of its resource, the front
    /// among them; form 3 to the thread that waits once the last has said it
    /// holds the sessions, never before; form 7 to the same threads.
    #[test]
    fn a_lapse_applies_once_every_other_thread_holds_it() {
        let (relay, rx) = five();
        let s = list(&[7, 9]);
        relay.others(1, Some(2), &body(&Hand::Coming { resource: 1, sessions: &s }));
        for t in [0, 3, 4] {
            assert_eq!(got(&rx[t]), [(2, vec![7, 9], false)], "form 2 on thread {t}");
        }
        assert!(got(&rx[1]).is_empty() && got(&rx[2]).is_empty(), "none to `#sessions`' own two");
        let held = body(&Hand::Held { resource: 1, sessions: &s });
        for t in [3, 0, 3] {
            relay.holds(t, 1, &s, &held);
            assert!(got(&rx[1]).is_empty(), "form 3 waits for thread 4");
        }
        // Another lapse's word is not this one's.
        relay.holds(4, 1, &list(&[7]), &held);
        relay.holds(4, 2, &s, &held);
        assert!(got(&rx[1]).is_empty());
        relay.holds(4, 1, &s, &held);
        assert_eq!(got(&rx[1]), [(3, vec![7, 9], false)]);
        relay.others(1, Some(2), &body(&Hand::Applied { resource: 1, sessions: &s, applied: true }));
        for t in [0, 3, 4] {
            assert_eq!(got(&rx[t]), [(7, vec![7, 9], true)], "form 7 on thread {t}");
        }
        assert!(got(&rx[2]).is_empty());
        // The close finds nothing waiting, and a later open the lapsed set.
        relay.closed(1, 1);
        assert!(rx.iter().all(|r| got(r).is_empty()));
        assert_eq!(relay.open(Vec::new(), [3, 4]).lists(), (vec![7, 9], vec![]));
    }

    /// A thread made between the phases: its form 4 names the sessions as
    /// waiting, no word is owed of it, and form 7 goes to it.
    #[test]
    fn a_thread_made_while_a_lapse_waits_holds_it_and_owes_no_word() {
        let (relay, rx) = five();
        let s = list(&[7]);
        relay.others(2, Some(1), &body(&Hand::Coming { resource: 1, sessions: &s }));
        let (a, late_a) = lane();
        let (b, late_b) = lane();
        assert_eq!(relay.open(vec![a, b], [5, 6]).lists(), (vec![], vec![7]));
        let held = body(&Hand::Held { resource: 1, sessions: &s });
        for t in [0, 3, 4] {
            relay.holds(t, 1, &s, &held);
        }
        assert_eq!(got(&rx[2]), [(3, vec![7], false)], "the late two owe nothing");
        relay.others(2, Some(1), &body(&Hand::Applied { resource: 1, sessions: &s, applied: true }));
        assert_eq!((got(&late_a), got(&late_b)), (vec![(7, vec![7], true)], vec![(7, vec![7], true)]));
    }

    /// One thread with two lapses between their phases, as a thread that
    /// held both of `#sessions`' groups could have: the first one's form 7
    /// leaves the second waiting for its last word.
    #[test]
    fn a_lapse_applied_leaves_the_thread_s_other_one_waiting() {
        let (relay, rx) = five();
        let (one, two) = (list(&[7]), list(&[8]));
        for s in [&one, &two] {
            relay.others(1, Some(2), &body(&Hand::Coming { resource: 1, sessions: s }));
        }
        relay.others(1, Some(2), &body(&Hand::Applied { resource: 1, sessions: &one, applied: true }));
        let held = body(&Hand::Held { resource: 1, sessions: &two });
        for t in [0, 3, 4] {
            relay.holds(t, 1, &two, &held);
        }
        assert_eq!(got(&rx[1]), [(3, vec![8], false)]);
    }

    /// Threads that groups share: every thread but the one that waits is
    /// told, `#sessions`' other one too. When the one that waits is told of
    /// its own lapse by form 4 (its `#sessions` closed, another resource
    /// opened there behind it), its form 7 lets it go, applied or not.
    #[test]
    fn a_shared_thread_told_of_its_own_lapse_lets_go() {
        for applied in [true, false] {
            let (front, _front) = lane();
            let relay = Relay::new(front);
            let (lanes, rx): (Vec<_>, Vec<_>) = [lane(), lane()].into_iter().unzip();
            drop(relay.open(lanes, [1, 2]));
            let s = list(&[7]);
            relay.others(1, None, &body(&Hand::Coming { resource: 1, sessions: &s }));
            assert_eq!(got(&rx[1]), [(2, vec![7], false)], "`#sessions`' other thread");
            assert_eq!(relay.open(Vec::new(), [1, 2]).lists(), (vec![], vec![7]));
            if applied {
                relay.others(1, None, &body(&Hand::Applied { resource: 1, sessions: &s, applied: true }));
            } else {
                relay.closed(1, 1);
            }
            assert_eq!(got(&rx[0]), [(7, vec![7], false)], "applied: {applied}");
            assert_eq!(got(&rx[1]), [(7, vec![7], applied)]);
        }
    }

    /// A register goes, as form 24, to every thread but its sender's and
    /// the front's, `#sessions`' other thread among them, and joins the
    /// life's set, which a later open reads; a lapse applied takes it out.
    #[test]
    fn a_register_goes_to_every_other_thread_and_a_later_open() {
        let (relay, rx) = five();
        relay.registered(1, &[7, 9]);
        for t in [2, 3, 4] {
            assert_eq!(got(&rx[t]), [(24, vec![7, 9], false)], "form 24 on thread {t}");
        }
        assert!(got(&rx[1]).is_empty(), "none to its sender");
        assert!(got(&rx[0]).is_empty(), "none to the front, which holds no group");
        assert_eq!(relay.open(Vec::new(), [3, 4]).known(), [7, 9]);
        let s = list(&[7]);
        relay.others(1, Some(2), &body(&Hand::Coming { resource: 1, sessions: &s }));
        relay.others(1, Some(2), &body(&Hand::Applied { resource: 1, sessions: &s, applied: true }));
        let opening = relay.open(Vec::new(), [3, 4]);
        assert_eq!((opening.lists(), opening.known()), ((vec![7], vec![]), vec![9]));
        drop(opening);
        relay.registered(2, &[7]);
        assert_eq!(relay.open(Vec::new(), [3, 4]).known(), [9], "a lapsed session stays out");
    }

    /// `#sessions` closed between the phases: every thread told, by form 2
    /// or by form 4, lets go, behind the word that it was coming; the other
    /// group's lapse is not touched, and a late form 3 does nothing.
    #[test]
    fn a_close_between_the_phases_lets_every_thread_told_go() {
        let (relay, rx) = five();
        let (one, two) = (list(&[7]), list(&[8]));
        relay.others(1, Some(2), &body(&Hand::Coming { resource: 1, sessions: &one }));
        relay.others(2, Some(1), &body(&Hand::Coming { resource: 1, sessions: &two }));
        let (a, late) = lane();
        let (b, _late) = lane();
        assert_eq!(relay.open(vec![a, b], [5, 6]).lists(), (vec![], vec![7, 8]));
        relay.closed(1, 1);
        for t in [0, 3, 4] {
            assert_eq!(got(&rx[t]), [(2, vec![7], false), (2, vec![8], false), (7, vec![7], false)]);
        }
        assert_eq!(got(&late), [(7, vec![7], false)]);
        let held = body(&Hand::Held { resource: 1, sessions: &one });
        for t in [0, 3, 4] {
            relay.holds(t, 1, &one, &held);
        }
        assert!(got(&rx[1]).is_empty(), "never applied in this life");
        relay.closed(2, 1);
        assert_eq!(got(&late), [(7, vec![8], false)]);
        assert_eq!(relay.open(Vec::new(), [3, 4]).lists(), (vec![], vec![]), "neither lapsed nor waiting");
    }
}
