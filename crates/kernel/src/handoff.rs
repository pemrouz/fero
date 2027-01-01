//! Node's side of a kernel thread a group (spec/SHELL.md 2.15): the
//! hand-offs a thread makes and steps, tape kind 23.
//!
//! Under `Threads::Group` a Node holds one group of each resource it holds,
//! or none (the front thread). Whatever spans a resource's two groups, or
//! every thread, crosses as a hand-off: an effect of the sender's step
//! (`NodeOut::hands`) and an input of the receiver's, on its tape before
//! its step. So each thread's tape alone replays its Node. Under
//! `Threads::One` no hand-off is made and none is taken.
//!
//! The forms (SHAPES 10.4, kind 23), as this file steps them:
//! 1. a group's leader known, or the other server of this folder that holds
//!    it, kept beside the resource for field 12;
//! 2. a lapse coming: each attempt of those sessions that reaches this
//!    thread's judge is held, unjudged, and `io` is told (form 3);
//! 3. a lapse held everywhere: the `#sessions` thread applies the entry it
//!    kept, and every entry after it, and hands form 7; a form 3 of
//!    another open, or of other sessions, is dropped;
//! 4. a thread's lapses at its open: the lapsed sessions are fed, and the
//!    waiting ones held as form 2 holds them;
//! 5. group 1's half of an open, which the home thread's kind 10 waits on;
//! 6. group 1's half of a fresh point, which the home thread's kind 12
//!    waits on;
//! 7. a lapse applied (1) or never applied in this life (0): the sessions
//!    are fed (1), and every attempt held is stepped again as it came;
//!    a session held by a form 2 of another open stays held;
//! 8. kind 10 gone: group 1's thread may hand up its calls of that open;
//! 9. a sub dropped: `flow` ends it with no `END`, and `io` is told;
//! 10. a group's open or close; 11. a fresh point asked; 12. a gather;
//! 24. sessions known, a register applied on a `#sessions` thread or the
//!     life's set at a thread's first open: each is known here, but one
//!     that lapsed (`presence-rows.5`). A thread's own registers go out by
//!     [`Node::registers`], since `io` keeps the life's set as it hands
//!     them on.
//!
//! A form that names an open this thread does not hold, by its number, is
//! dropped with nothing else done, so nothing of an earlier open reaches a
//! reopen (`open.2`). Forms 2, 3 and 7 name the `#sessions` open, which a
//! thread told of a lapse need not hold: it keeps the open's number with
//! each session it holds.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::batch::Checked;
use wire::num::ix64;
use wire::tape::{addresses, put_hand, sessions, Hand};

use crate::consensus::log::View;
use crate::input::{Entry, Held};
use crate::node::{Fact, HandTo, Node, NodeOut};
use crate::route::LAYOUT;

/// Puts hand-off `h`, for `to`, on `handing`.
pub(crate) fn hand(handing: &mut Vec<(HandTo, Vec<u8>)>, to: HandTo, h: &Hand<'_>) {
    let mut body = Vec::new();
    put_hand(&mut body, h);
    handing.push((to, body));
}

/// The lapse's two phases on one thread (spec/SHELL.md 2.15, "A session's
/// lapse").
#[derive(Debug, Default)]
pub(crate) struct Lapse {
    /// The sessions whose lapse is coming (forms 2 and 4): their attempts
    /// are held. Each with the number of the `#sessions` open whose form 2
    /// holds it, or none, held by form 4.
    pub(crate) waiting: BTreeMap<u64, Option<u64>>,
    /// The attempts held, each its resource's number, its link, its flags
    /// and its `ASK` body, copied out of its frame, in the order they came.
    pub(crate) held: Vec<(u64, u32, u8, Vec<u8>)>,
    /// The resources whose copy here stopped leading this step with
    /// attempts held: those attempts go at the step's settle (the race "A
    /// lost lead").
    pub(crate) lost: Vec<u64>,
    /// On a `#sessions` thread: the entries kept unapplied since the one
    /// that lapses `coming`.
    pub(crate) kept: Vec<KeptEntry>,
    /// The sessions the first kept entry lapses, as its form 2 names them.
    pub(crate) coming: Vec<u64>,
    /// Whether the kept entries are being applied now, at form 3.
    pub(crate) applying: bool,
}

/// A gain's or a drop's tail with the entries `kept` for a lapse ahead of
/// it. Raft counts a kept entry as applied, so its tail starts past them,
/// while the group never applied them: its log end is built from its
/// applied state through every entry its log holds. With none kept, the
/// tail as Raft gave it.
pub(crate) fn ahead<'a>(kept: &'a [KeptEntry], tail: Vec<Entry<'a>>) -> Vec<Entry<'a>> {
    if kept.is_empty() {
        return tail;
    }
    let mut all: Vec<Entry<'a>> = kept.iter().map(|k| Entry { index: k.index, term: k.term, data: &k.data }).collect();
    let last = all.last().map_or(0, |e| e.index);
    assert!(
        tail.first().is_none_or(|e| e.index == last + 1),
        "kernel: Raft's tail starts at the entry after the last kept for a lapse"
    );
    all.extend(tail);
    all
}

/// The batches a judge may read (DESIGN 2.5) while entries are `kept` for
/// a lapse: those of the kept entries, then those `log` holds, whose floor
/// may be past the kept ones, since Raft counts them as applied.
pub(crate) struct HeldAhead<'a> {
    pub(crate) kept: &'a [KeptEntry],
    pub(crate) log: View<'a>,
}

impl Held for HeldAhead<'_> {
    fn batch(&self, index: u64) -> Option<&[u8]> {
        let at = self.kept.first().and_then(|k| index.checked_sub(k.index));
        match at.and_then(|at| self.kept.get(ix64(at))) {
            Some(k) => Some(&k.data),
            None => self.log.batch(index),
        }
    }
}

/// An entry of `#sessions` kept unapplied while its lapse waits: its
/// group, index, term, bytes and the mark of its strict read.
#[derive(Debug)]
pub(crate) struct KeptEntry {
    group: u16,
    index: u64,
    term: u64,
    data: Vec<u8>,
    mark: Option<Checked>,
}

impl Lapse {
    /// Whether an attempt of `session` is held. `client-sessions.5`'s
    /// marker covers the hold; off, none is.
    pub(crate) fn holds(&self, session: u64) -> bool {
        rule!("client-sessions.5", self.waiting.contains_key(&session), off = false)
    }

    /// The entries of group `group` of `#sessions` kept unapplied.
    pub(crate) fn kept_in(&self, group: u16) -> &[KeptEntry] {
        if self.kept.first().is_some_and(|k| k.group == group) {
            &self.kept
        } else {
            &[]
        }
    }
}

impl Node {
    /// Whether some copy this Node holds leads its group: under several
    /// kernel threads, the shell keeps a wake's window only on a thread
    /// whose copies lead (spec/SHELL.md 2.2, "The spin"). A view of
    /// Node's state, so no tape byte moves.
    #[must_use]
    pub fn leads(&self) -> bool {
        self.drive.as_ref().is_some_and(crate::consensus::Drive::leads)
    }

    /// One hand-off, stepped (tape kind 23).
    pub(crate) fn hand_off(&mut self, h: &Hand<'_>, out: &mut NodeOut) {
        // Forms 13, 14, 15 and 27 to 29 come under every setting: under
        // `one` its Node takes them (spec/SURFACE.md 5.19 pick 4;
        // spec/DISK.md 2.10, 2.13, 2.14).
        let links = matches!(h, Hand::Paused { .. } | Hand::Go { .. });
        let holds = matches!(h, Hand::Holder { .. } | Hand::Follows { .. } | Hand::Wants { .. });
        let every = links || holds || matches!(h, Hand::Beside { .. });
        assert!(
            self.thread.is_some() || every,
            "kernel: a hand-off on a Node of `Threads::One` is the caller's fault (spec/SHELL.md 2.15)"
        );
        match *h {
            Hand::Leader { resource, group, term, leader, holder } => {
                // Forms 1 and 5 name a leader by its peer id, since each
                // thread numbers its own machines (spec/HEAL.md 2.1).
                let leader = self.number_of_peer(leader);
                let Some(r) = self.resources.get_mut(&resource) else { return };
                if r.id == group.resource && group.group < 2 && !r.holds(group.group) {
                    r.other.leader = Some((term, leader));
                    r.other.holder = String::from(holder);
                }
            }
            Hand::Coming { resource, sessions: s } => {
                self.lapse.waiting.extend(sessions(s).map(|session| (session, Some(resource))));
                hand(&mut self.handing, HandTo::Io, &Hand::Held { resource, sessions: s });
            }
            Hand::Held { resource, sessions: s } => {
                if self.sessions.resource == Some(resource) && sessions(s).eq(self.lapse.coming.iter().copied()) {
                    self.apply_kept(out);
                }
            }
            Hand::Lapses { lapsed, waiting } => {
                for session in sessions(lapsed) {
                    self.feed(session);
                }
                for session in sessions(waiting) {
                    self.lapse.waiting.entry(session).or_insert(None);
                }
            }
            Hand::Half { resource, leader, rows, .. } => {
                let leader = self.number_of_peer(leader);
                let Some(r) = self.resources.get_mut(&resource) else { return };
                if r.holds(0) && !r.holds(1) {
                    r.other.half = Some((leader, rows));
                    self.touch(resource);
                }
            }
            Hand::FreshHalf { resource, point, ended } => {
                if self.resources.get(&resource).is_some_and(|r| r.holds(0)) {
                    self.halves.entry(point).or_insert((resource, [None; 2])).1[1] = Some(!ended);
                    self.fresh_joined(resource, point);
                }
            }
            Hand::Applied { resource, sessions: s, applied } => {
                for session in sessions(s) {
                    if applied {
                        self.feed(session);
                    }
                    if self.lapse.waiting.get(&session).is_some_and(|n| n.is_none_or(|n| n == resource)) {
                        self.lapse.waiting.remove(&session);
                    }
                }
                self.release(out);
            }
            Hand::Gone { resource } => {
                if let Some(r) = self.resources.get_mut(&resource) {
                    r.opened = true;
                }
            }
            Hand::Records { resource, index, records } => self.records_in(resource, index, records, out),
            Hand::Dropped { link, sub } => {
                self.end_sub(crate::live::remote(link), sub);
                hand(&mut self.handing, HandTo::Io, h);
            }
            Hand::Paused { link } | Hand::Go { link } => self.paused(link, matches!(h, Hand::Paused { .. })),
            Hand::Holder { resource, address } => self.holder(resource, address, out),
            Hand::Follows { resource, address } => self.follows(resource, address, out),
            Hand::Wants { resource } => self.wants(resource, out),
            Hand::Beside { addresses: list } => self.beside = addresses(list).map(String::from).collect(),
            Hand::Open { resource, group, id, founds, name, options } => {
                assert!(
                    group < 2 && !self.resources.contains_key(&resource) && !self.names.contains_key(name),
                    "kernel: form 10 opens group {group} of resource {resource}, which this thread holds or no \
                     resource has: the hub's fault (spec/SHELL.md 2.15)"
                );
                self.open_with(resource, (id, founds), name, options, Some(group), out);
            }
            Hand::Close { resource } => {
                if self.resources.contains_key(&resource) {
                    self.close(resource, out);
                }
            }
            Hand::Fresh { resource, point } => {
                if self.resources.contains_key(&resource) {
                    self.fresh_group(resource, point, out);
                }
            }
            Hand::Known { sessions: s } => {
                for session in sessions(s) {
                    self.know(session);
                }
            }
            Hand::Gather => {
                self.gather();
                core::mem::swap(&mut out.items, &mut self.list.items);
                core::mem::swap(&mut out.cuts, &mut self.list.cuts);
                self.list.clear();
            }
            Hand::Taken => self.taken_all(),
        }
    }

    /// At each step's end under `Threads::Group`: form 1 for each group
    /// whose term, leader or holder known moved since its last form 1, form 5 once
    /// group 1 is held and applied and the main thread may read it, with
    /// the rows applied then, and each fresh point's half reached so
    /// ([`Node::fresh_gathered`]); then every hand-off of the step goes out.
    /// Only a resource the step touched can owe one, and a gather touches
    /// each whose form 5 waited for it.
    pub(crate) fn handed_off(&mut self, out: &mut NodeOut) {
        if self.thread.is_none() {
            return;
        }
        for &number in &self.touched {
            if !self.resources.contains_key(&number) {
                continue;
            }
            let holder = String::from(self.holder_of(number).unwrap_or_default());
            let r = self.resources.get_mut(&number).expect(crate::node::IN);
            let id = r.id;
            let other = r.other.halved || r.untaken();
            let mut half = None;
            for h in r.groups.iter_mut().flatten() {
                let group = h.g.opts().group;
                let (term, l) = (h.heard.max(h.term.unwrap_or(0)), h.leader);
                if h.told.as_ref().is_none_or(|t| (t.0, t.1, &t.2) != (term, l, &holder)) {
                    h.told = Some((term, l, holder.clone()));
                    let leader = crate::machines::peer_of(&self.machines, l);
                    let to = HandTo::Group { resource: number, group: 1 - group };
                    let g = wire::tape::Group { resource: id, group };
                    let known = Hand::Leader { resource: number, group: g, term, leader, holder: &holder };
                    hand(&mut self.handing, to, &known);
                }
                let applied = h.caught_up();
                // Group 1's rows applied now, not as the last take left
                // them: a boot makes form 5 before any take.
                if group == 1 && !other && applied {
                    let mut rows = 0u64;
                    h.g.rows(&r.chunks, &mut |_, _, _| rows += 1);
                    half = Some((crate::machines::peer_of(&self.machines, h.leader), rows));
                }
            }
            if let Some((leader, rows)) = half {
                r.other.halved = true;
                let run = &LAYOUT[1];
                let h = Hand::Half { resource: number, first: run.first, len: run.len, group: 1, leader, rows };
                hand(&mut self.handing, HandTo::Group { resource: number, group: 0 }, &h);
            }
        }
        self.fresh_gathered();
        out.hands.append(&mut self.handing);
        self.sessions.hand_registers();
    }

    /// Before an entry of `#sessions` is applied under `Threads::Group`:
    /// one that removes leases, and every entry after it, is kept
    /// unapplied, and form 2 goes to every other thread, at a thread a group
    /// but the resource's other group's. Whether it was kept. `client-sessions.5`'s marker
    /// covers the wait; off, nothing is kept.
    pub(crate) fn keep_for_lapse(&mut self, number: u64, group: u16, entry: Entry<'_>, mark: Option<Checked>) -> bool {
        if self.thread.is_none() || self.lapse.applying || !self.sessions.is(number) {
            return false;
        }
        if !rule!("client-sessions.5", true, off = false) {
            return false;
        }
        if self.lapse.coming.is_empty() {
            let coming = self.lapses_in(number, entry.data);
            if coming.is_empty() {
                return false;
            }
            self.coming(number, group, coming);
        }
        let (index, term, data) = (entry.index, entry.term, entry.data.to_vec());
        self.lapse.kept.push(KeptEntry { group, index, term, data, mark });
        true
    }

    /// Form 2: every other thread is told that group `group` of `#sessions`
    /// lapses `sessions`, which waits until each holds their attempts.
    pub(crate) fn coming(&mut self, number: u64, group: u16, sessions: Vec<u64>) {
        let mut s = Vec::new();
        wire::tape::put_sessions(&mut s, &sessions);
        let to = HandTo::Others { resource: number, group };
        hand(&mut self.handing, to, &Hand::Coming { resource: number, sessions: &s });
        self.lapse.coming = sessions;
    }

    /// The entries kept for a lapse of group `group` of the resource `id`
    /// names, taken out while a gain's or a drop's tail is folded; none on
    /// any other group, and none under `Threads::One`.
    pub(crate) fn kept_of(&mut self, id: &[u8; 16], group: u16) -> Vec<KeptEntry> {
        if self.lapse.kept.first().is_none_or(|k| k.group != group)
            || !self.ids.get(id).is_some_and(|&n| self.sessions.is(n))
        {
            return Vec::new();
        }
        core::mem::take(&mut self.lapse.kept)
    }

    /// The kept entries put back, ahead of any kept meanwhile.
    pub(crate) fn kept_back(&mut self, mut kept: Vec<KeptEntry>) {
        if kept.is_empty() {
            return;
        }
        kept.append(&mut self.lapse.kept);
        self.lapse.kept = kept;
    }

    /// Form 3, of this thread's open and the sessions its form 2 named:
    /// the kept entries applied in order, form 7 (1) handed in the same
    /// step. A later kept entry that removes leases waits again behind a
    /// form 2 of its own. The sessions of a save loaded are fed first, no
    /// entry having lapsed them here.
    fn apply_kept(&mut self, out: &mut NodeOut) {
        let kept = core::mem::take(&mut self.lapse.kept);
        let coming = core::mem::take(&mut self.lapse.coming);
        let Some(number) = self.sessions.resource else { return };
        let Some(r) = self.resources.get_mut(&number) else { return };
        let id = r.id;
        let loaded = r.groups.iter_mut().flatten().find(|h| h.lapsing).map(|h| {
            h.lapsing = false;
            h.g.opts().group
        });
        if let Some(group) = loaded {
            for &session in &coming {
                self.feed(session);
            }
            self.lapse_applied(number, group, &coming);
            self.touch(number);
        }
        let mut rest = kept.into_iter();
        let mut first = loaded.is_none();
        for KeptEntry { group, index, term, data, mark } in rest.by_ref() {
            let entry = Entry { index, term, data: &data };
            if !first && self.keep_for_lapse(number, group, entry, mark) {
                break;
            }
            self.lapse.applying = true;
            self.fact_marked(None, &id, group, &Fact::Apply { entry }, mark, out);
            self.lapse.applying = false;
            if first {
                self.lapse_applied(number, group, &coming);
                first = false;
            }
        }
        // Behind a lapse kept again, the entries after it stay kept.
        if !self.lapse.kept.is_empty() {
            self.lapse.kept.extend(rest);
        }
    }

    /// Form 7 (1): group `group` of `#sessions` applied the lapse of
    /// `sessions`.
    fn lapse_applied(&mut self, number: u64, group: u16, sessions: &[u64]) {
        let mut s = Vec::new();
        wire::tape::put_sessions(&mut s, sessions);
        let to = HandTo::Others { resource: number, group };
        hand(&mut self.handing, to, &Hand::Applied { resource: number, sessions: &s, applied: true });
    }

    /// The sessions entry `data` of `#sessions` lapses: each lease row it
    /// removes whole (as `sessions_applied` reads them).
    fn lapses_in(&mut self, number: u64, data: &[u8]) -> Vec<u64> {
        if data.is_empty() {
            return Vec::new();
        }
        self.sessions_removed(number, data)
    }

    /// Form 7: every attempt held is stepped again as it came, but those
    /// of a session still waiting.
    fn release(&mut self, out: &mut NodeOut) {
        let held = core::mem::take(&mut self.lapse.held);
        self.step_again(&held, out);
    }

    /// After a step's settle under `Threads::Group`: the attempts held of
    /// each resource whose copy here stopped leading in it go as any ask
    /// of a copy that does not lead, forwarded or answered as now; those
    /// of the other resources stay held (spec/SHELL.md 2.15).
    pub(crate) fn lost_lead(&mut self, out: &mut NodeOut) {
        self.unled(out);
        if self.lapse.lost.is_empty() {
            return;
        }
        let lost = core::mem::take(&mut self.lapse.lost);
        let (going, kept): (Vec<_>, Vec<_>) =
            core::mem::take(&mut self.lapse.held).into_iter().partition(|h| lost.contains(&h.0));
        self.lapse.held = kept;
        self.step_again(&going, out);
    }

    /// A close under `Threads::Group`: the attempts held of resource
    /// `number` go with no answer, as its close drops its asks; on its
    /// `#sessions` thread the entries kept go too, never applied in this
    /// life (spec/SHELL.md 2.15, "A close").
    pub(crate) fn lapse_closed(&mut self, number: u64) {
        self.lapse.held.retain(|h| h.0 != number);
        self.lapse.lost.retain(|&n| n != number);
        self.unkept(number);
    }

    /// The copies of resource `number` closed: the entries kept of a
    /// `#sessions` are not applied from here.
    pub(crate) fn unkept(&mut self, number: u64) {
        if self.sessions.is(number) {
            self.lapse.kept.clear();
            self.lapse.coming.clear();
        }
    }

    /// Each attempt of `held` stepped again as it came: a copy that leads
    /// holds again those of a session still waiting.
    pub(crate) fn step_again(&mut self, held: &[(u64, u32, u8, Vec<u8>)], out: &mut NodeOut) {
        let mut judge = Vec::new();
        for (_, link, flags, body) in held {
            let a = wire::ask::ask(*flags, body, &mut self.keys).expect("kernel: an attempt held reads, as it did");
            self.ask(*link, *flags, body, &a, &mut judge, out);
        }
        self.judge(&judge, out);
    }
}
