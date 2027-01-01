//! `#sessions`' leader half (server/DESIGN.md 2.12; V5-54).
//!
//! - **The lease table.** For each group of the resource opened as
//!   `#sessions`, each lease row's version and the writer time of the batch
//!   that last wrote it, read from each entry the group applies, so a
//!   replay rebuilds it. A lease row's key is one text step of 16
//!   lower-case hex digits, a session's id (the client page's 2.7).
//! - **The end.** A lease ends at its writer time plus `session_ms`, and has
//!   lapsed once the writer time a batch sealed now would carry is past its
//!   end (`writer-time.6`).
//! - **The lapse writer.** At each tick, each `#sessions` group this copy
//!   leads, once `election_ms` has passed since its gain
//!   (`presence-rows.3`), writes a remove of each lease row that has
//!   lapsed, guarded at the version held, in a stream of the life's own
//!   (`presence-rows.2`). A renew first wins: the remove meets `conflict`.
//! - **The feed.** On applying a remove of a lease row, Node feeds the
//!   session to each group of every other open resource, and a resource
//!   opened later is fed the life's whole set as it opens, so each group
//!   ends the session in its own log (`client-sessions.5`); only an
//!   applied entry feeds, so only a committed lapse (`client-sessions.9`).
//! - **The known sessions** (`presence-rows.5`; DESIGN 2.5, "Rows tied to a
//!   session"). The sessions whose lease row a set this thread applied
//!   wrote, a register or a renew, and whose lapse it has not applied:
//!   [`Known`], beside the lapsed set. The door answers a tied write of a
//!   session in neither `retry`. Under `Threads::Group` the `#sessions`
//!   thread gives each one new to it in [`Node::registers`], which `io`
//!   hands every other thread as form 24, and a thread's first open is
//!   handed the life's whole set (spec/SHELL.md 2.15).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use rule::rule;
use wire::answer::DONE;
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::batch::read;
use wire::change::{Step, Type};
use wire::num::{ix, ix64};
use wire::record::{Body, MARK_STREAM};
use wire::slot::{fnv1a64, slot_of, SLOT_MASK};
use wire::{Reader, Version};

use crate::effect::{Answer, Effects, Reply};
use crate::index::{stream_hash, Key};
use crate::input::{Ask, Input};
use crate::node::{Node, NodeOut};

/// The name of the resource that holds the leases.
pub(crate) const SESSIONS: &str = "#sessions";

/// The link number the lapse writer's asks carry: no link is given it, so
/// each answer on it is the writer's own.
pub(crate) const LAPSE_LINK: u32 = u32::MAX;

/// One lease, as the table holds it.
#[derive(Clone, Copy, Debug)]
struct Lease {
    /// The version of the record that last wrote the row.
    version: Version,
    /// The writer time of that record's batch.
    time: u64,
}

/// The lapse writer's numbers in one slot of its stream.
#[derive(Clone, Copy, Debug, Default)]
struct Nums {
    /// The highest number issued.
    issued: u64,
    /// The highest number answered `done`.
    done: u64,
}

/// One remove the writer has out.
#[derive(Clone, Copy, Debug)]
struct Out {
    group: u16,
    session: u64,
    slot: u16,
    number: u64,
}

/// One `#sessions` group's half.
#[derive(Debug, Default)]
struct Leases {
    /// The lease rows, by session id: their key order, since the ids are
    /// written as fixed-width lower-case hex.
    rows: BTreeMap<u64, Lease>,
    /// The same rows by writer time, then session: the first ends first.
    ends: BTreeSet<(u64, u64)>,
    /// The steady clock at this copy's gain, while it leads; `u64::MAX`
    /// for a gain before the life's first tick, which counts from it.
    gained: Option<u64>,
}

impl Leases {
    /// `session`'s lease row written, or removed for none, in both orders.
    fn set(&mut self, session: u64, lease: Option<Lease>) {
        let old = match lease {
            Some(l) => self.rows.insert(session, l),
            None => self.rows.remove(&session),
        };
        if let Some(o) = old {
            self.ends.remove(&(o.time, session));
        }
        if let Some(l) = lease {
            self.ends.insert((l.time, session));
        }
    }
}

/// Node's state for `#sessions`.
#[derive(Debug)]
pub(crate) struct Sessions {
    /// The lapse writer's stream: made from the life's seed.
    stream: u64,
    /// How long a lease lasts past its writer time, and how long a new
    /// leader waits, in milliseconds.
    session_ms: u64,
    election_ms: u64,
    /// The number of the resource opened as `#sessions`, while it is open.
    pub(crate) resource: Option<u64>,
    /// Its two groups' tables.
    groups: [Leases; 2],
    /// The writer's numbers, by group and slot.
    nums: BTreeMap<(u16, u16), Nums>,
    /// The removes out, by the ask number on `LAPSE_LINK`.
    out: BTreeMap<u64, Out>,
    /// The next ask number on `LAPSE_LINK`.
    ask: u64,
    /// The sessions whose lapse this life has applied (or, with a switch
    /// off, fed at their end), fed to every other group.
    lapsed: BTreeSet<u64>,
    /// The sessions known (`presence-rows.5`).
    known: Known,
    /// Under `Threads::Group`, the sessions this step's applies made known
    /// here; at its end, those of the step that ended, for
    /// [`Node::registers`].
    registered: Vec<u64>,
    handed: Vec<u64>,
}

/// The slot the known table hashes a session with: none of the 4,096, so
/// its starts are not the stream table's.
const KNOWN_SLOT: u16 = u16::MAX;

/// A set of sessions (`presence-rows.5`): open addressing, linear probing,
/// one `u64` a slot, 0 empty, since no session is 0. At most half full, it
/// doubles past that; a remove shifts the entries after it back, so no slot
/// is marked deleted. A probe starts at SipHash-1-3 of the session under
/// the life's key ([`stream_hash`]), so ids a client picks cannot be made
/// to start in one place, as the stream table's (DESIGN 2.2); the key is
/// handed to each call, since Node keeps it.
#[derive(Debug)]
pub(crate) struct Known {
    slots: Vec<u64>,
    /// The slots' count less one: a power of two less one.
    mask: u32,
    len: u32,
}

impl Known {
    /// An empty set.
    pub(crate) fn new() -> Known {
        Known { slots: alloc::vec![0; 16], mask: 15, len: 0 }
    }

    fn start(key: &Key, session: u64, mask: u32) -> u32 {
        let [a, b, c, d, ..] = stream_hash(key, session, KNOWN_SLOT).to_le_bytes();
        u32::from_le_bytes([a, b, c, d]) & mask
    }

    /// Where `session` is, or the empty slot that ends its probe.
    fn slot(&self, key: &Key, session: u64) -> (u32, bool) {
        let mask = self.mask;
        let mut at = Known::start(key, session, mask);
        loop {
            match self.slots[ix(at)] {
                0 => return (at, false),
                s if s == session => return (at, true),
                _ => at = (at + 1) & mask,
            }
        }
    }

    /// Whether `session` is in the set.
    pub(crate) fn has(&self, key: &Key, session: u64) -> bool {
        self.slot(key, session).1
    }

    /// How many sessions it holds.
    pub(crate) const fn len(&self) -> u32 {
        self.len
    }

    /// Puts `session` in; whether it was not in before.
    pub(crate) fn add(&mut self, key: &Key, session: u64) -> bool {
        debug_assert!(session != 0, "kernel: no session is 0");
        let (at, has) = self.slot(key, session);
        if has {
            return false;
        }
        self.slots[ix(at)] = session;
        self.len += 1;
        if self.len > self.mask.div_ceil(2) {
            self.mask = 2 * self.mask + 1;
            let old = core::mem::replace(&mut self.slots, alloc::vec![0; ix(self.mask) + 1]);
            for s in old.into_iter().filter(|&s| s != 0) {
                let (at, _) = self.slot(key, s);
                self.slots[ix(at)] = s;
            }
        }
        true
    }

    /// Takes `session` out; whether it was in.
    pub(crate) fn take(&mut self, key: &Key, session: u64) -> bool {
        let (mut hole, has) = self.slot(key, session);
        if !has {
            return false;
        }
        let mask = self.mask;
        let mut next = (hole + 1) & mask;
        loop {
            let s = self.slots[ix(next)];
            if s == 0 {
                break;
            }
            // It moves back to the hole when the hole is no nearer than its
            // start, counted back from where it sits.
            let start = Known::start(key, s, mask);
            if next.wrapping_sub(start) & mask >= next.wrapping_sub(hole) & mask {
                self.slots[ix(hole)] = s;
                hole = next;
            }
            next = (next + 1) & mask;
        }
        self.slots[ix(hole)] = 0;
        self.len -= 1;
        true
    }
}

impl Sessions {
    pub(crate) fn new(seed: &[u8; 16], session_ms: u64, election_ms: u64) -> Sessions {
        let mut input = Vec::with_capacity(seed.len() + 5);
        input.extend_from_slice(seed);
        input.extend_from_slice(b"lapse");
        let stream = match fnv1a64(&input) & !MARK_STREAM {
            0 => 1,
            s => s,
        };
        Sessions {
            stream,
            session_ms,
            election_ms,
            resource: None,
            groups: [Leases::default(), Leases::default()],
            nums: BTreeMap::new(),
            out: BTreeMap::new(),
            ask: 1,
            lapsed: BTreeSet::new(),
            known: Known::new(),
            registered: Vec::new(),
            handed: Vec::new(),
        }
    }

    /// Whether `number` is the resource opened as `#sessions`.
    pub(crate) fn is(&self, number: u64) -> bool {
        self.resource == Some(number)
    }

    /// `session`'s lease row of group `group` written: the table takes it,
    /// and any set of a lease row makes its session known, on a thread
    /// (`threaded`) a register to hand out.
    fn leased(&mut self, key: &Key, threaded: bool, group: u16, session: u64, lease: Lease) {
        self.groups[ix(u32::from(group))].set(session, Some(lease));
        if !self.lapsed.contains(&session) && self.known.add(key, session) && threaded {
            self.registered.push(session);
        }
    }

    /// What a save of group `group`, whose slots are `held`, carries of its
    /// log's sessions: those it lapsed, and each lease with its writer time.
    pub(crate) fn saved(&self, group: u16, (first, count): (u32, u32), cut: &mut crate::snap::Cut) {
        let here = |s: &u64| u32::from(slot_of(&hex(*s), SLOT_MASK)).wrapping_sub(first) < count;
        let leases = self.groups[ix(u32::from(group))].rows.iter().map(|(&session, l)| (session, l.time));
        cut.sessions(self.lapsed.iter().copied().filter(here), leases);
    }

    /// The step's end under `Threads::Group`: its registers are handed out
    /// ([`Node::registers`]), those of the step before dropped.
    pub(crate) fn hand_registers(&mut self) {
        self.handed.clear();
        core::mem::swap(&mut self.handed, &mut self.registered);
    }
}

/// The session a lease row's key names: one text step of 16 lower-case
/// hex digits, not 0 and with bit 63 clear. Any other key is no lease.
fn session_of(steps: wire::change::Steps<'_>) -> Option<u64> {
    if steps.left() != 1 {
        return None;
    }
    let mut s = steps;
    let Some(Step::Text(t)) = s.next() else { return None };
    if t.len() != 16 || !t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    let id = u64::from_str_radix(t, 16).ok()?;
    (id != 0 && id & MARK_STREAM == 0).then_some(id)
}

/// A session's id as its lease row's key.
fn hex(session: u64) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (k, b) in out.iter_mut().enumerate() {
        let shift = 60 - 4 * u32::try_from(k).unwrap_or_default();
        *b = b"0123456789abcdef"[ix64((session >> shift) & 0xf)];
    }
    out
}

impl Node {
    /// Whether a tied write of `session` goes on to its group: the session
    /// is known here, or has lapsed, and so meets `lapsed` there
    /// (`presence-rows.5`; spec/SURFACE.md 5.17 pick 3).
    #[cold]
    #[inline(never)]
    pub(crate) fn takes_tie(&self, session: u64) -> bool {
        self.sessions.known.has(&self.index_key, session) || self.sessions.lapsed.contains(&session)
    }

    /// `session` is known here (`presence-rows.5`): handed from another
    /// thread (form 24). One that has lapsed stays out.
    pub(crate) fn know(&mut self, session: u64) {
        let s = &mut self.sessions;
        if !s.lapsed.contains(&session) {
            s.known.add(&self.index_key, session);
        }
    }

    /// Under `Threads::Group`, the sessions the last step's applies of
    /// `#sessions` made known on this thread, each a register's first apply
    /// here, in apply order: the caller hands them to every other kernel
    /// thread as form 24's list, in one phase (`presence-rows.5`;
    /// spec/SHELL.md 2.15). Under `Threads::One` none.
    #[must_use]
    pub fn registers(&self) -> &[u64] {
        &self.sessions.handed
    }

    /// How many sessions this thread knows (`presence-rows.5`). A view, for
    /// tests.
    #[must_use]
    pub fn known(&self) -> u32 {
        self.sessions.known.len()
    }

    /// Resource `number` was opened, or a group of it made again:
    /// `#sessions` is noted, and any other resource's groups are fed every
    /// session this life has lapsed, one fed before being no news to it.
    pub(crate) fn sessions_opened(&mut self, number: u64) {
        let r = self.resources.get_mut(&number).expect("kernel: a resource just opened is open");
        if r.name == SESSIONS {
            self.sessions.resource = Some(number);
            return;
        }
        let mut fx = Effects::new();
        for &session in &self.sessions.lapsed {
            for h in r.groups.iter_mut().flatten() {
                h.g.step(&mut r.chunks, Input::Lapsed { session }, &mut fx);
            }
        }
    }

    /// Call 8 closed resource `number`: `#sessions`' tables and the removes
    /// out go with it. The sessions lapsed stay: the groups were fed them.
    /// So do the writer's numbers (server/DESIGN.md 2.12): its stream is the
    /// life's, and a number from 1 again in a slot would be answered as a
    /// repeat with no record.
    pub(crate) fn sessions_closed(&mut self, number: u64) {
        if self.sessions.is(number) {
            let s = &mut self.sessions;
            s.resource = None;
            s.groups = [Leases::default(), Leases::default()];
            s.out.clear();
        }
    }

    /// This copy gained or lost the lead of group `group` of resource
    /// `number`: a `#sessions` group's writer waits `election_ms` from a
    /// gain.
    pub(crate) fn sessions_lead(&mut self, number: u64, group: u16, gained: bool) {
        if self.sessions.is(number) {
            let since = if self.ticked { self.now } else { u64::MAX };
            self.sessions.groups[ix(u32::from(group))].gained = gained.then_some(since);
        }
    }

    /// The life's first tick: a gain before it counts from it, as a
    /// relay's deadline does.
    pub(crate) fn sessions_clocked(&mut self) {
        for l in &mut self.sessions.groups {
            if l.gained == Some(u64::MAX) {
                l.gained = Some(self.now);
            }
        }
    }

    /// Group `group` of resource `number` applied `entry`: a `#sessions`
    /// group's table takes its lease rows. Gives the sessions whose lapse
    /// it applied, which the caller feeds once the apply's answers have
    /// gone.
    pub(crate) fn sessions_applied(&mut self, number: u64, group: u16, entry: &[u8]) -> Vec<u64> {
        let mut lapsed = Vec::new();
        if !self.sessions.is(number) || entry.is_empty() {
            return lapsed;
        }
        let batch =
            read(entry, &mut self.keys).expect("kernel: an entry the group applied reads, as it did at its apply");
        let time = batch.head().time;
        let threaded = self.thread.is_some();
        let s = &mut self.sessions;
        for rec in batch.records() {
            let Body::Change { change, .. } = rec.body else { continue };
            let Some(session) = session_of(change.rows()) else { continue };
            if change.ty() == Type::Remove && change.path().left() == 0 {
                s.groups[ix(u32::from(group))].set(session, None);
                lapsed.push(session);
            } else {
                let version = crate::apply::version(0, rec.seq);
                s.leased(&self.index_key, threaded, group, session, Lease { version, time });
            }
        }
        lapsed
    }

    /// Group `group` of `#sessions` loaded a save whose tables are `t`
    /// (SHAPES 9 field 8, tables 6 and 7): its lease rows are in the table,
    /// each at its row's version, and the sessions its log lapsed go to
    /// every other group, as a lapse does: under `Threads::Group` once every
    /// other thread holds them (form 2).
    pub(crate) fn sessions_loaded(&mut self, number: u64, group: u16, t: &wire::snapshot::ReadTables<'_>) {
        let threaded = self.thread.is_some();
        let r = self.resources.get_mut(&number).expect("kernel: a resource loaded is open");
        let h = r.groups[ix(u32::from(group))].as_mut().expect(crate::resource::HELD);
        let (mut path, mut key, mut value) = (Vec::new(), Vec::new(), Vec::new());
        self.sessions.groups[ix(u32::from(group))] = Leases::default();
        for (session, time) in t.leases() {
            let text = hex(session);
            path.clear();
            let text = core::str::from_utf8(&text).expect("kernel: hex digits are text");
            wire::change::put_steps(&mut path, &[Step::Text(text)]);
            let place = h.g.place_of(&r.chunks, &path);
            let row = place.and_then(|k| h.g.place_at(&r.chunks, k, &mut key, &mut value));
            let (_, version, _) = row.expect("kernel: a save's lease is of a row it holds (spec/HEAL.md 2.10)");
            self.sessions.leased(&self.index_key, threaded, group, session, Lease { version, time });
        }
        let lapsed = t.lapsed();
        if !threaded {
            for session in lapsed {
                self.feed(session);
            }
        } else if !lapsed.is_empty() {
            h.lapsing = true;
            self.coming(number, group, lapsed);
        }
    }

    /// The sessions entry `entry` of `#sessions` would lapse at its apply:
    /// each lease row it removes whole, read as [`Node::sessions_applied`]
    /// reads them, with nothing changed (spec/SHELL.md 2.15).
    pub(crate) fn sessions_removed(&mut self, number: u64, entry: &[u8]) -> Vec<u64> {
        let mut lapsed = Vec::new();
        if !self.sessions.is(number) || entry.is_empty() {
            return lapsed;
        }
        let batch = read(entry, &mut self.keys).expect("kernel: an entry to apply reads, as it did at its seal");
        for rec in batch.records() {
            let Body::Change { change, .. } = rec.body else { continue };
            let Some(session) = session_of(change.rows()) else { continue };
            if change.ty() == Type::Remove && change.path().left() == 0 {
                lapsed.push(session);
            }
        }
        lapsed
    }

    /// Feeds `session`'s lapse to each group of every other open resource,
    /// once a life. Off (`client-sessions.5`, N12), no group is fed, so the
    /// groups go on taking the session's attempts.
    pub(crate) fn feed(&mut self, session: u64) {
        // A session lapsed is known no more (`presence-rows.5`).
        self.sessions.known.take(&self.index_key, session);
        if !rule!("client-sessions.5", true, off = false) || !self.sessions.lapsed.insert(session) {
            return;
        }
        let mut fx = Effects::new();
        for (&number, r) in &mut self.resources {
            if self.sessions.resource == Some(number) {
                continue;
            }
            for h in r.groups.iter_mut().flatten() {
                h.g.step(&mut r.chunks, Input::Lapsed { session }, &mut fx);
                // A leader with rows tied to the session seals at the
                // step's end, written or not (`presence-rows.6`).
                if h.g.ties_wait() {
                    for list in [&mut self.touched, &mut self.owing] {
                        crate::node::note(list, number);
                    }
                }
            }
        }
    }

    /// When the lapse writer next may remove a lease, as steady
    /// milliseconds, for a park's end (spec/HEAL.md 2.9): for each group
    /// this copy leads, its gain's wait or its first lease's end, the later,
    /// the writer time a batch sealed now would carry read as running with
    /// the steady clock.
    pub(crate) fn next_lapse(&self) -> Option<u64> {
        let s = &self.sessions;
        let number = s.resource?;
        let ends = (0u32..).zip(&s.groups).filter_map(|(g, gs)| {
            let gained = gs.gained.filter(|&at| at != u64::MAX)?;
            let first = gs.ends.first().map(|&(time, _)| time.saturating_add(s.session_ms))?;
            let h = self.resources.get(&number)?.groups[ix(g)].as_ref()?;
            let stamp = self.readings.last.max(h.g.time.end);
            let end = self.now.saturating_add(first.saturating_sub(stamp)).saturating_add(1);
            Some(gained.saturating_add(s.election_ms).max(end))
        });
        ends.min()
    }

    /// At each tick: each `#sessions` group this copy leads, once
    /// `election_ms` has passed since its gain, removes each lease that
    /// has lapsed and has no remove out.
    pub(crate) fn lapse_writer(&mut self, out: &mut NodeOut) {
        let Some(number) = self.sessions.resource else { return };
        let clock = self.writer_clock();
        for group in 0..2u16 {
            let g = ix(u32::from(group));
            let Some(gained) = self.sessions.groups[g].gained else { continue };
            // A new leader waits for any copy that led before it to stop
            // taking renews. Off (N15), no wait.
            let wait = rule!("presence-rows.3", self.sessions.election_ms, off = 0);
            if gained == u64::MAX || self.now < gained.saturating_add(wait) {
                continue;
            }
            let Some(h) = self.resources[&number].groups[g].as_ref() else { continue };
            if h.term.is_none() {
                continue;
            }
            // The writer time a batch sealed now would carry
            // (`writer-time.2`, `.3`).
            let stamp = clock.max(h.g.time.end);
            let s = &self.sessions;
            let table = &s.groups[g];
            // The sessions with a remove out, in order: thousands may be, and
            // each lease that has lapsed is looked up.
            let leaving: BTreeSet<u64> = s.out.values().map(|o| o.session).collect();
            let mut due: Vec<(u64, Version)> = Vec::new();
            for &(time, session) in &table.ends {
                // A lease ends at its writer time and the span. Off (N16),
                // it never ends.
                if !rule!("writer-time.6", stamp > time.saturating_add(s.session_ms), off = false) {
                    break;
                }
                if !leaving.contains(&session) {
                    due.push((session, table.rows[&session].version));
                }
            }
            // The removes go in the table's key order.
            due.sort_unstable_by_key(|&(session, _)| session);
            if due.is_empty() {
                continue;
            }
            // Only a committed lapse feeds the groups. Off (N13), the
            // groups are fed at the lease's end, before its lapse commits.
            if !rule!("client-sessions.9", true, off = false) {
                for &(session, _) in &due {
                    self.feed(session);
                }
            }
            // The lapse is a remove in `#sessions`' own log. Off (N14), none
            // is written, and the groups are fed at the end with no entry.
            if !rule!("presence-rows.2", true, off = false) {
                for &(session, _) in &due {
                    self.feed(session);
                }
                continue;
            }
            self.write_lapses(number, group, &due, out);
        }
    }

    /// The removes of the leases `due` in group `group` of `#sessions`,
    /// each guarded at the version held, judged by the group in one step,
    /// or in more when one batch does not hold them all (`links.4`); then
    /// their answers.
    fn write_lapses(&mut self, number: u64, group: u16, due: &[(u64, Version)], out: &mut NodeOut) {
        let s = &mut self.sessions;
        let mut bytes: Vec<Vec<u8>> = Vec::with_capacity(due.len());
        let mut heads = Vec::with_capacity(due.len());
        for &(session, version) in due {
            let key = hex(session);
            let text = core::str::from_utf8(&key).expect("kernel: hex digits are text");
            let slot = slot_of(&key, SLOT_MASK);
            let nums = s.nums.entry((group, slot)).or_default();
            nums.issued += 1;
            let (n, before) = (nums.issued, nums.done);
            let ask = s.ask;
            s.ask += 1;
            s.out.insert(ask, Out { group, session, slot, number: n });
            let mut b = Vec::new();
            put_ask_write(&mut b, Type::Remove, &[Step::Text(text)], &[], None, None, Guard::Version(version));
            bytes.push(b);
            heads.push((ask, n, before));
        }
        let stream = s.stream;
        let keys = &mut self.keys;
        let asks: Vec<Ask<'_>> = bytes
            .iter()
            .zip(&heads)
            .map(|(b, &(ask, n, before))| {
                let write = Reader::new(b).ask_write(keys).expect("kernel: the lapse writer's remove reads");
                // Its floor is its own number: no copy of it is ever sent.
                let parts =
                    AskParts { stream, number: n, floor: n, copy: 0, before, count: 1, item: Item::Write(write) };
                Ask { reply: Reply { link: LAPSE_LINK, tag: 0, ask, session: stream }, parts }
            })
            .collect();
        self.judge_group(number, group, &asks, "kernel: #sessions is open", out);
    }

    /// An answer to one of the writer's removes: `done` raises its slot's
    /// number before. Each answer ends the ask. A refusal of the judge
    /// rests on the log end, so a `conflict` comes once the renew that
    /// moved the row has committed, and the table takes the renew with its
    /// new end. Any other answer leaves the row as it was: while it still
    /// has lapsed it gets a remove with a new number at a later tick.
    pub(crate) fn lapse_answer(&mut self, a: &Answer) {
        let Some(o) = self.sessions.out.remove(&a.reply.ask) else {
            panic!("kernel: an answer to the lapse writer's ask {}, which it does not hold", a.reply.ask)
        };
        if a.code == DONE {
            let nums = self.sessions.nums.entry((o.group, o.slot)).or_default();
            nums.done = nums.done.max(o.number);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The known table against a plain set, over adds and takes drawn to
    /// grow it past several doublings and shrink it again: every answer,
    /// every member and its count, after each step.
    #[test]
    fn the_known_table_holds_what_a_plain_set_holds() {
        let key = Key::new(*b"known table test");
        let (mut k, mut model) = (Known::new(), BTreeSet::new());
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for step in 0..20_000u32 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // Few ids, so adds meet ids in and takes meet ids out; ids in a
            // narrow range, so their probes run into one another.
            let id = 1 + x % if step < 10_000 { 3_000 } else { 300 };
            if x >> 60 < 9 || step < 4_000 {
                assert_eq!(k.add(&key, id), model.insert(id), "add {id} at {step}");
            } else {
                assert_eq!(k.take(&key, id), model.remove(&id), "take {id} at {step}");
            }
            assert_eq!(u64::from(k.len()), u64::try_from(model.len()).unwrap());
            if step % 997 == 0 {
                for id in 1..=3_000 {
                    assert_eq!(k.has(&key, id), model.contains(&id), "{id} at {step}");
                }
            }
        }
        assert!(k.mask >= 4_095, "it grew past several doublings");
    }
}
