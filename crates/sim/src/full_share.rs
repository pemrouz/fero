//! The servers of a shared root share its groups (spec/DISK.md 2.14, 5.1):
//! the world's stand-in for `io`'s `share.rs`, in a small form of its own. A
//! free group is its one server's to take, and a live holder with two groups
//! more than another is asked for one. Each Node is told which other servers
//! live.
//!
//! `io`'s servers each work the share out from what they know; here it is
//! read from the holds as they are. The monitor `root`'s clause (8) reads the
//! groups each live server holds at the end ([`Root::unshared`]).

use crate::full::{FullWorld, In, ADDRESSES};
use crate::full_root::{Of, Root, Table, LEASE};
use crate::num::{ix, len32};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use wire::tape::{put_addresses, put_hand, Hand};

/// How long a free group waits for the server the share names, in ticks.
const TURN: u32 = 5;

/// How long the servers have been the same before one asks for a group, and
/// how long its ask is out, in ticks.
const SETTLE: u32 = 40;

/// What one server start knows of the share.
#[derive(Debug, Default)]
pub(crate) struct Evens {
    /// Until when each free group waits for the server the share names.
    turns: BTreeMap<Of, u32>,
    /// The live starts, while one holds two groups more than this, and since
    /// when.
    uneven: Option<(Vec<u32>, u32)>,
    /// The group it asked a live holder for, and when.
    asked: Option<(Of, u32)>,
    /// The other live servers, as its Nodes were told.
    beside: Vec<String>,
}

impl Evens {
    /// Group `of` has a live holder.
    pub(crate) fn met(&mut self, of: &Of) {
        self.turns.remove(of);
    }

    /// This start holds group `of`.
    pub(crate) fn taken(&mut self, of: &Of) {
        self.met(of);
        self.asked.take_if(|(asked, _)| asked == of);
    }

    /// The group whose ask is out at tick `now`.
    fn out(&self, now: u32) -> Option<&Of> {
        self.asked.as_ref().filter(|(_, at)| now < at + SETTLE).map(|(of, _)| of)
    }
}

impl Root {
    /// The servers whose starts look live at tick `now`, each with the groups
    /// it holds by their highest holds.
    fn shares(&self, now: u32) -> Vec<(u32, u32)> {
        let live = |s: &u32| {
            let s = &self.starts[ix(self.live[ix(*s)])];
            s.up && s.data == self.data && s.touched.is_some_and(|t| now - t < LEASE)
        };
        let has = |s: u32| {
            let tops = self.folders.values().filter_map(|f| f.holds.values().next_back());
            len32(&tops.filter(|h| h.start == self.live[ix(s)] && h.upto.is_none()).collect::<Vec<_>>())
        };
        (0..len32(&self.live)).filter(live).map(|s| (has(s), s)).collect()
    }

    /// Whether group `of`, which is free, is `server`'s to take at tick `now`:
    /// it asked for it, or the share names it, or the one named did not come
    /// in time. A start that let it go is not named by others: it stops.
    pub(crate) fn turn(&mut self, server: u32, of: &Of, now: u32) -> bool {
        let last = self.folders.get(of).and_then(|f| f.holds.values().next_back()).map(|h| h.start);
        let named = self.shares(now).into_iter().filter(|(_, s)| *s == server || last != Some(self.live[ix(*s)])).min();
        let e = &mut self.mine[ix(server)].evens;
        let mine = e.out(now) == Some(of) || named.is_none_or(|(_, s)| s == server);
        mine || *e.turns.entry(of.clone()).or_insert(now + TURN) <= now
    }

    /// The addresses of the servers that live beside `server` at tick `now`,
    /// where they are not those its Nodes were told last.
    fn beside(&mut self, server: u32, now: u32) -> Option<&[String]> {
        let live = self.shares(now).into_iter().map(|(_, s)| s).filter(|&s| s != server);
        let beside: Vec<String> = live.map(|s| ADDRESSES[ix(s)].to_string()).collect();
        let told = &mut self.mine[ix(server)].evens.beside;
        (*told != beside).then(|| {
            *told = beside;
            &**told
        })
    }

    /// The group `server` asks a live holder for at tick `now`: of the server
    /// with the most, once that has held two more than this one for long
    /// enough, one that this server follows and has read to its end: the last
    /// by name, or, after one it was not given, the next before that.
    fn wants(&mut self, server: u32, now: u32) -> Option<Of> {
        let mut shares = self.shares(now);
        shares.sort_unstable();
        let turn = shares.iter().position(|(_, s)| *s == server)?;
        let &(most, from) = shares.last()?;
        let e = &mut self.mine[ix(server)].evens;
        if most < shares[turn].0 + 2 {
            e.uneven = None;
            return None;
        }
        let mut starts: Vec<u32> = shares.iter().map(|(_, s)| self.live[ix(*s)]).collect();
        starts.sort_unstable();
        let since = e.uneven.take().filter(|u| u.0 == starts).map_or(now, |u| u.1);
        e.uneven = Some((starts, since));
        if e.out(now).is_some() || now - since < SETTLE * (1 + len32(&shares[..turn])) {
            return None;
        }
        // One of its own takes runs, or another's that it has not met.
        if self.mine[ix(server)].tables.values().any(|t| matches!(t, Table::Taking(None))) {
            return None;
        }
        let theirs = self.follows_from(server, from).into_iter();
        let asked = &mut self.mine[ix(server)].evens.asked;
        let last = asked.take().map(|(of, _)| of);
        let of = theirs.max_by_key(|of| (last.as_ref().is_some_and(|last| of < last), of.clone()))?;
        *asked = Some((of.clone(), now));
        self.hit("asked for", 1);
        Some(of)
    }

    /// `server` gives group `of` to the start that asked for it: let go,
    /// `upto` the last row its thread handed out.
    pub(crate) fn gives(&mut self, server: u32, of: &Of, upto: u64) {
        let Some(&Table::Held(hold)) = self.mine[ix(server)].tables.get(of) else { return };
        let h = self.folders.get_mut(of).and_then(|f| f.holds.get_mut(&hold.0)).filter(|h| h.ino == hold.1);
        if let Some((h, own)) = h.and_then(|h| h.stands.as_ref().map(|s| s.own).map(|own| (h, own))) {
            h.upto = Some(upto.max(own - 1));
            self.hit("given", 1);
        }
    }

    /// Whether the last to hold group `of` was `server`'s live start, which
    /// gave it.
    pub(crate) fn gave(&self, server: u32, of: &Of) -> bool {
        let last = self.folders.get(of).and_then(|f| f.holds.values().next_back());
        last.is_some_and(|h| h.start == self.live[ix(server)] && h.stands.is_some() && h.upto.is_some())
    }

    /// Clause (8) of `root`: two live servers, one of which holds two groups
    /// more than the other.
    pub(crate) fn unshared(&self, now: u32) -> Option<String> {
        let shares = self.shares(now);
        let (least, most) = (shares.iter().min()?, shares.iter().max()?);
        let uneven = self.apart && self.deleted.is_empty() && most.0 >= least.0 + 2;
        uneven.then(|| format!("server {} holds {} groups, and server {} holds {}", most.1, most.0, least.1, least.0))
    }
}

impl FullWorld {
    /// Form 29 to each thread of `server`, when other servers live beside it
    /// than it was told.
    pub(crate) fn root_beside(&mut self, server: u32, now: u32) {
        let Some(beside) = self.root.beside(server, now) else { return };
        let (mut addresses, mut body) = (Vec::new(), Vec::new());
        put_addresses(&mut addresses, beside);
        put_hand(&mut body, &Hand::Beside { addresses: &addresses });
        for t in &mut self.servers[ix(server)].threads {
            t.queue.push_back(In::Hand(body.clone()));
        }
    }

    /// A server's part in evening the share out, at its tick: form 28 to the
    /// thread of a group it wants.
    pub(crate) fn root_evens(&mut self, server: u32, now: u32) {
        if !self.root.apart || self.root.dials.unasked {
            return;
        }
        let Some((name, g)) = self.root.wants(server, now) else { return };
        for t in &mut self.servers[ix(server)].threads {
            if let Some(resource) = t.node.resource(&name, g) {
                let mut body = Vec::new();
                put_hand(&mut body, &Hand::Wants { resource });
                t.queue.push_back(In::Hand(body));
            }
        }
    }
}
