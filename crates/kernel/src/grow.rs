//! Growth in a running server (spec/HEAL.md 2.4, "Where it runs", and
//! 2.5, "What Node does with the output"): each group this Node leads
//! keeps a `Heal`, stepped after the facts it reads and at each tick, and
//! its one change goes to Raft, to the group's batch or to the home group.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use wire::answer::DONE;
use wire::code::RETRY;
use wire::ids::Held;
use wire::link::hello;
use wire::num::ix;
use wire::rows::{Change, Conf, MemberChange};
use wire::system::{put_group, put_placement, put_record, put_system_ask_of, system_ask, GroupKind, GroupRecord};
use wire::tape::Hand;
use wire::Reader;

use crate::consensus::Key;
use crate::heal::{Facts, Fx, Heal, Opts, Out, Words};
use crate::node::{HandTo, Node, NodeOut};

/// `again`, in Raft ticks: 1 s in the shell (spec/HEAL.md 2.4, "Numbers").
const AGAIN_TICKS: u64 = 20;

/// One group's heal while this copy leads it.
#[derive(Debug)]
struct Healing {
    heal: Heal,
    /// Whether it took its gain: it is told the log's last index at its
    /// first step, once the gain's own entry is in the log.
    led: bool,
    /// Whether a fact it reads changed since its last step.
    due: bool,
    /// Whether its placement entry waits in the group's batch for the
    /// batch's index.
    placing: bool,
}

/// A group's system records that wait for its open batch to empty.
#[derive(Debug, Default)]
struct Waiting {
    /// The records, one after another.
    bytes: Vec<u8>,
    count: u32,
    /// Whether the group's own placement is among them: its heal waits
    /// for the batch's index.
    placing: bool,
}

/// Node's growth: the heals, the code hashes each machine said, and the
/// room a step uses.
#[derive(Debug, Default)]
pub(crate) struct Grow {
    heals: BTreeMap<Key, Healing>,
    words: Words,
    /// None under `Dials::members_vote`, where no heal is made.
    opts: Option<Opts>,
    tick_ms: u64,
    /// Whether the step is a tick, until the step's first look at the heals.
    pub(crate) tick: bool,
    /// The groups whose copy this server makes, once its home record is
    /// read (`growth.5`).
    make: Vec<Key>,
    fx: Fx,
    outs: Vec<(Key, Out, Vec<u64>)>,
    /// System records that wait for their group's open batch to empty,
    /// by group: a system batch holds nothing else (spec/HEAL.md 2.5).
    waiting: BTreeMap<Key, Waiting>,
}

impl Grow {
    /// Node's growth under Raft's `dials` (spec/HEAL.md 2.4, "Numbers").
    pub(crate) fn new(dials: &crate::consensus::Dials) -> Grow {
        let tick = dials.tick_ms;
        let opts = Opts {
            evict_ms: crate::machines::EVICT_MS,
            answer_ms: tick.saturating_mul(2),
            again_ms: tick.saturating_mul(AGAIN_TICKS),
            won_ms: tick.saturating_mul(crate::consensus::ELECTION_TICK),
        };
        Grow { opts: (!dials.members_vote).then_some(opts), tick_ms: tick, ..Grow::default() }
    }

    /// A follower's answer at `now` to a copy this Node leads
    /// (spec/HEAL.md 2.4, "Answering now"): an append taken raises its
    /// match; a refused one or a heartbeat's raises nothing.
    #[inline]
    pub(crate) fn answer(&mut self, key: Key, answer: Option<(u64, Option<u64>)>, now: u64) {
        let (Some((from, matched)), Some(h)) = (answer, self.heals.get_mut(&key)) else { return };
        match matched {
            Some(index) => h.heal.answer(from, index, false, now),
            None => h.heal.refused(from, false, now),
        }
    }

    /// How long what a group asks of its home waits before it is asked
    /// again, and a Raft tick.
    pub(crate) fn again_ms(&self) -> u64 {
        self.tick_ms.saturating_mul(AGAIN_TICKS)
    }

    pub(crate) fn tick_ms(&self) -> u64 {
        self.tick_ms
    }

    /// Every heal of resource `id`, or every heal, is due.
    fn due(&mut self, id: Option<&[u8; 16]>) {
        for (k, h) in &mut self.heals {
            h.due |= id.is_none_or(|id| k.0 == *id);
        }
    }
}

impl Node {
    /// The peer id the table of machines gives the member on `link`,
    /// while it is a member's link that is up. A view, for the world's
    /// `new-peer` (spec/HEAL.md 5.1).
    #[must_use]
    pub fn link_peer(&self, link: u32) -> Option<u64> {
        let n = self.links.server_of(link)?;
        Some(crate::machines::peer_of(&self.machines, Some(n))).filter(|&p| p != 0)
    }

    /// The config of a copy, by its group's resource id and number, as
    /// its applied config entries left it. A view, for tests and the
    /// world's `voters` (spec/HEAL.md 5.1).
    #[must_use]
    pub fn config(&self, key: Key) -> Option<&crate::consensus::Config> {
        self.drive.as_ref()?.config(key)
    }

    /// A group's stored placement, by its resource id and number, as its
    /// own entries applied here left it. A view, for the world's `voters`.
    #[must_use]
    pub fn placement(&self, key: Key) -> Option<&[u64]> {
        let homes = self.resources.get(self.ids.get(&key.0)?)?.homes.as_deref()?;
        Some(homes.own[ix(u32::from(key.1 & 1))].placement())
    }

    /// A member's `HELLO` on link `link`: what its machine said it runs
    /// goes to `Words` (spec/HEAL.md 2.4, "With no directory").
    pub(crate) fn words_up(&mut self, link: u32, bytes: &[u8]) {
        let (Some(n), Ok(h)) = (self.links.server_of(link), hello(bytes)) else { return };
        let folds: Vec<(u64, u64)> = h.folds.folds().collect();
        self.grow.words.spoke(n, h.lowest, h.version, &folds);
        self.grow.words.said(n, h.hashes);
        self.grow.due(None);
    }

    /// The table of machines changed in the step: every heal is due.
    pub(crate) fn machines_changed(&mut self) {
        if !self.mfx.changes.is_empty() {
            self.grow.due(None);
        }
    }

    /// A fact of a copy that a heal reads (spec/HEAL.md 2.4, "Where it
    /// runs").
    pub(crate) fn grow_fact(&mut self, key: Key, fact: &crate::node::Fact<'_>) {
        use crate::node::Fact;
        let g = &mut self.grow;
        match *fact {
            Fact::Gained { .. } => {
                if let Some(opts) = g.opts {
                    let h = Healing { heal: Heal::new(opts), led: false, due: true, placing: false };
                    g.heals.insert(key, h);
                }
            }
            Fact::Lost => {
                g.heals.remove(&key);
                g.waiting.remove(&key);
            }
            Fact::Appended { .. } | Fact::Dropped { .. } => {
                let Some(h) = g.heals.get_mut(&key).filter(|h| h.placing) else { return };
                h.placing = false;
                match *fact {
                    Fact::Appended { index, .. } => h.heal.proposed(index),
                    _ => h.heal.dropped(),
                }
            }
            _ => {}
        }
    }

    /// What a copy said of its config (spec/HEAL.md 2.4, "The config").
    pub(crate) fn grow_said(&mut self, key: Key, s: &crate::consensus::Said) {
        use crate::consensus::Said;
        let Some(h) = self.grow.heals.get_mut(&key) else { return };
        match *s {
            Said::Changed { index } => h.heal.proposed(index),
            Said::Unchanged => h.heal.dropped(),
            _ => h.due = true,
        }
    }

    /// An entry of group `group` of resource `number` applied system
    /// records: its heal is due, and a home entry's are every heal's of
    /// the resource. Under `group` a home entry's records go to group 1's
    /// thread (spec/HEAL.md 2.5), and the groups this server makes are
    /// looked for.
    pub(crate) fn grow_records(&mut self, number: u64, group: u16, index: u64) {
        let Some(r) = self.resources.get(&number) else { return };
        let key = (r.id, group);
        if let Some(h) = self.grow.heals.get_mut(&key) {
            h.due = true;
        }
        if group != 0 {
            return;
        }
        self.grow.due(Some(&r.id));
        if self.thread.is_some() && r.groups[1].is_none() {
            let h = Hand::Records { resource: number, index, records: &self.fx.system };
            crate::handoff::hand(&mut self.handing, HandTo::Group { resource: number, group: 1 }, &h);
        }
        self.grow_makes(number);
    }

    /// Form 26 (SHAPES 10.4): a home entry's records, taken into this
    /// thread's home table; or, at index 0, a group record asked of the
    /// home group, put in its next batch while this thread leads it.
    pub(crate) fn records_in(&mut self, number: u64, index: u64, records: &[u8], out: &mut NodeOut) {
        let Some(r) = self.resources.get_mut(&number) else { return };
        if index == 0 {
            self.home_ask(number, records, out);
            return;
        }
        let homes = r.homes.get_or_insert_with(|| alloc::boxed::Box::new(crate::opens::Homes::new()));
        for rec in crate::opens::records(records) {
            homes.home.apply(index, rec).expect("kernel: a home record handed over reads (spec/HEAL.md 2.2)");
        }
        if homes.home.dropping().is_some() {
            self.drops.seen(number);
        }
        r.hears();
        let id = r.id;
        self.grow.due(Some(&id));
        self.grow_makes(number);
    }

    /// `growth.5`: each group the home table says this server makes is
    /// made at the next step, if its copy holds no config.
    fn grow_makes(&mut self, number: u64) {
        let Some(r) = self.resources.get(&number) else { return };
        let Some(homes) = &r.homes else { return };
        let me = crate::machines::peer_of(&self.machines, Some(self.machines.me()));
        for g in crate::found::makes(&homes.home, me, |_| Held::Nothing) {
            if r.groups.get(ix(u32::from(g))).is_some_and(Option::is_some) {
                self.grow.make.push((r.id, g));
            }
        }
    }

    /// Steps each heal that is due, or at a tick each not at rest, with
    /// the drive out of Node, and carries out what each gives. Whether
    /// one gave something that a seal or the drive must take.
    pub(crate) fn heals_step(&mut self, d: &mut crate::consensus::Drive, out: &mut NodeOut) -> bool {
        for key in core::mem::take(&mut self.grow.make) {
            d.bootstrap(key);
        }
        // A tick steps each heal once a step: a change Raft drops waits
        // for the next tick or input, and is not proposed again at once.
        let tick = core::mem::take(&mut self.grow.tick);
        let put = !self.grow.waiting.is_empty() && self.put_waiting();
        if self.grow.heals.is_empty() {
            return put;
        }
        let Grow { heals, words, fx, outs, .. } = &mut self.grow;
        for (&key, h) in heals.iter_mut() {
            if !h.due && !(tick && !h.heal.at_rest()) {
                continue;
            }
            let (Some(view), Some(config)) = (d.view(key), d.config(key)) else { continue };
            let number = self.ids.get(&key.0).copied();
            let r = number.and_then(|n| self.resources.get(&n));
            let Some(homes) = r.and_then(|r| r.homes.as_deref()) else { continue };
            if !h.led {
                h.led = true;
                h.heal.lead(d.last(key));
            }
            let f = Facts {
                now: self.now,
                voters: &config.voters,
                learners: &config.learners,
                joint: config.joint(),
                config_at: config.at,
                applied: view.applied,
                commit: view.commit,
                machines: &self.machines,
                words,
                home: &homes.home,
                own: &homes.own[ix(u32::from(key.1 & 1))],
            };
            let out = if h.due { h.heal.step(&f, fx) } else { h.heal.tick(&f, fx) };
            h.due = false;
            if let Some(o) = out {
                outs.push((key, o, fx.placement.clone()));
            }
        }
        let gave = !self.grow.outs.is_empty();
        for (key, o, placement) in core::mem::take(&mut self.grow.outs) {
            self.heal_out(d, key, o, &placement, out);
        }
        gave || put
    }

    /// Carries out a heal's change (spec/HEAL.md 2.5, "What Node does with
    /// the output").
    fn heal_out(&mut self, d: &mut crate::consensus::Drive, key: Key, o: Out, placement: &[u64], out: &mut NodeOut) {
        let change = |change, peer| Conf::Simple(MemberChange { change, peer });
        match o {
            Out::Learner(p) | Out::Demote(p) => d.change(key, change(Change::Learner, p)),
            Out::Promote(p) => d.change(key, change(Change::Voter, p)),
            Out::Grow(two) => d.change(key, Conf::Enter(two)),
            Out::Remove(p) => d.change(key, change(Change::Remove, p)),
            Out::Place => {
                let (mut body, mut bytes) = (Vec::new(), Vec::new());
                put_placement(&mut body, placement);
                put_record(&mut bytes, &body, &[]);
                if !self.put_records(key, &bytes, true) {
                    if let Some(h) = self.grow.heals.get_mut(&key) {
                        h.heal.dropped();
                    }
                }
            }
            Out::First | Out::Update { .. } => {
                let Some(number) = self.ids.get(&key.0).copied() else { return };
                let Some(bytes) = self.group_record(d, key, o, placement) else { return };
                self.home_ask(number, &bytes, out);
            }
            // A dial goes to the table, whose dials `io` does not take yet
            // (spec/HEAL.md 6); transfers and hints come only from inputs
            // Node does not give yet.
            Out::Dial(n) => self.machines.reach(n, self.now, &mut self.mfx),
            Out::Transfer { .. } | Out::Hint(_) => {}
        }
    }

    /// The group record a first placement or an update asks of the home
    /// group (spec/HEAL.md 2.5; SHAPES 8's kinds 2 and 3): the placement
    /// and the incarnation; an update's also the committed config, its
    /// index and this server as the leader hint.
    fn group_record(&mut self, d: &crate::consensus::Drive, key: Key, o: Out, placement: &[u64]) -> Option<Vec<u8>> {
        let config = d.config(key)?;
        let r = self.resources.get(self.ids.get(&key.0)?)?;
        let own = &r.homes.as_deref()?.own[ix(u32::from(key.1 & 1))];
        let me = crate::machines::peer_of(&self.machines, Some(self.machines.me()));
        let (voters, learners, leader, placement, kind, at) = match o {
            Out::Update { at } => {
                (&config.voters[..], &config.learners[..], me, own.placement(), GroupKind::Update, at)
            }
            _ => (&[][..], &[][..], 0, placement, GroupKind::FirstPlacement, 0),
        };
        let incarnation = own.incarnation();
        let g = GroupRecord { group: key.1, incarnation, voters, learners, leader, placement, preferred: 0, kind, at };
        let (mut body, mut bytes) = (Vec::new(), Vec::new());
        put_group(&mut body, &g);
        put_record(&mut bytes, &body, &[]);
        Some(bytes)
    }

    /// A group record asked of resource `number`'s home group: into its
    /// next batch while this Node leads it, handed to group 0's thread
    /// under `group`, sent as a kind 6 ask on the member link of the
    /// server known to lead it, or else dropped; its heal asks again after
    /// `again` (spec/HEAL.md 2.5).
    pub(crate) fn home_ask(&mut self, number: u64, record: &[u8], out: &mut NodeOut) {
        let Some(r) = self.resources.get(&number) else { return };
        let id = r.id;
        let Some(h) = r.groups[0].as_ref() else {
            if self.thread.is_some() {
                let h = Hand::Records { resource: number, index: 0, records: record };
                crate::handoff::hand(&mut self.handing, HandTo::Group { resource: number, group: 0 }, &h);
            }
            return;
        };
        let leader = h.leader.filter(|&l| l != self.me);
        if self.put_records((id, 0), record, false) {
            return;
        }
        // A table followed here is led by the start of this root that holds it.
        let to = leader.and_then(|l| self.link_of(l)).or_else(|| self.followed_on(number));
        let Some(to) = to else { return };
        // Numbered as a forward is (`Node::forward`): the answer, which
        // the sender never needs (SHAPES 7.5), matches no relay and is
        // dropped.
        let c = self.relays.next.get(&to).copied().unwrap_or(0);
        let n = self.thread.map_or(c, |t| crate::hub::tag(t, c + 1));
        self.relays.next.insert(to, c + 1);
        let mut msg = core::mem::take(&mut self.msg);
        msg.clear();
        let body = record_body(record);
        put_system_ask_of(&mut msg, n, &id, self.grow.again_ms(), body)
            .expect("kernel: a group record's ask fits its length field");
        self.send(to, &msg, out);
        self.msg = msg;
    }

    /// A kind 6 ask on `link` (SHAPES 7.5). A client's or the line's is a
    /// drop's (`drops.rs`). A member's is a record of its group: into the
    /// home group's next batch while this Node leads it, answered
    /// `done` then; else `moved` to the leader known, or `no-leader`; a
    /// resource not open here, `retry`. It is never forwarded again.
    pub(crate) fn system_ask_in(&mut self, link: u32, flags: u8, body: &[u8], out: &mut NodeOut) {
        let a = system_ask(flags, body).expect("kernel: a kept ask reads, as it did at the frame");
        if self.links.role(link) != Some(wire::link::Role::Member) {
            self.drop_asked(link, a.ask, &a.resource, out);
            return;
        }
        let Some(r) = self.ids.get(&a.resource).and_then(|n| self.resources.get(n)) else {
            self.answer_code(link, a.ask, RETRY, None, out);
            return;
        };
        let leader = r.groups[0].as_ref().and_then(|h| h.leader).filter(|&l| l != self.me);
        let mut bytes = Vec::new();
        put_record(&mut bytes, a.record, &[]);
        if self.put_records((a.resource, 0), &bytes, false) {
            self.answer_code(link, a.ask, DONE, None, out);
            return;
        }
        self.elsewhere(link, a.ask, leader, None, out);
    }

    /// System record `bytes` for the open batch of the copy of `key`,
    /// while it leads: it waits for the settle's round that finds that
    /// batch empty and no batch of it waiting, and goes in just before the
    /// round's seal, so nothing is judged into a system batch (a system
    /// batch holds nothing else). `placing` when it is the group's own
    /// placement, whose heal waits for its index. Whether it waits.
    pub(crate) fn put_records(&mut self, key: Key, bytes: &[u8], placing: bool) -> bool {
        if self.led(key).is_none() {
            return false;
        }
        let w = self.grow.waiting.entry(key).or_default();
        w.bytes.extend_from_slice(bytes);
        w.count += 1;
        w.placing |= placing;
        true
    }

    /// The resource's number and the copy of `key`, while this Node leads
    /// it and no batch of it waits.
    fn led(&mut self, key: Key) -> Option<(u64, &mut crate::resource::Held)> {
        let number = *self.ids.get(&key.0)?;
        let h = self.resources.get_mut(&number)?.groups[ix(u32::from(key.1))].as_mut()?;
        (h.term.is_some() && !h.waits).then_some((number, h))
    }

    /// Each group's waiting records into its open batch, together, where
    /// that batch is empty; those of a group no longer led here are
    /// dropped. Whether any went in.
    fn put_waiting(&mut self) -> bool {
        let mut waiting = core::mem::take(&mut self.grow.waiting);
        let mut put = false;
        waiting.retain(|&key, w| {
            let Some((number, h)) = self.led(key) else { return false };
            if !h.g.takes_system() {
                return true;
            }
            h.g.put_system(&w.bytes, w.count);
            self.touch(number);
            if let Some(heal) = self.grow.heals.get_mut(&key).filter(|_| w.placing) {
                heal.placing = true;
            }
            put = true;
            false
        });
        self.grow.waiting = waiting;
        put
    }
}

/// A system record's body code and body, past its length, kind byte and
/// slot sequence ([`put_record`]).
fn record_body(record: &[u8]) -> &[u8] {
    let mut r = Reader::new(record);
    let len = r.varint().expect("kernel: a system record made here reads");
    let rest = r.take(len).expect("kernel: a system record made here reads");
    &rest[2..]
}
