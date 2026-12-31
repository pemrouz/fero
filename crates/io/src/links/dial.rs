//! Whom a link thread dials (spec/SHELL.md 2.7): each member whose name is
//! above this server's, each `rendezvous` address, and, from thread 0, each
//! other start of this server's root whose table it follows (spec/DISK.md
//! 2.13), which the reader's thread names by its address ([`Siblings`]).

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use mio::net::TcpStream;

use super::Worker;
use crate::link::Came;
use crate::port::Taker;

/// The addresses of the root's other starts that this server follows, as
/// the reader's thread last said them, for link thread 0 to dial.
#[derive(Debug, Default)]
pub struct Siblings {
    said: Mutex<BTreeSet<String>>,
    news: AtomicBool,
    taker: OnceLock<Taker>,
}

impl Siblings {
    /// The thread that dials them is told by `taker`.
    pub(super) fn bind(&self, taker: Taker) {
        // Bound once, as the links start.
        let _ = self.taker.set(taker);
    }

    /// Says them all anew.
    pub fn say(&self, all: BTreeSet<String>) {
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = all;
        self.news.store(true, Ordering::Release);
        if let Some(t) = self.taker.get() {
            t.wake();
        }
    }

    /// What was said since the last call.
    fn heard(&self) -> Option<BTreeSet<String>> {
        let news = self.news.load(Ordering::Relaxed) && self.news.swap(false, Ordering::Acquire);
        news.then(|| self.said.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }
}

/// Whom a slot dials.
#[derive(Clone, Copy, Debug)]
pub(super) enum To {
    /// The member at this place in `hosts`.
    Member(usize),
    /// A directory at a `rendezvous` address.
    Directory(SocketAddr),
    /// Another start of this server's root, by its address and its member
    /// name.
    Sibling(SocketAddr, [u8; 16]),
}

/// One this thread dials.
#[derive(Debug)]
pub(super) struct Slot {
    pub(super) to: To,
    /// Its link now, if one is open.
    pub(super) link: Option<u32>,
    /// When it is dialled next, while no link is open.
    pub(super) at: u64,
    /// Whether it is dialled: a start is while a table of its is followed.
    pub(super) on: bool,
}

impl Slot {
    /// A slot dialled at once.
    pub(super) const fn new(to: To) -> Slot {
        Slot { to, link: None, at: 0, on: true }
    }
}

impl Worker {
    /// The address slot `k` dials.
    pub(super) fn address(&self, k: usize) -> SocketAddr {
        match self.slots[k].to {
            To::Member(m) => self.cluster.members[m].address,
            To::Directory(a) | To::Sibling(a, _) => a,
        }
    }

    /// Slot `k`'s link ended or its dial failed: a directory's is counted
    /// for the directory host (spec/HEAL.md 2.13, "The take-over").
    pub(super) fn ended(&self, k: usize) {
        if let (To::Directory(_), Some(w)) = (self.slots[k].to, &self.watch) {
            w.failed();
        }
    }

    /// The starts of the root to dial, when the reader said them anew. An
    /// open link to one followed no more stays, and costs nothing.
    pub(super) fn siblings(&mut self) {
        let Some(mut said) = self.siblings.as_ref().and_then(|s| s.heard()) else { return };
        let name = |address: &str| crate::names::name(&self.cluster.project, address);
        for slot in &mut self.slots {
            if let To::Sibling(_, named) = slot.to {
                let still = said.iter().find(|a| name(a) == named).cloned();
                slot.on = still.is_some_and(|a| said.remove(&a));
            }
        }
        let new = said.iter().filter_map(|a| Some(Slot::new(To::Sibling(a.parse().ok()?, name(a)))));
        self.slots.extend(new);
    }

    /// Dials each slot whose time has come.
    pub(super) fn dial(&mut self, now: u64) {
        for k in 0..self.slots.len() {
            let slot = &self.slots[k];
            if !slot.on || slot.link.is_some() || slot.at > now {
                continue;
            }
            let (address, came) = match slot.to {
                To::Member(m) => (self.cluster.members[m].address, Came::Dialled(self.cluster.members[m].name)),
                To::Directory(a) => (a, Came::Directory),
                To::Sibling(a, name) => (a, Came::Dialled(name)),
            };
            self.counts.dials.fetch_add(1, Ordering::Relaxed);
            self.slots[k].at = now + self.dials.redial_ms;
            let Ok(s) = TcpStream::connect(address) else {
                self.ended(k);
                continue;
            };
            self.counts.links[self.ix()].fetch_add(1, Ordering::Relaxed);
            match self.open(s, self.place(), came, Some(k), now) {
                Some(link) => self.slots[k].link = Some(link),
                None => {
                    self.counts.links[self.ix()].fetch_sub(1, Ordering::Relaxed);
                    self.ended(k);
                }
            }
        }
    }
}
