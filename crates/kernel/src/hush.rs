//! Node's half of quiet groups (spec/HEAL.md 2.9, "What Node does"; the
//! drive's half is `consensus/hush.rs`): each member's ping time, the
//! `PING`s and a member link's up, the `QUIET`s written, the views of
//! each copy's quiet state, and the park's end.

use alloc::vec::Vec;
use core::cmp::Reverse;

use crate::consensus::Drive;
use crate::node::{Node, NodeOut, IN};
use crate::quiet::State;
use rule::rule;

/// The most a thread parks: the front's lease touch waits for every
/// thread's tick (`dir-lease.7`; spec/HEAL.md 2.9, "A thread's turns and
/// its park").
const PARK_MOST_MS: u64 = 500;

impl Node {
    /// The quiet state of the copy of group `group` of resource `resource`;
    /// none for a copy not here, or while Node runs no quiet copy. A view,
    /// for tests and the world's monitors.
    #[must_use]
    pub fn quiet(&self, resource: u64, group: u16) -> Option<State> {
        let id = self.resources.get(&resource)?.id;
        self.drive.as_ref().expect(IN).quiet_state((id, group))
    }

    /// Tells Node, before its first open, that the clocks it is given are
    /// the time itself, as a test world's are. A live clock's reading is the
    /// last whole millisecond, and some of the next may be gone: so a row
    /// goes once the clock reads past its end, and never early. Of a whole
    /// clock's nothing is left at the end, and the row goes at it.
    pub fn whole_clock(&mut self) {
        self.whole_clock = true;
    }

    /// When this thread must next take a `Tick`, as steady milliseconds:
    /// none while it ticks at each tick, as it does with a copy in a turn,
    /// a copy stirred, a relay, a fresh point or a picture's walk waiting,
    /// or with no quiet copies run; else the earliest of its quiet copies'
    /// soonest due, its next `PING`, the soonest expiry, a `#sessions`
    /// lease's end, and [`PARK_MOST_MS`] from now ("A thread's turns and
    /// its park").
    #[must_use]
    pub fn idle_until(&self) -> Option<u64> {
        let d = self.drive.as_ref().expect(IN);
        let due = d.idle_until()?;
        if !self.relays.entries.is_empty() || !self.points.is_empty() || self.walk_owed() {
            return None;
        }
        // A test world's one thread has no dir's lease to touch.
        let most = if self.whole_clock { due } else { self.now.saturating_add(PARK_MOST_MS) };
        let mut at = due.min(most);
        if let Some((ping_ms, most_ms)) = self.ping_dials() {
            for (_, link) in self.member_links() {
                at = at.min(d.pings.next(link, self.now, ping_ms, most_ms));
            }
        }
        if let Some(due) = self.directory_ping_due() {
            at = at.min(due);
        }
        // An expiry's end is in writer time, which runs with the steady
        // clock.
        if let Some(&Reverse((end, _))) = self.wakes.peek() {
            at = at.min(self.now.saturating_add(end.saturating_sub(self.readings.last)));
        }
        if let Some(lapse) = self.next_lapse() {
            at = at.min(lapse);
        }
        Some(at.max(self.now.saturating_add(1)))
    }

    /// A frame came on `link`: on a member's, that member's ping time is
    /// now, and it is a sign of life to the table of machines.
    pub(crate) fn heard_on(&mut self, link: u32) {
        let Some(n) = self.links.server_of(link) else { return };
        let now = self.now;
        self.drive.as_mut().expect(IN).hush.heard(n, now);
        self.machine_frame(n);
    }

    /// Each `QUIET` the copies gave in the step, on its member's link.
    pub(crate) fn quiet_out(&mut self, d: &mut Drive, out: &mut NodeOut) {
        if d.hush.sends.is_empty() {
            return;
        }
        let mut at = 0;
        for &(to, len) in &d.hush.sends {
            let msg = &d.hush.sent[at..at + wire::num::ix(len)];
            at += wire::num::ix(len);
            if let Some(link) = self.link_of(to) {
                self.send(link, msg, out);
            }
        }
        d.hush.sends.clear();
        d.hush.sent.clear();
    }

    /// The `PING` dials of this thread, its gap and its longest, when it
    /// pings: the front alone under `Threads::Group`, every `ping_ms`
    /// whatever else it sent (spec/SHELL.md 2.15); under `Threads::One`
    /// while a group is here, or always with [`crate::Dials::ping_idle`].
    fn ping_dials(&self) -> Option<(u64, u64)> {
        let d = self.drive.as_ref().expect(IN);
        match self.thread {
            Some(crate::hub::FRONT) => Some((d.dials().ping_ms, d.dials().ping_ms)),
            Some(_) => None,
            None if !d.any() && !d.dials().ping_idle => None,
            None => Some((d.dials().ping_ms, d.dials().ping_most_ms)),
        }
    }

    /// The clocks the last frame's `PING`s read, each kept with the steady
    /// time it came (`writer-time.1`); or, a client's `PING`, this server's
    /// own in answer, the sign of life it asks for (`link-pings.5`), which
    /// says nothing of the disk, as no client link's does.
    pub(crate) fn pings_in(&mut self, out: &mut NodeOut) {
        for &(n, clock, flags) in self.links.pings() {
            self.readings.came(n, clock, self.now);
            self.machines.ping(n, flags, self.now, &mut self.mfx);
        }
        // Off, the question goes unanswered, and the client leaves.
        if let Some(link) = self.links.asked().filter(|_| rule!("link-pings.5", true, off = false)) {
            let mut msg = Vec::new();
            wire::link::put_ping(&mut msg, wire::link::Ping::at(self.wall)).expect("kernel: a PING's body is 8 bytes");
            self.send(link, &msg, out);
        }
    }

    /// At a tick, a `PING` to each member whose link is due one
    /// (`link-pings.1`, in `consensus/ping.rs`), or to each when its full
    /// flag changed (spec/HEAL.md 2.11), carrying this server's wall clock
    /// and its disk's level ([`Node::ping`]).
    pub(crate) fn pings(&mut self, out: &mut NodeOut) {
        let Some((ping_ms, most_ms)) = self.ping_dials() else { return };
        let flipped = self.full_flipped();
        let me = self.machines.me();
        let d = self.drive.as_mut().expect(IN);
        let mut due = Vec::new();
        for link in self.machines.rows().filter(|&(n, _)| n != me).filter_map(|(_, m)| m.link) {
            if flipped {
                d.pings.went_ping(link, self.now);
                due.push(link);
            } else if d.pings.due(link, self.now, ping_ms, most_ms) {
                due.push(link);
            }
        }
        self.ping(&due, out);
    }

    /// A member's link came up: it gets a `PING` at once, its first frame
    /// after `HELLO`, as at a tick (`link-pings.1`; spec/SHELL.md 2.6),
    /// under `Threads::Group` from the front alone (2.15); and each copy
    /// sends the member its log end (`quiet-groups.7`, spec/HEAL.md 2.9).
    pub(crate) fn member_up(&mut self, link: u32, out: &mut NodeOut) {
        let front = self.thread.is_none_or(|t| t == crate::hub::FRONT);
        // The link a member's frames go on: the one its row keeps.
        let Some(n) = self.links.server_of(link).filter(|&n| self.link_of(n) == Some(link)) else { return };
        let d = self.drive.as_mut().expect(IN);
        d.quiet_back(n);
        if front && d.pings.up(link, self.now) {
            self.ping(&[link], out);
        }
    }
}
