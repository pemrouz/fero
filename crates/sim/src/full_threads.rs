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
use crate::full::{disk_id, disks, member_id, members, room_for, Form, FullWorld, In, Msg, Srv, Thr};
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
/// and the thread its slot names, and each `SUB` by its number and the
/// thread it is for.
#[derive(Debug, Default)]
struct Plan {
    to: Vec<Routed>,
    asks: Vec<(u64, u32)>,
    subs: Vec<(u64, u32)>,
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
            Ask::Listen { resource, on, fields } => {
                (NodeIn::Line(LineCall::Listen { resource: *resource, on: *on, fields }), len64(fields))
            }
            Ask::Hand(body) => (NodeIn::Hand(hand(body)), len64(body)),
        };
        self.w.node_step(self.server, thread, input, room_for(len), self.out);
        let o = &self.w.servers[ix(self.server)].threads[ix(thread)].out;
        // None when `line` is the bytes a read needs past its room.
        filled.truncate(if o.line <= len64(&filled) { ix64(o.line) } else { 0 });
        Got { line: o.line, filled, items: o.items.clone(), cuts: o.cuts.clone() }
    }
}

impl FullWorld {
    /// The hosts a Node of `server` is made with and their disk ids
    /// (`NodeOpts.members`, `.disks`): in the world's form each founder's;
    /// in `io`'s, this server's own peer id and each other host's its dir
    /// keeps, 0 and none before (`Machines::kept`).
    pub(crate) fn hosts(&self, server: u32) -> (Vec<Member<'static>>, Vec<Option<[u8; 16]>>) {
        let names = self.cfg.names();
        let Some(kept) = self.machines.kept(server) else { return (members(names), disks(names)) };
        let own = self.machines.name(server);
        let disk = |k: u32| if k == own { Some(disk_id(server)) } else { kept[ix(k)] };
        let peer = |k| disk(k).map_or(0, |d| kernel::members::peer_id(&member_id(k), &d));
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

    fn is_member(&self, server: u32, link: u32) -> bool {
        let wl = self.servers[ix(server)].ends.get(&link);
        wl.and_then(|wl| self.links.get(wl)).is_some_and(|l| l.member)
    }

    /// A frame came on a link of the server. Under `one` its thread takes
    /// it. Under `group` it is routed, behind one that waits.
    pub(crate) fn hear_frame(&mut self, server: u32, link: u32, bytes: Vec<u8>, out: &mut Out<'_, Msg>) {
        let s = &mut self.servers[ix(server)];
        if self.setting == Setting::One {
            s.threads[ix(FRONT)].queue.push_back(In::Frame { link, bytes });
        } else if let Some(w) = s.hub.waiting.get_mut(&link) {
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
        if read.is_err() || parts.messages.is_empty() {
            s.hub.parts = parts;
            s.threads[ix(FRONT)].queue.push_back(In::Frame { link, bytes });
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
                }
            }
            if p.ask.is_some() && !member {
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
                        let a = read_ask(flags, body, &mut hub.keys).expect("full: an ask a Node took reads");
                        let named = hub.asks.remove(&(*link, a.ask));
                        assert!(
                            named == Some(thread),
                            "monitor: world: server {server} thread {thread} took ask {} of link {link}, which is \
                             {named:?}'s",
                            a.ask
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
                    }
                    h => panic!("full: a step hands form {} to every other thread", h.form()),
                }
                for to in others {
                    self.carry(server, (thread, to), body.clone(), None, out);
                }
            }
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
/// (spec/SHELL.md 2.15): the front for a resource not open. A check names
/// its resource by the id the store holds for its name.
fn seat(
    numbers: &BTreeMap<u64, [u8; 16]>,
    places: &BTreeMap<u64, [u32; 2]>,
    objects: &Objects,
    flags: u8,
    body: &[u8],
) -> u32 {
    let mut keys = Keys::new();
    let a = read_ask(flags, body, &mut keys).expect("full: an ask routed reads");
    let id = a.check.map_or(a.resource, |c| objects.stored(c.name).unwrap_or_default());
    let Some(two) = numbers.iter().find(|n| *n.1 == id).and_then(|n| places.get(n.0)) else { return FRONT };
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

/// The rows of spec/SHELL.md 2.15 the seeds reach only by chance, on a small
/// calm world driven by hand: row 4, an ask for a resource not open; 5, a
/// call number used again; 6, two threads' forwards on one link; 8, the
/// other group's leader and a stale form 1; 9, a lapse between its phases, a
/// thread made then and a close; 11, a fresh point's two halves, and one
/// after a row made and removed; 12, a take across threads; 17, the wake.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::{Chaos, Exec, Outside};
    use crate::full::{ClientEvent, FullConfig, ADDRESSES, PROJECT};
    use alloc::vec;
    use wire::answer::{DONE, LAPSED, NO_LEADER_HINT, WRONG_CLUSTER};
    use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, Check, Guard, NO_PATH};
    use wire::change::{Step, Type};
    use wire::code::RETRY;
    use wire::value::{put_value, Value};

    const SESSIONS: &str = "#sessions";
    /// The options every open gives: none.
    const OPTIONS: [u8; 2] = [8, 0];
    const ROOM: u64 = 1 << 16;

    /// How a server's main thread takes its turns.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Turns {
        /// It takes until a take leaves nothing behind.
        Whole,
        /// It takes once a turn, into this room.
        Once(u64),
    }

    /// What one take gave: its server, the threads its record names, and its
    /// items, each its kind and body.
    #[derive(Debug)]
    struct Took {
        server: u32,
        threads: Vec<u64>,
        items: Vec<(u8, Vec<u8>)>,
    }

    /// A calm world, one client whose frames a test makes, and what came
    /// back.
    struct Small {
        e: Exec<FullWorld>,
        me: u32,
        next_link: u32,
        turns: Turns,
        turned: Vec<(u32, u32)>,
        took: Vec<Took>,
        frames: Vec<(u32, Vec<u8>)>,
        downs: Vec<u32>,
        given: Vec<Given>,
    }

    /// What one line call gave: its server, its kind, its number, and its
    /// bytes.
    type Given = (u32, u8, u64, Vec<u8>);

    /// An answer: its ask, its code, and its check's leaders by group.
    type Said = (u64, u8, Vec<Option<u32>>);

    impl Small {
        fn new(cfg: FullConfig, seed: u64) -> Small {
            Small::under(Setting::Group, cfg, seed)
        }

        fn under(setting: Setting, cfg: FullConfig, seed: u64) -> Small {
            let mut e = Exec::new(FullWorld::new(cfg));
            e.world_mut().set_threads(setting);
            e.begin(seed, Chaos::CALM);
            Small {
                e,
                me: cfg.servers,
                next_link: 500,
                turns: Turns::Whole,
                turned: Vec::new(),
                took: Vec::new(),
                frames: Vec::new(),
                downs: Vec::new(),
                given: Vec::new(),
            }
        }

        fn w(&self) -> &FullWorld {
            self.e.world()
        }

        /// Runs `n` ticks.
        fn run(&mut self, n: u32) {
            self.e.set_chaos(Chaos { ticks: self.e.now() + n, ..Chaos::CALM });
            loop {
                match self.e.step() {
                    Outside::End => return,
                    Outside::Start { server } => {
                        for name in self.w().config().resources {
                            self.open(server, name);
                        }
                    }
                    Outside::Turn { server } => self.turn(server),
                    Outside::Deliver { client } | Outside::ClientTick { client } => {
                        while let Some(ev) = self.e.world_mut().client_next(client) {
                            match ev {
                                ClientEvent::Frame { link, bytes } => self.frames.push((link, bytes)),
                                ClientEvent::Down { link } => self.downs.push(link),
                                ClientEvent::Up { .. } => {}
                            }
                        }
                    }
                }
            }
        }

        /// Runs a tick at a time until `is`, at most `n`.
        fn until(&mut self, n: u32, is: impl Fn(&Small) -> bool) -> bool {
            for _ in 0..n {
                if is(self) {
                    return true;
                }
                self.run(1);
            }
            is(self)
        }

        fn turn(&mut self, server: u32) {
            self.turned.push((server, self.e.now()));
            let (room, once) = match self.turns {
                Turns::Whole => (ROOM, false),
                Turns::Once(room) => (room, true),
            };
            while self.take(server, room) && !once {}
        }

        /// One take: whether it left items behind (kind 13).
        fn take(&mut self, server: u32, room: u64) -> bool {
            let (_, bytes) = self.line(server, &Event::Take { room });
            let (mut r, mut items) = (wire::num::Reader::new(&bytes), Vec::new());
            while !r.is_done() {
                let (kind, len) = (r.u8().unwrap(), r.u32().unwrap());
                items.push((kind, r.take(u64::from(len)).unwrap().to_vec()));
            }
            let more = items.last().is_some_and(|i| i.0 == 13);
            // Its record is the front's last kind 24.
            let threads = self.events(server, FRONT, |e| match e {
                Event::Called { call: TAKE, threads, .. } => Some(tape::rising(threads).collect::<Vec<u64>>()),
                _ => None,
            });
            let threads = threads.last().expect("a take is on the front's tape").clone();
            self.took.push(Took { server, threads, items });
            more
        }

        fn line(&mut self, server: u32, e: &Event<'_>) -> (u64, Vec<u8>) {
            let (mut ev, mut buf) = (Vec::new(), Vec::new());
            tape::put_event(&mut ev, e);
            let given = self.e.act(|w, out| w.line(server, &ev, &mut buf, out)).expect("a line call");
            self.given.push((server, e.kind(), given, buf.clone()));
            (given, buf)
        }

        fn open(&mut self, server: u32, name: &str) -> u64 {
            self.line(server, &Event::Open { name, options: &OPTIONS }).0
        }

        /// Call 8 of `name`, then ticks until the hub places it: it holds
        /// an open until the front names its id (spec/HEAL.md 2.3, "The
        /// wait").
        fn placed(&mut self, server: u32, name: &str) -> u64 {
            let number = self.open(server, name);
            let placed = |s: &Small| s.w().servers[ix(server)].places.contains_key(&number);
            assert!(self.until(50, placed), "the open of {name} is placed");
            number
        }

        /// What `f` reads on the tape of `thread` in the server's life.
        fn events<R>(&self, server: u32, thread: u32, f: impl Fn(Event<'_>) -> Option<R>) -> Vec<R> {
            let read = tape::read(self.w().tape(server, self.w().life(server), thread)).expect("a tape reads");
            read.iter().filter_map(f).collect()
        }

        /// The threads of the newest open of `name`.
        fn places(&self, server: u32, name: &str) -> [u32; 2] {
            let s = &self.w().servers[ix(server)];
            s.places[&self.number(server, name).expect("open")]
        }

        /// The newest open of `name`.
        fn number(&self, server: u32, name: &str) -> Option<u64> {
            let id = self.w().id(name);
            let numbers = &self.w().servers[ix(server)].numbers;
            numbers.iter().filter(|n| *n.1 == id).map(|n| *n.0).max()
        }

        /// The leader a server's copy of a group knows.
        fn knows(&self, server: u32, name: &str, g: u16) -> Option<u32> {
            let number = self.number(server, name)?;
            let thread = self.places(server, name)[ix(u32::from(g))];
            self.w().node(server, thread)?.copy(number, g)?.leader
        }

        /// The leader every server up knows of a group, when they agree.
        fn leader(&self, name: &str, g: u16) -> Option<u32> {
            let mut up = (0..self.w().config().servers).filter(|&s| self.e.is_up(s));
            let first = self.knows(up.next()?, name, g)?;
            (up.all(|s| self.knows(s, name, g) == Some(first)) && self.e.is_up(first)).then_some(first)
        }

        /// Both groups of `name` have a leader every server knows, and each
        /// server's open of it has answered.
        fn led(&self, name: &str) -> bool {
            let answered = |s: u32| self.number(s, name).is_some_and(|n| self.w().servers[ix(s)].opened.contains(&n));
            (0..2).all(|g| self.leader(name, g).is_some())
                && (0..self.w().config().servers).filter(|&s| self.e.is_up(s)).all(answered)
        }

        /// A link of the client's to `server`, its `HELLO` taken.
        fn dial(&mut self, server: u32) -> u32 {
            let (link, me) = (self.next_link, self.me);
            self.next_link += 1;
            self.e.act(|w, out| w.client_dial(me, link, ADDRESSES[ix(server)].as_bytes(), out));
            self.run(3);
            let mut m = Vec::new();
            let hello = wire::link::Hello::client(PROJECT, 1, [5; 16]);
            wire::link::put_hello(&mut m, &hello).expect("a HELLO writes");
            self.send(link, &[m]);
            self.run(3);
            link
        }

        /// One frame of `messages`.
        fn send(&mut self, link: u32, messages: &[Vec<u8>]) {
            let (me, f) = (self.me, sealed(messages));
            self.e.act(|w, out| w.client_send(me, link, &f, out));
        }

        /// The answers that came on `link`, in order, taken out.
        fn said(&mut self, link: u32) -> Vec<Said> {
            let mut said = Vec::new();
            for (l, bytes) in core::mem::take(&mut self.frames) {
                let f = frame::read(&bytes, frame::CAP).expect("a server's frame reads");
                for m in f.messages().filter(|m| l == link && m.verb == frame::ANSWER) {
                    let mut keys = Keys::new();
                    let a = wire::answer::answer(m.flags, m.body, &mut keys).expect("an ANSWER reads");
                    let leaders = a.check.map(|c| {
                        c.groups.map(|g| (g.leader != NO_LEADER_HINT).then_some(u32::from(g.leader))).collect()
                    });
                    said.push((a.ask, a.code, leaders.unwrap_or_default()));
                }
            }
            said
        }

        /// The verb of each message of a sub that came on `link`, in order,
        /// taken out.
        fn verbs(&mut self, link: u32) -> Vec<u8> {
            let of_sub = |v: &u8| [frame::SNAP, frame::DELTA, frame::END].contains(v);
            let (mine, rest): (Vec<_>, _) = core::mem::take(&mut self.frames).into_iter().partition(|f| f.0 == link);
            self.frames = rest;
            let read = |f: &(u32, Vec<u8>)| -> Vec<u8> {
                let f = frame::read(&f.1, frame::CAP).expect("a server's frame reads");
                f.messages().map(|m| m.verb).filter(of_sub).collect()
            };
            mine.iter().flat_map(read).collect()
        }

        fn codes(&mut self, link: u32) -> Vec<(u64, u8)> {
            self.said(link).into_iter().map(|a| (a.0, a.1)).collect()
        }

        /// The hand-offs stepped on a thread of the server's life, by form.
        fn forms(&self, server: u32, thread: u32) -> Vec<u8> {
            self.events(server, thread, |e| if let Event::Hand(h) = e { Some(h.form()) } else { None })
        }

        /// Each hand-off on its way lands `by` ticks later.
        fn late_hands(&mut self, server: u32, by: u32) {
            let hub = &mut self.e.world_mut().servers[ix(server)].hub;
            hub.carried =
                core::mem::take(&mut hub.carried).into_iter().map(|((due, n), c)| ((due + by, n), c)).collect();
            for due in hub.last.values_mut() {
                *due += by;
            }
        }
    }

    /// A partition of group `g`.
    fn part(g: u16) -> String {
        (0u32..).map(|n| format!("p{n}")).find(|p| of_group(p) == g).expect("a partition of each group")
    }

    fn sealed(messages: &[Vec<u8>]) -> Vec<u8> {
        let mut f = Vec::new();
        frame::begin(&mut f);
        f.extend_from_slice(&messages.concat());
        frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
        f
    }

    fn head<'a>(ask: u64, kind: AskKind, name: &'a str, stream: u64, number: u64, path: &'a [u8]) -> AskHead<'a> {
        AskHead {
            ask,
            kind,
            resource: [0; 16],
            check: Some(Check { name, version: 1, incarnation: 0 }),
            stream,
            number,
            floor: 0,
            copy: 0,
            call_id: u64::from(kind != AskKind::Hint),
            time_left: 60_000,
            before: number.saturating_sub(1),
            stage: 0,
            path,
            count: u64::from(kind == AskKind::Write),
        }
    }

    /// Ask `ask`, write `number` of `stream`: 1 to `key`, with a check of
    /// the resource.
    fn write(ask: u64, name: &str, key: &[&str], stream: u64, number: u64) -> Vec<u8> {
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head(ask, AskKind::Write, name, stream, number, NO_PATH));
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(1));
        let steps: Vec<Step<'_>> = key.iter().map(|k| Step::Text(k)).collect();
        put_ask_write(&mut m, Type::Update, &steps, &[], None, Some(&v), Guard::None);
        frame::end_message(&mut m, at, 0).expect("an ASK ends");
        m
    }

    /// Ask `ask`, a call of `m` on `[part, "r"]` of `orders`, in `stream`.
    fn call(ask: u64, name: &str, part: &str, stream: u64) -> Vec<u8> {
        let mut path = Vec::new();
        wire::change::put_key(&mut path, &[Step::Text(part), Step::Text("r")], &[]);
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head(ask, AskKind::Call, name, stream, 1, &path));
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(7));
        put_call(&mut m, "m", &v);
        frame::end_message(&mut m, at, 0).expect("an ASK ends");
        m
    }

    /// Ask `ask`, a hint of `name`, which group 0's thread answers.
    fn hint(ask: u64, name: &str) -> Vec<u8> {
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head(ask, AskKind::Hint, name, 5, 0, NO_PATH));
        frame::end_message(&mut m, at, 0).expect("an ASK ends");
        m
    }

    /// Row 4: an ask for a resource no one opened is refused
    /// `wrong-cluster`, once, by the front; one read while the hub holds the
    /// open, before the front names its id, is the front's, which answers
    /// `retry` (spec/HEAL.md 2.3, "The wait"); and one read once it is
    /// placed goes to its group's thread, never to the front. Red with the
    /// link threads' table written a tick after the placing.
    #[test]
    fn row_4_an_ask_for_a_resource_not_open_is_the_front_s_until_the_open_is_placed() {
        let mut s = Small::new(FullConfig::SOLO, 1);
        s.run(5);
        let link = s.dial(0);
        let (a, b) = (part(0), part(1));
        s.send(link, &[write(1, "later", &[&a], 5, 1), write(2, "later", &[&b], 6, 1)]);
        s.run(5);
        assert_eq!(s.codes(link), [(1, WRONG_CLUSTER), (2, WRONG_CLUSTER)]);
        let own = *s.w().servers[0].hub.hellos.keys().next().expect("the client's link");
        // A frame read as call 8 returns, in the same tick: the hub holds
        // the open.
        let number = s.open(0, "later");
        let held = sealed(&[write(3, "later", &[&a], 5, 1), write(4, "later", &[&b], 6, 1)]);
        s.e.act(|w, out| w.hear_frame(0, own, held, out));
        assert!(!s.w().servers[0].places.contains_key(&number), "the hub still holds the open");
        s.run(5);
        assert_eq!(s.codes(link), [(3, RETRY), (4, RETRY)], "the front: early");
        // The next frame is read as the open is placed, in the same tick.
        assert!(s.until(50, |s| s.w().servers[0].places.contains_key(&number)));
        let next = sealed(&[write(5, "later", &[&a], 5, 1), write(6, "later", &[&b], 6, 1)]);
        s.e.act(|w, out| w.hear_frame(0, own, next, out));
        s.run(2);
        let two = s.w().servers[0].places[&number];
        let asks = |s: &Small, t: u32| {
            s.events(0, t, |e| match e {
                Event::Part { link: _, list, .. } => Some(tape::rising(list).collect::<Vec<u64>>()),
                Event::Frame { .. } => Some(vec![]),
                _ => None,
            })
        };
        assert_eq!(asks(&s, FRONT).len(), 2, "the front took the first two frames alone");
        assert_eq!((asks(&s, two[0]), asks(&s, two[1])), (vec![vec![0]], vec![vec![1]]), "each thread its own ask");
        s.run(80);
        assert!(s.codes(link).iter().all(|a| a.1 != WRONG_CLUSTER));
    }

    /// Row 5: a call number used again on a link, its call of the other
    /// group's: the link closes, for every thread, and no thread has the
    /// second call (`links.3`). Red with the rising numbers kept a thread.
    #[test]
    fn row_5_a_call_number_used_again_across_the_groups_closes_the_link() {
        let mut s = Small::new(FullConfig::SOLO, 1);
        assert!(s.until(200, |s| s.led("orders")));
        let link = s.dial(0);
        s.send(link, &[call(5, "orders", &part(0), 5)]);
        s.run(3);
        assert!(s.downs.is_empty());
        s.send(link, &[call(5, "orders", &part(1), 6)]);
        s.run(3);
        assert_eq!(s.downs, [link], "the link closed");
        let mut taken = 0;
        for t in 0..s.w().threads(0, 1) {
            let of = s.events(0, t, |e| match e {
                Event::Frame { frame: f, .. } | Event::Part { frame: f, .. } => {
                    let f = frame::read(f, frame::CAP).ok()?;
                    Some(f.messages().filter(|m| m.verb == frame::ASK).count())
                }
                _ => None,
            });
            taken += of.iter().sum::<usize>();
            assert!(s.w().servers[0].threads[ix(t)].links.is_empty(), "thread {t} was told the link is down");
        }
        assert_eq!(taken, 1, "the first call alone is on a tape");
    }

    /// Row 6: a server that follows both groups of a resource, both led by
    /// one other server, forwards an ask of each from two threads on the one
    /// member link, both counting from the same number; each answer comes
    /// back to its own thread, and the client has both. Red with a forward's
    /// number left untagged.
    #[test]
    fn row_6_two_threads_forwards_on_one_member_link_are_both_answered() {
        let mut s = (1..60)
            .find_map(|seed| {
                let mut s = Small::new(FullConfig::BASE, seed);
                (s.until(200, |s| s.led("orders")) && s.leader("orders", 0) == s.leader("orders", 1)).then_some(s)
            })
            .expect("a seed where one server leads both groups");
        let lead = s.leader("orders", 0).expect("led");
        let at = (lead + 1) % 3;
        let link = s.dial(at);
        s.send(link, &[write(1, "orders", &[&part(0)], 5, 1), write(2, "orders", &[&part(1)], 6, 1)]);
        s.run(30);
        let mut said = s.codes(link);
        said.sort_unstable();
        assert_eq!(said, [(1, DONE), (2, DONE)]);
        // On the leader's tapes: two forwards on one link, each its thread's
        // tag over the same count.
        let mut tags: Vec<(u32, u64)> = Vec::new();
        for t in 0..s.w().threads(lead, 1) {
            tags.extend(s.events(lead, t, |e| {
                let (link, f, list) = match e {
                    Event::Frame { link, frame: f } => (link, f, None),
                    Event::Part { link, list, frame: f } => (link, f, Some(tape::rising(list).collect::<Vec<u64>>())),
                    _ => return None,
                };
                let f = frame::read(f, frame::CAP).ok()?;
                let mine = |k: &u64| list.as_ref().is_none_or(|l| l.contains(k));
                let mut asks = (0u64..).zip(f.messages()).filter(|(k, m)| m.verb == frame::ASK && mine(k));
                asks.next().map(|(_, m)| (link, wire::num::Reader::new(m.body).varint().expect("an ASK's number")))
            }));
        }
        assert_eq!(tags.len(), 2, "{tags:?}");
        assert_eq!(tags[0].0, tags[1].0, "one member link");
        assert_eq!(tags[0].1 & 0xff_ffff_ffff, tags[1].1 & 0xff_ffff_ffff, "two threads count alike");
        let from: BTreeSet<u64> = tags.iter().map(|t| kernel::hub::tagged(t.1)).collect();
        assert_eq!(from, s.places(at, "orders").map(u64::from).into(), "each with its thread's tag");
    }

    /// Row 7: a thread made after its links are up steps, before its group's
    /// open, a `Tick`, then every link up, then each member's last `PING`,
    /// so the time it would stamp stands on every member's; and every thread
    /// reads each `PING` after. Red with either hand-over left out, with the
    /// first `PING` kept and not the last, and with a member's `PING` read by
    /// the front alone.
    #[test]
    fn row_7_a_thread_made_late_holds_every_link_and_reading_before_its_open() {
        let mut s = Small::new(FullConfig::BASE, 1);
        assert!(s.until(200, |s| s.led("orders")));
        s.dial(0);
        // Long enough that each member's first clock is no longer its last.
        s.run(400);
        let hub = &s.w().servers[0].hub;
        let links: Vec<(u8, u32)> = hub.hellos.keys().map(|&l| (1, l)).collect();
        let pings: Vec<(u8, u32)> = hub.pings.keys().map(|&l| (2, l)).collect();
        assert_eq!(pings.len(), 2, "both members' clocks");
        assert_eq!(links.len(), 3, "both members' links and the client's");
        s.placed(0, "later");
        let pinged = |s: &Small, t: u32| {
            let on = s.events(0, t, |e| {
                let (link, f) = match e {
                    Event::Frame { link, frame: f } | Event::Part { link, frame: f, .. } => (link, f),
                    _ => return None,
                };
                let f = frame::read(f, frame::CAP).ok()?;
                f.messages().any(|m| m.verb == PING).then_some(link)
            });
            on
        };
        for t in s.places(0, "later") {
            let steps = s.events(0, t, |e| match e {
                Event::Tick { .. } => Some((0u8, 0u32)),
                Event::LinkUp { link, .. } => Some((1, link)),
                Event::Frame { link, .. } => Some((2, link)),
                Event::Hand(h) => Some((3, u32::from(h.form()))),
                _ => None,
            });
            let open = steps.iter().position(|e| *e == (3, 10)).expect("form 10");
            assert_eq!(steps[..open], [&[(0, 0)][..], &links, &pings].concat(), "thread {t}");
            assert_eq!(pinged(&s, t).len(), 2);
        }
        s.run(200);
        for t in s.places(0, "later") {
            let on = pinged(&s, t);
            for (_, link) in &pings {
                assert!(on.iter().filter(|l| *l == link).count() > 1, "thread {t} reads link {link}'s next `PING`");
            }
        }
    }

    /// Row 8: the answer to an ask with a check names both groups' leaders,
    /// whichever group's thread gives it, and the new one after a leader
    /// died; and a form 1 of a closed open, landing after the reopen, does
    /// nothing. Red with form 1 handed out only once a group, and with a
    /// form 1 taken for the newest open of its group whatever its number.
    #[test]
    fn row_8_an_answer_names_the_other_group_s_leader_after_it_changes() {
        let mut s = Small::new(FullConfig::BASE, 1);
        assert!(s.until(200, |s| s.led("orders")));
        let old = s.leader("orders", 1).expect("led");
        let at = (old + 1) % 3;
        let link = s.dial(at);
        let ask = |s: &mut Small, n: u64| -> Vec<Vec<Option<u32>>> {
            let w = |k: u64, g: u16| write(3 * n + k, "orders", &[&part(g)], 4 + k, n);
            s.send(link, &[hint(3 * n, "orders"), w(1, 0), w(2, 1)]);
            s.run(30);
            let mut said = s.said(link);
            said.sort_by_key(|a| a.0);
            assert_eq!(said.iter().map(|a| a.0).collect::<Vec<_>>(), [3 * n, 3 * n + 1, 3 * n + 2]);
            said.into_iter().map(|a| a.2).collect()
        };
        let both = |s: &Small| vec![s.leader("orders", 0), s.leader("orders", 1)];
        let want = both(&s);
        assert_eq!(ask(&mut s, 1), vec![want; 3]);
        // Group 1's leader dies, and another leads.
        assert!(s.e.crash_now(old, u32::MAX));
        assert!(s.until(400, |s| s.led("orders") && s.leader("orders", 1) != Some(old)));
        s.run(10);
        let want = both(&s);
        assert_ne!(want[1], Some(old));
        assert_eq!(ask(&mut s, 2), vec![want; 3]);
        // Closed and opened again, with a form 1 of the first open still on
        // its way that names a leader no one has.
        let first = s.number(at, "orders").expect("open");
        let _ = s.line(at, &Event::Close { resource: first });
        let again = s.open(at, "orders");
        assert_ne!(first, again);
        assert!(s.until(400, |s| s.led("orders")));
        s.run(10);
        let two = s.places(at, "orders");
        s.e.act(|w, out| {
            for group in 0..2u16 {
                let of = Group { resource: w.id("orders"), group };
                let mut body = Vec::new();
                put_hand(
                    &mut body,
                    &Hand::Leader { resource: first, group: of, term: 1 << 40, leader: u64::from(old) + 1 },
                );
                let (from, to) = (two[ix(u32::from(group))], two[ix(u32::from(1 - group))]);
                w.arrives(at, Carried { from, to, body }, out);
            }
        });
        s.run(5);
        let want = both(&s);
        assert_eq!(ask(&mut s, 3), vec![want; 3]);
    }

    /// A lone server whose `#sessions` holds one lease, `session`'s, in
    /// group 0, stopped between the lapse's two phases: every group's thread
    /// has form 2 and the sender not yet form 3, for 200 ticks more. The
    /// first seed whose draws leave such a tick. A client's link to it, with
    /// ask 1 the lease, the session and the seed.
    fn between_the_phases() -> (Small, u32, u64, u64) {
        let session = (1u64..).find(|s| of_group(&format!("{s:016x}")) == 0).expect("a session of group 0");
        for seed in 1..40 {
            let mut s = Small::new(FullConfig::SOLO, seed);
            s.run(2);
            s.open(0, SESSIONS);
            assert!(s.until(200, |s| s.led("orders") && s.led(SESSIONS)));
            let link = s.dial(0);
            s.send(link, &[write(1, SESSIONS, &[&format!("{session:016x}")], session, 1)]);
            s.run(20);
            assert_eq!(s.codes(link), [(1, DONE)], "the lease");
            let waits = |s: &Small| {
                let hub = &s.w().servers[0].hub;
                let held = s.places(0, "orders").iter().all(|&t| s.forms(0, t).contains(&2));
                !hub.lapsing.is_empty() && !hub.carried.is_empty() && held
            };
            if s.until(1_800, waits) {
                s.late_hands(0, 200);
                return (s, link, session, seed);
            }
        }
        panic!("no seed of 40 stops between a lapse's phases");
    }

    fn of_group(p: &str) -> u16 {
        wire::slot::part_group(p.as_bytes())
    }

    /// Row 9, the two phases and a thread made between them. An attempt of
    /// the lapsing session waits at its group's thread while the lapse does,
    /// and is refused `lapsed` once it applied, never judged; a resource
    /// opened meanwhile holds it too (form 4, then form 7), and refuses the
    /// same. No thread is told it applied before each said it holds it. Red
    /// with the threads fed at form 2, and with form 4 naming no lapse that
    /// waits.
    #[test]
    fn row_9_a_lapse_is_held_by_every_thread_between_its_phases() {
        let (mut s, link, session, seed) = between_the_phases();
        s.open(0, "later");
        assert!(s.until(60, |s| s.led("later")));
        s.send(link, &[write(2, "orders", &[&part(0)], session, 1), write(3, "later", &[&part(1)], session, 1)]);
        s.run(20);
        assert!(!s.w().servers[0].hub.lapsing.is_empty(), "still between the phases");
        assert_eq!(s.codes(link), [], "both attempts wait");
        assert!(s.until(300, |s| s.w().servers[0].hub.lapsing.is_empty()));
        s.run(60);
        let mut said = s.codes(link);
        said.sort_unstable();
        assert_eq!(said, [(2, LAPSED), (3, LAPSED)]);
        assert_eq!(form_4(&s, "later"), vec![(vec![], vec![session]); 2]);
        assert_eq!(lined(&s, Setting::Group, seed).as_ref(), Ok(&s.given), "the open's lists, from its threads");
        for t in s.places(0, "later") {
            assert!(s.forms(0, t).contains(&7), "form 7 on thread {t}: {:?}", s.forms(0, t));
        }
        // The sender applied it only once each thread held it: its form 3
        // comes after every other thread's form 2.
        let sender = s.places(0, SESSIONS)[0];
        assert!(s.forms(0, sender).contains(&3));
    }

    /// Row 9, the close: `#sessions` closed between the phases never applies
    /// the lapse in this life, so every thread lets go (form 7 with 0) and
    /// the attempt that waited is judged as any other. Red with no form 7 at
    /// the close.
    #[test]
    fn row_9_a_close_of_the_sessions_lets_the_held_attempts_go() {
        let (mut s, link, session, _) = between_the_phases();
        s.send(link, &[write(2, "orders", &[&part(0)], session, 1)]);
        s.run(10);
        assert_eq!(s.codes(link), [], "it waits");
        let number = s.number(0, SESSIONS).expect("open");
        let _ = s.line(0, &Event::Close { resource: number });
        assert!(s.until(300, |s| !s.w().servers[0].hub.busy()));
        s.run(30);
        assert_eq!(s.codes(link), [(2, DONE)], "judged as any other");
        s.send(link, &[write(3, "orders", &[&part(0)], session, 2)]);
        s.run(30);
        assert_eq!(s.codes(link), [(3, DONE)], "and the session goes on");
        let never = |t| {
            s.events(0, t, |e| match e {
                Event::Hand(Hand::Applied { applied, .. }) => Some(applied),
                _ => None,
            })
        };
        for t in s.places(0, "orders") {
            assert_eq!(never(t), [false], "form 7 with 0 on thread {t}");
        }
    }

    /// Row 10: a resource's kind 10 waits for both groups' halves and comes
    /// once, and a call its group 1 took meanwhile comes up after it. Here
    /// group 1's thread leads, has the call and is gathered (a write's
    /// notice wakes the main thread) while its half (form 5) is still on
    /// its way. Red with no form 8, which leaves the call for good, and with
    /// a call handed up at once.
    #[test]
    fn row_10_a_resource_opens_once_with_both_halves_and_no_call_before_it() {
        let half = |c: &Carried, of: u64| matches!(hand(&c.body), Hand::Half { resource, .. } if resource == of);
        let found = (1..40).find_map(|seed| {
            let mut s = Small::new(FullConfig::SOLO, seed);
            assert!(s.until(200, |s| s.led("orders")));
            let link = s.dial(0);
            let number = s.open(0, "later");
            let waits = |s: &Small| s.w().servers[0].hub.carried.values().any(|c| half(c, number));
            s.until(60, waits).then_some((s, link, number))
        });
        let (mut s, link, number) = found.expect("a seed whose form 5 is a tick late");
        s.late_hands(0, 120);
        s.took.clear();
        assert!(s.until(60, |s| s.knows(0, "later", 1).is_some()), "group 1 leads");
        s.send(link, &[call(1, "later", &part(1), 5), write(2, "later", &[&part(1)], 6, 1)]);
        s.run(30);
        assert_eq!(s.codes(link), [(2, DONE)], "the call runs");
        let thread = u64::from(s.places(0, "later")[1]);
        assert!(s.took.iter().any(|t| t.threads.contains(&thread)), "group 1's thread is gathered");
        let kinds = |s: &Small| -> Vec<u8> {
            s.took.iter().flat_map(|t| &t.items).map(|i| i.0).filter(|k| [2, 10].contains(k)).collect()
        };
        assert_eq!(kinds(&s), [], "neither, with one half");
        s.run(150);
        assert_eq!(kinds(&s), [10, 2], "one kind 10, then the call");
        let opened = s.took.iter().flat_map(|t| &t.items).find(|i| i.0 == 10).expect("kind 10");
        assert_eq!(wire::num::Reader::new(&opened.1).varint(), Ok(number));
    }

    /// The kind 12 items a server's takes gave: each point, and whether it
    /// ended first.
    fn points(s: &Small, server: u32) -> Vec<(u64, u8)> {
        let items = s.took.iter().filter(|t| t.server == server).flat_map(|t| &t.items).filter(|i| i.0 == 12);
        items.map(|i| wire::num::Reader::new(&i.1)).map(|mut r| (r.varint().unwrap(), r.u8().unwrap())).collect()
    }

    /// Row 11: a fresh point is reached only when both groups' halves are:
    /// asked while one group's leader is dead and the other's is not, it
    /// ends 1, once; asked once both lead, 0. Both ways round, so neither
    /// group's half speaks for the point. Red with the home thread's own
    /// half taken for the whole.
    #[test]
    fn row_11_a_fresh_point_is_reached_only_when_both_halves_are() {
        for dead in 0..2u16 {
            let mut s = (1..60)
                .find_map(|seed| {
                    let mut s = Small::new(FullConfig::BASE, seed);
                    (s.until(200, |s| s.led("orders")) && s.leader("orders", 0) != s.leader("orders", 1)).then_some(s)
                })
                .expect("a seed where the groups have two leaders");
            let (gone, stays) = (s.leader("orders", dead).unwrap(), s.leader("orders", 1 - dead).unwrap());
            let at = 3 - gone - stays;
            let number = s.number(at, "orders").expect("open");
            assert_eq!(s.line(at, &Event::Fresh { resource: number }).0, 1);
            s.run(20);
            assert_eq!(points(&s, at), [(1, 0)], "both groups lead");
            assert!(s.e.crash_now(gone, u32::MAX));
            let half = |s: &Small| s.knows(at, "orders", dead).is_none() && s.knows(at, "orders", 1 - dead).is_some();
            assert!(s.until(100, half), "group {dead} knows no leader, the other does");
            assert_eq!(s.line(at, &Event::Fresh { resource: number }).0, 2);
            s.run(60);
            assert_eq!(points(&s, at), [(1, 0), (2, 1)], "one half ended first");
            assert!(s.until(400, |s| s.led("orders")));
            assert_eq!(s.line(at, &Event::Fresh { resource: number }).0, 3);
            s.run(20);
            assert_eq!(points(&s, at), [(1, 0), (2, 1), (3, 0)]);
        }
    }

    /// Row 11: a row made and removed in one entry of group 1 owes no take,
    /// and a fresh point asked after it is reached with that thread never
    /// gathered (SURFACE 5.15). Red with the monitor taking it for a miss.
    #[test]
    fn row_11_a_fresh_point_after_a_row_made_and_removed_waits_for_no_take() {
        let mut s = Small::new(FullConfig::SOLO, 1);
        assert!(s.until(200, |s| s.led("orders")));
        let (link, number, thread) = (s.dial(0), s.number(0, "orders").unwrap(), s.places(0, "orders")[1]);
        let mut gone = Vec::new();
        let at = begin_ask(&mut gone, &head(2, AskKind::Write, "orders", 6, 1, NO_PATH));
        put_ask_write(&mut gone, Type::Remove, &[Step::Text(&part(1))], &[], None, None, Guard::None);
        frame::end_message(&mut gone, at, 0).expect("an ASK ends");
        s.took.clear();
        s.send(link, &[write(1, "orders", &[&part(1)], 5, 1), gone]);
        s.run(30);
        assert_eq!(s.line(0, &Event::Fresh { resource: number }).0, 1);
        s.run(20);
        assert_eq!((s.codes(link), points(&s, 0)), (vec![(1, DONE), (2, DONE)], vec![(1, 0)]), "reached");
        assert!(s.took.iter().all(|t| !t.threads.contains(&u64::from(thread))), "group 1's thread not gathered");
    }

    /// `solo` with `orders` led and listened to, its main thread woken and
    /// not yet at its take while each group applies a client's write and an
    /// own ask: what one gather of two threads holds, and no second wake
    /// before the take. With the client's link.
    fn two_threads_full() -> (Small, u32) {
        let mut s = Small::new(FullConfig::SOLO, 1);
        assert!(s.until(200, |s| s.led("orders")));
        let number = s.number(0, "orders").expect("open");
        let _ = s.line(0, &Event::Listen { resource: number, on: true, fields: &[0] });
        let link = s.dial(0);
        s.run(5);
        s.e.world_mut().servers[0].hub.taken = false;
        (s.took, s.turned) = (Vec::new(), Vec::new());
        let mut own = Vec::new();
        for g in 0..2u16 {
            own.extend_from_slice(&0u32.to_le_bytes());
            own.extend_from_slice(&write(u64::from(g) + 1, "orders", &[&part(g), "own"], 7 + u64::from(g), 1));
        }
        let _ = s.line(0, &Event::HandIn(&own));
        s.send(link, &[write(1, "orders", &[&part(0)], 5, 1), write(2, "orders", &[&part(1)], 6, 1)]);
        s.run(30);
        assert_eq!(s.codes(link), [(1, DONE), (2, DONE)]);
        assert_eq!(s.turned, [], "one wake until a take");
        assert_eq!(s.w().servers[0].hub.woken, [1, 2].into(), "both threads woke");
        (s, link)
    }

    /// Row 12: the items of two threads come up as one list, in pick 16's
    /// order, a resource's two groups' notices side by side; a take into a
    /// small room gives the same items, kind 13 at its end while more wait;
    /// and only the take that finds the list empty gathers. Red with the
    /// threads' items laid end to end.
    #[test]
    fn row_12_a_take_across_threads_is_one_list_in_any_room() {
        let gathered = |room: u64| {
            let (mut s, _) = two_threads_full();
            while s.take(0, room) {}
            s.took
        };
        let items = |took: &[Took]| -> Vec<(u8, Vec<u8>)> {
            took.iter().flat_map(|t| t.items.clone()).filter(|i| i.0 != 13).collect()
        };
        let threads = |took: &[Took]| -> Vec<Vec<u64>> { took.iter().map(|t| t.threads.clone()).collect() };
        let one = gathered(ROOM);
        let whole = items(&one);
        assert_eq!(threads(&one), [[1, 2]], "a wide room takes once");
        let kinds: Vec<u8> = whole.iter().map(|i| i.0).collect();
        assert_eq!(kinds, [8, 8, 9, 9], "the two groups' notices side by side, then the own asks' answers");
        let largest = whole.iter().map(|i| len64(&i.1)).max().expect("items");
        let cut = gathered(largest + 10);
        assert_eq!(items(&cut), whole, "the same items in any room");
        let takes = threads(&cut);
        assert!(takes.len() > 1, "{takes:?}");
        assert_eq!(takes[0], [1, 2], "the first take gathers both threads");
        assert!(takes[1..].iter().all(Vec::is_empty), "and no other: {takes:?}");
    }

    /// Row 17: a thread that wakes while the main thread hands out an
    /// earlier gather is gathered by a turn of its own. The main thread
    /// takes part of the list; a thread commits and wakes it, and that turn
    /// finds the rest of the list and gathers nothing; so at its take's end
    /// the woken set is not empty, and the main thread is woken again. Red
    /// with a wake only when the woken set goes from empty to not empty.
    #[test]
    fn row_17_a_thread_that_wakes_while_a_turn_hands_out_the_list_is_gathered_next() {
        let (mut s, link) = two_threads_full();
        s.turns = Turns::Once(ROOM);
        assert!(s.take(0, 64), "a part of the list");
        s.send(link, &[write(3, "orders", &[&part(1)], 6, 2)]);
        s.run(30);
        assert_eq!(s.codes(link), [(3, DONE)]);
        // Each thread made its take ahead at its first wake, so the client's
        // write it applied after waits for a take of its own: both threads
        // woke again while the turn handed out the list (spec/ROWSTORE.md
        // part 2).
        let threads: Vec<&[u64]> = s.took.iter().map(|t| &t.threads[..]).collect();
        assert_eq!(threads, [&[1, 2][..], &[], &[1, 2], &[2]], "the list, its rest, then the threads that woke");
        assert_eq!(s.turned.len(), 3, "a turn a wake");
        assert_eq!(s.took[3].items.iter().map(|i| i.0).collect::<Vec<_>>(), [7]);
    }

    /// The line view of a life of several threads gives what each line call
    /// gave its main thread, as the world's line gave it (spec/SHELL.md
    /// 2.15): a resource's notices told in parts, reads that both threads
    /// answer, and the end of a root call whose link the front itself
    /// closed. Red with a gather's cuts, a read's bytes or the front's own
    /// closes left out of a replay.
    #[test]
    fn a_line_view_gives_what_the_main_thread_was_given() {
        let (mut s, _) = two_threads_full();
        while s.take(0, ROOM) {}
        let number = s.number(0, "orders").expect("open");
        // Eight writes a group before the next take, whose notices no take of this room holds.
        s.turns = Turns::Once(48);
        s.e.world_mut().servers[0].hub.taken = false;
        let link = s.dial(0);
        for n in 0..16u64 {
            let (key, g) = (format!("r{n}"), u16::from(n % 2 == 1));
            s.send(link, &[write(n + 1, "orders", &[&part(g), &key], 20 + u64::from(g), n / 2 + 1)]);
        }
        s.run(30);
        s.took.clear();
        while s.take(0, 48) {}
        let notices = s.took.iter().flat_map(|t| &t.items).filter(|i| i.0 == 7).count();
        assert!(notices > 2, "the two groups' notices in {notices} items");
        s.turns = Turns::Whole;
        // Forms 4 and 3 (SHAPES 10.1 call 6): the count, and a pass in rooms of two sizes.
        for (form, operands, room) in [(4, &[][..], 9), (3, &[0, 0][..], 64), (3, &[0, 0][..], 4_096)] {
            let (n, bytes) = s.line(0, &Event::Read { resource: number, room, form, operands });
            assert!(n > 0 && n == len64(&bytes), "form {form} in a room of {room}");
        }
        // A root call, up; then a frame that does not read, for which the front closes the link; then the call's end.
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head(40, AskKind::Call, "orders", 30, 0, NO_PATH));
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(7));
        put_call(&mut m, "m", &v);
        frame::end_message(&mut m, at, 0).expect("an ASK ends");
        s.took.clear();
        s.send(link, &[m]);
        s.run(5);
        let up = s.took.iter().flat_map(|t| &t.items).find(|i| i.0 == 2).expect("the root call is up").1.clone();
        let on = u32::from_le_bytes(up[..4].try_into().expect("its link"));
        let (me, mut bad) = (s.me, sealed(&[hint(41, "orders")]));
        *bad.last_mut().expect("a frame") ^= 1;
        s.e.act(|w, out| w.client_send(me, link, &bad, out));
        s.run(3);
        assert_eq!(s.downs, [link], "the link closed");
        let mut undefined = Vec::new();
        put_value(&mut undefined, &Value::Undefined);
        let (mut hand, mut entry) = (Vec::new(), alloc::vec![0u8; 6]);
        wire::hand::put_hand_in(
            &mut hand,
            &wire::hand::Head::of_no_group(on, 40),
            wire::hand::Outcome::Ended(&undefined),
            0,
        );
        entry.extend_from_slice(&len32(&hand).to_le_bytes());
        entry.extend_from_slice(&hand);
        let _ = s.line(0, &Event::HandIn(&entry));
        s.run(5);

        assert_eq!(lined(&s, Setting::Group, 1), Ok(s.given));
    }

    /// What server 0's life gave its main thread, call by call, by the
    /// replay of its line: a world of `setting` begun from `seed`.
    fn lined(s: &Small, setting: Setting, seed: u64) -> Result<Vec<Given>, String> {
        let (w, cfg) = (s.w(), *s.w().config());
        let dials = cfg.dials(setting);
        let (names, ping_ms) = (cfg.names(), cfg.ping_ms);
        let o = crate::replay::Opts { names, seed, server: 0, every: 1, dials, plant: None, setting, ping_ms };
        let (mut at, mut view) = ([0; 4], Vec::new());
        crate::replay_hub::replay_views(
            &o,
            1,
            (&w.trace(0)[0], w.ids(0)[0]),
            w.journal(0).bytes(),
            &mut at,
            None,
            &mut view,
        )?;
        let mut r = wire::num::Reader::new(&view);
        let mut seen: Vec<Given> = Vec::new();
        while !r.is_done() {
            let (kind, _, line) = (r.u8().unwrap(), r.u32().unwrap(), r.u64().unwrap());
            let filled = matches!(kind, tape::kind::TAKE | tape::kind::READ);
            seen.push((0, kind, line, r.take(if filled { line } else { 0 }).unwrap().to_vec()));
        }
        Ok(seen)
    }

    /// Form 4's lists on each thread of the newest open of `name`: one that
    /// lapsed, or one whose lapse waits.
    fn form_4(s: &Small, name: &str) -> Vec<(Vec<u64>, Vec<u64>)> {
        let told = |t: u32| {
            let all = s.events(0, t, |e| match e {
                Event::Hand(Hand::Open { .. }) => Some(None),
                Event::Hand(Hand::Lapses { lapsed, waiting }) => {
                    Some(Some((sessions(lapsed).collect(), sessions(waiting).collect())))
                }
                _ => None,
            });
            all.last().cloned().expect("an open")
        };
        s.places(0, name).into_iter().filter_map(told).collect()
    }

    /// An open after a session has lapsed tells its threads so (form 4),
    /// and the line's replay reads those lists from the threads that open
    /// alone: here `orders` opens again after the lapse, and its two
    /// threads, idle since its close, come before those of `other`, which
    /// opened again before it. Where every thread holds an open group no
    /// thread is told. Red with the lists of the first thread whose next
    /// part is any open, and with none.
    #[test]
    fn an_open_after_a_lapse_replays_with_its_own_lists() {
        let session = (1u64..).find(|s| of_group(&format!("{s:016x}")) == 0).expect("a session of group 0");
        for (setting, told) in [(Setting::Group, 2), (Setting::Shared(6), 2), (Setting::Shared(2), 0)] {
            let mut s = Small::under(setting, FullConfig::SOLO, 1);
            s.run(2);
            for name in [SESSIONS, "other"] {
                s.open(0, name);
            }
            assert!(s.until(200, |s| [SESSIONS, "orders", "other"].iter().all(|n| s.led(n))));
            let link = s.dial(0);
            s.send(link, &[write(1, SESSIONS, &[&format!("{session:016x}")], session, 1)]);
            s.run(20);
            assert_eq!(s.codes(link), [(1, DONE)], "the lease");
            for name in ["orders", "other"] {
                let resource = s.number(0, name).expect("open");
                let _ = s.line(0, &Event::Close { resource });
            }
            s.placed(0, "other");
            assert_eq!(form_4(&s, "other"), vec![(vec![], vec![]); told], "{setting:?}: before the lapse");
            assert!(s.until(1_800, |s| s.w().servers[0].hub.lapsed.contains(&session)), "{setting:?}: it lapses");
            s.placed(0, "orders");
            assert_eq!(form_4(&s, "orders"), vec![(vec![session], vec![]); told], "{setting:?}: after it");
            // A name whose place hangs on what the closes freed
            // (spec/SHELL.md 2.15), and a read of every thread's health.
            let resource = s.number(0, "other").expect("open");
            let _ = s.line(0, &Event::Close { resource });
            s.open(0, "later");
            assert!(s.line(0, &Event::Health { room: ROOM }).0 > 0);
            // A line view holds no call 4, whose answer has the journal's mark; its parts are held all the same.
            s.given.pop();
            s.run(30);
            assert_eq!(lined(&s, setting, 1).as_ref(), Ok(&s.given), "{setting:?}");
        }
    }

    /// `two_threads_full` with a local reader of group 1 in log mode that
    /// the main thread ends after its thread applied a batch and before the
    /// gather that gives it.
    fn ended_with_a_batch_applied() -> Small {
        let (mut s, link) = two_threads_full();
        // Every take made ahead taken, the later ones too, and the turn of
        // their last wake run.
        while s.take(0, ROOM) || !s.w().servers[0].hub.woken.is_empty() {}
        s.run(5);
        s.e.world_mut().servers[0].hub.taken = false;
        let (mut m, mut end, id) = (Vec::new(), Vec::new(), s.w().id("orders"));
        wire::flow::put_sub(&mut m, 1, &id, wire::flow::WHOLE, wire::flow::LOG, 1, &[], None).expect("a SUB writes");
        wire::flow::put_end(&mut end, 1, wire::code::END, None, None).expect("an END writes");
        let _ = s.line(0, &Event::Sub { link: 0, message: &m });
        s.send(link, &[write(3, "orders", &[&part(1)], 6, 2)]);
        s.run(30);
        assert_eq!(s.codes(link), [(3, DONE)]);
        let _ = s.line(0, &Event::Sub { link: 0, message: &end });
        s.took.clear();
        s
    }

    /// A thread applies after its gather, so a batch it applied before the
    /// main thread ended its reader comes up after that end, and the `flow`
    /// monitor lets it. Red with every batch of an ended reader refused.
    #[test]
    fn a_batch_applied_before_its_reader_s_end_comes_after_it() {
        let mut s = ended_with_a_batch_applied();
        let _ = s.take(0, ROOM);
        let kinds: Vec<u8> = s.took[0].items.iter().map(|i| i.0).collect();
        assert!(kinds.contains(&1), "{kinds:?}");
    }

    /// And one past what its copy had applied at the end is red.
    #[test]
    #[should_panic(expected = "monitor: flow: server 0 gave the batch at index")]
    fn a_batch_past_its_reader_s_end_is_red() {
        let mut s = ended_with_a_batch_applied();
        s.e.world_mut().left.get_mut(&(0, 1)).expect("an ended reader").1 = 1;
        let _ = s.take(0, ROOM);
    }

    /// Row 18: a sub number used again for the resource's other group. The
    /// frame waits while the old sub's thread, not told yet, still sends of
    /// it; then the old sub ends with no `END`, and all that follows is the
    /// new sub's. Red with the `SUB` handed on at once.
    #[test]
    fn row_18_a_sub_number_used_again_ends_the_old_sub_first() {
        let (mut s, link, other) = used_again(&[]);
        s.late_hands(0, 60);
        s.send(other, &[write(1, "orders", &[&part(0)], 5, 1)]);
        s.run(30);
        assert_eq!(s.verbs(link), [frame::DELTA], "the old sub goes on");
        s.run(40);
        assert_eq!(s.verbs(link), [frame::SNAP], "the new sub's picture, and no `END`");
        s.send(other, &[write(2, "orders", &[&part(0)], 5, 2), write(3, "orders", &[&part(1)], 6, 1)]);
        s.run(30);
        assert_eq!(s.verbs(link), [frame::DELTA], "group 1's write alone");
    }

    /// Sub 1 of group `g` of `orders`, of id `id`, whole, in state mode.
    fn sub(id: [u8; 16], g: u16) -> Vec<u8> {
        let mut m = Vec::new();
        wire::flow::put_sub(&mut m, 1, &id, wire::flow::WHOLE, wire::flow::STATE, g, &[], None).expect("a SUB writes");
        m
    }

    /// A small world whose client used sub number 1 again, for the other
    /// group, on the first link given back, with the frame `behind` right
    /// after it if it holds anything; form 9 is on its way. The first seed
    /// whose draws make it a tick late. The second link is another client's.
    fn used_again(behind: &[Vec<u8>]) -> (Small, u32, u32) {
        let found = (1..40).find_map(|seed| {
            let mut s = Small::new(FullConfig::SOLO, seed);
            assert!(s.until(200, |s| s.led("orders")));
            let (link, other) = (s.dial(0), s.dial(0));
            let id = s.w().id("orders");
            s.send(link, &[sub(id, 0)]);
            s.run(5);
            assert_eq!(s.verbs(link), [frame::SNAP]);
            s.send(link, &[sub(id, 1)]);
            if !behind.is_empty() {
                s.send(link, behind);
            }
            let told =
                |s: &Small| s.w().servers[0].hub.carried.values().any(|c| hand(&c.body).form() == 9 && c.from == IO);
            s.until(4, told).then_some((s, link, other))
        });
        found.expect("a seed whose form 9 is a tick late")
    }

    /// Row 18, what comes behind: a hint and an `END` of the new sub, in a
    /// frame right after its `SUB`, wait with it and then go in their order.
    /// Red with a frame behind one that waits dropped, whose hint has no
    /// answer, and with it routed at once, whose `END` finds no sub, so the
    /// new one lives on.
    #[test]
    fn row_18_what_comes_behind_a_sub_that_waits_goes_after_it() {
        let mut end = Vec::new();
        wire::flow::put_end(&mut end, 1, wire::code::END, None, None).expect("an END writes");
        let (mut s, link, other) = used_again(&[hint(9, "orders"), end]);
        s.late_hands(0, 60);
        s.run(30);
        let _ = s.verbs(link);
        let waiting = &s.w().servers[0].hub.waiting;
        assert_eq!(waiting.values().map(|w| w.behind.len()).collect::<Vec<_>>(), [1], "the link is not read past it");
        s.run(40);
        assert_eq!(s.said(link).iter().map(|a| a.0).collect::<Vec<_>>(), [9], "the hint, answered once");
        s.send(other, &[write(1, "orders", &[&part(0)], 5, 1), write(2, "orders", &[&part(1)], 6, 1)]);
        s.run(30);
        assert_eq!(s.verbs(link), [], "both subs are gone");
    }

    /// Row 18, back to back: two `SUB`s of one number, for the resource's
    /// two groups, each in a frame of its own, read by the link before the
    /// first one's thread steps it. The old thread drops the old sub all the
    /// same, since form 9 goes behind the link's frames (spec/SHELL.md
    /// 2.15). Red with form 9 on the returns, which are read first: it finds
    /// no sub, and both live on.
    #[test]
    fn row_18_a_sub_number_used_twice_back_to_back_leaves_one() {
        for seed in 1..20 {
            let mut s = Small::new(FullConfig::SOLO, seed);
            assert!(s.until(200, |s| s.led("orders")));
            let (link, other) = (s.dial(0), s.dial(0));
            let own = *s.w().servers[0].hub.hellos.keys().next().expect("the client's link");
            s.e.act(|w, out| {
                let id = w.id("orders");
                w.hear_frame(0, own, sealed(&[sub(id, 0)]), out);
                w.hear_frame(0, own, sealed(&[sub(id, 1)]), out);
            });
            s.run(20);
            let _ = s.verbs(link);
            s.send(other, &[write(1, "orders", &[&part(0)], 5, 1)]);
            s.run(30);
            assert_eq!(s.verbs(link), [], "seed {seed}: a write to group 0 reaches no sub");
            s.send(other, &[write(2, "orders", &[&part(1)], 6, 1)]);
            s.run(30);
            assert_eq!(s.verbs(link), [frame::DELTA], "seed {seed}: the new sub is group 1's");
        }
    }
}
