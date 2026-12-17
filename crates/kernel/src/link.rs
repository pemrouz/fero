//! Links and frames (server/DESIGN.md 2.11, as built at S3a).
//!
//! A link is a connection to one peer: a member of the cluster or a
//! client. Node keeps one link a peer (`links.1`), takes the peer's `HELLO`
//! when the link comes up (`links.2`), reads each frame whole before any
//! of it goes on, and closes the link `bad-shape` on any fault
//! (`links.3`). An `ASK` in a form with one meaning that is not the legal
//! one is written in its legal form before anything reads it (`links.5`).
//! Every frame Node makes carries its protocol version (`cluster-version.1`).
//!
//! A frame's asks, and the answers a member sends to relayed asks, are
//! kept in the order they came, for the routing (`route.rs`) and the
//! relays (`relay.rs`), and since S3f its `SUB`s and `END`s, for `flow`
//! (`live.rs`).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use rule::rule;
use wire::ask::{ask, AskKind};
use wire::frame::{self, Splice, ANSWER, ASK, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::link::{put_hello, Hello, Role};
use wire::num::len64;
use wire::slot::fnv1a64;
use wire::{Keys, Refused};

use crate::consensus::verbs;
use crate::node::{NodeOut, LOCAL};

/// The protocol version Node speaks: the one version of slice 1 (SHAPES
/// 7.1 field 2).
pub const VERSION: u8 = frame::VERSION;

/// SHAPES 11.7's `bad-shape`: a `HELLO` or a frame that does not decode.
pub const BAD_SHAPE: u8 = 5;

/// SHAPES 11.7's `ended`: a link that a newer link to the same peer
/// replaced.
pub const ENDED: u8 = 102;

/// SHAPES 11.7's `wrong-project`: a peer of another project.
pub const WRONG_PROJECT: u8 = 123;

/// One link that is up: its peer's kind, and a member's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Link {
    role: Role,
    member: [u8; 16],
}

/// The links that are up, the last frame's asks in their legal form and
/// its answers, and the room the frame read reuses.
#[derive(Debug, Default)]
pub(crate) struct Links {
    /// Each link that is up, by its number.
    up: BTreeMap<u32, Link>,
    /// Each member's one link, by the member's id (`links.1`).
    members: BTreeMap<[u8; 16], u32>,
    /// The asks and answers of the last step, their legal bodies one
    /// after another.
    asks: Vec<u8>,
    /// Each of them: its link, its verb, its flags, and where its body
    /// starts and ends in `asks`.
    spans: Vec<Kept>,
    /// The ask number of the last call each client link sent: the next one
    /// must be above it (SHAPES 7.5 field 1).
    last_call: BTreeMap<u32, u64>,
    /// The room the read that encodes again writes into.
    room: Vec<u8>,
    /// The room the strict reads keep a wide object's keys in.
    keys: Keys,
    /// Under `Inside`, this server's peer id and each member's, by its
    /// member id: a member's Raft verbs are read then (since H4b).
    ids: Option<(u64, BTreeMap<[u8; 16], u64>)>,
    /// The last frame's `PING`s from members: each member's id and its
    /// clock (since H4b, for writer time).
    pings: Vec<([u8; 16], u64)>,
    /// The marks of the strict reads of the last frame's members' batches,
    /// in the order they came (`batch-checksum.1`; spec/SHELL.md 2.6,
    /// "Before H4c's switch").
    marks: Vec<Option<wire::batch::Checked>>,
}

impl Links {
    /// Under `Inside`: this server's peer id, and each member's by its
    /// member id, which a member's Raft verbs name (spec/SHELL.md 2.6, as
    /// built at H4b).
    pub(crate) fn inside(&mut self, me: u64, peers: BTreeMap<[u8; 16], u64>) {
        self.ids = Some((me, peers));
    }

    /// Forgets the last step's asks.
    pub(crate) fn clear(&mut self) {
        self.asks.clear();
        self.spans.clear();
        self.pings.clear();
        self.marks.clear();
    }

    /// A link comes up, with its peer's `HELLO` body.
    ///
    /// # Panics
    /// When `link` is up already: the caller's fault.
    pub(crate) fn up(&mut self, link: u32, hello: &[u8], project: &str, out: &mut NodeOut) {
        assert!(
            link & LOCAL == 0,
            "kernel: LinkUp for link {link}, past 2^31, is the caller's fault: Node names a local link with bit 31 \
             (server/DESIGN.md 2.10, as built at S5a)"
        );
        assert!(
            !self.up.contains_key(&link),
            "kernel: LinkUp for link {link}, which is up, is the caller's fault (server/DESIGN.md 2.5)"
        );
        let h = match wire::link::hello(hello) {
            Ok(h) if h.version == VERSION => h,
            _ => {
                out.closed.push((link, BAD_SHAPE));
                return;
            }
        };
        // `links.2`: a peer of another project is refused. Off, it is taken.
        if rule!("links.2", h.project != project, off = false) {
            out.closed.push((link, WRONG_PROJECT));
            return;
        }
        if h.role == Role::Member {
            // `links.1`: two machines keep one link, so a newer link from a
            // member replaces its older one, which is closed. Off, the two
            // stay side by side.
            if let Some(old) = rule!("links.1", self.members.insert(h.member, link), off = None) {
                self.up.remove(&old);
                out.closed.push((old, ENDED));
            }
        }
        self.up.insert(link, Link { role: h.role, member: h.member });
    }

    /// A link goes down. One that is not up changes nothing.
    pub(crate) fn down(&mut self, link: u32) {
        self.last_call.remove(&link);
        if let Some(l) = self.up.remove(&link) {
            if self.members.get(&l.member) == Some(&link) {
                self.members.remove(&l.member);
            }
        }
    }

    /// Closes a link with `code`.
    pub(crate) fn close(&mut self, link: u32, code: u8, out: &mut NodeOut) {
        self.down(link);
        out.closed.push((link, code));
    }

    /// A frame received on `link`. One on a link that is not up changes
    /// nothing, since a frame can come after its link closed.
    pub(crate) fn frame(&mut self, link: u32, bytes: &[u8], out: &mut NodeOut) {
        let Some(l) = self.up.get(&link).copied() else {
            return;
        };
        let read = self.read(link, l, bytes);
        // `links.3`: a frame that does not decode closes its link, and none
        // of it goes on. Off, the link stays up and what was read goes on.
        if rule!("links.3", !read, off = false) {
            self.clear();
            self.close(link, BAD_SHAPE, out);
        }
    }

    /// Reads a frame whole: the frame, its version, then each message's
    /// body by its verb's reader. Whether it all reads.
    fn read(&mut self, link: u32, l: Link, bytes: &[u8]) -> bool {
        let role = l.role;
        let Ok(f) = frame::read(bytes, frame::CAP) else {
            return false;
        };
        if f.head.version != VERSION {
            return false;
        }
        f.messages().all(|m| match m.verb {
            PING => match wire::link::ping(m.flags, m.body) {
                Ok(p) => {
                    if role == Role::Member {
                        self.pings.push((l.member, p.clock));
                    }
                    true
                }
                Err(_) => false,
            },
            ASK => self.take_ask(link, m.flags, m.body),
            // An answer to a relayed ask comes only from a member, for the
            // relays.
            ANSWER => {
                role == Role::Member
                    && wire::answer::answer(m.flags, m.body, &mut self.keys).is_ok()
                    && self.keep(link, ANSWER, m.flags, m.body)
            }
            // Kept for `flow`, in the frame's order.
            SUB => wire::flow::sub(m.body).is_ok() && self.keep(link, SUB, m.flags, m.body),
            END => wire::flow::end(m.body).is_ok() && self.keep(link, END, m.flags, m.body),
            // A second `HELLO`, and what a server never takes.
            HELLO | SNAP | DELTA => false,
            // A Raft verb (SHAPES 7.4), from a member under `Inside`, read
            // under `links.7`'s bound and naming the link's member and this
            // server (spec/SHELL.md 2.6, as built at H4b).
            v if verbs::is_verb(v) => role == Role::Member && self.take_verb(link, l.member, m.verb, m.flags, m.body),
            // The frame's read refused every verb not yet built.
            _ => false,
        })
    }

    /// A member's Raft verb: read, its sender the link's member and its
    /// receiver this server, and kept as it came. Under `Outside` it closes
    /// the link, as in 1a.
    fn take_verb(&mut self, link: u32, member: [u8; 16], verb: u8, flags: u8, body: &[u8]) -> bool {
        let Some((me, peers)) = &self.ids else { return false };
        let Some(&from) = peers.get(&member) else { return false };
        verbs::check(verb, flags, body, (from, *me), &mut self.keys, &mut self.marks)
            && self.keep(link, verb, flags, body)
    }

    /// The clocks the last frame's `PING`s from a member read, each with
    /// the member's id.
    pub(crate) fn pings(&self) -> &[([u8; 16], u64)] {
        &self.pings
    }

    /// The marks of the strict reads of the last frame's members' batches,
    /// in the order they came.
    pub(crate) fn marks(&self) -> &[Option<wire::batch::Checked>] {
        &self.marks
    }

    /// The Raft verbs the last frame brought, each its verb, its flags and
    /// its body, in the order they came.
    pub(crate) fn verbs(&self) -> impl Iterator<Item = (u8, u8, &[u8])> {
        self.spans
            .iter()
            .filter(|k| verbs::is_verb(k.verb))
            .map(|k| (k.verb, k.flags, &self.asks[wire::num::ix64(k.from)..wire::num::ix64(k.to)]))
    }

    /// An `ASK`'s body: read strictly, and kept in its legal form.
    fn take_ask(&mut self, link: u32, flags: u8, body: &[u8]) -> bool {
        let from = len64(&self.asks);
        let read = match ask(flags, body, &mut self.keys) {
            Ok(a) => {
                self.asks.extend_from_slice(body);
                (a.kind, a.ask)
            }
            Err(Refused::LongVarint | Refused::IntAsFloat | Refused::OtherNan) => {
                // `links.5`: a form with one meaning is written again in its
                // legal form. Off, it is kept as sent, and the strict read
                // below refuses it.
                let again = rule!(
                    "links.5",
                    wire::again::ask(flags, body, &mut self.room).is_ok(),
                    off = {
                        self.room.clear();
                        self.room.extend_from_slice(body);
                        true
                    }
                );
                if !again {
                    return false;
                }
                let Ok(a) = ask(flags, &self.room, &mut self.keys) else {
                    return false;
                };
                let read = (a.kind, a.ask);
                self.asks.extend_from_slice(&self.room);
                read
            }
            Err(_) => return false,
        };
        // A link's calls come with rising ask numbers (SHAPES 7.5 field
        // 1); one that repeats or falls breaks the link's rule, and the
        // link closes as for any bad frame (`links.3`).
        if read.0 == AskKind::Call && self.last_call.get(&link).is_some_and(|&n| read.1 <= n) {
            return false;
        }
        if read.0 == AskKind::Call {
            self.last_call.insert(link, read.1);
        }
        self.spans.push(Kept { link, verb: ASK, flags, from, to: len64(&self.asks) });
        true
    }

    /// Keeps a message's body as it came.
    fn keep(&mut self, link: u32, verb: u8, flags: u8, body: &[u8]) -> bool {
        let from = len64(&self.asks);
        self.asks.extend_from_slice(body);
        self.spans.push(Kept { link, verb, flags, from, to: len64(&self.asks) });
        true
    }

    /// The last step's asks, in their legal form.
    pub(crate) fn asks(&self) -> Asks<'_> {
        Asks { links: self, at: 0 }
    }

    /// Lends out the last step's asks and answers, with where each sits,
    /// so the routing can read them while it changes Node; [`Links::lend_back`]
    /// gives them back.
    pub(crate) fn lend(&mut self) -> (Vec<u8>, Vec<Kept>) {
        (core::mem::take(&mut self.asks), core::mem::take(&mut self.spans))
    }

    /// Takes back what [`Links::lend`] lent.
    pub(crate) fn lend_back(&mut self, asks: Vec<u8>, spans: Vec<Kept>) {
        self.asks = asks;
        self.spans = spans;
    }

    /// The kind of the peer on `link`, when it is up.
    pub(crate) fn role(&self, link: u32) -> Option<Role> {
        self.up.get(&link).map(|l| l.role)
    }

    /// Whether `link` is up.
    pub(crate) fn is_up(&self, link: u32) -> bool {
        self.up.contains_key(&link)
    }

    /// The link of the member whose id is `member`, when one is up.
    pub(crate) fn member(&self, member: &[u8; 16]) -> Option<u32> {
        self.members.get(member).copied()
    }
}

/// One message kept from the last step's frame: its link, its verb, its
/// flags, and where its body starts and ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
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
/// project, version 1, lowest 1, role member, its member id and the link's
/// nonce (`links.2`'s server half). The link layer sends it once, first.
pub(crate) fn hello(project: &str, member: [u8; 16], seed: &[u8; 16], link: u32, out: &mut Vec<u8>) {
    frame::begin(out);
    let h = Hello { project, version: VERSION, lowest: VERSION, role: Role::Member, member, nonce: nonce(seed, link) };
    put_hello(out, &h).expect("kernel: a project's name past 4 GiB does not fit a HELLO");
    seal(out, &[]);
}

/// The nonce of `link`: FNV-1a 64 over the seed, the link's number and the
/// byte 0, then the same with the byte 1, each hash low byte first. Fresh
/// for each link of a life, since a caller never gives two links of one
/// life the same number.
fn nonce(seed: &[u8; 16], link: u32) -> [u8; 16] {
    let mut input = [0; 21];
    input[..16].copy_from_slice(seed);
    input[16..20].copy_from_slice(&link.to_le_bytes());
    let mut n = [0; 16];
    for (half, i) in n.chunks_exact_mut(8).zip([0u8, 1]) {
        input[20] = i;
        half.copy_from_slice(&fnv1a64(&input).to_le_bytes());
    }
    n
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
