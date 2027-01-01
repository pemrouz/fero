//! Links and frames (server/DESIGN.md 2.11).
//!
//! A link is a connection to one peer: a member of the cluster or a
//! client. Node takes the peer's `HELLO` when the link comes up
//! (`links.2`), a member's into its table of machines, which keeps one
//! link a machine (`links.1`, `members.rs`), but for one of another start of
//! this server's own root, which is no machine (spec/DISK.md 2.13); it takes
//! each frame whole, read into its parts, before any of it goes on, and closes the link `bad-shape` on
//! any fault (`links.3`). An `ASK` in a form with one meaning that is not
//! the legal one is written in its legal form before anything reads it
//! (`links.5`). Every frame Node makes carries its protocol version
//! (`cluster-version.1`).
//!
//! A frame's parts come from the link thread that read it (`links.8`;
//! spec/SHELL.md 2.2), lent for the step, and this file runs no frame read
//! and no ask read of its own: a frame stepped with no parts (the world, a
//! replay, the kernel's tests) is read into parts here by
//! `wire::parts::read`, the link thread's own function, and then walked
//! the same way.
//!
//! A frame's asks, and the answers a member sends to relayed asks, are
//! kept in the order they came, for the routing (`route.rs`) and the
//! relays (`relay.rs`), and its `SUB`s and `END`s, for `flow` (`live.rs`).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use rule::rule;
use wire::ask::AskKind;
use wire::frame::{self, Splice, ANSWER, ASK, CREDIT, END, LISTING, PING, SUB, TRANSFER};
use wire::link::{put_hello, Hello, Role};
use wire::num::len64;
use wire::parts::{Limits, Part, Parts};
use wire::slot::{fnv1a64, fnv1a64_on};
use wire::Keys;

use crate::consensus::verbs;
use crate::members::{Fx, Machines, Who};
use crate::node::{NodeOut, LOCAL};

pub use wire::code::{BAD_SHAPE, ENDED, WRONG_CLUSTER, WRONG_PROJECT};

/// The bit of a link's number that names a link this server dialled to
/// a directory at a `rendezvous` address (spec/HEAL.md 2.13): its peer's
/// `HELLO` is the directory's own, of role 3 and no project, and no other
/// link takes one, so a peer that dials this server cannot pass for a
/// directory.
pub const DIRECTORY: u32 = 1 << 30;

/// The protocol version Node speaks: the one version of slice 1 (SHAPES
/// 7.1 field 2).
pub const VERSION: u8 = frame::VERSION;

/// One link that is up: its peer's kind, and a member's server number,
/// none for another start of this server's root, and peer id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Link {
    role: Role,
    server: Option<u32>,
    peer: u64,
}

/// The links that are up, the last frame's asks in their legal form and
/// its answers, and the room the frame read reuses.
#[derive(Debug, Default)]
pub(crate) struct Links {
    /// Each link that is up, by its number.
    up: BTreeMap<u32, Link>,
    /// How many of them are directory links: with none, a tick looks for
    /// none (spec/HEAL.md 2.13, "Announcements").
    directories: u32,
    /// The asks and answers of the last step, their legal bodies one
    /// after another.
    asks: Vec<u8>,
    /// Each of them: its link, its verb, its flags, and where its body
    /// starts and ends in `asks`.
    spans: Vec<KeptMessage>,
    /// The ask number of the last call each link sent: the next one must be
    /// above it (SHAPES 7.5 field 1). A member's threads count apart, each
    /// under its tag, so a member link has one a thread.
    last_call: BTreeMap<(u32, u64), u64>,
    /// The room the read that encodes again writes into.
    room: Vec<u8>,
    /// The parts of a frame Node reads itself, their room kept.
    parts: Parts,
    /// The parts the link thread read, lent for one step
    /// ([`crate::Node::step_frame`]); `lent` while they stand for the
    /// frame.
    given: Parts,
    lent: bool,
    /// Whether `parts` are the next frame's already ([`Links::reads`]).
    ahead: bool,
    /// The room the strict reads keep a wide object's keys in.
    keys: Keys,
    /// This server's peer id: a member's Raft verbs are read once it is
    /// known.
    me: Option<u64>,
    /// The links to the root's other starts, each with its peer's member
    /// name (spec/DISK.md 2.13).
    siblings: Vec<(Option<u32>, [u8; 16])>,
    /// The last frame's `PING`s from members: each member's server
    /// number, its clock (for writer time) and its flags.
    pings: Vec<(u32, u64, u8)>,
    /// The client's link the last frame came on, if it held a `PING`.
    asked: Option<u32>,
    /// The marks of the strict reads of the last frame's members' batches,
    /// in the order they came (`batch-checksum.1`; spec/SHELL.md 2.6).
    marks: Vec<Option<wire::batch::Checked>>,
    /// Whether a member's link went down in this step: the relays on it
    /// end then (server/DESIGN.md 2.5, "The leader's link down").
    fell: bool,
    /// Each member's link that went down since the table of machines last
    /// took them: its server number and its link.
    dropped: Vec<(u32, u32)>,
}

impl Links {
    /// This server's peer id, which a member's Raft verbs name (spec/SHELL.md 2.6).
    pub(crate) fn know(&mut self, me: u64) {
        self.me = Some(me);
    }

    /// Forgets the last step's asks, and its links down.
    pub(crate) fn clear(&mut self) {
        self.fell = false;
        self.asks.clear();
        self.spans.clear();
        self.pings.clear();
        self.asked = None;
        self.marks.clear();
    }

    /// A link comes up, with its peer's `HELLO` body; a member's goes to
    /// the table of machines `m`, at steady time `now`, its effects into
    /// `fx`, and one the table refuses, or of a name `hosts` does not
    /// name, is closed `wrong-cluster`.
    ///
    /// # Panics
    /// When `link` is up already: the caller's fault.
    pub(crate) fn up(
        &mut self,
        link: u32,
        hello: &[u8],
        project: &str,
        (m, now, fx): (&mut Machines, u64, &mut Fx),
        out: &mut NodeOut,
    ) {
        assert!(
            link & LOCAL == 0,
            "kernel: LinkUp for link {link}, past 2^31, is the caller's fault: Node names a local link with bit 31 \
             (server/DESIGN.md 2.10)"
        );
        assert!(
            !self.up.contains_key(&link),
            "kernel: LinkUp for link {link}, which is up, is the caller's fault (server/DESIGN.md 2.5)"
        );
        // A member port takes no directory link, and a link dialled to a
        // directory takes the directory's own `HELLO` alone (SHAPES 7.3, "A
        // directory link's `HELLO`s").
        let dialled = link & DIRECTORY != 0;
        let h = match wire::link::hello(hello) {
            Ok(h)
                if h.version == VERSION
                    && (h.role == Role::Directory) == dialled
                    && (!dialled || h.project.is_empty()) =>
            {
                h
            }
            _ => {
                out.closed.push((link, BAD_SHAPE));
                return;
            }
        };
        // `links.2`: a peer of another project is refused. Off, it is taken.
        // A directory serves every project of its box and names none
        // (V5-83).
        if !dialled && rule!("links.2", h.project != project, off = false) {
            out.closed.push((link, WRONG_PROJECT));
            return;
        }
        let mut l = Link { role: h.role, server: None, peer: 0 };
        let mine = m.get(m.me()).filter(|r| r.who.is_some_and(|w| w.disk == h.disk && w.name != h.member));
        if let Some(mine) = mine.filter(|_| h.role == Role::Member) {
            self.siblings.retain(|s| *s != (None, h.member));
            self.siblings.push((Some(link), h.member));
            l.peer = mine.peer;
        } else if h.role == Role::Member {
            // A name `hosts` does not name, while it names any, is refused,
            // as `io` refuses it (HEAL 2.1, "The table's rows").
            if !m.named(&h.member) {
                out.closed.push((link, WRONG_CLUSTER));
                return;
            }
            let Ok(n) = m.up(link, Who { name: h.member, disk: h.disk }, now, fx) else {
                out.closed.push((link, WRONG_CLUSTER));
                return;
            };
            l.server = Some(n);
            l.peer = m.get(n).map_or(0, |r| r.peer);
        }
        self.directories += u32::from(dialled);
        self.up.insert(link, l);
    }

    /// A link goes down. One that is not up changes nothing.
    pub(crate) fn down(&mut self, link: u32) {
        if let Some(l) = self.up.remove(&link) {
            self.last_call.retain(|(of, _), _| *of != link);
            self.directories -= u32::from(link & DIRECTORY != 0);
            self.fell |= l.role == Role::Member;
            match l.server {
                Some(n) => self.dropped.push((n, link)),
                None => {
                    let of = self.siblings.iter().position(|s| s.0 == Some(link));
                    if let Some((_, name)) = of.map(|at| self.siblings.swap_remove(at)) {
                        if self.sibling(&name).is_none() {
                            self.siblings.push((None, name));
                        }
                    }
                }
            }
        }
    }

    /// Closes a link with `code`.
    pub(crate) fn close(&mut self, link: u32, code: u8, out: &mut NodeOut) {
        self.down(link);
        out.closed.push((link, code));
    }

    /// Whether a frame taken in part reads whole: the tape keeps only the
    /// messages taken of one that does (SHAPES 10.4, "A frame in part"), so
    /// this is asked before the record. One with no parts lent is read here,
    /// once, for the step too.
    pub(crate) fn reads(&mut self, link: u32, bytes: &[u8]) -> bool {
        if !self.lent {
            // On a link that is not up the step changes nothing, so any
            // peer's kind will do.
            let role = self.up.get(&link).map_or(Role::Member, |l| l.role);
            self.ahead = self.parse(role, bytes, false);
        }
        self.lent || self.ahead
    }

    /// A frame received on `link`. One on a link that is not up changes
    /// nothing, since a frame can come after its link closed. With `only`,
    /// a rising list, this thread takes the messages at those places alone
    /// (tape kind 25; spec/SHELL.md 2.15), each walked by its part. With
    /// `cut` the bytes are the part of a frame a tape holds, for a replay,
    /// and every message there is taken.
    pub(crate) fn frame(&mut self, link: u32, bytes: &[u8], only: Option<&[u8]>, cut: bool, out: &mut NodeOut) {
        let ahead = core::mem::take(&mut self.ahead);
        let Some(l) = self.up.get(&link).copied() else {
            return;
        };
        // Its parts are the link thread's, those read ahead or read here.
        let lent = self.lent;
        let read = lent || ahead || self.parse(l.role, bytes, cut);
        let parts = core::mem::take(if lent { &mut self.given } else { &mut self.parts });
        // A frame that did not read is walked as far as it read, which
        // only `links.3` off lets go on.
        let only: Option<Vec<u64>> = only.map(|o| wire::tape::rising(o).collect());
        let taken = |k: &u64| only.as_ref().is_none_or(|o| o.binary_search(k).is_ok());
        let walked = (0u64..)
            .zip(parts.messages.iter())
            .filter(|(k, _)| taken(k))
            .all(|(_, p)| self.walk(link, l, p, parts.body(bytes, p)));
        *(if lent { &mut self.given } else { &mut self.parts }) = parts;
        // `links.3`: a frame that does not decode closes its link, and none
        // of it goes on. Off, the link stays up and what was read goes on.
        if rule!("links.3", !(read && walked), off = false) {
            self.clear();
            self.close(link, BAD_SHAPE, out);
        }
    }

    /// The link thread's parts of the next frame, lent for its step: they
    /// stand for the frame unless they hold no message, which a link
    /// thread gives for a frame it did not read (`links.3` off there), and
    /// which Node then reads itself. `parts` gets Node's room back.
    pub(crate) fn lend_parts(&mut self, parts: &mut Parts) {
        core::mem::swap(&mut self.given, parts);
        self.lent = !self.given.messages.is_empty();
    }

    /// The lent parts go back to their caller after the step.
    pub(crate) fn give_parts_back(&mut self, parts: &mut Parts) {
        core::mem::swap(&mut self.given, parts);
        self.lent = false;
    }

    /// Reads `bytes`, a frame or with `cut` the part of one, into `parts`:
    /// the link thread's read, with Node's own limits. Whether it reads.
    fn parse(&mut self, role: Role, bytes: &[u8], cut: bool) -> bool {
        // The frame's cap, no batch cap and no bound, since `links.4`'s
        // batch half is read at the link thread and `links.7` at a Raft
        // verb's check below. `links.5`: a form with one meaning is written
        // again in its legal form. Off, it is kept as sent, and the strict
        // read refuses it.
        let limits = Limits {
            version: VERSION,
            frame: frame::CAP,
            batch: u64::MAX,
            bound: u64::MAX,
            again: rule!("links.5", true, off = false),
        };
        let read = if cut { wire::parts::read_part } else { wire::parts::read };
        read(bytes, role, &limits, &mut self.keys, &mut self.room, &mut self.parts).is_ok()
    }

    /// One message of a frame read, by its part: its legal body is `body`.
    fn walk(&mut self, link: u32, l: Link, p: &Part, body: &[u8]) -> bool {
        match p.verb {
            // A member's clock, for writer time; a client's question.
            PING => match wire::link::ping(p.flags, body) {
                Ok(ping) => {
                    match (l.role, l.server) {
                        (Role::Member, Some(n)) => self.pings.push((n, ping.clock, p.flags)),
                        (Role::Client, _) => self.asked = Some(link),
                        _ => {}
                    }
                    true
                }
                Err(_) => false,
            },
            ASK => self.take_ask(link, l.role, p, body),
            // A directory's answer to a lookup, which the read takes only
            // from a directory: Node makes no lookup, so it is passed over.
            LISTING => l.role == Role::Directory,
            // An answer to a relayed ask, which the read takes only from a
            // member, for the relays; a `SUB` and an `END`, for `flow`;
            // each kept in the frame's order.
            ANSWER | SUB | END => self.keep(link, p.verb, p.flags, body),
            // A credit, which the read takes only from a client: a link's,
            // whose count its link thread keeps (spec/SURFACE.md 5.19 pick
            // 2), or a log reader's own, which the hub routes to its sub's
            // thread, kept for `flow` (spec/LOG.md pick 8).
            CREDIT => self.keep(link, p.verb, p.flags, body),
            // A Raft verb (SHAPES 7.4), from a member, read
            // under `links.7`'s bound and naming the link's member and this
            // server (spec/SHELL.md 2.6).
            // One between two starts of one root is a read index's alone,
            // or the ask for a group, which no member sends yet
            // (spec/DISK.md 2.13, 2.14).
            v if verbs::is_verb(v) => {
                let named = if l.server.is_some() { v != TRANSFER } else { verbs::beside(v, p.flags) };
                named && self.take_verb(link, l.peer, v, p.flags, body)
            }
            // The read refused every other verb.
            _ => false,
        }
    }

    /// A member's Raft verb: read, its sender the link's member, `from`,
    /// and its receiver this server, and kept as it came. Before the links
    /// know this server ([`Links::know`], at Node's start) none is taken.
    fn take_verb(&mut self, link: u32, from: u64, verb: u8, flags: u8, body: &[u8]) -> bool {
        let Some(me) = self.me else { return false };
        verbs::check(verb, flags, body, (from, me), &mut self.keys, &mut self.marks)
            && self.keep(link, verb, flags, body)
    }

    /// The last frame's `PING`s from a member, each the member's server
    /// number, the clock it read and its flags.
    pub(crate) fn pings(&self) -> &[(u32, u64, u8)] {
        &self.pings
    }

    /// The client's link the last frame came on, if it held a `PING`.
    pub(crate) const fn asked(&self) -> Option<u32> {
        self.asked
    }

    /// The marks of the strict reads of the last frame's members' batches,
    /// in the order they came.
    pub(crate) fn marks(&self) -> &[Option<wire::batch::Checked>] {
        &self.marks
    }

    /// The Raft verbs the last frame brought, each its link, its verb, its
    /// flags and its body, in the order they came.
    pub(crate) fn verbs(&self) -> impl Iterator<Item = (u32, u8, u8, &[u8])> {
        self.spans
            .iter()
            .filter(|k| verbs::is_verb(k.verb))
            .map(|k| (k.link, k.verb, k.flags, &self.asks[wire::num::ix64(k.from)..wire::num::ix64(k.to)]))
    }

    /// An `ASK`, read already: kept in its legal form, its kind and its
    /// number from its part. One with no kind is a member's of kind 6,
    /// a group record for the home group's leader (SHAPES 7.5).
    fn take_ask(&mut self, link: u32, role: Role, p: &Part, body: &[u8]) -> bool {
        let Some((kind, _)) = p.ask else { return self.keep(link, ASK, p.flags, body) };
        // A link's calls come with rising ask numbers (SHAPES 7.5 field
        // 1), a member's those of each of its threads; one that repeats or
        // falls breaks the link's rule, and the link closes as for any bad
        // frame (`links.3`).
        if kind == AskKind::Call {
            let last = (link, if role == Role::Member { crate::hub::tagged(p.number) } else { 0 });
            if self.last_call.insert(last, p.number).is_some_and(|n| p.number <= n) {
                return false;
            }
        }
        self.keep(link, ASK, p.flags, body)
    }

    /// Keeps a message's body as it came.
    fn keep(&mut self, link: u32, verb: u8, flags: u8, body: &[u8]) -> bool {
        let from = len64(&self.asks);
        self.asks.extend_from_slice(body);
        self.spans.push(KeptMessage { link, verb, flags, from, to: len64(&self.asks) });
        true
    }

    /// The last step's asks, in their legal form.
    pub(crate) fn asks(&self) -> Asks<'_> {
        Asks { links: self, at: 0 }
    }

    /// Lends out the last step's asks and answers, with where each sits,
    /// so the routing can read them while it changes Node; [`Links::lend_back`]
    /// gives them back.
    pub(crate) fn lend(&mut self) -> (Vec<u8>, Vec<KeptMessage>) {
        (core::mem::take(&mut self.asks), core::mem::take(&mut self.spans))
    }

    /// Takes back what [`Links::lend`] lent.
    pub(crate) fn lend_back(&mut self, asks: Vec<u8>, spans: Vec<KeptMessage>) {
        self.asks = asks;
        self.spans = spans;
    }

    /// The kind of the peer on `link`, when it is up.
    pub(crate) fn role(&self, link: u32) -> Option<Role> {
        self.up.get(&link).map(|l| l.role)
    }

    /// The server number of the member on `link`, while it is a member's
    /// link that is up.
    pub(crate) fn server_of(&self, link: u32) -> Option<u32> {
        self.up.get(&link)?.server
    }

    /// A link to the start of this server's root whose member name is
    /// `name`, while one is up.
    pub(crate) fn sibling(&self, name: &[u8; 16]) -> Option<u32> {
        self.siblings.iter().find(|s| s.1 == *name)?.0
    }

    /// Whether the last link to that start has gone down, and none is up.
    pub(crate) fn sibling_fell(&self, name: &[u8; 16]) -> bool {
        self.siblings.contains(&(None, *name))
    }

    /// Whether `link` is up.
    pub(crate) fn is_up(&self, link: u32) -> bool {
        self.up.contains_key(&link)
    }

    /// Each member's link that went down since the last call, its server
    /// number and its link, for the table of machines; emptied, its room
    /// kept.
    pub(crate) fn dropped(&mut self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.dropped.drain(..)
    }

    /// Whether a member's link went down in this step.
    pub(crate) fn fell(&self) -> bool {
        self.fell
    }

    /// The directory links that are up, by number.
    pub(crate) fn directories(&self) -> impl Iterator<Item = u32> + '_ {
        self.up.range(DIRECTORY..LOCAL).map(|(&link, _)| link)
    }

    /// Whether any directory link is up.
    pub(crate) fn any_directory(&self) -> bool {
        self.directories > 0
    }
}

/// One message kept from the last step's frame: its link, its verb, its
/// flags, and where its body starts and ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeptMessage {
    pub(crate) link: u32,
    pub(crate) verb: u8,
    pub(crate) flags: u8,
    pub(crate) from: u64,
    pub(crate) to: u64,
}

/// The asks of the last step, each its link, its flags and its body in
/// its legal form, in the order they came ([`crate::Node::asks`]).
#[derive(Clone, Copy, Debug)]
pub struct Asks<'a> {
    links: &'a Links,
    at: u32,
}

impl<'a> Iterator for Asks<'a> {
    type Item = (u32, u8, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let k = *self.links.spans.get(wire::num::ix(self.at))?;
            self.at += 1;
            if k.verb == ASK {
                return Some((k.link, k.flags, &self.links.asks[wire::num::ix64(k.from)..wire::num::ix64(k.to)]));
            }
        }
    }
}

/// Writes into `out` Node's `HELLO` for `link`, one whole frame: its
/// project, version 1, lowest 1, role member (a caller's role 3 on a link
/// to a directory, SHAPES 7.3), its member id and disk id, the link's nonce
/// (`links.2`'s server half), and no code hash or fold version, until Node
/// holds a build's (spec/HEAL.md 2.14). The link layer sends it once, first.
pub(crate) fn hello(project: &str, member: [u8; 16], disk: [u8; 16], seed: &[u8; 16], link: u32, out: &mut Vec<u8>) {
    frame::begin(out);
    let n = nonce(seed, link);
    let h = if link & DIRECTORY == 0 {
        Hello::member(project, VERSION, member, disk, n)
    } else {
        Hello::caller(project, VERSION, member, disk, n)
    };
    put_hello(out, &h).expect("kernel: a project's name past 4 GiB does not fit a HELLO");
    seal(out, &[]);
}

/// The nonce of `link`: FNV-1a 64 over the seed, the link's number and the
/// byte 0, then the same with the byte 1, each hash low byte first. Fresh
/// for each link of a life, since a caller never gives two links of one
/// life the same number.
fn nonce(seed: &[u8; 16], link: u32) -> [u8; 16] {
    crate::found::halves(fnv1a64_on(fnv1a64(seed), &link.to_le_bytes()))
}

/// Seals the frame begun in `out` with Node's version, the one sealer of
/// every frame Node makes; `parts` are the shared parts of `flow`'s
/// messages that go in its gaps (`wire::frame::seal`).
pub(crate) fn seal(out: &mut [u8], parts: &[Splice]) {
    // `cluster-version.1`: every frame carries its sender's protocol
    // version. Off, version 0.
    let version = rule!("cluster-version.1", VERSION, off = 0);
    frame::seal(out, version, parts).expect("kernel: a frame Node makes fits its header");
}
