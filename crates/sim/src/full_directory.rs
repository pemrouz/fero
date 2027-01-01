//! The world's soft directory (spec/HEAL.md 5.1, `directory` and
//! `dirhost`; 2.13): the directory host, a service of the machine that
//! binds the world's `rendezvous` address, run by the `directory` crate's
//! own [`Directory`] and [`Takeover`]; each server's link there; the life's
//! `extra`; and clause (3) of the `directory` monitor.
//!
//! A link to the host is a loopback one, so it rides no link of the fake
//! network: the chaos neither loses nor cuts it, and its bytes reach the
//! far end within the step that sends them (5.1's picks). Node numbers it
//! with its `DIRECTORY` bit, below its other links' numbers.
//!
//! As `io`'s host (`dirhost.rs`): each server tries to bind the address at
//! its life's start, and binds when no machine hosts. Each time its link
//! there ends or its dial there fails while no try waits, it tries again
//! after the crate's drawn wait; a link there that comes up starts the
//! waits again. A server dials at its life's start and again 100 ticks
//! after its link ends or its dial fails, as no machine hosts. A crash of
//! the host's machine ends its table and every link to it. The table beats
//! each `ping.ms` while it has a link.
//!
//! A client dials the host at [`RENDEZVOUS`], a loopback link too: its
//! dial fails at once while no machine hosts; else it is up at once, the
//! directory's `HELLO` its first frame, and each `LISTING` reaches it in the
//! step that made it. A crash of the host's machine ends it.
//!
//! In `directory`, until the chaos ends, each host's table lists first,
//! for each resource a client asks, a stale entry of another id at
//! [`STALE`], no machine's address, on a link of the host's own; a client's
//! dial there is up at once, a member's `HELLO` its first frame, and each
//! check on it is answered `wrong-cluster` (5.1).
//!
//! (3), read at the seed's end, once calm: the host's table holds, for
//! each resource, one entry for each live machine that holds it, at that
//! machine's address, and no other (`soft-directory.1`, `.3`, `.4`, `.5`).
//! The calm waits for each live server's take-over try and, while a
//! machine hosts, for its link there ([`FullWorld::directory_unsettled`]).

use crate::exec::Out;
use crate::full::{ClientEvent, FullWorld, Msg, ADDRESSES, PROJECT};
use crate::full_machines::Changes;
use crate::full_threads::Heard;
use crate::num::{ix, len64};
use crate::rng::{mix, Rng};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use directory::{Directory, Effect, Effects, Input, Named, Takeover};
use kernel::{name_hash, DIRECTORY};
use wire::answer::{put_answer, Answer};
use wire::code::WRONG_CLUSTER;
use wire::frame;
use wire::link::{put_hello, Hello, Role};
use wire::link_heal::{self, Link};

/// The resource each life of a directory world opens beside its
/// configuration's, which no client asks (5.1).
pub const EXTRA: &str = "extra";

/// The world's `rendezvous` address, the client's default (spec/HEAL.md
/// 2.13): a client's dial there is a link to the host.
pub const RENDEZVOUS: &[u8] = b"127.0.0.1:3376";

/// The address of `directory`'s stale entries, no machine's (5.1).
pub const STALE: &str = "s9";

/// How the end's clause (3) starts each red.
const RED: &str = "monitor: directory: (3) at the end";

/// How long after its link ends, or its dial fails, a server dials the
/// host again, in ticks (5.1's pick).
const REDIAL_TICKS: u32 = 100;

/// Where a seed's directory draws come from: `mix(seed ^ DRAWS ^ ...)`, a
/// stream of its own, so no other configuration draws otherwise.
const DRAWS: u64 = 0x6469_7265_6374_6f72;

/// The world's directory: its host, if a machine hosts, and each server's
/// side of it.
#[derive(Debug, Default)]
pub(crate) struct Dirs {
    host: Option<Host>,
    sides: Vec<Side>,
    /// Listings the host sent, each to a server's Node link, to be heard
    /// at the server's next tick or frame.
    owed: Vec<(u32, u32, Vec<u8>)>,
    /// Each client's link to the host, by the client and its link: the
    /// host's number, and whether its `HELLO` came.
    clients: BTreeMap<(u32, u32), (u32, bool)>,
    /// The host's link of the stale entries, while it lists them.
    stale: Option<u32>,
    /// Each client's link to [`STALE`], by the client and its link.
    stale_links: BTreeSet<(u32, u32)>,
}

/// The far end of one of the host's links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Caller {
    /// A server's, by its Node's link number.
    Server(u32, u32),
    /// A client's, by its own link number.
    Client(u32, u32),
    /// The stale entries' own.
    Stale,
}

/// The host: its machine, its table, and its links.
#[derive(Debug)]
struct Host {
    machine: u32,
    dir: Directory,
    fx: Effects,
    /// Each link, by the host's number: its caller.
    links: BTreeMap<u32, Caller>,
    next: u32,
    /// The tick of its next beat.
    beat: u32,
}

/// One server life's side: its take-over, its next try and dial, its link
/// there, and when its `extra` closes.
#[derive(Debug, Default)]
struct Side {
    takeover: Option<Takeover>,
    try_at: Option<u32>,
    dial_at: Option<u32>,
    /// Node's number of the link, and the host's.
    link: Option<(u32, u32)>,
    extra: Option<u32>,
}

impl FullWorld {
    /// Whether this configuration runs a directory.
    pub(crate) fn directs(&self) -> bool {
        matches!(self.cfg.changes, Changes::Directory | Changes::DirHost)
    }

    /// A seed's start: no host, and no side yet.
    pub(crate) fn directory_reset(&mut self) {
        self.dirs = Dirs::default();
        self.dirs.sides.resize_with(ix(self.cfg.servers), Side::default);
    }

    /// A server's life starts at `now`: it tries to bind and dials at
    /// once, before its app opens anything, and draws its `extra`'s close.
    pub(crate) fn directory_life(&mut self, server: u32, now: u32) {
        if !self.directs() {
            return;
        }
        let life = u64::from(self.servers[ix(server)].life);
        let mut rng = Rng::new(mix(self.seed ^ DRAWS ^ (u64::from(server) << 32) ^ life));
        let side = &mut self.dirs.sides[ix(server)];
        *side = Side {
            takeover: Some(Takeover::new(rng.next_u64())),
            try_at: Some(now),
            dial_at: Some(now),
            link: None,
            extra: Some(now + 20 + rng.below(100)),
        };
        self.directory_due(server, now);
    }

    /// The machine a planned kill takes: on `dirhost`, the host's while one
    /// hosts (spec/HEAL.md 5.1), else the one planned.
    #[must_use]
    pub fn directory_kill(&self, planned: u32) -> u32 {
        match &self.dirs.host {
            Some(h) if self.cfg.changes == Changes::DirHost => h.machine,
            _ => planned,
        }
    }

    /// The tick at which this life of `server` closes `extra`, in a
    /// directory world.
    #[must_use]
    pub fn extra_close(&self, server: u32) -> Option<u32> {
        self.dirs.sides.get(ix(server)).and_then(|s| s.extra)
    }

    /// Whether a wake of `server`'s main thread is owed, which a close of
    /// `extra` waits out (spec/HEAL.md 5.1): a close after a take that left
    /// one would drop the items it woke for, and the next turn's take would
    /// give nothing (`main-wake.1`).
    #[must_use]
    pub fn wake_owed(&self, server: u32) -> bool {
        let s = &self.servers[ix(server)];
        s.woke || !s.hub.woken.is_empty()
    }

    /// At a server's tick: the listings owed it, its try and its dial when
    /// due, and the host's beat on its machine.
    pub(crate) fn directory_tick(&mut self, server: u32, now: u32, out: &mut Out<'_, Msg>) {
        if !self.directs() {
            return;
        }
        self.directory_owed(out);
        if now >= self.cfg.chaos.ticks {
            if let Some(hl) = self.dirs.stale.take() {
                self.host_end(hl, now);
            }
        }
        self.directory_due(server, now);
        // The beat is `ping.ms`, as `io`'s (spec/HEAL.md 2.13).
        let ping = self.cfg.ping_ms.unwrap_or(kernel::Dials::default().ping_ms);
        let every = u32::try_from(ping).unwrap_or(u32::MAX).max(1);
        let Some(h) = self.dirs.host.as_mut().filter(|h| h.machine == server) else { return };
        if h.links.is_empty() {
            h.beat = now + every;
        } else if h.beat <= now {
            // A late beat is stepped once, not once for each it missed.
            h.beat = if h.beat + every > now { h.beat + every } else { now + every };
            self.host_step(Input::Tick, now);
        }
    }

    /// A server's try and dial, when due.
    fn directory_due(&mut self, server: u32, now: u32) {
        let side = &mut self.dirs.sides[ix(server)];
        if side.try_at.is_some_and(|t| t <= now) {
            side.try_at = None;
            if self.dirs.host.is_none() {
                let seed = mix(self.seed ^ DRAWS ^ u64::from(now));
                let host = Host {
                    machine: server,
                    dir: Directory::new(seed),
                    fx: Effects::new(),
                    links: BTreeMap::new(),
                    next: 1,
                    beat: now,
                };
                self.dirs.host = Some(host);
                self.stale_up(now);
            }
        }
        if self.dirs.sides[ix(server)].dial_at.is_some_and(|t| t <= now) {
            self.directory_dial(server, now);
        }
    }

    /// In `directory`, until the chaos ends, a new host's table takes, on a
    /// link of its own, an entry at [`STALE`] for each resource a client
    /// asks, its id made in another project.
    fn stale_up(&mut self, now: u32) {
        if self.cfg.changes != Changes::Directory || now >= self.cfg.chaos.ticks {
            return;
        }
        let Some(h) = self.dirs.host.as_mut() else { return };
        let hl = h.next;
        h.next += 1;
        h.links.insert(hl, Caller::Stale);
        self.dirs.stale = Some(hl);
        self.host_step(Input::Up { link: hl, project: PROJECT }, now);
        let mut f = Vec::new();
        frame::begin(&mut f);
        for &name in self.cfg.resources {
            let entry = Link::AnnounceResource { name, id: name_hash(STALE, name), address: STALE };
            link_heal::put(&mut f, &entry).expect("a stale entry writes");
        }
        frame::seal(&mut f, frame::VERSION, &[]).expect("the stale entries seal");
        self.host_frame(hl, &f, now);
    }

    /// A server dials the host: with none, its dial fails; else its link is
    /// up at both ends, the caller's `HELLO` and the directory's crossing.
    fn directory_dial(&mut self, server: u32, now: u32) {
        self.dirs.sides[ix(server)].dial_at = None;
        if self.dirs.host.is_none() {
            return self.directory_failed(server, now);
        }
        let s = &mut self.servers[ix(server)];
        let nl = DIRECTORY | s.next_link;
        s.next_link += 1;
        let mut said = Vec::new();
        s.threads[0].node.hello(nl, &mut said);
        let h = self.dirs.host.as_mut().expect("a machine hosts");
        let hl = h.next;
        h.next += 1;
        h.links.insert(hl, Caller::Server(server, nl));
        let side = &mut self.dirs.sides[ix(server)];
        side.link = Some((nl, hl));
        if let Some(t) = side.takeover.as_mut() {
            t.up();
        }
        let f = self.host_hello_frame(hl);
        if !self.host_hello(hl, &said, now) {
            return;
        }
        let (hello, _) = crate::full::split_first(&f).expect("the directory's HELLO reads");
        if self.dirs.sides[ix(server)].link == Some((nl, hl)) {
            self.hear(server, nl, Heard::Up(hello));
        }
    }

    /// The directory's `HELLO` on the host's link `hl`, in a frame of its
    /// own, its nonce drawn from the seed, the machine and the link.
    fn host_hello_frame(&self, hl: u32) -> Vec<u8> {
        let machine = self.dirs.host.as_ref().map_or(0, |h| h.machine);
        let a = mix(self.seed ^ DRAWS ^ (u64::from(machine) << 32) ^ u64::from(hl));
        let mut nonce = [0; 16];
        nonce[..8].copy_from_slice(&a.to_le_bytes());
        nonce[8..].copy_from_slice(&mix(a).to_le_bytes());
        let mut f = Vec::new();
        frame::begin(&mut f);
        put_hello(&mut f, &Hello::directory(frame::VERSION, nonce)).expect("the directory's HELLO writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("the directory's HELLO seals");
        f
    }

    /// An event to client `client`, taken at its next step.
    fn client_event(&mut self, client: u32, e: ClientEvent) {
        self.clients[ix(client - self.cfg.servers)].inbox.push_back(e);
    }

    /// A client dials [`RENDEZVOUS`] as its link `link`: with no host its
    /// dial fails at once; else its link is up, the directory's `HELLO` its
    /// first frame. Gives whether the address is the rendezvous one.
    pub(crate) fn client_rendezvous(&mut self, client: u32, link: u32, address: &[u8]) -> bool {
        if self.cfg.changes == Changes::Directory && address == STALE.as_bytes() {
            self.stale_dial(client, link);
            return true;
        }
        if !self.directs() || address != RENDEZVOUS {
            return false;
        }
        let Some(h) = self.dirs.host.as_mut().filter(|_| !self.dirs.clients.contains_key(&(client, link))) else {
            self.client_event(client, ClientEvent::Down { link });
            return true;
        };
        let hl = h.next;
        h.next += 1;
        h.links.insert(hl, Caller::Client(client, link));
        self.dirs.clients.insert((client, link), (hl, false));
        let bytes = self.host_hello_frame(hl);
        self.client_event(client, ClientEvent::Up { link });
        self.client_event(client, ClientEvent::Frame { link, bytes });
        true
    }

    /// A client dials [`STALE`] as its link `link`: up at once, a member's
    /// `HELLO` of the world's project its first frame.
    fn stale_dial(&mut self, client: u32, link: u32) {
        if !self.dirs.stale_links.insert((client, link)) {
            return self.client_event(client, ClientEvent::Down { link });
        }
        let mut f = Vec::new();
        frame::begin(&mut f);
        let hello = Hello::member(PROJECT, frame::VERSION, [9; 16], [9; 16], [9; 16]);
        put_hello(&mut f, &hello).expect("a HELLO writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("a HELLO seals");
        self.client_event(client, ClientEvent::Up { link });
        self.client_event(client, ClientEvent::Frame { link, bytes: f });
    }

    /// A client's frame on its link to [`STALE`]: each ask in it answered
    /// `wrong-cluster`, in one frame; anything else passed over.
    fn stale_frame(&mut self, client: u32, link: u32, f: &[u8]) {
        let Ok(read) = frame::read(f, frame::CAP) else { return };
        let (mut out, mut keys) = (Vec::new(), wire::Keys::new());
        frame::begin(&mut out);
        let mut any = false;
        for m in read.messages().filter(|m| m.verb == frame::ASK) {
            let Ok(a) = wire::ask::ask(m.flags, m.body, &mut keys) else { continue };
            let said = Answer::of(a.ask, WRONG_CLUSTER);
            put_answer(&mut out, &said).expect("an ANSWER writes");
            any = true;
        }
        if any {
            frame::seal(&mut out, frame::VERSION, &[]).expect("the answers seal");
            self.client_event(client, ClientEvent::Frame { link, bytes: out });
        }
    }

    /// A client's frame on its link `link`: on a link to the host, the host
    /// takes it, its `HELLO` first; on one to [`STALE`], its asks are
    /// answered. Gives whether the link is one.
    pub(crate) fn client_rendezvous_frame(&mut self, client: u32, link: u32, f: &[u8]) -> bool {
        if self.dirs.stale_links.contains(&(client, link)) {
            self.stale_frame(client, link, f);
            return true;
        }
        let Some(&(hl, hello)) = self.dirs.clients.get(&(client, link)) else { return false };
        let now = self.now;
        if hello {
            self.host_frame(hl, f, now);
            return true;
        }
        // The client's first frame holds its `HELLO` and the lookups after it.
        if !self.host_hello(hl, f, now) {
            return true;
        }
        self.dirs.clients.insert((client, link), (hl, true));
        if let Some((_, Some(rest))) = crate::full::split_first(f) {
            self.host_frame(hl, &rest, now);
        }
        true
    }

    /// A client closed its link `link`: on a link to the host, the host's
    /// table drops it. Gives whether the link is one, or one to [`STALE`].
    pub(crate) fn client_rendezvous_close(&mut self, client: u32, link: u32) -> bool {
        if self.dirs.stale_links.remove(&(client, link)) {
            return true;
        }
        let Some((hl, _)) = self.dirs.clients.remove(&(client, link)) else { return false };
        let now = self.now;
        if self.dirs.host.as_mut().and_then(|h| h.links.remove(&hl)).is_some() {
            self.host_step(Input::Down { link: hl }, now);
        }
        true
    }

    /// The host ended the link to `caller`: a server's Node hears it down,
    /// a client is told it is down.
    fn caller_down(&mut self, caller: Caller, now: u32) {
        match caller {
            Caller::Server(server, nl) => self.directory_down(server, nl, now),
            Caller::Client(client, link) => {
                if self.dirs.clients.remove(&(client, link)).is_some() {
                    self.client_event(client, ClientEvent::Down { link });
                }
            }
            Caller::Stale => self.dirs.stale = None,
        }
    }

    /// A server's link to the host ended, or its dial failed: a try after
    /// the drawn wait unless one waits or it hosts, and a dial 100 ticks on.
    fn directory_failed(&mut self, server: u32, now: u32) {
        let hosts = self.dirs.host.as_ref().is_some_and(|h| h.machine == server);
        let side = &mut self.dirs.sides[ix(server)];
        side.link = None;
        if !hosts && side.try_at.is_none() {
            let wait = side.takeover.as_mut().and_then(Takeover::failed);
            side.try_at = wait.map(|ms| now + u32::try_from(ms).unwrap_or(u32::MAX));
        }
        side.dial_at = Some(now + REDIAL_TICKS);
    }

    /// A frame `thread` sent on a link of no end in the fake network: on
    /// its directory link `nl`, a loopback one (5.1), the host takes it
    /// while the link is up, and `Sent` counts it as any link's.
    pub(crate) fn directory_frame(&mut self, server: u32, thread: u32, nl: u32, f: &[u8], out: &mut Out<'_, Msg>) {
        let side = self.dirs.sides.get(ix(server));
        let Some((_, hl)) = side.and_then(|s| s.link).filter(|l| l.0 == nl) else { return };
        *self.servers[ix(server)].threads[ix(thread)].sent.entry(nl).or_insert(0) += len64(f);
        let now = out.now;
        self.host_frame(hl, f, now);
        self.directory_owed(out);
    }

    /// Node closed its directory link `nl`, `by` its thread: the host
    /// drops it, and the server's other threads hear it down.
    pub(crate) fn directory_closed(&mut self, server: u32, nl: u32, by: Option<u32>) {
        let side = self.dirs.sides.get(ix(server));
        let Some((_, hl)) = side.and_then(|s| s.link).filter(|l| l.0 == nl) else { return };
        let now = self.now;
        if let Some(h) = self.dirs.host.as_mut() {
            h.links.remove(&hl);
        }
        self.host_step(Input::Down { link: hl }, now);
        self.directory_failed(server, now);
        self.link_gone(server, nl, by);
    }

    /// A server crashed: the table goes with its host's machine, and every
    /// link to it ends; its own link to another host ends at once.
    pub(crate) fn directory_crash(&mut self, server: u32) {
        if !self.directs() {
            return;
        }
        let now = self.now;
        if self.dirs.host.as_ref().is_some_and(|h| h.machine == server) {
            let h = self.dirs.host.take().expect("a machine hosts");
            self.counters.host_ends += 1;
            for caller in h.links.into_values().filter(|c| !matches!(c, Caller::Server(s, _) if *s == server)) {
                self.caller_down(caller, now);
            }
        } else if let Some((_, hl)) = self.dirs.sides[ix(server)].link {
            if let Some(h) = self.dirs.host.as_mut() {
                h.links.remove(&hl);
            }
            self.host_step(Input::Down { link: hl }, now);
        }
        self.dirs.sides[ix(server)] = Side::default();
        self.dirs.owed.retain(|o| o.0 != server);
    }

    /// The host ended `server`'s link `nl`: its Node hears it down.
    fn directory_down(&mut self, server: u32, nl: u32, now: u32) {
        if self.dirs.sides[ix(server)].link.is_some_and(|l| l.0 == nl) {
            for t in &mut self.servers[ix(server)].threads {
                t.sent.remove(&nl);
            }
            self.hear(server, nl, Heard::Down);
            self.directory_failed(server, now);
        }
    }

    /// The caller's first frame on the host's link `hl`, its `HELLO` of
    /// role 3 naming its project, as `io`'s host reads it: the table takes
    /// the link up. One that does not read ends the link. Gives whether it
    /// is up.
    fn host_hello(&mut self, hl: u32, f: &[u8], now: u32) -> bool {
        let read = frame::read(f, frame::CAP).ok();
        let first = read.as_ref().and_then(|r| r.messages().next()).filter(|m| m.verb == frame::HELLO);
        let caller = first.and_then(|m| wire::link::hello(m.body).ok());
        match caller.filter(|h| h.version == frame::VERSION && h.role == Role::Directory && !h.project.is_empty()) {
            Some(h) => {
                let project = String::from(h.project);
                self.host_step(Input::Up { link: hl, project: &project }, now);
                true
            }
            None => {
                self.host_end(hl, now);
                false
            }
        }
    }

    /// A later frame on the host's link `hl`: each message a step of the
    /// table. A frame that does not read ends the link.
    fn host_frame(&mut self, hl: u32, f: &[u8], now: u32) {
        let Ok(read) = frame::read(f, frame::CAP) else { return self.host_end(hl, now) };
        if read.head.version != frame::VERSION {
            return self.host_end(hl, now);
        }
        for m in read.messages() {
            if !self.dirs.host.as_ref().is_some_and(|h| h.links.contains_key(&hl)) {
                return;
            }
            self.host_step(Input::Message { link: hl, verb: m.verb, flags: m.flags, body: m.body }, now);
        }
    }

    /// The host ends its link `hl`: its table drops it, and the caller's
    /// Node hears it down.
    fn host_end(&mut self, hl: u32, now: u32) {
        let Some(h) = self.dirs.host.as_mut() else { return };
        let Some(caller) = h.links.remove(&hl) else { return };
        self.host_step(Input::Down { link: hl }, now);
        self.caller_down(caller, now);
    }

    /// One step of the host's table, and its effects: a listing owed its
    /// caller's Node, an end.
    fn host_step(&mut self, input: Input<'_>, now: u32) {
        let Some(h) = self.dirs.host.as_mut() else { return };
        h.dir.step(input, &mut h.fx);
        let (mut ends, mut told) = (Vec::new(), Vec::new());
        for e in &h.fx.list {
            match *e {
                Effect::Send { link, bytes } => {
                    let Some(&caller) = h.links.get(&link) else { continue };
                    let mut f = Vec::new();
                    frame::begin(&mut f);
                    f.extend_from_slice(h.fx.of(bytes));
                    frame::seal(&mut f, frame::VERSION, &[]).expect("a listing seals");
                    match caller {
                        Caller::Server(server, nl) => self.dirs.owed.push((server, nl, f)),
                        Caller::Client(client, link) => told.push((client, ClientEvent::Frame { link, bytes: f })),
                        Caller::Stale => {}
                    }
                }
                Effect::End { link, .. } => ends.push(link),
            }
        }
        for (client, e) in told {
            self.client_event(client, e);
        }
        for hl in ends {
            if let Some(caller) = self.dirs.host.as_mut().and_then(|h| h.links.remove(&hl)) {
                self.caller_down(caller, now);
            }
        }
    }

    /// Each listing owed a Node, heard on its link while it is up.
    fn directory_owed(&mut self, out: &mut Out<'_, Msg>) {
        for (server, nl, f) in core::mem::take(&mut self.dirs.owed) {
            if self.dirs.sides[ix(server)].link.is_some_and(|l| l.0 == nl) {
                self.hear_frame(server, nl, f, out);
            }
        }
    }

    /// Whether the seed's end reads the copies of resource `id`: of any but
    /// `extra`, and of `extra` once a machine up has one its group's
    /// configuration names. A life that opens `extra`, whose journal lacks
    /// its first entry, waits for a machine that knows what it holds
    /// (`resource-shape.1`), and once each of those closed its own for good
    /// that wait has no end.
    pub(crate) fn can_open(&self, id: [u8; 16]) -> bool {
        !self.directs()
            || id != self.id(EXTRA)
            || (0..self.cfg.servers).any(|k| !self.machines.is_gone(k) && self.names_itself(k, (id, 0)))
    }

    /// Whether `server`'s copy of `group` is in the configuration it holds.
    pub(crate) fn names_itself(&self, server: u32, group: ([u8; 16], u16)) -> bool {
        let peer = self.machines.peer_id(server);
        self.servers[ix(server)].threads.iter().any(|t| t.node.config(group).is_some_and(|c| c.names(peer)))
    }

    /// What the calm still waits for in a directory world: while no
    /// machine hosts, a live server's take-over try; while one does, each
    /// live server's link there. A try while one hosts finds the address
    /// taken, so the calm does not wait for it.
    #[must_use]
    pub fn directory_unsettled(&self) -> Option<String> {
        if !self.directs() {
            return None;
        }
        let hosted = self.dirs.host.is_some();
        for k in (0..self.cfg.servers).filter(|&k| !self.machines.is_gone(k)) {
            let side = &self.dirs.sides[ix(k)];
            if !hosted && side.try_at.is_some() {
                return Some(format!("server {k}'s take-over try waits, and no machine hosts"));
            }
            if hosted && side.link.is_none() {
                return Some(format!("server {k} has no link to the directory host"));
            }
        }
        None
    }

    /// `directory` (3), at `finish`.
    ///
    /// # Panics
    /// `monitor: directory: ...` when it does not hold.
    pub(crate) fn directory_check(&self) {
        if let Some(red) = self.directory_end() {
            panic!("{red}");
        }
    }

    /// `directory` (3), at the seed's end (spec/HEAL.md 5.1): what is
    /// wrong, in words.
    #[must_use]
    pub fn directory_end(&self) -> Option<String> {
        if !self.directs() {
            return None;
        }
        // A listing's name is right when its id is the one the store holds
        // for it (spec/HEAL.md 2.3).
        let named = |id: &[u8; 16]| {
            let mut names = self.cfg.resources.iter().copied().chain([EXTRA, "#sessions"]);
            names.find(|n| self.id(n) == *id).map_or_else(|| format!("{id:02x?}"), String::from)
        };
        let mut want: Vec<([u8; 16], &str, u32)> = Vec::new();
        for k in (0..self.cfg.servers).filter(|&k| !self.machines.is_gone(k)) {
            let address = ADDRESSES[ix(self.machines.name(k))];
            want.extend(self.servers[ix(k)].numbers.values().map(|id| (*id, address, k)));
        }
        let Some(h) = &self.dirs.host else {
            let (id, _, k) = want.first()?;
            let name = named(id);
            return Some(format!("{RED} no machine hosts the directory, and server {k} holds {name}"));
        };
        let mut got: Vec<([u8; 16], String, String)> = Vec::new();
        for v in h.dir.entries() {
            match v.named {
                Named::Resource { name, id, address } if v.project == PROJECT && self.id(name) == id => {
                    got.push((id, String::from(address), String::from(name)));
                }
                _ => return Some(format!("{RED} the host's table holds {v:?}, which no server announced")),
            }
        }
        got.sort();
        if let Some(w) = got.windows(2).find(|w| w[0] == w[1]) {
            return Some(format!("{RED} the host's table lists {} at {} twice", w[0].2, w[0].1));
        }
        for (id, address, k) in &want {
            if !got.iter().any(|g| g.0 == *id && g.1 == *address) {
                let name = named(id);
                return Some(format!("{RED} the host's table lacks {name} at {address}, which server {k} holds"));
            }
        }
        if let Some(g) = got.iter().find(|g| !want.iter().any(|w| w.0 == g.0 && w.1 == g.1)) {
            return Some(format!("{RED} the host's table lists {} at {}, which no live machine holds", g.2, g.1));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::Exec;
    use crate::full::FullConfig;
    use crate::full_client::{run_full_seed, Driver};

    /// One message forged onto the host's link `hl`, in a frame of its own.
    fn forge(w: &mut FullWorld, hl: u32, m: &Link<'_>) {
        let mut f = Vec::new();
        frame::begin(&mut f);
        link_heal::put(&mut f, m).expect("a forged message writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("a forged frame seals");
        let now = w.now;
        w.host_frame(hl, &f, now);
    }

    /// (3) on a green seed's table forged: red on an entry no live machine
    /// holds, on one a machine holds and the table lacks, and with no
    /// host; green on each put right.
    #[test]
    fn three_is_red_on_a_forged_table_and_green_put_right() {
        let cfg = FullConfig::DIRECTORY;
        let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
        let _ = run_full_seed(&mut e, &mut d, 1);
        let w = e.world_mut();
        assert_eq!(w.directory_end(), None);
        let links = &w.dirs.host.as_ref().expect("a machine hosts").links;
        let found = links.iter().find_map(|(&hl, c)| if let Caller::Server(k, _) = *c { Some((hl, k)) } else { None });
        let (hl, k) = found.expect("a server's link");
        let address = ADDRESSES[ix(w.machines.name(k))];
        let ghost = Link::AnnounceResource { name: "ghost", id: w.id("ghost"), address };
        forge(w, hl, &ghost);
        let red = w.directory_end().unwrap_or_default();
        assert!(red.ends_with(&format!("lists ghost at {address}, which no live machine holds")), "{red}");
        forge(w, hl, &Link::WithdrawResource("ghost"));
        assert_eq!(w.directory_end(), None);
        forge(w, hl, &Link::WithdrawResource("orders"));
        let red = w.directory_end().unwrap_or_default();
        assert!(red.ends_with(&format!("lacks orders at {address}, which server {k} holds")), "{red}");
        let orders = Link::AnnounceResource { name: "orders", id: w.id("orders"), address };
        forge(w, hl, &orders);
        assert_eq!(w.directory_end(), None);
        let host = w.dirs.host.take();
        let red = w.directory_end().unwrap_or_default();
        assert!(red.starts_with("monitor: directory: (3) at the end no machine hosts the directory"), "{red}");
        w.dirs.host = host;
        assert_eq!(w.directory_end(), None);
    }

    /// `directory`'s stale entries (spec/HEAL.md 5.1): listed at [`STALE`]
    /// with another id, and (3) red on them; a client's link there is up
    /// with a member's `HELLO`, and its check is answered `wrong-cluster`;
    /// at the chaos's end they go, and (3) is green.
    #[test]
    fn a_stale_entry_is_listed_until_the_chaos_ends_and_its_check_is_refused() {
        use wire::ask::{begin_ask, AskHead, AskKind, Check, NO_PATH};
        let cfg = FullConfig::DIRECTORY;
        let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
        let _ = run_full_seed(&mut e, &mut d, 1);
        let w = e.world_mut();
        let stale = |w: &FullWorld| {
            let h = w.dirs.host.as_ref().expect("a machine hosts");
            h.dir.entries().filter(|v| matches!(v.named, Named::Resource { address, .. } if address == STALE)).count()
        };
        assert_eq!((stale(w), w.directory_end()), (0, None), "none at a calm seed's end");
        w.stale_up(0);
        assert_eq!(stale(w), cfg.resources.len(), "one for each resource a client asks");
        let red = w.directory_end().unwrap_or_default();
        assert!(red.ends_with("which no server announced") && red.contains(STALE), "{red}");
        let client = cfg.servers;
        while w.client_next(client).is_some() {}
        assert!(w.client_rendezvous(client, 900, STALE.as_bytes()));
        assert!(matches!(w.client_next(client), Some(ClientEvent::Up { link: 900 })));
        let Some(ClientEvent::Frame { link: 900, bytes }) = w.client_next(client) else { panic!("no HELLO") };
        let read = frame::read(&bytes, frame::CAP).expect("the HELLO's frame reads");
        let h = wire::link::hello(read.messages().next().expect("a message").body).expect("a HELLO");
        assert_eq!((h.role, h.project), (Role::Member, PROJECT));
        let mut f = Vec::new();
        frame::begin(&mut f);
        let check = Some(Check { name: cfg.resources[0], version: frame::VERSION, incarnation: 0 });
        let head = AskHead {
            ask: 7,
            kind: AskKind::Hint,
            resource: [0; 16],
            check,
            stream: 3,
            number: 0,
            floor: 0,
            copy: 0,
            call_id: 0,
            time_left: 40,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 0,
        };
        let at = begin_ask(&mut f, &head);
        frame::end_message(&mut f, at, 0).expect("an ASK ends");
        frame::seal(&mut f, frame::VERSION, &[]).expect("the frame seals");
        assert!(w.client_rendezvous_frame(client, 900, &f));
        let Some(ClientEvent::Frame { link: 900, bytes }) = w.client_next(client) else { panic!("no ANSWER") };
        let read = frame::read(&bytes, frame::CAP).expect("the ANSWER's frame reads");
        let m = read.messages().next().expect("a message");
        let a = wire::answer::answer(m.flags, m.body, &mut wire::Keys::new()).expect("an ANSWER");
        assert_eq!((m.verb, a.ask, a.code), (frame::ANSWER, 7, WRONG_CLUSTER));
        assert!(w.client_rendezvous_close(client, 900));
        let (server, end) = (w.dirs.host.as_ref().map_or(0, |h| h.machine), cfg.chaos.ticks);
        e.act(|w, out| w.directory_tick(server, end, out));
        assert_eq!((stale(e.world()), e.world().directory_end()), (0, None), "gone at the chaos's end");
    }

    /// A client's link to [`RENDEZVOUS`] (spec/HEAL.md 5.1): up with the
    /// host's `HELLO`; its own `HELLO` and a `LOOKUP` in one frame are
    /// answered with a `LISTING` of the name; with no host its dial fails
    /// at once.
    #[test]
    fn a_client_looks_a_name_up_at_the_host() {
        let cfg = FullConfig::DIRECTORY;
        let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
        let _ = run_full_seed(&mut e, &mut d, 1);
        let w = e.world_mut();
        let client = cfg.servers;
        while w.client_next(client).is_some() {}
        assert!(w.client_rendezvous(client, 900, RENDEZVOUS));
        assert!(matches!(w.client_next(client), Some(ClientEvent::Up { link: 900 })));
        let Some(ClientEvent::Frame { link: 900, bytes }) = w.client_next(client) else { panic!("no HELLO") };
        let read = frame::read(&bytes, frame::CAP).expect("the host's frame reads");
        let m = read.messages().next().expect("a message");
        let h = wire::link::hello(m.body).expect("a HELLO");
        assert_eq!((m.verb, h.role, h.project), (frame::HELLO, Role::Directory, ""));
        let mut f = Vec::new();
        frame::begin(&mut f);
        let hello = Hello { role: Role::Directory, ..Hello::client(PROJECT, frame::VERSION, [5; 16]) };
        put_hello(&mut f, &hello).expect("a HELLO writes");
        link_heal::put(&mut f, &Link::LookupResource { number: 4, name: "orders" }).expect("a LOOKUP writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("the frame seals");
        assert!(w.client_rendezvous_frame(client, 900, &f));
        let Some(ClientEvent::Frame { link: 900, bytes }) = w.client_next(client) else { panic!("no LISTING") };
        let read = frame::read(&bytes, frame::CAP).expect("the host's frame reads");
        let m = read.messages().next().expect("a message");
        let listing = link_heal::read(m.verb, m.flags, m.body).expect("a LISTING");
        let Link::ListingAddresses { number: 4, addresses } = listing else { panic!("{listing:?}") };
        assert!(addresses.count() > 0, "orders listed at no address");
        assert!(w.client_rendezvous_close(client, 900));
        let host = w.dirs.host.take();
        assert!(w.client_rendezvous(client, 901, RENDEZVOUS));
        assert!(matches!(w.client_next(client), Some(ClientEvent::Down { link: 901 })));
        w.dirs.host = host;
    }
}
