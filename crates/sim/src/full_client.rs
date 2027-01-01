//! The Rust driver of the full-stack world and its scripted client
//! (server/DESIGN.md 2.1): the stand-ins for `world/run.ts` and the
//! TypeScript client. The driver takes each outside step through the same
//! calls the WASM exports give: a life's start opens the configuration's
//! resources (call 8), a turn takes into 1 MiB until a take gives 0 (call
//! 2), and each client's delivery and tick run the scripted client, which
//! dials, sends and closes through the world's client calls. At its tick a
//! client first takes the events the world filed for it outside phase 4 (a
//! down from a crash, a cut or a loss). With readers on (a test's dial), 20
//! ticks into each life each server takes a local reader for each group of
//! `orders` (call 3).
//!
//! **The scripted client** keeps one link to each server it uses and sends
//! each write as an `ASK` with the resource check (field 3 zero): a
//! whole-row set of an integer on one of six partitions of a resource, one
//! write at a time a slot, a version guard on one write in five, an old
//! version on one in ten of those. It numbers each write as SHAPES 7.5
//! says: a number a slot, the floor, the number before (a first send's
//! refusal leaves a hole), a copy and a call id each attempt, and 40 ms
//! left. It sends a copy again after 60 ticks with no answer; at once
//! after `unknown`; to the server a `moved` names; and to the next server
//! after `no-leader` or a link down. Client 0 also sends the hint for
//! `orders` and a whole-resource `SUB` of each group, in state mode, and
//! reads each `SNAP`, `DELTA` and `END` strictly. In `base`, client 1 sends
//! the scripted frames once a seed: a byte flipped, another project's
//! `HELLO`, a long `varint`, a key named twice, a whole `i32` as a float
//! and a NaN in another form. Where a server has a kernel thread a group,
//! it also uses a sub number again across `orders`' groups ([`Reuse`]).

use crate::exec::{Chaos, Exec, Outcome, Outside};
use crate::full::{ClientEvent, FullConfig, FullWorld, Refusal, Setting, ADDRESSES, PROJECT};
use crate::full_credit::{fold, Held};
use crate::num::{ix, len32};
use crate::rng::{mix, Rng};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use wire::answer::answer;
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::change::{put_steps, Step, Type};
use wire::code::{CONFLICT, DISK_FULL, DONE, GAP, MOVED, NO_LEADER, RETRY, UNKNOWN};
use wire::frame::{self, end_message, ANSWER, DELTA, END, SNAP};
use wire::line::item;
use wire::link::{put_hello, Hello};
use wire::slot::{slot_group, slot_of, SLOT_MASK};
use wire::tape::{put_event, Event, Fnv};
use wire::value::{put_value, Value};
use wire::{Keys, Version};

/// Partitions a resource has, by name.
const PARTS: [&str; 6] = ["p0", "p1", "p2", "p3", "p4", "p5"];

/// A take's room.
const TAKE_ROOM: u64 = 1 << 20;

/// Ticks with no answer before a copy goes again.
const RESEND_TICKS: u32 = 60;

/// Field 9 of each write.
const TIME_LEFT_MS: u64 = 40;

/// The options of every open, `{ rows: 'grouped' }` (SHAPES 4): each row
/// key here has two steps.
pub(crate) const OPTIONS: &[u8] = b"\x08\x01\x04rows\x07\x07grouped";

/// A write told `done`: its resource's name, its row key and its version.
type Acked = (String, Vec<u8>, Version);

/// What the driver did, for the seed line and the drain's share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Steps {
    pub starts: u64,
    pub turns: u64,
    pub takes: u64,
    pub delivers: u64,
    pub client_ticks: u64,
    pub writes: u64,
    pub sends: u64,
    pub done: u64,
    pub refused: u64,
    pub snaps: u64,
    pub deltas: u64,
    pub ends: u64,
    pub scripted: u64,
    pub readers: u64,
    /// The reader's fresh pictures that came whole: a picture on a sub
    /// whose picture came whole before, with no `END` between (a skip's,
    /// spec/SURFACE.md 5.19 pick 5); and those `skip` checked.
    pub fresh: u64,
    pub skips: u64,
}

/// One write of the scripted client.
#[derive(Clone, Debug)]
struct Write {
    resource: u32,
    part: u32,
    slot: u16,
    value: Value,
    guard: Option<Version>,
    number: u64,
    before: u64,
    /// Copies sent so far.
    copies: u64,
    /// The writer's count of its attempts, this write's (field 19).
    call: u64,
    /// The server the next copy goes to.
    target: u32,
    /// The latest copy's link and ask number, while it is out.
    out: Option<(u32, u64)>,
    /// The tick the latest copy went, or when to send again.
    at: u32,
    /// The tick it was made at.
    made: u32,
    /// Sent again at `at`, not waiting for an answer.
    again: bool,
    done: bool,
    /// The codes of the answers it took, for a seed that does not settle.
    codes: Vec<u8>,
}

/// A link of the scripted client.
#[derive(Clone, Copy, Debug)]
struct ClientLink {
    server: u32,
    up: bool,
    /// A link for one scripted frame alone.
    probe: bool,
    next_ask: u64,
    /// On `pace`, whether it sent its window, and the bytes of `flow`'s
    /// messages read since its last `CREDIT` (`full_credit.rs`).
    granted: bool,
    freed: u64,
}

/// Under a kernel thread a group, `base`'s scripted reuse of a sub number
/// (spec/SHELL.md 2.15): on a link of its own, a `SUB` 1 of `orders`' group
/// 0 and, 5 to 40 ticks after, a `SUB` 1 of its group 1. The link stays
/// open. A link that ends before the second goes starts it again, at the
/// next server.
#[derive(Clone, Copy, Debug)]
struct Reuse {
    at: u32,
    server: u32,
    link: Option<u32>,
    /// The tick the second `SUB` goes at, once the first went.
    second: Option<u32>,
    done: bool,
}

/// One scripted client.
#[derive(Debug)]
struct Scripted {
    endpoint: u32,
    index: u32,
    servers: u32,
    rng: Rng,
    stream: u64,
    /// Attempts made under the stream, for each write's call id.
    attempts: u64,
    links: BTreeMap<u32, ClientLink>,
    next_link: u32,
    writes: Vec<Write>,
    /// Each slot's numbers: the last given, the holes.
    numbers: BTreeMap<(u32, u16), (u64, BTreeSet<u64>)>,
    /// Each row's versions known: the last and the one before.
    known: BTreeMap<(u32, u32), (Version, Option<Version>)>,
    /// The server thought to lead each resource's group.
    lead: BTreeMap<(u32, u16), u32>,
    /// Client 0: each group's live sub number, and the next one.
    subs: [Option<(u32, u64)>; 2],
    next_sub: u64,
    sub_at: u32,
    /// The scripted frames still to send, each at its tick.
    script: Vec<(u32, u8)>,
    reuse: Option<Reuse>,
    /// Each write told `done`, and the tick it was made at.
    acked: Vec<(Acked, u32)>,
    keys: Keys,
    /// The subs whose picture came whole, by link and number, until their
    /// `END` or their link's end: a `SNAP` on one is a fresh picture.
    pictured: BTreeSet<(u32, u64)>,
    /// Client 0's rows of each sub, by link and number, for `skip`.
    folds: BTreeMap<(u32, u64), Fold>,
    /// `skip`'s plant: a fresh picture's fold keeps a row's older version.
    keeps_old: bool,
}

/// A sub's rows as client 0 folds them: its picture's, then each record
/// of its `DELTA`s; the picture coming in, and a row cut across its parts.
#[derive(Debug, Default)]
struct Fold {
    rows: Held,
    picture: Held,
    cut: Option<(Vec<u8>, u64, Vec<u8>, u64)>,
    fresh: bool,
    /// A change the fold does not read came: `skip` reads it no more.
    odd: bool,
}

/// The scripted reuse's `SUB`: number 1, `orders`' group `group` whole, in
/// state mode, by the id the store holds (spec/HEAL.md 2.3).
fn sub_of(out: &mut Vec<u8>, cfg: &FullConfig, w: &FullWorld, group: u16) {
    let id = w.id(cfg.resources[0]);
    wire::flow::put_sub(out, 1, &id, wire::flow::WHOLE, wire::flow::STATE, group, &[], None).expect("a SUB writes");
}

impl Scripted {
    fn new(endpoint: u32, index: u32, cfg: &FullConfig, seed: u64) -> Scripted {
        let mut rng = Rng::new(mix(seed ^ 0x00c1_1e47 ^ (u64::from(index) << 32)));
        let mut script = Vec::new();
        if cfg.scripted && index == 1 {
            for what in 0..6u8 {
                script.push((50 + rng.below(250), what));
            }
            script.sort_unstable();
        }
        Scripted {
            endpoint,
            index,
            servers: cfg.names(),
            rng,
            stream: (1 << 40) | u64::from(index),
            attempts: 0,
            links: BTreeMap::new(),
            next_link: 0,
            writes: Vec::new(),
            numbers: BTreeMap::new(),
            known: BTreeMap::new(),
            lead: BTreeMap::new(),
            subs: [None, None],
            next_sub: 1,
            sub_at: 0,
            script,
            reuse: None,
            acked: Vec::new(),
            keys: Keys::new(),
            pictured: BTreeSet::new(),
            folds: BTreeMap::new(),
            keeps_old: false,
        }
    }

    /// Every write has its final answer.
    fn settled(&self) -> bool {
        self.writes.iter().all(|w| w.done)
    }

    /// The link up to a server, for writes; dials one when none is.
    fn link_to(&mut self, server: u32, exec: &mut Exec<FullWorld>) -> Option<u32> {
        if let Some((&l, c)) = self.links.iter().find(|(_, c)| c.server == server && !c.probe) {
            return c.up.then_some(l);
        }
        let _ = self.dial(server, false, exec);
        None
    }

    fn dial(&mut self, server: u32, probe: bool, exec: &mut Exec<FullWorld>) -> u32 {
        let l = self.next_link;
        self.next_link += 1;
        self.links.insert(l, ClientLink { server, up: false, probe, next_ask: 0, granted: false, freed: 0 });
        let me = self.endpoint;
        exec.act(|w, out| w.client_dial(me, l, ADDRESSES[ix(server)].as_bytes(), out));
        l
    }

    fn send(&mut self, link: u32, messages: &[u8], exec: &mut Exec<FullWorld>) {
        let mut f = Vec::new();
        frame::begin(&mut f);
        f.extend_from_slice(messages);
        frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
        let me = self.endpoint;
        exec.act(|w, out| w.client_send(me, link, &f, out));
    }

    fn hello(&mut self, project: &str) -> Vec<u8> {
        let mut nonce = [0u8; 16];
        nonce[..8].copy_from_slice(&self.rng.next_u64().to_le_bytes());
        nonce[8..].copy_from_slice(&self.rng.next_u64().to_le_bytes());
        let mut m = Vec::new();
        let h = Hello::client(project, 1, nonce);
        put_hello(&mut m, &h).expect("a HELLO writes");
        m
    }

    /// The next ask number on a link.
    fn ask_no(&mut self, link: u32) -> u64 {
        let c = self.links.get_mut(&link).expect("a link of this client");
        let n = c.next_ask;
        c.next_ask += 1;
        n
    }

    /// Takes what the world filed for this client; on `pace`, client 0
    /// reads nothing while its stop lasts, and after each delivery frees on
    /// each link what it read of `flow`'s, one `CREDIT` a link.
    fn deliver(&mut self, exec: &mut Exec<FullWorld>, cfg: &FullConfig, steps: &mut Steps) {
        let (from, to) = exec.world().pace().stop;
        if cfg.pace && self.index == 0 && (from..to).contains(&exec.now()) {
            return;
        }
        self.take_events(exec, cfg, steps);
        if !cfg.pace {
            return;
        }
        let freed: Vec<(u32, u64)> =
            self.links.iter().filter(|(_, c)| c.freed > 0).map(|(l, c)| (*l, c.freed)).collect();
        for (link, n) in freed {
            let mut m = Vec::new();
            wire::flow::put_credit(&mut m, 0, n).expect("a CREDIT writes");
            self.send(link, &m, exec);
            if let Some(c) = self.links.get_mut(&link) {
                c.freed = 0;
            }
        }
    }

    fn take_events(&mut self, exec: &mut Exec<FullWorld>, cfg: &FullConfig, steps: &mut Steps) {
        while let Some(e) = exec.world_mut().client_next(self.endpoint) {
            match e {
                ClientEvent::Up { link } => {
                    let Some(c) = self.links.get_mut(&link) else { continue };
                    c.up = true;
                    let probe = c.probe;
                    if let Some(mut r) = self.reuse.filter(|r| r.link == Some(link)) {
                        let mut m = self.hello(PROJECT);
                        sub_of(&mut m, cfg, exec.world(), 0);
                        self.send(link, &m, exec);
                        r.second = Some(exec.now() + 5 + self.rng.below(36));
                        self.reuse = Some(r);
                        continue;
                    }
                    let h = self.hello(if probe { "other" } else { PROJECT });
                    self.send(link, &h, exec);
                    if probe {
                        steps.scripted += 1;
                    }
                }
                ClientEvent::Down { link } => {
                    let Some(c) = self.links.remove(&link) else { continue };
                    self.pictured.retain(|p| p.0 != link);
                    self.folds.retain(|p, _| p.0 != link);
                    if let Some(r) = self.reuse.as_mut().filter(|r| r.link == Some(link) && !r.done) {
                        *r = Reuse { server: (r.server + 1) % self.servers, link: None, second: None, ..*r };
                    }
                    for w in &mut self.writes {
                        if !w.done && w.out.is_some_and(|o| o.0 == link) {
                            w.out = None;
                            w.target = (c.server + 1) % self.servers;
                            w.again = true;
                            w.at = 0;
                        }
                    }
                    for s in &mut self.subs {
                        if s.is_some_and(|x| x.0 == link) {
                            *s = None;
                        }
                    }
                }
                ClientEvent::Frame { link, bytes } => self.frame(link, &bytes, exec.now(), exec.world(), cfg, steps),
            }
        }
    }

    /// A frame from a server, each message read strictly.
    #[allow(clippy::too_many_arguments)]
    fn frame(&mut self, link: u32, bytes: &[u8], now: u32, w: &FullWorld, cfg: &FullConfig, steps: &mut Steps) {
        let f = frame::read(bytes, frame::CAP).expect("a client reads every frame a server sends");
        for m in f.messages() {
            if matches!(m.verb, SNAP | DELTA | END) {
                if let Some(c) = self.links.get_mut(&link).filter(|c| c.granted) {
                    c.freed += u64::from(frame::MESSAGE_HEAD) + crate::num::len64(m.body);
                }
            }
            match m.verb {
                frame::HELLO => {
                    let _ = wire::link::hello(m.body).expect("a server's HELLO reads");
                }
                ANSWER => {
                    let a = answer(m.flags, m.body, &mut self.keys).expect("an ANSWER reads");
                    let moved = a.moved_to.and_then(|t| ADDRESSES.iter().position(|x| *x == t));
                    let moved = moved.and_then(|k| u32::try_from(k).ok());
                    self.answered(link, a.ask, a.code, a.version, a.current, moved, now, cfg, steps);
                }
                SNAP => {
                    let s = wire::flow::snap(m.flags, m.body, &mut self.keys).expect("a SNAP reads");
                    steps.snaps += 1;
                    let fresh = s.first && self.pictured.contains(&(link, s.sub));
                    if s.last {
                        self.pictured.insert((link, s.sub));
                    }
                    if self.index == 0 {
                        self.picture_part(link, &s, fresh, w, cfg, steps);
                    }
                }
                DELTA => {
                    let d = wire::flow::delta(m.flags, m.body, &mut self.keys).expect("a DELTA reads");
                    steps.deltas += 1;
                    if let Some(f) = self.folds.get_mut(&(link, d.sub)).filter(|_| self.index == 0) {
                        for rec in d.runs.flat_map(|r| r.records()) {
                            if let wire::record::Body::Change { change, .. } = rec.body {
                                f.odd |= fold(&mut f.rows, &change, rec.seq).is_err();
                            }
                        }
                    }
                }
                END => {
                    let e = wire::flow::end(m.flags, m.body).expect("an END reads");
                    steps.ends += 1;
                    self.pictured.remove(&(link, e.sub));
                    self.folds.remove(&(link, e.sub));
                    for s in &mut self.subs {
                        if s.is_some_and(|x| x.1 == e.sub) {
                            *s = None;
                        }
                    }
                }
                // The answer to a client's own (`link-pings.5`): a test's
                // client sends one, a seed's never does.
                frame::PING => {
                    let _ = wire::link::ping(m.flags, m.body).expect("a PING reads");
                }
                v => panic!("monitor: frames: a client got verb {v:#x}"),
            }
        }
    }

    /// A part of a picture on client 0's sub: its rows held, a row cut
    /// across parts joined, and at the last part the picture folded in, one
    /// change a row: rows whose sequence differs put, rows gone dropped
    /// (the client's fold, spec/SURFACE.md 5.19 pick 5). After a fresh
    /// picture, `skip`: the rows are the server's at the picture's place.
    fn picture_part(
        &mut self,
        link: u32,
        s: &wire::flow::Snap<'_>,
        fresh: bool,
        w: &FullWorld,
        cfg: &FullConfig,
        steps: &mut Steps,
    ) {
        let group = self.subs.iter().position(|x| *x == Some((link, s.sub)));
        let f = self.folds.entry((link, s.sub)).or_default();
        if s.first {
            f.picture.clear();
            f.cut = None;
            f.fresh = fresh;
        }
        if let (Some(piece), Some(c)) = (s.piece, f.cut.as_mut()) {
            c.2.extend_from_slice(piece);
        }
        if f.cut.as_ref().is_some_and(|c| crate::num::len64(&c.2) >= c.3) {
            let (key, seq, value, _) = f.cut.take().expect("a row cut");
            f.picture.insert(key, (seq, value));
        }
        for row in s.rows {
            let (key, seq, value) = (row.key.bytes().to_vec(), row.version.seq(), row.value.to_vec());
            match row.whole {
                Some(whole) => f.cut = Some((key, seq, value, whole)),
                None => {
                    f.picture.insert(key, (seq, value));
                }
            }
        }
        if !s.last {
            return;
        }
        let picture = core::mem::take(&mut f.picture);
        let old = core::mem::take(&mut f.rows);
        f.rows = picture;
        if self.keeps_old && f.fresh {
            for (key, row) in &mut f.rows {
                if let Some(was) = old.get(key).filter(|was| was.0 != row.0) {
                    *row = was.clone();
                }
            }
        }
        if f.fresh {
            steps.fresh += 1;
        }
        let (Some(group), Some(place), true, false) = (group, s.place, f.fresh, f.odd) else { return };
        let at = s.at.expect("monitor: skip: a whole picture says its entry").seq();
        let place: Vec<(u16, u64)> = place.map(|(slot, v)| (slot, v.seq())).collect();
        let group = u16::try_from(group).expect("a group of two");
        let want = w.rows_at(cfg.resources[0], group, at, &place).unwrap_or_else(|why| panic!("monitor: skip: {why}"));
        steps.skips += 1;
        if f.rows != want {
            let differs = want.iter().find(|(k, v)| f.rows.get(*k) != Some(*v)).map(|(k, _)| k.clone());
            let extra = f.rows.keys().find(|k| !want.contains_key(*k)).cloned();
            panic!(
                "monitor: skip: client {} link {link} sub {}: after a fresh picture its {} rows are not the server's {} \
                 at its place, first {:?}",
                self.endpoint,
                s.sub,
                f.rows.len(),
                want.len(),
                differs.or(extra)
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn answered(
        &mut self,
        link: u32,
        ask: u64,
        code: u8,
        version: Option<Version>,
        current: Option<Version>,
        moved: Option<u32>,
        now: u32,
        cfg: &FullConfig,
        steps: &mut Steps,
    ) {
        let Some(k) = self.writes.iter().position(|w| !w.done && w.out == Some((link, ask))) else { return };
        let w = &mut self.writes[k];
        w.out = None;
        w.codes.push(code);
        let group = slot_group(w.slot);
        match code {
            NO_LEADER => {
                w.target = (w.target + 1) % self.servers;
                w.again = true;
                w.at = now + 2;
            }
            MOVED => {
                if let Some(t) = moved {
                    w.target = t;
                    self.lead.insert((w.resource, group), t);
                }
                w.again = true;
                w.at = now + 1;
            }
            RETRY | GAP => {
                w.again = true;
                w.at = now + 1;
            }
            UNKNOWN => {
                w.again = true;
                w.at = now;
            }
            code => {
                w.done = true;
                let row = (w.resource, w.part);
                if code == DONE {
                    steps.done += 1;
                    let v = version.expect("monitor: node-asks: a write told `done` has no version");
                    let mut key = Vec::new();
                    put_steps(&mut key, &[Step::Text(PARTS[ix(w.part)]), Step::Text("r")]);
                    self.acked.push(((String::from(cfg.resources[ix(w.resource)]), key, v), w.made));
                    self.lead.insert((w.resource, group), w.target);
                } else {
                    steps.refused += 1;
                }
                if code == CONFLICT || code == DONE {
                    if let Some(v) = version.or(current) {
                        let prev = self.known.get(&row).map(|k| k.0);
                        self.known.insert(row, (v, prev));
                    }
                }
                // A first send's refusal is left out of the log, and so is
                // `disk-full` on any copy: its number is a hole, and the next
                // write names the one before it (client/DESIGN.md 2.4).
                if code != DONE && (w.copies == 1 || code == DISK_FULL) {
                    let (slot, number) = ((w.resource, w.slot), w.number);
                    self.numbers.entry(slot).or_default().1.insert(number);
                }
            }
        }
    }

    /// The client's tick: new writes, copies due, the subscriptions and
    /// the scripted frames.
    fn tick(&mut self, exec: &mut Exec<FullWorld>, cfg: &FullConfig, healing: bool, steps: &mut Steps) {
        let now = exec.now();
        if !healing && self.rng.chance(300) {
            self.make(cfg, now, steps);
        }
        for k in 0..len32(&self.writes) {
            let w = &self.writes[ix(k)];
            if w.done {
                continue;
            }
            let due = match w.out {
                Some(_) => w.at + RESEND_TICKS <= now,
                None => w.at <= now,
            };
            if !due {
                continue;
            }
            let target = w.target;
            // A name no machine runs under any more fails each dial at once
            // (spec/HEAL.md 5.1): the copy moves on to the next server.
            if exec.world().machines.at(ADDRESSES[ix(target)].as_bytes()).is_none() {
                self.writes[ix(k)].target = (target + 1) % self.servers;
                continue;
            }
            let Some(link) = self.link_to(target, exec) else {
                // Dialing: the copy goes when the link is up, unless the
                // dial fails, which moves it on to the next server.
                continue;
            };
            self.send_write(k, link, now, exec, steps);
        }
        if self.index == 0 && !healing {
            self.subscribe(exec, cfg, now);
        }
        while self.script.first().is_some_and(|s| s.0 <= now) && !healing {
            let (_, what) = self.script.remove(0);
            self.scripted(what, exec, cfg, now, steps);
        }
        if self.index == 1 && !healing && cfg.name == "base" && exec.world().setting() != Setting::One {
            self.use_again(exec, cfg, now, steps);
        }
    }

    /// The scripted reuse of a sub number; its draws are made only where it
    /// runs, so `one`'s do not move.
    fn use_again(&mut self, exec: &mut Exec<FullWorld>, cfg: &FullConfig, now: u32, steps: &mut Steps) {
        let mut r = self.reuse.unwrap_or_else(|| {
            let (at, server) = (50 + self.rng.below(250), self.rng.below(self.servers));
            Reuse { at, server, link: None, second: None, done: false }
        });
        if !r.done && r.link.is_none() && r.at <= now {
            r.link = Some(self.dial(r.server, true, exec));
        }
        if let (Some(link), Some(_), false) = (r.link, r.second.filter(|at| *at <= now), r.done) {
            let mut m = Vec::new();
            sub_of(&mut m, cfg, exec.world(), 1);
            self.send(link, &m, exec);
            steps.scripted += 1;
            r.done = true;
        }
        self.reuse = Some(r);
    }

    /// A new write on a free slot, if the one drawn is free.
    fn make(&mut self, cfg: &FullConfig, now: u32, steps: &mut Steps) {
        let resource = self.rng.below(u32::try_from(cfg.resources.len()).expect("a few resources"));
        let part = self.rng.below(6);
        let slot = slot_of(PARTS[ix(part)].as_bytes(), SLOT_MASK);
        if self.writes.iter().any(|w| !w.done && w.resource == resource && w.slot == slot) {
            return;
        }
        let guard = if self.rng.chance(200) {
            let known = self.known.get(&(resource, part)).copied();
            if self.rng.chance(100) {
                known.and_then(|k| k.1)
            } else {
                known.map(|k| k.0)
            }
        } else {
            None
        };
        let value = Value::Int(i32::try_from(self.rng.below(1000)).expect("small"));
        let group = slot_group(slot);
        let target = self.lead.get(&(resource, group)).copied().unwrap_or(self.index % self.servers);
        steps.writes += 1;
        self.attempts += 1;
        self.writes.push(Write {
            resource,
            part,
            slot,
            value,
            guard,
            number: 0,
            before: 0,
            copies: 0,
            call: self.attempts,
            target,
            out: None,
            at: now,
            made: now,
            again: false,
            done: false,
            codes: Vec::new(),
        });
    }

    /// One copy of write `k` on `link`.
    fn send_write(&mut self, k: u32, link: u32, now: u32, exec: &mut Exec<FullWorld>, steps: &mut Steps) {
        let ask = self.ask_no(link);
        let w = &mut self.writes[ix(k)];
        if w.number == 0 {
            let slot = (w.resource, w.slot);
            let (last, holes) = self.numbers.entry(slot).or_default();
            *last += 1;
            w.number = *last;
            let mut b = w.number - 1;
            while b > 0 && holes.contains(&b) {
                b -= 1;
            }
            w.before = b;
        } else {
            // The number before is worked out afresh: a hole may have come.
            let (_, holes) = self.numbers.entry((w.resource, w.slot)).or_default();
            let mut b = w.number - 1;
            while b > 0 && holes.contains(&b) {
                b -= 1;
            }
            w.before = b;
        }
        let copy = w.copies;
        w.copies += 1;
        w.out = Some((link, ask));
        w.at = now;
        w.again = false;
        let name = exec.world().config().resources[ix(w.resource)];
        let head = AskHead {
            ask,
            kind: AskKind::Write,
            resource: [0; 16],
            check: Some(Check { name, version: 1, incarnation: 0 }),
            stream: self.stream,
            number: w.number,
            floor: w.number,
            copy,
            call_id: w.call,
            time_left: TIME_LEFT_MS,
            before: w.before,
            stage: 0,
            path: NO_PATH,
            count: 1,
        };
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        let mut v = Vec::new();
        put_value(&mut v, &w.value);
        let guard = w.guard.map_or(Guard::None, Guard::Version);
        put_ask_write(
            &mut m,
            Type::Update,
            &[Step::Text(PARTS[ix(w.part)]), Step::Text("r")],
            &[],
            None,
            Some(&v),
            guard,
        );
        end_message(&mut m, at, 0).expect("an ASK ends");
        steps.sends += 1;
        self.send(link, &m, exec);
    }

    /// Client 0's hint and whole-resource `SUB`s of `orders`, on its first
    /// link up, again after an `END` or a link down, at most every 10 ticks.
    fn subscribe(&mut self, exec: &mut Exec<FullWorld>, cfg: &FullConfig, now: u32) {
        if self.subs.iter().all(Option::is_some) || now < self.sub_at {
            return;
        }
        let Some((&link, _)) = self.links.iter().find(|(_, c)| c.up && !c.probe) else { return };
        self.sub_at = now + 10;
        let id = exec.world().id(cfg.resources[0]);
        let mut ms = Vec::new();
        let ask = self.ask_no(link);
        let head = AskHead {
            ask,
            kind: AskKind::Hint,
            resource: [0; 16],
            check: Some(Check { name: cfg.resources[0], version: 1, incarnation: 0 }),
            stream: self.stream,
            number: 0,
            floor: 0,
            copy: 0,
            call_id: 0,
            time_left: TIME_LEFT_MS,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 0,
        };
        let at = begin_ask(&mut ms, &head);
        end_message(&mut ms, at, 0).expect("an ASK ends");
        // On `pace`, the window just before the link's first `SUB`.
        if let Some(c) = self.links.get_mut(&link).filter(|c| cfg.pace && !c.granted) {
            c.granted = true;
            wire::flow::put_credit(&mut ms, 0, exec.world().pace().window).expect("a CREDIT writes");
        }
        for g in 0..2u16 {
            if self.subs[ix(u32::from(g))].is_none() {
                let sub = self.next_sub;
                self.next_sub += 1;
                wire::flow::put_sub(&mut ms, sub, &id, wire::flow::WHOLE, wire::flow::STATE, g, &[], None)
                    .expect("a SUB writes");
                self.subs[ix(u32::from(g))] = Some((link, sub));
            }
        }
        self.send(link, &ms, exec);
    }

    /// One scripted frame (server/DESIGN.md 5.1, `base`).
    fn scripted(&mut self, what: u8, exec: &mut Exec<FullWorld>, cfg: &FullConfig, now: u32, steps: &mut Steps) {
        let server = self.rng.below(self.servers);
        if what == 1 {
            // Another project's `HELLO`, on a link of its own.
            let _ = self.dial(server, true, exec);
            return;
        }
        if what == 4 || what == 5 {
            // A whole `i32` as a float, and a NaN in another form: writes
            // like any other, their values in a form with one meaning.
            let bits: u64 = if what == 4 { 0x4000_0000_0000_0000 } else { 0x7ff8_0000_0000_0001 };
            self.make(cfg, now, steps);
            if let Some(w) = self.writes.last_mut().filter(|w| !w.done && w.number == 0) {
                w.value = Value::Float(bits);
                steps.scripted += 1;
            }
            return;
        }
        let Some((&link, _)) = self.links.iter().find(|(_, c)| c.up && !c.probe) else {
            // No link up: the frame waits for a later tick.
            self.script.insert(0, (now + 1, what));
            return;
        };
        steps.scripted += 1;
        let ask = self.ask_no(link);
        let mut head = AskHead {
            ask,
            kind: AskKind::Hint,
            resource: [0; 16],
            check: Some(Check { name: cfg.resources[0], version: 1, incarnation: 0 }),
            stream: self.stream + 2,
            number: 0,
            floor: 0,
            copy: 0,
            call_id: 0,
            time_left: TIME_LEFT_MS,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 0,
        };
        let mut m = Vec::new();
        match what {
            0 => {
                // A byte flipped in a frame: the frame's checksum fails.
                let at = begin_ask(&mut m, &head);
                end_message(&mut m, at, 0).expect("an ASK ends");
                let mut f = Vec::new();
                frame::begin(&mut f);
                f.extend_from_slice(&m);
                frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
                let last = f.len() - 1;
                f[last] ^= 0x40;
                let me = self.endpoint;
                exec.act(|w, out| w.client_send(me, link, &f, out));
                return;
            }
            2 => {
                // A long `varint`: the ask number one byte longer than it
                // needs. Its field 1 comes first in the body.
                let at = begin_ask(&mut m, &head);
                end_message(&mut m, at, 0).expect("an ASK ends");
                let mut last = 6;
                while m[last] & 0x80 != 0 {
                    last += 1;
                }
                m[last] |= 0x80;
                m.insert(last + 1, 0);
                let len = u32::from_le_bytes([m[2], m[3], m[4], m[5]]) + 1;
                m[2..6].copy_from_slice(&len.to_le_bytes());
            }
            _ => {
                // A value naming a key twice: a write of its own stream,
                // which no judge sees, since the server closes the link.
                head.kind = AskKind::Write;
                head.number = 1;
                head.floor = 1;
                head.call_id = 1;
                head.count = 1;
                let at = begin_ask(&mut m, &head);
                let v =
                    Value::Object(alloc::vec![(String::from("a"), Value::Int(1)), (String::from("a"), Value::Int(2)),]);
                let mut vb = Vec::new();
                put_value(&mut vb, &v);
                put_ask_write(
                    &mut m,
                    Type::Update,
                    &[Step::Text("p0"), Step::Text("r")],
                    &[],
                    None,
                    Some(&vb),
                    Guard::None,
                );
                end_message(&mut m, at, 0).expect("an ASK ends");
            }
        }
        self.send(link, &m, exec);
    }
}

/// The driver: the stand-in for `world/run.ts`.
#[derive(Debug)]
pub struct Driver {
    cfg: FullConfig,
    clients: Vec<Scripted>,
    buf: Vec<u8>,
    ev: Vec<u8>,
    healing: bool,
    /// Whether each life of each server gets local readers (call 3).
    readers: bool,
    /// For each server, the tick its life's readers are due, until made.
    reader_at: Vec<Option<u32>>,
    /// In a directory world, each server life's `extra`: its number and
    /// the tick it closes, until closed (spec/HEAL.md 5.1).
    extra: Vec<Option<(u64, u32)>>,
    /// The writes told `done` to a client outside this driver (the
    /// TypeScript ones), for `finish`: each its resource, row key and
    /// version.
    outside: Vec<Acked>,
    /// `skip`'s plant (`set_keeps_old`).
    keeps_old: bool,
    pub steps: Steps,
}

impl Driver {
    #[must_use]
    pub fn new(cfg: FullConfig) -> Driver {
        Driver {
            cfg,
            clients: Vec::new(),
            buf: Vec::new(),
            ev: Vec::new(),
            healing: false,
            readers: false,
            reader_at: Vec::new(),
            extra: Vec::new(),
            outside: Vec::new(),
            keeps_old: false,
            steps: Steps::default(),
        }
    }

    /// Local readers: 20 ticks into each life, each server takes a call 3
    /// for each group of `orders`, in log mode, from 0 on one slot, so a
    /// small ring has it fed the log below it.
    pub fn set_readers(&mut self, on: bool) {
        self.readers = on;
    }

    /// `skip`'s plant, from the next reset on: client 0's fold of a fresh
    /// picture keeps a row's older version, as a fold that puts no row it
    /// already holds would.
    pub fn set_keeps_old(&mut self, on: bool) {
        self.keeps_old = on;
    }

    /// A new seed.
    pub fn reset(&mut self, seed: u64) {
        let cfg = self.cfg;
        self.clients = (0..cfg.clients).map(|c| Scripted::new(cfg.servers + c, c, &cfg, seed)).collect();
        for c in &mut self.clients {
            c.keeps_old = self.keeps_old;
        }
        self.healing = false;
        self.reader_at = (0..cfg.servers).map(|_| None).collect();
        self.extra = (0..cfg.servers).map(|_| None).collect();
        self.outside.clear();
        self.steps = Steps::default();
    }

    /// A driver outside this one (`world/run.ts`) made a server's local
    /// readers itself: the tick they fall due, given at the life's start,
    /// or none once they are made. `finish` reads it as it reads its own.
    pub fn set_reader_due(&mut self, server: u32, due: Option<u32>) {
        self.reader_at[ix(server)] = due;
    }

    /// A write a client outside this driver was told is `done`, for
    /// `finish`: its resource's name, its row key's bytes and its version.
    pub fn add_acked(&mut self, resource: String, key: Vec<u8>, version: Version) {
        self.outside.push((resource, key, version));
    }

    /// Writes a client outside this driver was told are `done`, in the
    /// WASM export `full_acked`'s form: each its resource's name (a text),
    /// its row key (SHAPES 5.1's list) and its version (a position), back
    /// to back.
    ///
    /// # Panics
    /// Bytes that do not read so, naming the part that failed.
    pub fn add_acked_bytes(&mut self, bytes: &[u8]) {
        let mut r = wire::num::Reader::new(bytes);
        while !r.is_done() {
            let name = r.text().expect("full: an acked write's resource is a text");
            let key = r.steps().expect("full: an acked write's row key is a list of steps");
            let version = r.position().expect("full: an acked write's version is a position");
            self.add_acked(String::from(name), key.bytes().to_vec(), version);
        }
    }

    /// No new writes from now on, only copies of those made.
    pub fn heal(&mut self) {
        self.healing = true;
    }

    /// Every client's writes have their final answers.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.clients.iter().all(Scripted::settled)
    }

    /// What is still open, for a seed that did not settle, but a write of a
    /// resource `off` lets off.
    #[must_use]
    pub fn unsettled(&self, off: impl Fn(u32) -> bool) -> Option<String> {
        for c in &self.clients {
            if let Some(w) = c.writes.iter().find(|w| !w.done && !off(w.resource)) {
                return Some(format!(
                    "client {} write {} to server {} copies {} out {:?}: resource {} slot {} guard {:?} value {:?} codes {:?}",
                    c.index, w.number, w.target, w.copies, w.out, w.resource, w.slot, w.guard, w.value, w.codes
                ));
            }
        }
        None
    }

    /// Each write told `done`, its own clients' and those added from
    /// outside: its resource's name, its row key and its version. One made
    /// before its table was deleted is left out (spec/DISK.md 5.1).
    fn acked(&self, w: &FullWorld) -> Vec<Acked> {
        let kept = self.clients.iter().flat_map(|c| &c.acked).filter(|(a, made)| !w.root.let_off(&a.0, *made));
        kept.map(|a| a.0.clone()).chain(self.outside.iter().cloned()).collect()
    }

    /// One line call through the world, as its tape event's bytes.
    fn call(&mut self, exec: &mut Exec<FullWorld>, server: u32, e: &Event<'_>) -> u64 {
        self.ev.clear();
        put_event(&mut self.ev, e);
        let (ev, buf) = (&self.ev, &mut self.buf);
        match exec.act(|w, out| w.line(server, ev, buf, out)) {
            Ok(n) => n,
            Err(Refusal::Down) => 0,
            Err(Refusal::Bytes(why)) => panic!("the driver made a call the line refuses: {why}"),
        }
    }

    /// A local reader for each group of `orders`: call 3, in log mode, from
    /// 0 on the slot of the first partition in the group.
    fn local_readers(&mut self, exec: &mut Exec<FullWorld>, server: u32) {
        let id = exec.world().id(self.cfg.resources[0]);
        for group in 0..2u16 {
            let mut slots = PARTS.iter().map(|p| slot_of(p.as_bytes(), SLOT_MASK));
            let Some(slot) = slots.find(|s| slot_group(*s) == group) else { continue };
            let zero = Version::new(0, 0).expect("version 0 is a version");
            let mut m = Vec::new();
            let (sub, whole, log) = (u64::from(group) + 1, wire::flow::WHOLE, wire::flow::LOG);
            wire::flow::put_sub(&mut m, sub, &id, whole, log, group, &[(slot, zero)], None).expect("a SUB writes");
            self.steps.readers += 1;
            let _ = self.call(exec, server, &Event::Sub { link: 0, message: &m });
        }
    }

    /// Runs one outside step.
    pub fn on(&mut self, exec: &mut Exec<FullWorld>, step: Outside) {
        match step {
            Outside::Start { server } => {
                self.steps.starts += 1;
                for name in self.cfg.resources {
                    let _ = self.call(exec, server, &Event::Open { name, options: OPTIONS });
                }
                if let Some(at) = exec.world().extra_close(server) {
                    let name = crate::full_directory::EXTRA;
                    let number = self.call(exec, server, &Event::Open { name, options: OPTIONS });
                    self.extra[ix(server)] = Some((number, at));
                    exec.world_mut().set_due(server, Some(at));
                }
                if self.readers {
                    self.reader_at[ix(server)] = Some(exec.now() + 20);
                }
            }
            Outside::Turn { server } => {
                self.steps.turns += 1;
                if self.reader_at[ix(server)].is_some_and(|t| t <= exec.now()) {
                    self.reader_at[ix(server)] = None;
                    self.local_readers(exec, server);
                }
                // Until a take ends without kind 13: one that left
                // nothing behind (SHAPES 10.3, 10.7).
                loop {
                    self.steps.takes += 1;
                    let n = self.call(exec, server, &Event::Take { room: TAKE_ROOM });
                    if n == 0 || !more(&self.buf) {
                        break;
                    }
                }
                // After the turn's takes, so a close drops no item its wake
                // was for.
                if let Some((resource, _)) = self.extra[ix(server)].filter(|e| e.1 <= exec.now()) {
                    self.extra[ix(server)] = None;
                    let _ = self.call(exec, server, &Event::Close { resource });
                }
            }
            Outside::Deliver { client } => {
                self.steps.delivers += 1;
                let cfg = self.cfg;
                let k = ix(client - cfg.servers);
                self.clients[k].deliver(exec, &cfg, &mut self.steps);
            }
            Outside::ClientTick { client } => {
                self.steps.client_ticks += 1;
                let cfg = self.cfg;
                let k = ix(client - cfg.servers);
                // A down event filed outside phase 4 (a crash, a cut, a loss,
                // a dial no server takes) is taken first.
                self.clients[k].deliver(exec, &cfg, &mut self.steps);
                self.clients[k].tick(exec, &cfg, self.healing, &mut self.steps);
            }
            Outside::End => {}
        }
    }

    /// Steps until the end, running each outside step.
    pub fn run_to_end(&mut self, exec: &mut Exec<FullWorld>) {
        loop {
            match exec.step() {
                Outside::End => return,
                o => self.on(exec, o),
            }
        }
    }
}

/// Whether a take's items end with kind 13: it left items behind.
fn more(items: &[u8]) -> bool {
    let mut r = wire::num::Reader::new(items);
    let mut last = None;
    while !r.is_done() {
        let kind = r.u8().expect("a take's item has its kind");
        let len = r.u32().expect("a take's item has its length");
        r.take(u64::from(len)).expect("a take's item is whole");
        last = Some(kind);
    }
    last == Some(item::MORE)
}

/// Runs one seed whole with the Rust driver: the chaos, then the heal (every
/// cut ended, each server down restarted, calm ticks until settled), then
/// `finish`, then `voters`.
///
/// # Panics
/// A monitor's failure, by its name.
pub fn run_full_seed(exec: &mut Exec<FullWorld>, d: &mut Driver, seed: u64) -> Outcome {
    let cfg = *exec.world().config();
    exec.begin(seed, cfg.chaos);
    d.reset(seed);
    d.run_to_end(exec);
    heal(exec, d);
    let o = finish(exec, d);
    if let Some(red) = voters_end(exec.world()) {
        panic!("{red}");
    }
    o
}

/// The heal: every cut ended, each server down restarted, then calm ticks,
/// one at a time, until every write is answered, every copy of a group is
/// at one index and `voters` (2) holds.
///
/// # Panics
/// When it does not settle in the configuration's calm ticks.
pub fn heal(exec: &mut Exec<FullWorld>, d: &mut Driver) {
    heal_start(exec, d);
    d.run_to_end(exec);
    let mut n = 0;
    while !settled(exec, d) {
        n += 1;
        heal_more(exec, d, n);
        d.run_to_end(exec);
    }
}

/// The heal's start: no new writes, every cut ended and each server down
/// restarted (`Exec::heal`; a server up keeps its life), with no calm tick
/// yet. Then a driver steps to `End`.
pub fn heal_start(exec: &mut Exec<FullWorld>, d: &mut Driver) {
    d.heal();
    exec.set_chaos(Chaos { ticks: exec.now(), ..Chaos::CALM });
    exec.heal();
    exec.world_mut().counters.heal = 0;
}

/// Whether the seed settled: every copy of a group on a server up at one
/// index, and every write the clients made with its final answer.
#[must_use]
pub fn settled(exec: &Exec<FullWorld>, d: &Driver) -> bool {
    exec.world().unsettled(false).is_none() && d.settled() && voters_end(exec.world()).is_none()
}

/// The heal's `n`th calm tick, from 1. Then a driver steps to `End`.
///
/// # Panics
/// Past the configuration's calm ticks: `directory`'s (3) if the world is
/// calm and it fails, else `voters` (2) if all else is calm, else
/// `node-asks` if an ask is still open, else `finish`.
pub fn heal_more(exec: &mut Exec<FullWorld>, d: &Driver, n: u32) {
    let cfg = *exec.world().config();
    if n > cfg.heal_ticks {
        // `directory`'s (3) is read once the world is calm, before any
        // other end check (spec/HEAL.md 5.1).
        let world = exec.world().unsettled(false);
        if let Some(red) = exec.world().directory_end().filter(|_| world.is_none()) {
            panic!("{red}");
        }
        // `voters` (2) once all else is calm (spec/HEAL.md 5.1).
        if let Some(red) = voters_end(exec.world()).filter(|_| world.is_none() && d.settled()) {
            panic!("{red}");
        }
        let open = exec.world().open_asks();
        assert!(
            open.is_empty(),
            "monitor: node-asks: asks with no answer after {} calm ticks: {open:?}",
            cfg.heal_ticks
        );
        let why = world.or_else(|| d.unsettled(|_| false)).unwrap_or_default();
        // A table whose folder was deleted, and nothing else (spec/DISK.md
        // 5.1, *Found*): in words of its own.
        let w = exec.world();
        let gone = cfg.resources.iter().find_map(|r| w.deleted(r));
        let rest = w.unsettled(true).or_else(|| d.unsettled(|n| w.deleted(cfg.resources[ix(n)]).is_some()));
        if let Some(what) = gone.filter(|_| rest.is_none()) {
            panic!("monitor: finish: {what} left it unsettled after {} calm ticks: {why}", cfg.heal_ticks);
        }
        panic!("monitor: finish: not settled after {} calm ticks: {why}", cfg.heal_ticks);
    }
    exec.world_mut().counters.heal = u64::from(n);
    exec.set_chaos(Chaos { ticks: exec.now() + 1, ..Chaos::CALM });
}

/// `finish`: the world's rows and versions, with readers on the readers
/// each server made still held and none left unmade where a wake of
/// Node's was owed a turn at or after they fell due, and no ask left open.
/// Its hash is the seed line's, [`seed_hash`].
///
/// # Panics
/// A monitor's failure, by its name.
pub fn finish(exec: &mut Exec<FullWorld>, d: &Driver) -> Outcome {
    let o = finish_trace(exec, d);
    Outcome { hash: seed_hash(o.hash, exec.world()), ..o }
}

/// [`finish`], with the executive's own trace hash, before the seed line
/// folds the servers' traces into it.
///
/// # Panics
/// A monitor's failure, by its name.
pub fn finish_trace(exec: &mut Exec<FullWorld>, d: &Driver) -> Outcome {
    exec.world().finish(&d.acked(exec.world()));
    if d.readers {
        // A life's start sets its readers due; a turn at or after that tick
        // makes them, and leaves none due. A wake owed a turn at or after
        // that tick, set then or still owed then, owes such a turn: Node
        // wakes its main thread again only after a take, so a server whose
        // turns never come sets one wake and no more. No wake is still owed
        // at the end: the heal waits for every turn owed, and `world` fails
        // one left (server/DESIGN.md 2.1, "No turn owed at the end"). A
        // server with no wake owed from that tick to the end
        // gets no turn, and rightly makes none; nor does one whose readers
        // fall due at the end or after it, when no tick is left.
        let end = exec.now();
        let gone = |k: u32| exec.world().machines.is_gone(k);
        for (k, due) in (0..).zip(&d.reader_at).filter(|(k, _)| !gone(*k)) {
            match (*due, exec.world().last_owed(k, end)) {
                (None, _) => exec.world().holds_readers(k, d.cfg.resources[0]),
                (Some(at), Some(owed)) => assert!(
                    at >= end || owed < at,
                    "monitor: flow: server {k}'s readers fell due at tick {at}, a wake was owed a turn at or after it, and they were never made"
                ),
                (Some(_), None) => {}
            }
        }
    }
    let open = exec.world().open_asks();
    assert!(open.is_empty(), "monitor: node-asks: asks with no answer at the end: {open:?}");
    exec.end()
}

/// `voters` (2), a seed's last check, after every other monitor
/// (spec/HEAL.md 5.1): what is wrong, in words.
#[must_use]
pub fn voters_end(w: &FullWorld) -> Option<String> {
    w.voters_calm()
}

/// The seed line's hash (spec/RECORDER.md 2.7): FNV-1a 64 over the
/// executive's trace hash, then each server's trace digest (FNV-1a 64 over
/// its tapes in life order, a life's in its threads' order, then its
/// journal), each eight bytes little end first, in server order. So a
/// seed's line moves when a tape or a journal does, and with `every`.
#[must_use]
pub fn seed_hash(exec: u64, w: &FullWorld) -> u64 {
    let traces: Vec<(Vec<&[u8]>, &[u8])> =
        (0..w.config().servers).map(|s| (w.trace(s).into_iter().flatten().collect(), w.journal(s).bytes())).collect();
    fold_traces(exec, &traces)
}

/// [`seed_hash`] on the traces themselves: each server's tapes, life 1
/// first, and its journal, in server order.
#[must_use]
pub fn fold_traces(exec: u64, servers: &[(Vec<&[u8]>, &[u8])]) -> u64 {
    let mut line = Fnv::new();
    line.fold_u64(exec);
    for (tapes, journal) in servers {
        let mut server = Fnv::new();
        for t in tapes {
            server.fold(t);
        }
        server.fold(journal);
        line.fold_u64(server.value());
    }
    line.value()
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{fold_traces, run_full_seed, seed_hash, Driver};
    use crate::exec::Exec;
    use crate::full::{FullConfig, FullWorld};
    use alloc::vec::Vec;
    use wire::tape::Fnv;

    /// One server's tapes and journal, owned.
    type Own = (Vec<Vec<u8>>, Vec<u8>);

    fn borrowed(o: &[Own]) -> Vec<(Vec<&[u8]>, &[u8])> {
        o.iter().map(|(t, j)| (t.iter().map(Vec::as_slice).collect(), j.as_slice())).collect()
    }

    /// A base seed whose server 0 or another restarted (two lives or more),
    /// with its executive hash, its traces and the line's hash.
    fn restarted() -> (u64, Vec<Own>, u64) {
        let cfg = FullConfig::BASE;
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        for seed in 1..200 {
            let exec = run_full_seed(&mut e, &mut d, seed).hash;
            let w = e.world();
            if (0..cfg.servers).any(|s| w.life(s) >= 2) {
                let own = (0..cfg.servers)
                    .map(|s| (w.trace(s).iter().flatten().map(|t| t.to_vec()).collect(), w.journal(s).bytes().to_vec()))
                    .collect();
                return (exec, own, seed_hash(exec, w));
            }
        }
        unreachable!("no base seed of 199 restarts a server")
    }

    /// The fold is over the world's own traces, and one changed journal
    /// byte, and separately one changed tape byte, moves it.
    #[test]
    fn the_seed_hash_moves_with_a_journal_byte_and_with_a_tape_byte() {
        let (exec, own, line) = restarted();
        assert_eq!(fold_traces(exec, &borrowed(&own)), line, "the fold of the world's traces is the line's hash");
        for s in 0..own.len() {
            let mut j = own.clone();
            let at = j[s].1.len() / 2;
            j[s].1[at] ^= 1;
            assert_ne!(fold_traces(exec, &borrowed(&j)), line, "server {s}: a journal byte");
            for l in 0..own[s].0.len() {
                let mut t = own.clone();
                let at = t[s].0[l].len() / 2;
                t[s].0[l][at] ^= 1;
                assert_ne!(fold_traces(exec, &borrowed(&t)), line, "server {s} life {}: a tape byte", l + 1);
            }
        }
        assert_ne!(fold_traces(exec ^ 1, &borrowed(&own)), line, "the executive's hash");
    }

    /// The order is fixed: the executive's hash, then each server's digest
    /// in server order, each over its lives in order, then its journal; each
    /// digest eight bytes little end first. The reference builds the bytes
    /// whole, and a swap of two servers or two lives gives another hash.
    #[test]
    fn the_seed_hash_folds_servers_in_order_and_lives_in_order() {
        let (exec, own, line) = restarted();
        let mut digests = Vec::new();
        for (tapes, journal) in &own {
            let whole: Vec<u8> = tapes.iter().flatten().chain(journal).copied().collect();
            let mut f = Fnv::new();
            f.fold(&whole);
            digests.extend_from_slice(&f.value().to_le_bytes());
        }
        let mut f = Fnv::new();
        f.fold(&exec.to_le_bytes());
        f.fold(&digests);
        assert_eq!(f.value(), line, "the documented order");
        let mut servers = own.clone();
        servers.swap(0, 1);
        assert_ne!(fold_traces(exec, &borrowed(&servers)), line, "servers swapped");
        let mut lives = own.clone();
        let s = lives.iter().position(|o| o.0.len() >= 2).expect("a server that restarted");
        lives[s].0.swap(0, 1);
        assert_ne!(fold_traces(exec, &borrowed(&lives)), line, "lives swapped");
    }
}
