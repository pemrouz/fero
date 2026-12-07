//! The monitors of the full-stack world (server/DESIGN.md 5.2; 2.1, as
//! built at S4a). Each fails the seed with `monitor: <name>: ...` at the
//! step that broke it, as the leader-path world's do.
//!
//! - `frames`: every frame a Node sends reads whole under the cap, in
//!   version 1, each message by its verb's strict reader, each `moved` with
//!   its `where`; each batch a Node proposes reads strictly; a frame a
//!   server must refuse closes its link in that step, and one it must take
//!   keeps it, with its asks in their legal form; an `ASK` that came on a
//!   member link never goes out on one (one member hop); a Node never holds
//!   two member links up to one peer.
//! - `world`: a `LinkUp` whose `HELLO` names another project closes its
//!   link in that step.
//! - `node-asks`: each write or hint Node reads on a client link gets one
//!   `ANSWER` on that link, unless the link goes first; a forwarded one gets
//!   it by the first `Tick` at or past its deadline; no `ANSWER` on a client
//!   link answers an ask that is not open.
//! - `raft`: the model's [`RaftMonitor`], on each `Apply` and each gain.
//! - `journal`: each journal pointer a Raft fact or a log read hands Node
//!   names the rows of its batches. The world's (`full.rs`), since it holds
//!   the journals.
//! - `flow`: `Node::faults()` stays empty. Its watch of local readers is
//!   the world's (`full.rs`), since it reads the disks.
//!
//! `finish` is the world's own, at the end of a seed (`full.rs`).

use crate::lead_monitor::RaftMonitor;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use kernel::{Node, NodeOut, BAD_SHAPE, WRONG_PROJECT};
use wire::answer::answer;
use wire::ask::AskKind;
use wire::frame::{self, ANSWER, ASK, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::link::{hello, ping};
use wire::{Keys, Refused};

/// SHAPES 11.7's `moved`.
const MOVED: u8 = 141;

/// An ask a Node read on a client link, still open.
#[derive(Clone, Copy, Debug)]
struct Open {
    /// Field 9, in milliseconds.
    time_left: u64,
    /// Forwarded on a member link: the deadline counts from this Node
    /// time, or from the life's first tick when none yet.
    forwarded: Option<Option<u64>>,
}

/// One server life's view.
#[derive(Debug, Default)]
struct Life {
    /// The last tick's time Node was given, in milliseconds.
    now: Option<u64>,
    /// Open asks, by link and ask number.
    open: BTreeMap<(u32, u64), Open>,
    /// The keys of asks that came on a member link.
    hops: BTreeSet<HopKey>,
    /// Member links up, each its peer's member id.
    members: BTreeMap<u32, [u8; 16]>,
}

/// What the monitors read of a step's input, copied out of it before the
/// step takes it.
#[derive(Clone, Copy, Debug)]
pub enum Seen<'a> {
    LinkUp {
        link: u32,
        hello: &'a [u8],
    },
    LinkDown {
        link: u32,
    },
    Frame {
        link: u32,
        bytes: &'a [u8],
    },
    /// A tick, in milliseconds of the steady clock.
    Tick {
        ms: u64,
    },
    Apply {
        resource: [u8; 16],
        group: u16,
        index: u64,
        term: u64,
        data: &'a [u8],
    },
    Gained {
        resource: [u8; 16],
        group: u16,
        term: u64,
    },
    Other,
}

/// What the world tells the monitors about a step's links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Client,
    Member,
}

/// The monitors of one seed.
#[derive(Debug, Default)]
pub struct Monitor {
    lives: BTreeMap<u32, Life>,
    raft: BTreeMap<([u8; 16], u16), RaftMonitor>,
    keys: Keys,
    /// Counts for the seed line and the tests.
    pub counts: Counts,
}

/// What the monitors saw, for the tests' coverage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub asks: u64,
    pub answers: u64,
    pub forwards: u64,
    pub refused_frames: u64,
    pub legal_again: u64,
    pub other_project: u64,
    pub applies: u64,
    /// Journal pointers the `journal` monitor checked.
    pub pointers: u64,
}

/// What a server must do with a frame on a link: close it, or keep it with
/// these asks, each its flags and its legal body; none when the frame holds
/// a verb slice 1 does not name, whose fate the monitor leaves alone.
fn expect(bytes: &[u8], role: Role, keys: &mut Keys) -> Option<Expected> {
    let Ok(f) = frame::read(bytes, frame::CAP) else { return Some((true, Vec::new(), false)) };
    if f.head.version != frame::VERSION {
        return Some((true, Vec::new(), false));
    }
    let mut asks = Vec::new();
    let mut again = false;
    for m in f.messages() {
        let ok = match m.verb {
            HELLO | SNAP | DELTA => false,
            ANSWER => role == Role::Member && answer(m.flags, m.body, keys).is_ok(),
            ASK => match wire::ask::ask(m.flags, m.body, keys) {
                Ok(_) => {
                    asks.push((m.flags, m.body.to_vec()));
                    true
                }
                Err(Refused::LongVarint | Refused::IntAsFloat | Refused::OtherNan) => {
                    let mut legal = Vec::new();
                    let ok = wire::again::ask(m.flags, m.body, &mut legal).is_ok()
                        && wire::ask::ask(m.flags, &legal, keys).is_ok();
                    if ok {
                        asks.push((m.flags, legal));
                        again = true;
                    }
                    ok
                }
                Err(_) => false,
            },
            SUB => wire::flow::sub(m.body).is_ok(),
            END => wire::flow::end(m.body).is_ok(),
            PING => ping(m.flags, m.body).is_ok(),
            _ => return None,
        };
        if !ok {
            return Some((true, Vec::new(), false));
        }
    }
    Some((false, asks, again))
}

/// A write's key, as one member hop reads it: stream, number, copy, call
/// id. A writer's call ids count its attempts under its stream, so no two
/// copies of a stream share one.
/// A write's copy across hops: its stream, number, copy and call id.
type HopKey = (u64, u64, u64, u64);

/// What a frame asks of a server: close the link; or keep it with these
/// asks, each its flags and legal body, and whether one came in a form
/// read again.
type Expected = (bool, Vec<(u8, Vec<u8>)>, bool);

fn key_of(a: &wire::ask::Ask<'_>) -> HopKey {
    (a.stream, a.number, a.copy, a.call_id)
}

impl Monitor {
    /// A new seed.
    pub fn reset(&mut self) {
        self.lives.clear();
        self.raft.clear();
        self.counts = Counts::default();
    }

    /// A server's life ended: what it held open goes with it.
    pub fn life_ends(&mut self, server: u32) {
        self.lives.remove(&server);
    }

    /// The asks still open on a server, each its link and ask number.
    #[must_use]
    pub fn open_asks(&self, server: u32) -> Vec<(u32, u64)> {
        self.lives.get(&server).map(|l| l.open.keys().copied().collect()).unwrap_or_default()
    }

    /// Checks one Node step. `role` gives a link's role, none for a link the
    /// world does not know (a local link, or one already gone).
    pub fn step(
        &mut self,
        server: u32,
        input: &Seen<'_>,
        out: &NodeOut,
        node: &Node,
        role: &dyn Fn(u32) -> Option<Role>,
    ) {
        let life = self.lives.entry(server).or_default();
        let closed: BTreeSet<u32> = out.closed.iter().map(|c| c.0).collect();
        let mut read_now: Vec<(u32, u64, HopKey)> = Vec::new();
        match input {
            Seen::LinkUp { link, hello: h } => match hello(h) {
                Ok(hl) if hl.project != "shop" => {
                    self.counts.other_project += 1;
                    assert!(
                        out.closed.contains(&(*link, WRONG_PROJECT)),
                        "monitor: world: server {server} took link {link}, whose HELLO names project {:?}",
                        hl.project
                    );
                }
                Ok(hl) if role(*link) == Some(Role::Member) && !closed.contains(link) => {
                    life.members.insert(*link, hl.member);
                }
                _ => {}
            },
            Seen::LinkDown { link } => {
                life.open.retain(|(l, _), _| l != link);
                life.members.remove(link);
            }
            Seen::Frame { link, bytes } => {
                if let Some(r) = role(*link) {
                    if let Some((close, want, again)) = expect(bytes, r, &mut self.keys) {
                        if close {
                            self.counts.refused_frames += 1;
                            assert!(
                                out.closed.contains(&(*link, BAD_SHAPE)),
                                "monitor: frames: server {server} kept link {link} after a frame it must refuse"
                            );
                        } else {
                            assert!(
                                !out.closed.contains(&(*link, BAD_SHAPE)),
                                "monitor: frames: server {server} closed link {link} on a frame it must take"
                            );
                        }
                        let got: Vec<(u8, Vec<u8>)> =
                            node.asks().filter(|a| a.0 == *link).map(|a| (a.1, a.2.to_vec())).collect();
                        assert!(
                            got == want,
                            "monitor: frames: server {server} link {link}: the asks taken are not the frame's, in their legal form"
                        );
                        if again {
                            self.counts.legal_again += 1;
                        }
                    }
                    for (l, flags, body) in node.asks() {
                        if l != *link {
                            continue;
                        }
                        let a = wire::ask::ask(flags, body, &mut self.keys).expect("an ask taken reads");
                        match r {
                            Role::Member if a.kind == AskKind::Write => {
                                life.hops.insert(key_of(&a));
                            }
                            Role::Member => {}
                            Role::Client if matches!(a.kind, AskKind::Write | AskKind::Hint) => {
                                read_now.push((l, a.ask, key_of(&a)));
                                let o = Open { time_left: a.time_left, forwarded: None };
                                assert!(
                                    life.open.insert((l, a.ask), o).is_none(),
                                    "monitor: node-asks: server {server} link {l} read ask {} twice",
                                    a.ask
                                );
                                self.counts.asks += 1;
                            }
                            Role::Client => {}
                        }
                    }
                }
            }
            Seen::Tick { ms } => {
                let now = *ms;
                life.now = Some(now);
                for o in life.open.values_mut() {
                    if o.forwarded == Some(None) {
                        o.forwarded = Some(Some(now));
                    }
                }
            }
            Seen::Apply { resource, group, index, term, data } => {
                let mut d = crate::trace::Trace::new();
                d.varint(*term);
                d.bytes(data);
                let m = self.raft.entry((*resource, *group)).or_default();
                let _ = m.applies(u32::from(*group), server, *index, d.value());
                self.counts.applies += 1;
            }
            Seen::Gained { resource, group, term } => {
                self.raft.entry((*resource, *group)).or_default().leads(
                    u32::from(*group),
                    *term,
                    u64::from(server) + 1,
                );
            }
            Seen::Other => {}
        }

        // What the step sent.
        for (link, f) in &out.frames {
            let read = frame::read(f, frame::CAP).unwrap_or_else(|r| {
                panic!("monitor: frames: server {server} sent link {link} a frame that does not read: {r:?}")
            });
            assert!(
                read.head.version == frame::VERSION,
                "monitor: frames: server {server} sent a frame of version {}",
                read.head.version
            );
            let r = role(*link);
            for m in read.messages() {
                match m.verb {
                    ANSWER => {
                        let a = answer(m.flags, m.body, &mut self.keys).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent an ANSWER that does not read: {e:?}")
                        });
                        assert!(
                            a.code != MOVED || a.moved_to.is_some(),
                            "monitor: frames: server {server} sent `moved` with no `where`"
                        );
                        if r == Some(Role::Client) {
                            assert!(
                                life.open.remove(&(*link, a.ask)).is_some(),
                                "monitor: node-asks: server {server} answered ask {} on link {link}, which is not open",
                                a.ask
                            );
                            self.counts.answers += 1;
                        }
                    }
                    ASK => {
                        let a = wire::ask::ask(m.flags, m.body, &mut self.keys).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent an ASK that does not read: {e:?}")
                        });
                        if r == Some(Role::Member) && a.kind == AskKind::Write {
                            let k = key_of(&a);
                            assert!(
                                !life.hops.contains(&k),
                                "monitor: frames: server {server} sent on member link {link} an ask that came on one (one member hop): {k:?}, kind {:?}, after {input:?}",
                                a.kind
                            );
                            for (l, n, rk) in &read_now {
                                if *rk == k {
                                    if let Some(o) = life.open.get_mut(&(*l, *n)) {
                                        o.forwarded = Some(life.now);
                                        self.counts.forwards += 1;
                                    }
                                }
                            }
                        }
                    }
                    SNAP => {
                        let _ = wire::flow::snap(m.flags, m.body, &mut self.keys).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent a SNAP that does not read: {e:?}")
                        });
                    }
                    DELTA => {
                        let _ = wire::flow::delta(m.body, &mut self.keys).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent a DELTA that does not read: {e:?}")
                        });
                    }
                    END => {
                        let _ = wire::flow::end(m.body).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent an END that does not read: {e:?}")
                        });
                    }
                    PING => {
                        let _ = ping(m.flags, m.body).unwrap_or_else(|e| {
                            panic!("monitor: frames: server {server} sent a PING that does not read: {e:?}")
                        });
                    }
                    v => panic!("monitor: frames: server {server} sent verb {v:#x}"),
                }
            }
        }
        for (_, _, batch) in &out.proposals {
            let _ = wire::batch::read(batch, &mut self.keys).unwrap_or_else(|e| {
                panic!("monitor: frames: server {server} proposed a batch that does not read: {e:?}")
            });
        }
        for (link, _) in &out.closed {
            life.open.retain(|(l, _), _| l != link);
            life.members.remove(link);
        }
        if let Seen::Tick { .. } = input {
            let now = life.now.unwrap_or(0);
            for ((l, n), o) in &life.open {
                if let Some(Some(base)) = o.forwarded {
                    assert!(
                        base + o.time_left > now,
                        "monitor: node-asks: server {server} link {l}: forwarded ask {n} has no answer at its deadline, {} ms",
                        base + o.time_left
                    );
                }
            }
        }
        let mut peers = BTreeSet::new();
        for id in life.members.values() {
            assert!(peers.insert(*id), "monitor: frames: server {server} holds two member links up to one peer");
        }
        assert!(node.faults().is_empty(), "monitor: flow: server {server}: {}", fault_text(node));
    }
}

fn fault_text(node: &Node) -> String {
    format!("{:?}", node.faults())
}
