//! A server of the full-stack world with a kernel thread a group
//! (spec/SHELL.md 2.15): what runs beside the Nodes of such a server, and
//! what crosses between them. Under [`Setting::One`] a server is thread 0
//! alone, and nothing here moves a draw, a trace byte or a tape byte of it.
//!
//! - **Where a group runs** is asked in one place, [`Setting::lay`], at the
//!   resource's first open in a life ([`FullWorld::place`]); everywhere else
//!   it is read from the server's `places` or a routing table.
//! - **The line** goes through the kernel's hub ([`kernel::hub::Line`]),
//!   whose door ([`At`]) steps each part's Node inside the call.
//! - **The links**: what comes on one is routed here as a link thread
//!   routes it, message by message; a `SUB` that reuses a number live at
//!   another thread holds its frame, and the link behind it, until form 9
//!   has come back.
//! - **Hand-offs** wait in the channel of their sender and receiver and
//!   land in order after a drawn delay. `io` is a party of its own, [`IO`],
//!   which plays the lapse's two phases.
//! - **The wake**: a thread's wake makes its take ahead
//!   ([`crate::full_ahead`]), then joins the woken set, and wakes the main
//!   thread when it has taken since the last wake.

use crate::exec::Out;
use crate::full::{disk_id, disks, members, room_for, Form, FullWorld, In, Msg, Srv, Thr};
use crate::full_found::Objects;
use crate::full_monitor::{self, Seen};
use crate::num::{ix, ix64, len32, len64};
use crate::rng::mix;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use kernel::hub::{Ask, Door, Got, Line, Part, Routed, Router, Seats};
use kernel::{HandTo, LineCall, NodeIn, Threads};
use wire::answer::Member;
use wire::ask::{ask as read_ask, AskKind, Item};
use wire::frame::{self, PING};
use wire::line::call::TAKE;
use wire::link::Role;
use wire::parts::{self, Limits, Parts};
use wire::slot::{slot_group, SLOT_MASK};
use wire::tape::{self, put_hand, put_rising, put_sessions, read_hand, sessions, Event, Group, Hand};
use wire::Keys;

/// How a server lays its groups on kernel threads (spec/SHELL.md 2.15), a
/// seed's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Setting {
    /// Every group on one kernel thread.
    #[default]
    One,
    /// A kernel thread a group, and the front's, which holds none.
    Group,
    /// This many kernel threads at most, 2 at least, that groups of every
    /// resource share, and the front's (spec/SHELL.md 2.15).
    Shared(u32),
}

impl Setting {
    /// The setting a runner's `--threads` names.
    #[must_use]
    pub fn named(name: &str) -> Option<Setting> {
        match name {
            "one" => Some(Setting::One),
            "group" => Some(Setting::Group),
            "shared2" => Some(Setting::Shared(2)),
            "shared3" => Some(Setting::Shared(3)),
            "shared4" => Some(Setting::Shared(4)),
            _ => None,
        }
    }

    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Setting::One => "one",
            Setting::Group => "group",
            Setting::Shared(2) => "shared2",
            Setting::Shared(3) => "shared3",
            Setting::Shared(4) => "shared4",
            Setting::Shared(_) => "shared",
        }
    }

    /// What the Node of thread `thread` is told.
    #[must_use]
    pub fn of(self, thread: u32) -> Threads {
        match self {
            Setting::One => Threads::One,
            Setting::Group | Setting::Shared(_) => Threads::Group { thread: u64::from(thread) },
        }
    }

    /// The threads of a resource's two groups, asked at its first open in a
    /// life that has made `made` threads, the front among them: with
    /// [`FullWorld::seated`], the one place that says where a group runs. A
    /// thread named and not yet made is made then.
    const fn lay(self, made: u32) -> [u32; 2] {
        match self {
            Setting::One => [0, 0],
            Setting::Group => [made, made + 1],
            Setting::Shared(_) => panic!("full: groups that share threads are seated"),
        }
    }
}

/// The groups a kernel thread's Node held in a life, in the order they first
/// opened, as its tape names them: each open of a group is on it (form 10),
/// with its resource's id. None for a tape of [`Setting::One`], whose
/// thread holds every group, and for the front's.
#[must_use]
pub fn groups_of(tape: &[u8]) -> Vec<Group> {
    let mut groups = Vec::new();
    let Some(r) = tape::read(tape).ok() else { return groups };
    for e in r.iter() {
        if let Event::Hand(Hand::Open { group, id, .. }) = e {
            let g = Group { resource: id, group };
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
    }
    groups
}

/// `io` as a sender and a receiver of hand-offs: no kernel thread's number.
const IO: u32 = u32::MAX;

/// The front thread's number.
const FRONT: u32 = 0;

/// What reached a server's end of a link, in the link's order.
#[derive(Debug)]
pub(crate) enum Heard {
    /// The peer's `HELLO`, its body.
    Up(Vec<u8>),
    /// The link ended at its other end.
    Down,
}

/// A hand-off on its way: its sender, its receiver, its kind 23 body.
#[derive(Debug)]
struct Carried {
    from: u32,
    to: u32,
    body: Vec<u8>,
}

/// Where a frame goes: each of its messages, each client ask by its number
/// and the thread its slot names, each `SUB` by its number and the thread
/// it is for, and in order the thread of each `SUB` and `END`, whether an
/// `END`, as the link's credit notes them.
#[derive(Debug, Default)]
struct Plan {
    to: Vec<Routed>,
    asks: Vec<(u64, u32)>,
    subs: Vec<(u64, u32)>,
    noted: Vec<(u32, bool)>,
}

/// A frame held until each form 9 it owes has come back, with what came on
/// its link behind it.
#[derive(Debug)]
struct Waiting {
    frame: Vec<u8>,
    plan: Plan,
    /// Each old sub's thread and number.
    owed: BTreeSet<(u32, u64)>,
    behind: VecDeque<Vec<u8>>,
}

/// A lapse between its two phases, as `io` keeps it.
#[derive(Debug)]
struct Lapsing {
    /// The `#sessions` open, and the thread that waits to apply the entry.
    resource: u64,
    sender: u32,
    sessions: Vec<u64>,
    /// The threads form 2 went to, and those that have not yet said it is
    /// held.
    told: BTreeSet<u32>,
    owed: BTreeSet<u32>,
}

/// What a server of several threads keeps beside their Nodes, a life's.
#[derive(Debug, Default)]
pub(crate) struct Hub {
    /// The line's hub.
    line: Line,
    /// The link threads' copy of the routing table, with each link's sub
    /// numbers.
    router: Router,
    /// The resource whose open is under way: its number, its id, its name
    /// and its groups' threads, until the link threads' table takes it.
    opening: Option<(u64, [u8; 16], String, [u64; 2])>,
    /// The resources in the link threads' table.
    listed: BTreeSet<u64>,
    /// The threads of each resource opened in the life, by its name.
    names: BTreeMap<String, [u32; 2]>,
    /// Where the groups sit when they share threads; none otherwise.
    seats: Option<Seats>,
    /// Each link up, its peer's `HELLO`.
    hellos: BTreeMap<u32, Vec<u8>>,
    /// Each member link's last `PING`, sealed alone in a frame.
    pings: BTreeMap<u32, Vec<u8>>,
    /// The last call number of each link and, on a member link, of the
    /// thread the number carries (`links.3`).
    calls: BTreeMap<(u32, u64), u64>,
    waiting: BTreeMap<u32, Waiting>,
    /// Whose each sub's messages are, by link and number: the thread its
    /// newest `SUB` was handed to, or none from the step that dropped it
    /// (form 9) until its number is used again (row 18).
    subs: BTreeMap<(u32, u64), Option<u32>>,
    /// The asks handed on and not yet read by a Node, each by its link and
    /// number: the thread its slot names (spec/SHELL.md 2.15).
    asks: BTreeMap<(u32, u64), u32>,
    /// The woken set, and whether the main thread has taken since its last
    /// wake.
    pub(crate) woken: BTreeSet<u64>,
    taken: bool,
    /// The sessions whose lapse the life applied, and those between the
    /// two phases.
    lapsed: BTreeSet<u64>,
    lapsing: Vec<Lapsing>,
    /// The sessions registered and not lapsed (`presence-rows.5`).
    known: BTreeSet<u64>,
    /// The hand-offs on their way, by the tick each lands at and its place
    /// in the order sent; and the last landing tick of each channel, by its
    /// sender and receiver.
    carried: BTreeMap<(u32, u64), Carried>,
    sent: u64,
    last: BTreeMap<(u32, u32), u32>,
    /// The links the front's Node has seen end since the last line call.
    downs: Vec<u32>,
    /// How far each group of each open had applied at its thread's last
    /// take taken, which is what a read of its rows answers as of.
    pub(crate) gathered: BTreeMap<(u64, u16), u64>,
    /// The threads' takes made ahead.
    pub(crate) ahead: crate::full_ahead::Ahead,
    keys: Keys,
    room: Vec<u8>,
    parts: Parts,
}

impl Hub {
    /// A life's, its main thread ready to be woken, its line with the id
    /// files the dir held (`NodeOpts.ids`).
    pub(crate) fn new(ids: &[kernel::Known<'_>]) -> Hub {
        Hub { line: Line::new(ids), taken: true, ..Hub::default() }
    }

    /// The front's kind 14 items the line took in the life.
    pub(crate) fn named(&self) -> u64 {
        self.line.named()
    }

    /// Whether a hand-off is on its way, or a frame waits for one.
    pub(crate) fn busy(&self) -> bool {
        !self.carried.is_empty() || !self.waiting.is_empty()
    }

    /// Nothing is kept of a link that ended.
    fn forget(&mut self, link: u32) {
        self.router.down(link);
        self.hellos.remove(&link);
        self.pings.remove(&link);
        self.calls.retain(|&(l, _), _| l != link);
        self.waiting.remove(&link);
        self.subs.retain(|&(l, _), _| l != link);
        self.asks.retain(|&(l, _), _| l != link);
    }

    /// For a red's report: what is on its way.
    pub(crate) fn describe(&self) -> String {
        if self.listed.is_empty() && self.hellos.is_empty() {
            return String::new();
        }
        let ways: Vec<_> = self.carried.iter().map(|((due, _), c)| (*due, c.from, c.to, c.body[0])).collect();
        format!(
            " hands (due, from, to, form) {ways:?} held {:?} woken {:?} taken {}",
            self.waiting.keys().collect::<Vec<_>>(),
            self.woken,
            self.taken
        )
    }
}

/// A hand-off's body, read.
///
/// # Panics
/// One that does not read: a Node or this world made it.
pub(crate) fn hand(body: &[u8]) -> Hand<'_> {
    read_hand(body, &mut Keys::new()).expect("full: a hand-off reads")
}

/// A tape event's body: past its kind and its length.
///
/// # Panics
/// Bytes that are not one event, which their caller read.
pub(crate) fn body_of(event: &[u8]) -> &[u8] {
    let mut r = wire::num::Reader::new(event);
    r.u8().expect("full: an event has its kind");
    let len = r.varint().expect("full: an event has its length");
    r.take(len).expect("full: an event is whole")
}

/// A server's threads as the line's hub asks them, inside one call.
struct At<'w, 'o> {
    w: &'w mut FullWorld,
    server: u32,
    out: &'w mut Out<'o, Msg>,
}

impl Door for At<'_, '_> {
    fn record(&mut self, call: u8, input: &[u8], threads: &[u64]) {
        let mut list = Vec::new();
        if call == TAKE {
            put_rising(&mut list, threads);
        }
        let room = room_for(len64(input) + len64(&list));
        self.w.node_step(self.server, FRONT, NodeIn::Called { call, input, threads: &list }, room, self.out);
    }

    /// A take's gathers are the threads' takes made ahead, from their
    /// slots; every other part is stepped on its thread inside the call.
    fn step(&mut self, parts: Vec<Part>) -> Vec<Got> {
        let mut got = Vec::with_capacity(parts.len());
        for p in &parts {
            if matches!(&p.ask, Ask::Hand(b) if hand(b) == Hand::Gather) {
                let t = u32::try_from(p.thread).expect("full: a part names a thread of the server");
                let made = self.w.servers[ix(self.server)].hub.ahead.take(t);
                got.push(made.expect("full: only a thread that made its take ahead is woken"));
            } else {
                got.push(self.part(p));
            }
        }
        got
    }

    fn woken(&mut self) -> Vec<u64> {
        core::mem::take(&mut self.w.servers[ix(self.server)].hub.woken).into_iter().collect()
    }

    fn threads(&mut self) -> Vec<u64> {
        (0u64..).zip(&self.w.servers[ix(self.server)].threads).map(|(t, _)| t).collect()
    }

    fn place(&mut self, number: u64, name: &str, id: [u8; 16]) -> [u64; 2] {
        self.w.place(self.server, (number, name, id), self.out)
    }

    fn unplace(&mut self, number: u64) {
        if let Some(seats) = &mut self.w.servers[ix(self.server)].hub.seats {
            seats.close(number);
        }
    }

    /// The threads opened are told what waits, so each is one a lapse never
    /// applied is told of.
    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>) {
        let hub = &mut self.w.servers[ix(self.server)].hub;
        let opened = hub.opening.as_ref().map_or([None; 2], |o| o.3.map(|t| u32::try_from(t).ok()));
        let mut waiting = BTreeSet::new();
        for l in &mut hub.lapsing {
            waiting.extend(l.sessions.iter().copied());
            // Groups that share threads may open on the lapse's own, which
            // is told of nothing it says itself.
            l.told.extend(opened.iter().flatten().filter(|&&t| t != l.sender));
        }
        (hub.lapsed.iter().copied().collect(), waiting.into_iter().collect())
    }

    fn known(&mut self) -> Vec<u64> {
        self.w.servers[ix(self.server)].hub.known.iter().copied().collect()
    }

    fn durable(&mut self) -> u64 {
        self.w.store[ix(self.server)].durable()
    }

    /// The link threads' table follows the hub's.
    fn routed(&mut self, router: &Router) {
        let hub = &mut self.w.servers[ix(self.server)].hub;
        if let Some((number, id, name, threads)) = hub.opening.take() {
            hub.router.open(number, id, &name, threads);
            hub.listed.insert(number);
        }
        let gone: Vec<u64> = hub.listed.iter().copied().filter(|&n| router.threads(n).is_none()).collect();
        for n in gone {
            hub.router.close(n);
            hub.listed.remove(&n);
        }
    }
}

impl At<'_, '_> {
    /// One part of a call, stepped on its thread, and what it gave.
    fn part(&mut self, p: &Part) -> Got {
        let thread = u32::try_from(p.thread).expect("full: a part names a thread of the server");
        let mut filled = Vec::new();
        let (input, len) = match &p.ask {
            Ask::HandIn(entries) => (NodeIn::Line(LineCall::HandIn(entries)), len64(entries)),
            Ask::Sub(message) => (NodeIn::Line(LineCall::Sub { link: 0, message }), len64(message)),
            Ask::Health { room } => {
                filled.resize(ix64(*room), 0);
                (NodeIn::Line(LineCall::Health(&mut filled)), 0)
            }
            Ask::Read { resource, form, operands, room } => {
                filled.resize(ix64(*room), 0);
                let read = LineCall::Read { resource: *resource, form: *form, operands, buf: &mut filled };
                (NodeIn::Line(read), len64(operands))
            }
            Ask::Step { resource, group, asks, room } => {
                filled.resize(ix64(*room), 0);
                let step = LineCall::Step { resource: *resource, group: *group, asks, buf: &mut filled };
                (NodeIn::Line(step), len64(asks))
            }
            Ask::Listen { resource, on, fields } => {
                (NodeIn::Line(LineCall::Listen { resource: *resource, on: *on, fields }), len64(fields))
            }
            Ask::Hand(body) => (NodeIn::Hand(hand(body)), len64(body)),
        };
        self.w.step_alone(self.server, thread, input, room_for(len), self.out);
        let o = &self.w.servers[ix(self.server)].threads[ix(thread)].out;
        // None when `line` is the bytes a read needs past its room.
        filled.truncate(if o.line <= len64(&filled) { ix64(o.line) } else { 0 });
        let got = Got { line: o.line, filled, items: o.items.clone(), cuts: o.cuts.clone() };
        self.w.made_ahead(self.server, self.out);
        got
    }
}

impl FullWorld {
    /// The hosts a Node of `server` is made with and their disk ids
    /// (`NodeOpts.members`, `.disks`): in the world's form each founder's;
    /// in `io`'s, this server's own peer id and each other host's its dir
    /// keeps, 0 and none before (`Machines::kept`).
    pub(crate) fn hosts(&self, server: u32) -> (Vec<Member<'static>>, Vec<Option<[u8; 16]>>) {
        let names = self.cfg.names();
        if self.root.on {
            // A server on this one's own root is no member (`TwoMachines`).
            let own = members(names)[ix(server)];
            let own = Member { peer: self.machines.peer_id(server), id: self.machines.member(server), ..own };
            return (alloc::vec![own], alloc::vec![Some(self.machines.disk(server))]);
        }
        let Some(kept) = self.machines.kept(server) else { return (members(names), disks(names)) };
        let own = self.machines.name(server);
        let disk = |k: u32| if k == own { Some(disk_id(server)) } else { kept[ix(k)] };
        let peer = |k| disk(k).map_or(0, |d| kernel::members::peer_id(&d));
        (members(names).into_iter().zip(0..).map(|(m, k)| Member { peer: peer(k), ..m }).collect(), kept)
    }

    /// A `HELLO` before a Node of `server` takes it: under `io`'s form, a
    /// member's is kept in its dir (`Machines::keep`).
    pub(crate) fn kept_hello(&mut self, server: u32, hello: &[u8]) {
        if self.machines.form == Form::World {
            return;
        }
        if let Some(h) = wire::link::hello(hello).ok().filter(|h| h.role == Role::Member) {
            self.machines.keep(server, h.member, h.disk);
        }
    }

    // ---- the draws ----

    /// The next number of a server's own stream, which moves no draw of the
    /// executive's (pick 3).
    pub(crate) fn draw(&mut self, server: u32) -> u64 {
        let s = &mut self.servers[ix(server)];
        s.draws += 1;
        mix(mix(mix(self.seed ^ 0xf3u64.wrapping_shl(56)) ^ u64::from(server)) ^ s.draws)
    }

    /// The threads of a server in an order drawn; its one thread, and no
    /// draw, when it has one.
    pub(crate) fn drawn_order(&mut self, server: u32) -> Vec<u32> {
        let mut left: Vec<u32> = (0u32..).zip(&self.servers[ix(server)].threads).map(|(t, _)| t).collect();
        let mut order = Vec::with_capacity(left.len());
        while left.len() > 1 {
            let k = self.draw(server) % len64(&left);
            order.push(left.remove(ix64(k)));
        }
        order.append(&mut left);
        order
    }

    // ---- the line ----

    /// Call `call` of the line, its input as SHAPES 10.1 draws it, through
    /// the server's hub; what it gives.
    pub(crate) fn hub_call(
        &mut self,
        server: u32,
        call: u8,
        input: &[u8],
        buf: &mut [u8],
        out: &mut Out<'_, Msg>,
    ) -> u64 {
        let hub = &mut self.servers[ix(server)].hub;
        let mut line = core::mem::take(&mut hub.line);
        for link in core::mem::take(&mut hub.downs) {
            line.router.down(link);
        }
        let given = line.call(call, input, buf, &mut At { w: self, server, out });
        let hub = &mut self.servers[ix(server)].hub;
        let (open, closed): (Vec<Lapsing>, Vec<Lapsing>) =
            core::mem::take(&mut hub.lapsing).into_iter().partition(|l| line.router.threads(l.resource).is_some());
        hub.lapsing = open;
        hub.line = line;
        // `#sessions` closed with a lapse between its phases: it is never
        // applied in this life, so every thread told of it lets go, behind
        // the word that it was coming.
        for l in closed {
            let mut s = Vec::new();
            put_sessions(&mut s, &l.sessions);
            let mut body = Vec::new();
            put_hand(&mut body, &Hand::Applied { resource: l.resource, sessions: &s, applied: false });
            for &t in &l.told {
                self.carry(server, (IO, t), body.clone(), Some(l.sender), out);
            }
        }
        if call == TAKE {
            self.servers[ix(server)].hub.taken = true;
            self.wake_main(server, out.now);
        }
        given
    }

    /// The threads of resource `number`'s two groups, `name` its name and
    /// `id` the id the hub hands, at its open (picks 2 and 7).
    fn place(&mut self, server: u32, (number, name, id): (u64, &str, [u8; 16]), out: &mut Out<'_, Msg>) -> [u64; 2] {
        let at = self.seated(server, number, name);
        assert!(
            at[0] != at[1] && !at.contains(&FRONT),
            "monitor: world: server {server}: the two groups of {name} are not on two threads of their own: {at:?}"
        );
        while len32(&self.servers[ix(server)].threads) <= at[0].max(at[1]) {
            self.late(server, out);
        }
        self.opened(server, name, id);
        self.settle_in(server, number, id, at);
        self.servers[ix(server)].numbers.insert(number, id);
        let threads = at.map(u64::from);
        let hub = &mut self.servers[ix(server)].hub;
        hub.names.insert(String::from(name), at);
        hub.opening = Some((number, id, String::from(name), threads));
        threads
    }

    /// The threads of a resource's two groups, at its first open in the
    /// life and at each open after it.
    fn seated(&mut self, server: u32, number: u64, name: &str) -> [u32; 2] {
        let setting = self.setting;
        let s = &mut self.servers[ix(server)];
        if let Setting::Shared(most) = setting {
            let seats = s.hub.seats.get_or_insert_with(|| Seats::new(Some(u64::from(most))));
            return seats.open(number, name).threads.map(|t| u32::try_from(t).expect("full: a thread of the server"));
        }
        s.hub.names.get(name).copied().unwrap_or_else(|| setting.lay(len32(&s.threads)))
    }

    /// A thread made late (pick 7): a `Tick`, so it has the server's time,
    /// each link up with its `HELLO`, then each member link's last `PING`.
    /// Its group's open and the life's lapses come after, from the hub.
    fn late(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let thread = self.new_thread(server);
        self.tick_node(server, thread, out);
        let hub = &self.servers[ix(server)].hub;
        let (hellos, pings) = (hub.hellos.clone(), hub.pings.clone());
        for (link, hello) in &hellos {
            self.kept_hello(server, hello);
            let room = room_for(len64(hello));
            self.node_step(server, thread, NodeIn::LinkUp { link: *link, hello }, room, out);
        }
        for (link, bytes) in &pings {
            let room = room_for(len64(bytes));
            self.node_step(server, thread, NodeIn::Frame { link: *link, bytes }, room, out);
        }
    }

    // ---- the wake ----

    /// A thread's Node woke the main thread; with several threads, its take
    /// is made ahead first.
    pub(crate) fn thread_woke(&mut self, server: u32, thread: u32, now: u32) {
        if self.setting == Setting::One {
            self.servers[ix(server)].woke = true;
            self.monitor.woke(server, now);
            return;
        }
        self.woke_ahead(server, thread);
    }

    /// A thread's take made ahead is in its slot: it joins the woken set.
    pub(crate) fn thread_made(&mut self, server: u32, thread: u32, now: u32) {
        self.servers[ix(server)].hub.woken.insert(u64::from(thread));
        self.wake_main(server, now);
    }

    /// The main thread is woken when a thread is in the woken set and it has
    /// taken since its last wake.
    ///
    /// The hook is `io`'s, and so is its half of `main-wake.1`
    /// (spec/SHELL.md 2.15); this stand-in reads the rule's switch as `io`'s
    /// site does, with no marker of its own. Off, a wake at every thread's
    /// wake.
    fn wake_main(&mut self, server: u32, now: u32) {
        let s = &mut self.servers[ix(server)];
        let taken = s.hub.taken || !rule::on(rule::hash("main-wake.1"));
        if taken && !s.hub.woken.is_empty() {
            s.hub.taken = false;
            s.woke = true;
            self.monitor.woke(server, now);
        }
    }

    // ---- the links ----

    /// A link of the server came up, or its other end is gone: every thread
    /// is told.
    pub(crate) fn hear(&mut self, server: u32, link: u32, heard: Heard) {
        let member = self.is_member(server, link);
        let s = &mut self.servers[ix(server)];
        if self.setting != Setting::One {
            match &heard {
                Heard::Up(hello) => {
                    s.hub.router.up(link, member);
                    s.hub.hellos.insert(link, hello.clone());
                }
                Heard::Down => s.hub.forget(link),
            }
        }
        for t in &mut s.threads {
            t.queue.push_back(match &heard {
                Heard::Up(hello) => In::LinkUp { link, hello: hello.clone() },
                Heard::Down => In::LinkDown { link },
            });
        }
    }

    /// A server closed its end of link `link`, `by` the thread that did, or
    /// by its routing: every other thread is told it is down.
    pub(crate) fn link_gone(&mut self, server: u32, link: u32, by: Option<u32>) {
        if self.setting == Setting::One {
            return;
        }
        let s = &mut self.servers[ix(server)];
        s.hub.forget(link);
        for (k, t) in (0u32..).zip(&mut s.threads) {
            if by != Some(k) {
                t.queue.push_back(In::LinkDown { link });
            }
        }
    }

    pub(crate) fn is_member(&self, server: u32, link: u32) -> bool {
        let wl = self.servers[ix(server)].ends.get(&link);
        wl.and_then(|wl| self.links.get(wl)).is_some_and(|l| l.member)
    }

    /// A frame came on a link of the server. Under `one` its thread takes
    /// it. Under `group` it is routed, behind one that waits.
    pub(crate) fn hear_frame(&mut self, server: u32, link: u32, bytes: Vec<u8>, out: &mut Out<'_, Msg>) {
        if self.setting == Setting::One {
            if !self.credits_in(server, link, &bytes, out) {
                self.servers[ix(server)].threads[ix(FRONT)].queue.push_back(In::Frame { link, bytes });
            }
        } else if let Some(w) = self.servers[ix(server)].hub.waiting.get_mut(&link) {
            w.behind.push_back(bytes);
        } else {
            self.route(server, link, bytes, out);
        }
    }

    /// A frame routed as a link thread routes it: one that does not read
    /// goes whole to the front, whose Node closes the link; one with a call
    /// number that does not rise closes the link for every thread, none of
    /// it handed on (`links.3`, whose switch this stand-in for a link thread
    /// reads as `io`'s site does, with no marker of its own); and one with a
    /// `SUB` that reuses a number live at another thread waits for form 9.
    fn route(&mut self, server: u32, link: u32, bytes: Vec<u8>, out: &mut Out<'_, Msg>) {
        let member = self.is_member(server, link);
        let s = &mut self.servers[ix(server)];
        let limits = Limits {
            version: frame::VERSION,
            frame: frame::CAP,
            batch: u64::MAX,
            bound: wire::raft::MOST,
            again: true,
        };
        let plain = if member { Role::Member } else { Role::Client };
        let role = if link & kernel::DIRECTORY != 0 { Role::Directory } else { plain };
        let mut parts = core::mem::take(&mut s.hub.parts);
        let read = parts::read(&bytes, role, &limits, &mut s.hub.keys, &mut s.hub.room, &mut parts);
        let stops = read.is_ok() && role == Role::Client && self.route_credits(server, link, &parts, &bytes, out);
        let s = &mut self.servers[ix(server)];
        if stops || read.is_err() || parts.messages.is_empty() {
            s.hub.parts = parts;
            if !stops {
                s.threads[ix(FRONT)].queue.push_back(In::Frame { link, bytes });
            }
            return;
        }
        let calls = parts.messages.iter().filter(|p| p.ask.is_some_and(|a| a.0 == AskKind::Call));
        let mut rising = true;
        for p in calls {
            let by = if member { kernel::hub::tagged(p.number) } else { 0 };
            rising &= s.hub.calls.insert((link, by), p.number).is_none_or(|last| last < p.number);
        }
        if !rising && rule::on(rule::hash("links.3")) {
            s.hub.parts = parts;
            self.close_end(server, link, None, out);
            return;
        }
        let mut plan = Plan::default();
        let mut owed = BTreeSet::new();
        for p in &parts.messages {
            let body = parts.body(&bytes, p);
            let routed = s.hub.router.route(link, p.verb, p.flags, body);
            if p.verb == frame::SUB {
                let sub = wire::num::Reader::new(body).varint().expect("full: a SUB routed has its number");
                let thread = |t: u64| u32::try_from(t).expect("full: a thread of the server");
                if let Routed::Again { held, .. } = routed {
                    owed.insert((thread(held), sub));
                }
                if let Routed::To(to) | Routed::Again { to, .. } = routed {
                    plan.subs.push((sub, thread(to)));
                    plan.noted.push((thread(to), false));
                }
            }
            if let (frame::END, Routed::To(to)) = (p.verb, routed) {
                plan.noted.push((u32::try_from(to).expect("full: a thread of the server"), true));
            }
            if p.verb == frame::ASK && !member {
                plan.asks.push((p.number, seat(&s.numbers, &s.places, &self.objects, p.flags, body)));
            }
            if p.verb == PING && member {
                s.hub.pings.insert(link, seal_alone(p.verb, p.flags, body));
            }
            plan.to.push(routed);
        }
        s.hub.parts = parts;
        if owed.is_empty() {
            self.give(server, link, &bytes, &plan);
            return;
        }
        for &(held, sub) in &owed {
            let mut body = Vec::new();
            put_hand(&mut body, &Hand::Dropped { link, sub });
            self.carry(server, (IO, held), body, None, out);
        }
        let w = Waiting { frame: bytes, plan, owed, behind: VecDeque::new() };
        self.servers[ix(server)].hub.waiting.insert(link, w);
    }

    /// A frame handed on: whole to a thread that takes all of it, and with
    /// the places of its messages to one that takes a part.
    fn give(&mut self, server: u32, link: u32, bytes: &[u8], plan: &Plan) {
        self.subbed(server, link, &plan.noted);
        let to = &plan.to;
        let s = &mut self.servers[ix(server)];
        for (thread, t) in (0u64..).zip(&mut s.threads) {
            let mine = |r: &Routed| match r {
                Routed::To(t) | Routed::Again { to: t, .. } => *t == thread,
                Routed::Every => true,
            };
            let places: Vec<u64> = (0u64..).zip(to).filter(|(_, r)| mine(r)).map(|(k, _)| k).collect();
            if places.len() == to.len() {
                t.queue.push_back(In::Frame { link, bytes: bytes.to_vec() });
            } else if !places.is_empty() {
                let mut list = Vec::new();
                put_rising(&mut list, &places);
                t.queue.push_back(In::Part { link, list, bytes: bytes.to_vec() });
            }
        }
        s.hub.asks.extend(plan.asks.iter().map(|&(ask, thread)| ((link, ask), thread)));
        s.hub.subs.extend(plan.subs.iter().map(|&(sub, thread)| ((link, sub), Some(thread))));
    }

    /// Every form 9 a link's frame owed has come back: it is handed on, and
    /// what waited behind it is routed, until another waits.
    fn let_go(&mut self, server: u32, link: u32, out: &mut Out<'_, Msg>) {
        let Some(w) = self.servers[ix(server)].hub.waiting.remove(&link) else { return };
        self.give(server, link, &w.frame, &w.plan);
        let mut behind = w.behind;
        while let Some(f) = behind.pop_front() {
            if !self.servers[ix(server)].ends.contains_key(&link) {
                return;
            }
            self.route(server, link, f, out);
            if let Some(next) = self.servers[ix(server)].hub.waiting.get_mut(&link) {
                next.behind = behind;
                return;
            }
        }
    }

    // ---- what a step is checked by ----

    /// A late thread misses nothing: as it is handed its group's open, it
    /// holds every link up, and on each member link the clock the front read
    /// last. A link with an item still waiting for either thread is passed
    /// over.
    pub(crate) fn opens(&self, server: u32, thread: u32) {
        let s = &self.servers[ix(server)];
        let (t, front) = (&s.threads[ix(thread)], &s.threads[ix(FRONT)]);
        let waits = |t: &Thr, link: u32| {
            t.queue.iter().any(|i| match i {
                In::LinkUp { link: l, .. } | In::LinkDown { link: l } => *l == link,
                In::Frame { link: l, .. } | In::Part { link: l, .. } => *l == link,
                _ => false,
            })
        };
        for &link in s.hub.hellos.keys().filter(|&&l| !waits(t, l) && !waits(front, l)) {
            assert!(
                t.links.contains(&link) && t.pinged.get(&link) == front.pinged.get(&link),
                "monitor: world: server {server} thread {thread} opens a group with links {:?} up and the clocks {:?} \
                 read: link {link} is up, its last clock {:?}",
                t.links,
                t.pinged,
                front.pinged.get(&link)
            );
        }
    }

    /// A sub number used again: a thread handed form 9 for a sub hands out no
    /// message of it from that step on, no `END` either.
    pub(crate) fn drops(&mut self, server: u32, thread: u32, link: u32, sub: u64) {
        let of = self.servers[ix(server)].hub.subs.get_mut(&(link, sub));
        if let Some(of) = of.filter(|t| **t == Some(thread)) {
            *of = None;
        }
    }

    /// After a thread's step, before what it handed out goes: the links it
    /// holds and the clocks it has read (row 7), each client ask it read
    /// against the thread its slot names (row 3), and each message of a sub it
    /// sends against the thread the sub is with (row 18).
    pub(crate) fn stepped(
        &mut self,
        server: u32,
        thread: u32,
        seen: &Seen<'_>,
        role: &dyn Fn(u32) -> Option<full_monitor::Role>,
    ) {
        let Srv { threads, hub, .. } = &mut self.servers[ix(server)];
        let t = &mut threads[ix(thread)];
        match seen {
            Seen::LinkUp { link, .. } => {
                t.links.insert(*link);
            }
            Seen::LinkDown { link } => {
                t.links.remove(link);
                t.pinged.remove(link);
                if thread == FRONT {
                    hub.downs.push(*link);
                }
            }
            Seen::Frame { link, bytes, list } => {
                let mine: Option<BTreeSet<u64>> = list.map(|l| tape::rising(l).collect());
                if role(*link) == Some(full_monitor::Role::Member) {
                    if let Some(clock) = clock_of(bytes, mine.as_ref()) {
                        t.pinged.insert(*link, clock);
                    }
                }
                if role(*link) == Some(full_monitor::Role::Client) {
                    for (_, flags, body) in t.node.asks().filter(|a| a.0 == *link) {
                        let ask = if wire::system::is_system_ask(body) {
                            wire::system::system_ask(flags, body).map(|a| a.ask)
                        } else {
                            read_ask(flags, body, &mut hub.keys).map(|a| a.ask)
                        };
                        let ask = ask.expect("full: an ask a Node took reads");
                        let named = hub.asks.remove(&(*link, ask));
                        assert!(
                            named == Some(thread),
                            "monitor: world: server {server} thread {thread} took ask {ask} of link {link}, which is \
                             {named:?}'s"
                        );
                    }
                }
            }
            _ => {}
        }
        for (link, f) in &t.out.frames {
            if role(*link) != Some(full_monitor::Role::Client) {
                continue;
            }
            let f = frame::read(f, frame::CAP).expect("full: a frame a Node hands out reads");
            for m in f.messages().filter(|m| [frame::SNAP, frame::DELTA, frame::END].contains(&m.verb)) {
                let sub = wire::num::Reader::new(m.body).varint().expect("full: a sub's message has its number");
                let of = hub.subs.get(&(*link, sub)).copied().flatten();
                assert!(
                    of == Some(thread),
                    "monitor: world: server {server} thread {thread} sends verb {} of sub {sub} on link {link}, which \
                     is thread {of:?}'s",
                    m.verb
                );
            }
        }
        for (link, _) in &t.out.closed {
            t.links.remove(link);
            t.pinged.remove(link);
            if thread == FRONT {
                hub.downs.push(*link);
            }
        }
    }

    /// With every queue of the server empty, no client ask handed on is
    /// still to be read (row 3), and every thread holds the same links up
    /// and has read the clock of the same members' (row 7).
    pub(crate) fn all_read(&self, server: u32) {
        let Srv { threads, hub, .. } = &self.servers[ix(server)];
        let asks = &hub.asks;
        assert!(asks.is_empty(), "monitor: world: server {server}: asks handed on that no thread took: {asks:?}");
        let Some((front, rest)) = threads.split_first() else { return };
        for (k, t) in (1u32..).zip(rest) {
            assert!(
                t.links == front.links && t.pinged == front.pinged,
                "monitor: world: server {server} thread {k} holds links {:?} up and has pings read on {:?}, the front \
                 {:?} and {:?}",
                t.links,
                t.pinged,
                front.links,
                front.pinged
            );
        }
    }

    // ---- the hand-offs ----

    /// A hand-off a thread's step made: to its group's thread, to every
    /// other thread, or to `io`, which keeps where each lapse stands.
    pub(crate) fn hand_off(&mut self, server: u32, thread: u32, to: HandTo, body: Vec<u8>, out: &mut Out<'_, Msg>) {
        let s = &mut self.servers[ix(server)];
        let holds = |resource: &u64| *s.places.get(resource).expect("full: a hand-off names a resource opened");
        match to {
            HandTo::Io => self.carry(server, (thread, IO), body, None, out),
            HandTo::Group { resource, group } => {
                let to = holds(&resource)[ix(u32::from(group))];
                self.carry(server, (thread, to), body, None, out);
            }
            HandTo::Others { resource, .. } => {
                // The threads of the resource's own groups need no word of
                // it, unless they hold groups of others too: then only the
                // sender (spec/SHELL.md 2.15).
                let two = if let Setting::Shared(_) = self.setting { [thread; 2] } else { holds(&resource) };
                let others: BTreeSet<u32> =
                    (0u32..).zip(&s.threads).map(|(t, _)| t).filter(|t| !two.contains(t)).collect();
                match hand(&body) {
                    Hand::Coming { sessions: list, .. } => s.hub.lapsing.push(Lapsing {
                        resource,
                        sender: thread,
                        sessions: sessions(list).collect(),
                        told: others.clone(),
                        owed: others.clone(),
                    }),
                    Hand::Applied { sessions: list, applied: true, .. } => {
                        s.hub.lapsing.retain(|l| l.sender != thread || l.resource != resource);
                        s.hub.lapsed.extend(sessions(list));
                        s.hub.known.retain(|k| !s.hub.lapsed.contains(k));
                    }
                    h => panic!("full: a step hands form {} to every other thread", h.form()),
                }
                for to in others {
                    self.carry(server, (thread, to), body.clone(), None, out);
                }
            }
        }
    }

    /// The registers a thread's step applied go to every other thread but
    /// the front, which holds no group, as form 24 (`presence-rows.5`).
    pub(crate) fn registered(&mut self, server: u32, thread: u32, out: &mut Out<'_, Msg>) {
        let Srv { threads, hub, .. } = &mut self.servers[ix(server)];
        let new = threads[ix(thread)].node.registers();
        if new.is_empty() {
            return;
        }
        let (mut list, mut body) = (Vec::new(), Vec::new());
        put_sessions(&mut list, new);
        put_hand(&mut body, &Hand::Known { sessions: &list });
        hub.known.extend(new.iter().filter(|s| !hub.lapsed.contains(s)));
        for to in (1..len32(threads)).filter(|&t| t != thread) {
            self.carry(server, (thread, to), body.clone(), None, out);
        }
    }

    /// A hand-off goes its way: it lands after a delay drawn, none in half
    /// the draws, one tick in a quarter, two or three in an eighth each;
    /// never before the one ahead of it in its channel, nor, when `io` makes
    /// it because of what thread `after` handed the same receiver, before
    /// that.
    fn carry(
        &mut self,
        server: u32,
        (from, to): (u32, u32),
        body: Vec<u8>,
        after: Option<u32>,
        out: &mut Out<'_, Msg>,
    ) {
        let delay = match self.draw(server) % 8 {
            0..=3 => 0,
            4 | 5 => 1,
            6 => 2,
            _ => 3,
        };
        let hub = &mut self.servers[ix(server)].hub;
        let ahead = |f: u32| hub.last.get(&(f, to)).copied().unwrap_or(0);
        let due = (out.now + delay).max(ahead(from)).max(after.map_or(0, ahead));
        let behind = hub.carried.values().any(|c| c.to == to && (c.from == from || Some(c.from) == after));
        hub.last.insert((from, to), due);
        if due <= out.now && !behind {
            self.arrives(server, Carried { from, to, body }, out);
            return;
        }
        hub.sent += 1;
        hub.carried.insert((due, hub.sent), Carried { from, to, body });
    }

    /// At a server's tick: the hand-offs whose tick has come land, in the
    /// order of their ticks and then as sent.
    pub(crate) fn land_hands(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        while let Some(first) = self.servers[ix(server)].hub.carried.first_entry() {
            if first.key().0 > out.now {
                return;
            }
            let c = first.remove();
            self.arrives(server, c, out);
        }
    }

    /// A hand-off reaches its receiver: a thread's queue, or `io`, which
    /// hands form 3 on once every thread holds the lapse, and lets a frame
    /// go once its old subs are dropped.
    fn arrives(&mut self, server: u32, c: Carried, out: &mut Out<'_, Msg>) {
        let s = &mut self.servers[ix(server)];
        if c.to != IO {
            s.threads[ix(c.to)].queue.push_back(In::Hand(c.body));
            return;
        }
        match hand(&c.body) {
            Hand::Held { resource, sessions: list } => {
                let mine = |l: &&mut Lapsing| l.resource == resource && sessions(list).eq(l.sessions.iter().copied());
                let Some(l) = s.hub.lapsing.iter_mut().find(mine) else { return };
                if l.owed.remove(&c.from) && l.owed.is_empty() {
                    let to = l.sender;
                    self.carry(server, (IO, to), c.body, None, out);
                }
            }
            Hand::Dropped { link, sub } => {
                let Some(w) = s.hub.waiting.get_mut(&link) else { return };
                if w.owed.remove(&(c.from, sub)) && w.owed.is_empty() {
                    self.let_go(server, link, out);
                }
            }
            h => panic!("full: a thread hands `io` form {}", h.form()),
        }
    }
}

/// The thread an ask's slot names, read beside [`Router`]'s own reading
/// (spec/SHELL.md 2.15): the front for a resource not open, and the home
/// group's for an ask to drop a table. A check names the table of its name
/// open here, which may be one dropped since (spec/DROP.md 4).
fn seat(
    numbers: &BTreeMap<u64, [u8; 16]>,
    places: &BTreeMap<u64, [u32; 2]>,
    objects: &Objects,
    flags: u8,
    body: &[u8],
) -> u32 {
    let threads = |of: &dyn Fn(&[u8; 16]) -> bool| numbers.iter().find(|n| of(n.1)).and_then(|n| places.get(n.0));
    if wire::system::is_system_ask(body) {
        let a = wire::system::system_ask(flags, body).expect("full: an ask routed reads");
        let of = |id: &[u8; 16]| a.check.map_or(*id == a.resource, |c| objects.is(id, c.name));
        return threads(&of).map_or(FRONT, |two| two[0]);
    }
    let mut keys = Keys::new();
    let a = read_ask(flags, body, &mut keys).expect("full: an ask routed reads");
    let of = |id: &[u8; 16]| a.check.map_or(*id == a.resource, |c| objects.is(id, c.name));
    let Some(two) = threads(&of) else { return FRONT };
    let slot = match a.kind {
        AskKind::Hint => None,
        AskKind::Call => a.rows.slot(SLOT_MASK),
        _ => a.parts().map(|p| match &p.item {
            Item::Write(w) => w.change.slot(SLOT_MASK),
            Item::Mark(slot) => *slot,
        }),
    };
    two[ix(u32::from(slot.map_or(0, slot_group)))]
}

/// The clock of the last `PING` among the messages a thread takes of a
/// frame, those at the places listed; all of them with no list.
fn clock_of(bytes: &[u8], places: Option<&BTreeSet<u64>>) -> Option<u64> {
    let f = frame::read(bytes, frame::CAP).ok()?;
    let taken = |k: &u64| places.is_none_or(|m| m.contains(k));
    let last = (0u64..).zip(f.messages()).filter(|(k, m)| m.verb == PING && taken(k)).last()?.1;
    wire::link::ping(last.flags, last.body).ok().map(|p| p.clock)
}

/// One message sealed alone in a frame of its own.
fn seal_alone(verb: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    let at = frame::begin_message(&mut f, verb, flags);
    f.extend_from_slice(body);
    frame::end_message(&mut f, at, 0).expect("full: a message of a frame is under the cap");
    frame::seal(&mut f, frame::VERSION, &[]).expect("full: a message of a frame is under the cap");
    f
}

#[cfg(test)]
mod tests;
