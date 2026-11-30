//! The fake network: late messages and cut links.
//!
//! An **endpoint** is one end of a link: a server, or a client in a world
//! that has clients. Servers come first, then clients.
//!
//! A message waits in the slot of the tick it is due. The executive looks at
//! the cuts when a message is due, not when it is sent: it drops the message
//! if the sender's or the receiver's links are cut at that tick. So a message
//! sent in the last ticks of a cut can still arrive after the cut ends. A new
//! cut of a server replaces its old one, even a longer one. Loss and the size
//! of a delay are drawn by the executive; this file only stores and hands
//! back.
//!
//! There are two kinds of cut. A plain cut blocks every link of a server. A
//! **peers cut** blocks only its links to other servers, so clients still
//! reach it. The two are kept apart, and each ends on its own.

use crate::num::ix;
use alloc::vec;
use alloc::vec::Vec;

/// The longest delay the ring can hold, in ticks. The size of the ring is
/// never hashed, so raising it does not change a run that stays below it.
pub const MAX_DELAY: u32 = 8;
const SLOTS: u32 = MAX_DELAY + 1;

/// One message on its way.
#[derive(Debug)]
pub struct Envelope<M> {
    pub from: u32,
    pub to: u32,
    /// The hash of the message's bytes, taken when it was sent.
    pub digest: u64,
    pub msg: M,
}

/// The network between the simulated endpoints.
#[derive(Debug)]
pub struct Net<M> {
    /// Slot `t % SLOTS` holds what is due at tick `t`.
    ring: Vec<Vec<Envelope<M>>>,
    /// How many endpoints are servers. The rest are clients.
    servers: u32,
    /// An endpoint's links are cut while `cut_until > now`.
    cut_until: Vec<u32>,
    /// A server's links to other servers are cut while `peers_until > now`.
    peers_until: Vec<u32>,
}

impl<M> Net<M> {
    /// A network of `servers` servers and `clients` clients.
    #[must_use]
    pub fn new(servers: u32, clients: u32) -> Net<M> {
        let mut ring = Vec::new();
        for _ in 0..SLOTS {
            ring.push(Vec::new());
        }
        let n = ix(servers + clients);
        Net { ring, servers, cut_until: vec![0; n], peers_until: vec![0; n] }
    }

    /// Empties the network. Keeps its buffers.
    pub fn reset(&mut self) {
        for slot in &mut self.ring {
            slot.clear();
        }
        for c in &mut self.cut_until {
            *c = 0;
        }
        for c in &mut self.peers_until {
            *c = 0;
        }
    }

    /// Queues a message for the tick `now + delay`.
    pub fn send(&mut self, now: u32, delay: u32, e: Envelope<M>) {
        assert!((1..=MAX_DELAY).contains(&delay), "delay {delay} is outside 1..={MAX_DELAY}");
        self.ring[ix((now + delay) % SLOTS)].push(e);
    }

    /// Moves what is due at `now` into `due`, in the order it was sent.
    /// `due` must be empty; the two buffers swap, so neither is freed.
    pub fn take_due(&mut self, now: u32, due: &mut Vec<Envelope<M>>) {
        debug_assert!(due.is_empty());
        core::mem::swap(&mut self.ring[ix(now % SLOTS)], due);
    }

    /// Cuts a server's links until the tick `until`.
    pub fn cut(&mut self, server: u32, until: u32) {
        self.cut_until[ix(server)] = until;
    }

    /// True while the server's links are cut.
    #[must_use]
    pub fn is_cut(&self, server: u32, now: u32) -> bool {
        self.cut_until[ix(server)] > now
    }

    /// Cuts a server's links to other servers until the tick `until`. Its
    /// links to clients stay open.
    pub fn cut_peers(&mut self, server: u32, until: u32) {
        assert!(server < self.servers, "only a server has peers");
        self.peers_until[ix(server)] = until;
    }

    /// True while the server's links to other servers are cut.
    #[must_use]
    pub fn is_peers_cut(&self, server: u32, now: u32) -> bool {
        self.peers_until[ix(server)] > now
    }

    /// True when a message from `from` to `to` gets through at `now`: no cut
    /// at either end, and no peers cut at either end of a link between two
    /// servers.
    #[must_use]
    pub fn is_open(&self, from: u32, to: u32, now: u32) -> bool {
        if self.is_cut(from, now) || self.is_cut(to, now) {
            return false;
        }
        let peers = from < self.servers && to < self.servers;
        !(peers && (self.is_peers_cut(from, now) || self.is_peers_cut(to, now)))
    }

    /// How many messages are still on their way.
    #[must_use]
    pub fn in_flight(&self) -> u64 {
        let mut n = 0;
        for slot in &self.ring {
            n += crate::num::len64(slot);
        }
        n
    }
}
