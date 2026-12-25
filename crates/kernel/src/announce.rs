//! A server's announcements to the soft directory (spec/HEAL.md 2.13,
//! "Announcements"). A directory link is one this server dialled to a
//! `rendezvous` address, numbered with [`crate::link::DIRECTORY`]; it
//! takes the directory's `PING`s and `LISTING`s alone (`wire::parts`).
//!
//! A resource's home thread, the one that holds its group 0 (under
//! `Threads::One`, the one Node), announces it on each directory link at
//! its open (`soft-directory.1`) and on each new directory link
//! (`soft-directory.3`), with its id and this server's member address, and
//! withdraws it at its close (`soft-directory.5`). The front, which holds
//! no group, and the one Node ping each directory link at its up and each
//! `ping.ms` after, since the host ends a link silent for 20 of its beats.

use alloc::vec::Vec;

use rule::rule;
use wire::link_heal::{self, Link};

use crate::node::{Node, NodeOut, IN};

impl Node {
    /// A directory link is up: it gets a `PING` from the thread that
    /// pings, and each resource whose home is this thread, in the order of
    /// their numbers (`soft-directory.3`).
    pub(crate) fn directory_up(&mut self, link: u32, out: &mut NodeOut) {
        if self.pings_directories() && self.drive.as_mut().expect(IN).pings.up(link, self.now) {
            let mut msg = Vec::new();
            self.ping(&mut msg);
            self.send(link, &msg, out);
        }
        if !rule!("soft-directory.3", true, off = false) {
            return;
        }
        let address = self.address_of(self.me);
        let mut said = Vec::new();
        for r in self.resources.values().filter(|r| r.groups[0].is_some()) {
            said.push(message(&Link::AnnounceResource { name: &r.name, id: r.id, address }));
        }
        for msg in said {
            self.send(link, &msg, out);
        }
    }

    /// Resource `number` opened on this thread: if this is its home, it is
    /// announced on each directory link (`soft-directory.1`).
    pub(crate) fn announce_opened(&mut self, number: u64, out: &mut NodeOut) {
        if !self.links.any_directory() {
            return;
        }
        let Some(r) = self.resources.get(&number).filter(|r| r.groups[0].is_some()) else { return };
        let address = self.address_of(self.me);
        let msg = message(&Link::AnnounceResource { name: &r.name, id: r.id, address });
        if rule!("soft-directory.1", true, off = false) {
            self.tell_directories(&msg, out);
        }
    }

    /// A resource named `name`, whose home was this thread, closed: it is
    /// withdrawn on each directory link (`soft-directory.5`).
    pub(crate) fn withdraw_closed(&mut self, name: &str, out: &mut NodeOut) {
        if self.links.any_directory() && rule!("soft-directory.5", true, off = false) {
            self.tell_directories(&message(&Link::WithdrawResource(name)), out);
        }
    }

    /// At a tick, a `PING` to each directory link due one, from the thread
    /// that pings; with no directory link, nothing to look at.
    pub(crate) fn directory_pings(&mut self, out: &mut NodeOut) {
        if !self.links.any_directory() || !self.pings_directories() {
            return;
        }
        let d = self.drive.as_mut().expect(IN);
        let ping_ms = d.dials().ping_ms;
        let due: Vec<u32> = self.links.directories().filter(|&l| d.pings.due(l, self.now, ping_ms, ping_ms)).collect();
        if due.is_empty() {
            return;
        }
        let mut msg = Vec::new();
        self.ping(&mut msg);
        for link in due {
            self.send(link, &msg, out);
        }
    }

    /// When the next directory link is due a `PING`, for a park's end.
    pub(crate) fn directory_ping_due(&self) -> Option<u64> {
        if !self.links.any_directory() || !self.pings_directories() {
            return None;
        }
        let d = self.drive.as_ref().expect(IN);
        let ping_ms = d.dials().ping_ms;
        self.links.directories().map(|l| d.pings.next(l, self.now, ping_ms, ping_ms)).min()
    }

    /// Whether this thread pings directory links: the front under
    /// `Threads::Group`, the one Node under `One`.
    fn pings_directories(&self) -> bool {
        self.thread.is_none_or(|t| t == crate::hub::FRONT)
    }

    /// One message on each directory link.
    fn tell_directories(&mut self, msg: &[u8], out: &mut NodeOut) {
        let links: Vec<u32> = self.links.directories().collect();
        for link in links {
            self.send(link, msg, out);
        }
    }
}

/// One of the directory's messages, whole, as `wire` writes it.
fn message(m: &Link<'_>) -> Vec<u8> {
    let mut msg = Vec::new();
    link_heal::put(&mut msg, m)
        .expect("kernel: a resource's name and this server's address are within SHAPES's bounds");
    msg
}
