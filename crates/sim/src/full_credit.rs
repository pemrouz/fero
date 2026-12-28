//! A client link's credit and its socket in the full-stack world: the
//! stand-ins for `io`'s link thread (spec/SURFACE.md 5.19 picks 2 and 4,
//! `crates/io/src/links/credit.rs`) and for a socket whose reader stops
//! (the client's page 7.2 item 1, `slow`); the `pace` configuration
//! (spec/SURFACE.md 5.1); and the monitors `credit` and `skip`.
//!
//! - **The credit**, one a client link under every setting, kept as `io`
//!   keeps it. The link's first `CREDIT` is its window, W; each later one
//!   frees bytes, one past `out` setting it to 0, and what then fits goes.
//!   A frame of `flow`'s (its first message a `SNAP`, a `DELTA` or an
//!   `END`) goes while none waits and `out` and its bytes fit W; else it
//!   waits, with each after it, but for the messages that fit, cut at a
//!   message's end into a frame of the same version. At `out` 0 one
//!   message goes alone. Node's other frames never wait, so an answer
//!   passes what waits. A link with no `CREDIT` holds nothing back.
//! - **Forms 13 and 14.** When a frame is first left waiting, form 13 goes
//!   to each kernel thread handed a `SUB` of the link (thread 0 while none
//!   was, as under `one`), and to a thread handed one later, before that
//!   `SUB`; once none waits, form 14. Each goes on its thread's queue at
//!   once, in the link's order: `io` puts them on the inbox of the link's
//!   kind beside its frames, behind those already there and before a `SUB`
//!   handed after (spec/SHELL.md 2.15). A form is not one of a thread's
//!   returns.
//! - **Node's close** lets what waits go past W before the end, so the
//!   client reads its `END`s; a close by the routing (`links.3`) drops it.
//! - **The socket**, on `pace` alone: a client link carries at most 4 KiB
//!   its client has not read, or one frame while it carries none; the rest
//!   wait at the server's end, in order, and go at the server's tick once
//!   the client has read. Node's close lets them go before the end.
//! - **`Sent`** counts a frame once it went on the link: a frame that waited
//!   then, a piece its share of the frame it was cut from, the first piece
//!   with the header, so the counts sum to what Node handed. The `world`
//!   monitor is told of each wait and each share that went
//!   ([`crate::full_monitor::Monitor::hold`]).
//! - **`credit`**, the monitor: a count of its own of each credited link,
//!   read where the credit reads a `CREDIT` and where it lets a frame of
//!   `flow`'s go, holds that no such frame takes the link past its window
//!   but one of one message with nothing out, and none but at Node's close.
//! - **`skip`**, the monitor: after a fresh picture on a live sub, the Rust
//!   driver's reader's rows are the server's at the picture's place
//!   ([`FullWorld::rows_at`]; the reader's fold is `full_client.rs`'s).
//!
//! The credit reads `subscribe.33`'s switch as `io`'s site does, with no
//! marker of its own (the crate's README): off, a frame goes past W.

use crate::exec::Out;
use crate::full::{ClientEvent, FullConfig, FullWorld, In, Item, Msg};
use crate::num::{ix, ix64, len64};
use crate::rng::mix;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use wire::change::{Change, Type};
use wire::frame::{self, DELTA, END, SNAP};
use wire::record::Body;
use wire::slot::SLOT_MASK;
use wire::tape::{put_hand, Hand};

/// A frame's header, as a count.
const HEAD: u64 = frame::HEAD as u64;

/// What the world keeps of its client links beside `Link` and `Srv`: each
/// link's credit and socket, `pace`'s draws, the `credit` monitor's count
/// and the plant, so the rest of the world reads none of it.
#[derive(Debug, Default)]
pub(crate) struct Pacing {
    /// Each client link's credit, by server and Node's link, from its first
    /// `CREDIT`.
    credits: BTreeMap<(u32, u32), Credit>,
    /// Each client link's socket, by world link.
    sockets: BTreeMap<u32, Socket>,
    /// The `credit` monitor's count of each credited link, by server and
    /// Node's link: its window, and the bytes of `flow`'s messages let go
    /// and not freed.
    check: BTreeMap<(u32, u32), (u64, u64)>,
    pace: Pace,
    stormed: bool,
    /// `credit`'s plant ([`FullWorld::set_frame_alone`]).
    frame_alone: bool,
}

impl Pacing {
    /// A new seed of `cfg`: all goes but the plant.
    pub(crate) fn reset(&mut self, cfg: &FullConfig, seed: u64) {
        let pace = if cfg.pace { Pace::of(seed) } else { Pace::default() };
        *self = Pacing { pace, frame_alone: self.frame_alone, ..Pacing::default() };
    }
}

/// What the client links' credit and sockets did, for the tests: the frames
/// of `flow`'s that waited for credit, the pieces they were cut into, those
/// the `credit` monitor checked, the frames that waited for a socket, and
/// the links `pace`'s storm cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreditCounts {
    pub held: u64,
    pub pieces: u64,
    pub checked: u64,
    pub socket: u64,
    pub storm: u64,
}

/// A link's credit.
#[derive(Debug, Default)]
struct Credit {
    /// W: the link's first `CREDIT`.
    window: u64,
    /// The bytes of `flow`'s messages let go and not freed.
    out: u64,
    /// `flow`'s frames that wait, in order.
    waits: VecDeque<Wait>,
    /// Form 13 went to the threads, and 14 not yet.
    paused: bool,
    /// The kernel threads handed a `SUB` of the link.
    subs: Vec<u32>,
}

/// A frame of `flow`'s that waits: its thread, and the bytes of its
/// messages gone already.
#[derive(Debug)]
struct Wait {
    frame: Vec<u8>,
    from: u32,
    at: u64,
}

/// A client link's socket: the bytes it carries that its client has not
/// read, and the frames that wait at the server's end for room.
#[derive(Debug, Default)]
struct Socket {
    unread: u64,
    waits: VecDeque<Going>,
}

/// A frame on its way to a client link, through its socket: its bytes, the
/// kernel thread whose frame it is or was cut from, its share of that
/// frame's `Sent`, and whether it outlived the step that handed it out.
#[derive(Debug)]
struct Going {
    bytes: Vec<u8>,
    from: u32,
    share: u64,
    held: bool,
}

/// The `credit` monitor: a frame of `flow`'s of `n` bytes of messages, `one`
/// whether it holds one message, let go on a credited link.
fn checked(check: &mut BTreeMap<(u32, u32), (u64, u64)>, (server, link): (u32, u32), n: u64, one: bool) -> bool {
    let Some((window, out)) = check.get_mut(&(server, link)) else { return false };
    assert!(
        *out + n <= *window || (*out == 0 && one),
        "monitor: credit: server {server} link {link}: a frame of {n} bytes of flow's went with {out} out, past the \
         window of {window} the client granted"
    );
    *out += n;
    true
}

/// The socket's room: the bytes a client link on `pace` carries that its
/// client has not read, past which the rest wait.
const SOCKET: u64 = 4 << 10;

/// What `pace` draws of a seed, apart from the executive's stream and the
/// servers' own, so no other draw moves.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pace {
    /// The tick every client's links are cut at.
    pub storm: u32,
    /// The Rust driver's reader: the window it grants, and the ticks from
    /// and to which it reads nothing.
    pub window: u64,
    pub stop: (u32, u32),
}

/// The ticks the storm is drawn from: within the chaos, after the first
/// links are up.
const STORM_FROM: u32 = 50;
const STORM_SPAN: u32 = 300;

/// The ticks the Rust driver's reader stops from, and how long: it reads
/// again before the chaos's 400 ticks are long past, so the heal settles.
const STOP_FROM: u32 = 20;
const STOP_SPAN: u32 = 300;
const STOP_LEAST: u32 = 30;
const STOP_MORE: u32 = 120;

/// The window the Rust driver's reader grants on `pace`: 0 to 64 KiB, below
/// a bound drawn from 64 KiB, 32 KiB, and so on down to 1 byte, so most
/// seeds grant little.
const WINDOW_MOST: u64 = 64 << 10;
const WINDOW_SCALES: u64 = 17;

impl Pace {
    /// A seed's draws.
    #[must_use]
    pub fn of(seed: u64) -> Pace {
        let d = |k: u64| mix(mix(seed ^ 0x9ace_u64.wrapping_shl(40)) ^ k);
        let below = |k: u64, n: u32| u32::try_from(d(k) % u64::from(n)).unwrap_or(0);
        let from = STOP_FROM + below(3, STOP_SPAN);
        Pace {
            storm: STORM_FROM + below(1, STORM_SPAN),
            window: d(2) % ((WINDOW_MOST >> (d(5) % WINDOW_SCALES)) + 1),
            stop: (from, from + STOP_LEAST + below(4, STOP_MORE)),
        }
    }
}

impl FullConfig {
    /// `pace` (spec/SURFACE.md 5.1, 5.19): `base`'s world with a socket of
    /// 4 KiB on each client link, `flow`'s ring at 1 KiB, its pictures in
    /// parts of 24 bytes as on `churn`, its queues at 16 KiB and its frames
    /// at 4 KiB, so a reader that stops is held back and one that grants
    /// little is paused, skips, or is cut. Every client's
    /// links are cut at one tick, drawn ([`Pace`]). The Rust driver's reader
    /// grants a window drawn from 0 to 64 KiB and stops reading once; the
    /// TypeScript clients' window is the client's own, and each stops once
    /// outside Rust.
    pub const PACE: FullConfig = FullConfig {
        name: "pace",
        ring_cap: 1 << 10,
        part_cap: 24,
        queue_cap: 16 << 10,
        thread_queue_cap: 16 << 10,
        frame_budget: 4 << 10,
        pace: true,
        ..FullConfig::BASE
    };
}

/// The bytes of a frame's messages.
fn body(f: &[u8]) -> u64 {
    len64(f).saturating_sub(HEAD)
}

/// Whether a frame's messages, walked by their heads, hold a `CREDIT`: the
/// cheap look before a frame is read whole.
fn has_credit(f: &[u8]) -> bool {
    let total = body(f);
    let mut at = 0;
    while at < total {
        if f.get(ix64(HEAD + at)) == Some(&frame::CREDIT) {
            return true;
        }
        let Some(len) = message_len(f, at) else { return false };
        at += len;
    }
    false
}

/// Whether a frame is `flow`'s: its first message is.
fn flows(f: &[u8]) -> bool {
    matches!(f.get(ix64(HEAD)), Some(&(SNAP | DELTA | END)))
}

/// The length of the message at `at` of a frame's messages, its head too.
fn message_len(f: &[u8], at: u64) -> Option<u64> {
    let s = HEAD + at + 2;
    let b = f.get(ix64(s)..ix64(s + 4))?;
    Some(u64::from(frame::MESSAGE_HEAD) + u64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
}

/// Where in a frame's messages the ones from `at` that fit `room` end;
/// with `alone`, at least one goes.
fn fits(f: &[u8], at: u64, room: u64, alone: bool) -> u64 {
    let total = body(f);
    let mut to = at;
    while to < total {
        let len = message_len(f, to).unwrap_or(total - to);
        if to + len - at > room {
            if to == at && alone {
                to += len;
            }
            break;
        }
        to += len;
    }
    to.min(total)
}

/// Whether the messages of a frame from `at` to `to` are one.
fn one_message(f: &[u8], at: u64, to: u64) -> bool {
    message_len(f, at).is_some_and(|len| at + len >= to)
}

/// Bytes `at` to `to` of a frame's messages as a frame of their own, of
/// the frame's version.
fn piece(f: &[u8], at: u64, to: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    frame::begin(&mut bytes);
    bytes.extend_from_slice(&f[ix64(HEAD + at)..ix64(HEAD + to)]);
    let _ = frame::seal(&mut bytes, f.get(1).copied().unwrap_or(frame::VERSION), &[]);
    bytes
}

/// Form 13 for `link` when `paused`, else form 14.
fn form(link: u32, paused: bool) -> Vec<u8> {
    let mut b = Vec::new();
    put_hand(&mut b, &if paused { Hand::Paused { link } } else { Hand::Go { link } });
    b
}

impl FullWorld {
    /// `credit`'s plant, from the next seed on: at `out` 0 the whole frame
    /// that waits goes alone, not its first message.
    pub fn set_frame_alone(&mut self, on: bool) {
        self.pacing.frame_alone = on;
    }

    /// This seed's draws of `pace`.
    #[must_use]
    pub fn pace(&self) -> Pace {
        self.pacing.pace
    }

    /// Under `one`, a frame of link `nl` before its thread takes it: on a
    /// client link, each `CREDIT` in it, read as the link thread reads it.
    pub(crate) fn credits_in(&mut self, server: u32, nl: u32, bytes: &[u8], out: &mut Out<'_, Msg>) {
        let client = nl & kernel::DIRECTORY == 0 && !self.links_member(server, nl);
        if !client || !has_credit(bytes) {
            return;
        }
        let Ok(f) = frame::read(bytes, frame::CAP) else { return };
        let told: Vec<u64> =
            f.messages().filter(|m| m.verb == frame::CREDIT).map(|m| wire::flow::credit(m.body).unwrap_or(0)).collect();
        for n in told {
            self.credit_told(server, nl, n, out);
        }
    }

    /// Whether Node's link `nl` of `server` is a member link.
    fn links_member(&self, server: u32, nl: u32) -> bool {
        let wl = self.servers[ix(server)].ends.get(&nl);
        wl.and_then(|wl| self.links.get(wl)).is_some_and(|l| l.member)
    }

    /// Under `group`, the `CREDIT`s of a frame read on client link `nl`,
    /// before the link thread routes it.
    pub(crate) fn route_credits(
        &mut self,
        server: u32,
        nl: u32,
        parts: &wire::parts::Parts,
        bytes: &[u8],
        out: &mut Out<'_, Msg>,
    ) {
        let of = |p: &&wire::parts::Part| p.verb == frame::CREDIT;
        let told: Vec<u64> =
            parts.messages.iter().filter(of).map(|p| wire::flow::credit(parts.body(bytes, p)).unwrap_or(0)).collect();
        for n in told {
            self.credit_told(server, nl, n, out);
        }
    }

    /// A `CREDIT` of `bytes` read on client link `nl`: the first is its
    /// window; each later one frees bytes, and what then fits goes.
    fn credit_told(&mut self, server: u32, nl: u32, bytes: u64, out: &mut Out<'_, Msg>) {
        let p = &mut self.pacing;
        match p.check.get_mut(&(server, nl)) {
            None => {
                p.check.insert((server, nl), (bytes, 0));
            }
            Some((_, out)) => *out = out.saturating_sub(bytes),
        }
        match p.credits.get_mut(&(server, nl)) {
            None => {
                p.credits.insert((server, nl), Credit { window: bytes, ..Credit::default() });
            }
            Some(cr) => {
                cr.out = cr.out.saturating_sub(bytes);
                self.drain(server, nl, out);
            }
        }
    }

    /// Kernel threads handed a `SUB` of link `nl`: from now each takes the
    /// forms, and form 13 at once, before the `SUB`, while a frame waits.
    pub(crate) fn subbed(&mut self, server: u32, nl: u32, threads: impl Iterator<Item = u32>) {
        let Some(cr) = self.pacing.credits.get_mut(&(server, nl)) else { return };
        for t in threads {
            if !cr.subs.contains(&t) {
                cr.subs.push(t);
                if cr.paused {
                    self.servers[ix(server)].threads[ix(t)].queue.push_back(In::Hand(form(nl, true)));
                }
            }
        }
    }

    /// A frame Node of thread `thread` handed out on link `nl`, `wl` in
    /// the world: on a member link it goes at once; on a client link to the
    /// socket, unless it is `flow`'s on a credited link and must wait.
    pub(crate) fn hand_frame(
        &mut self,
        server: u32,
        thread: u32,
        (nl, wl): (u32, u32),
        f: Vec<u8>,
        out: &mut Out<'_, Msg>,
    ) {
        if self.links.get(&wl).is_some_and(|l| l.member) {
            *self.servers[ix(server)].threads[ix(thread)].sent.entry(nl).or_insert(0) += len64(&f);
            return self.send_item(wl, server, Item::Frame(f), out);
        }
        let n = body(&f);
        let share = len64(&f);
        let p = &mut self.pacing;
        let Some(cr) = p.credits.get_mut(&(server, nl)).filter(|_| flows(&f)) else {
            return self.socket_takes(server, nl, Going { bytes: f, from: thread, share, held: false }, out);
        };
        // Off, a frame goes past the window, as at `io`'s site.
        let fits = cr.out.saturating_add(n) <= cr.window || !rule::on(rule::hash("subscribe.33"));
        if cr.waits.is_empty() && fits {
            cr.out += n;
            if checked(&mut p.check, (server, nl), n, one_message(&f, 0, n)) {
                self.counters.credit.checked += 1;
            }
            return self.socket_takes(server, nl, Going { bytes: f, from: thread, share, held: false }, out);
        }
        cr.waits.push_back(Wait { frame: f, from: thread, at: 0 });
        let first = cr.waits.len() == 1;
        self.counters.credit.held += 1;
        self.monitor.hold(server, thread, nl, share, true);
        if first {
            self.drain(server, nl, out);
        }
    }

    /// What fits of the frames that wait goes, the last cut at a message's
    /// end; at `out` 0 one message goes alone. Form 13 to each thread with a
    /// sub once a frame is left waiting, form 14 once none is.
    fn drain(&mut self, server: u32, nl: u32, out: &mut Out<'_, Msg>) {
        loop {
            let p = &mut self.pacing;
            let Some(cr) = p.credits.get_mut(&(server, nl)) else { return };
            let Some(w) = cr.waits.front_mut() else { break };
            let (at, total) = (w.at, body(&w.frame));
            let to = if p.frame_alone && cr.out == 0 {
                total
            } else {
                fits(&w.frame, at, cr.window.saturating_sub(cr.out), cr.out == 0)
            };
            if to == at {
                break;
            }
            let one = one_message(&w.frame, at, to);
            cr.out += to - at;
            let from = w.from;
            let going = if at == 0 && to == total {
                let w = cr.waits.pop_front().expect("a frame waits");
                Going { share: len64(&w.frame), bytes: w.frame, from, held: true }
            } else {
                let bytes = piece(&w.frame, at, to);
                let share = to - at + if at == 0 { HEAD } else { 0 };
                if to == total {
                    cr.waits.pop_front();
                } else {
                    w.at = to;
                }
                self.counters.credit.pieces += 1;
                Going { bytes, from, share, held: true }
            };
            if checked(&mut p.check, (server, nl), to - at, one) {
                self.counters.credit.checked += 1;
            }
            self.socket_takes(server, nl, going, out);
            if to < total {
                break;
            }
        }
        let Some(cr) = self.pacing.credits.get_mut(&(server, nl)) else { return };
        let waits = !cr.waits.is_empty();
        if waits != cr.paused {
            cr.paused = waits;
            let to = if cr.subs.is_empty() { alloc::vec![0] } else { cr.subs.clone() };
            for t in to {
                self.servers[ix(server)].threads[ix(t)].queue.push_back(In::Hand(form(nl, waits)));
            }
        }
    }

    /// A frame to the socket of client link `nl`: on the link at once while
    /// it fits, else behind what waits there. Only `pace` bounds a socket.
    fn socket_takes(&mut self, server: u32, nl: u32, mut g: Going, out: &mut Out<'_, Msg>) {
        let Some(&wl) = self.servers[ix(server)].ends.get(&nl) else { return };
        if self.cfg.pace {
            let n = len64(&g.bytes);
            let s = self.pacing.sockets.entry(wl).or_default();
            if !s.waits.is_empty() || (s.unread > 0 && s.unread + n > SOCKET) {
                if !g.held {
                    g.held = true;
                    self.monitor.hold(server, g.from, nl, n, true);
                }
                self.counters.credit.socket += 1;
                s.waits.push_back(g);
                return;
            }
            s.unread += n;
        }
        self.went(server, nl, wl, g, out);
    }

    /// A frame goes on client link `nl`: its share counts to its thread's
    /// next `Sent`.
    fn went(&mut self, server: u32, nl: u32, wl: u32, g: Going, out: &mut Out<'_, Msg>) {
        if let Some(t) = self.servers[ix(server)].threads.get_mut(ix(g.from)) {
            *t.sent.entry(nl).or_insert(0) += g.share;
        }
        if g.held {
            self.monitor.hold(server, g.from, nl, g.share, false);
        }
        self.send_item(wl, server, Item::Frame(g.bytes), out);
    }

    /// At a server's tick: each client link's socket takes what its client
    /// has room for again.
    pub(crate) fn sockets(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        if !self.cfg.pace {
            return;
        }
        let ends: Vec<(u32, u32)> = self.servers[ix(server)].ends.iter().map(|(n, w)| (*n, *w)).collect();
        for (nl, wl) in ends {
            while let Some(s) = self.pacing.sockets.get_mut(&wl) {
                let Some(n) = s.waits.front().map(|g| len64(&g.bytes)) else { break };
                if s.unread > 0 && s.unread + n > SOCKET {
                    break;
                }
                s.unread += n;
                let g = s.waits.pop_front().expect("a frame waits");
                self.went(server, nl, wl, g, out);
            }
        }
    }

    /// A client takes an event: a frame read leaves its link's socket.
    pub(crate) fn read_frame(&mut self, client: u32, e: Option<&ClientEvent>) {
        let Some(ClientEvent::Frame { link, bytes }) = e else { return };
        let Some(wl) = self.clients[ix(client - self.cfg.servers)].links.get(link) else { return };
        if let Some(s) = self.pacing.sockets.get_mut(wl) {
            s.unread = s.unread.saturating_sub(len64(bytes));
        }
    }

    /// Node closed client link `nl` (`by` its thread), or the routing did:
    /// at Node's close what waits for the credit goes past W, and then what
    /// waits in the socket, before the end; the routing's drops both.
    pub(crate) fn closing(&mut self, server: u32, nl: u32, by: Option<u32>, out: &mut Out<'_, Msg>) {
        let p = &mut self.pacing;
        p.check.remove(&(server, nl));
        let cr = p.credits.remove(&(server, nl));
        let Some(&wl) = self.servers[ix(server)].ends.get(&nl) else { return };
        let waiting = p.sockets.remove(&wl).map(|s| s.waits).unwrap_or_default();
        if by.is_none() {
            return;
        }
        let mut bytes: Vec<Vec<u8>> = waiting.into_iter().map(|g| g.bytes).collect();
        for w in cr.map(|c| c.waits).unwrap_or_default() {
            bytes.push(if w.at == 0 { w.frame } else { piece(&w.frame, w.at, body(&w.frame)) });
        }
        for b in bytes {
            self.send_item(wl, server, Item::Frame(b), out);
        }
    }

    /// The other end of client link `nl` is gone: its credit and its
    /// socket go with it.
    pub(crate) fn credit_gone(&mut self, server: u32, nl: u32) {
        self.pacing.check.remove(&(server, nl));
        self.pacing.credits.remove(&(server, nl));
        if let Some(wl) = self.servers[ix(server)].ends.get(&nl) {
            self.pacing.sockets.remove(wl);
        }
    }

    /// A server's life ended: its links' credits and sockets go.
    pub(crate) fn credit_life_ends(&mut self, server: u32) {
        self.pacing.check.retain(|&(s, _), _| s != server);
        self.pacing.credits.retain(|&(s, _), _| s != server);
        for wl in self.servers[ix(server)].ends.values() {
            self.pacing.sockets.remove(wl);
        }
    }

    /// `pace`'s storm: at the first client tick at or past its tick, every
    /// link with a client's end is cut.
    pub(crate) fn storm(&mut self, now: u32) {
        if !self.cfg.pace || self.pacing.stormed || now < self.pacing.pace.storm {
            return;
        }
        self.pacing.stormed = true;
        let cut: Vec<u32> = self.links.iter().filter(|(_, l)| !l.member).map(|(wl, _)| *wl).collect();
        self.counters.credit.storm += len64(&cut);
        for wl in cut {
            self.break_link(wl);
        }
    }
}

/// Rows as the `skip` monitor reads them, a reader's or the server's: each
/// by its key's bytes, with its sequence and its value's bytes.
pub type Held = BTreeMap<Vec<u8>, (u64, Vec<u8>)>;

/// One change folded into rows held whole: a whole row's set or remove.
///
/// # Errors
/// A change to a field: the Rust driver writes whole rows only, so the fold
/// reads no other.
pub fn fold(rows: &mut Held, change: &Change<'_>, seq: u64) -> Result<(), String> {
    if change.path().next().is_some() {
        return Err(String::from("a change to a field"));
    }
    let key = change.rows().bytes().to_vec();
    match change.ty() {
        Type::Remove => {
            rows.remove(&key);
        }
        Type::Update | Type::Insert => {
            rows.insert(key, (seq, change.value().unwrap_or_default().to_vec()));
        }
    }
    Ok(())
}

impl FullWorld {
    /// `skip`'s truth: the rows of group `group` of resource `name` at a
    /// picture's place, each slot's sequence there (a slot not named is at
    /// 0). It folds the records of every entry a copy applied this seed, as
    /// a disk holds it at its term, each at or below its slot's sequence.
    ///
    /// # Errors
    /// An entry applied that no disk holds at its term, one that does not
    /// read, or a change the fold does not read.
    pub fn rows_at(&self, name: &str, group: u16, place: &[(u16, u64)]) -> Result<Held, String> {
        let id = self.id(name);
        let mut keys = wire::value::Keys::default();
        let mut rows = Held::new();
        for (&(_, index), &term) in self.applied.range(((id, group), 0)..=((id, group), u64::MAX)) {
            let on = |s: u32| {
                let &(t, chain) = self.store[ix(s)].written.get(&(id, group))?.entries.get(&index)?;
                if t == term {
                    self.journals[ix(s)].batch(chain)
                } else {
                    None
                }
            };
            let batch = (0..self.cfg.servers).find_map(on).ok_or_else(|| {
                format!("group {group} of {name}: index {index}, applied in term {term}, is on no disk")
            })?;
            if batch.is_empty() {
                continue;
            }
            let b = wire::batch::read(batch, &mut keys)
                .map_err(|r| format!("group {group} of {name}: index {index} does not read: {r:?}"))?;
            for rec in b.records() {
                let Body::Change { change, .. } = rec.body else { continue };
                let slot = change.slot(SLOT_MASK);
                if rec.seq <= place.iter().find(|p| p.0 == slot).map_or(0, |p| p.1) {
                    fold(&mut rows, &change, rec.seq)?;
                }
            }
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of `n` messages of `flow`'s, each a `DELTA` of `len` bytes
    /// of body.
    fn frame_of(n: u64, len: u32) -> Vec<u8> {
        let mut f = Vec::new();
        frame::begin(&mut f);
        for _ in 0..n {
            let at = frame::begin_message(&mut f, DELTA, 0);
            f.extend(core::iter::repeat_n(7u8, ix(len)));
            frame::end_message(&mut f, at, 0).expect("a message ends");
        }
        frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
        f
    }

    /// The cut falls at a message's end, at `out` 0 one message goes alone,
    /// and a piece is a frame that reads, of the frame's version.
    #[test]
    fn a_frame_is_cut_at_its_messages_ends() {
        let f = frame_of(3, 10);
        assert_eq!(body(&f), 48);
        assert!(flows(&f));
        assert_eq!(fits(&f, 0, 100, false), 48);
        assert_eq!(fits(&f, 0, 40, false), 32);
        assert_eq!(fits(&f, 0, 15, false), 0);
        assert_eq!(fits(&f, 0, 0, true), 16);
        assert_eq!(fits(&f, 16, 16, false), 32);
        assert!(one_message(&f, 16, 32) && !one_message(&f, 0, 32));
        let p = piece(&f, 16, 48);
        let r = frame::read(&p, frame::CAP).expect("a piece reads");
        assert_eq!(r.head.version, frame::VERSION);
        assert_eq!(r.messages().count(), 2);
    }

    /// The count: a frame on a link with no window is not checked; one past
    /// the window is red but for one message with nothing out.
    #[test]
    fn credit_holds_each_frame_to_the_window() {
        let mut c = BTreeMap::new();
        assert!(!checked(&mut c, (0, 1), 1 << 30, false));
        c.insert((0, 1), (100, 0));
        assert!(checked(&mut c, (0, 1), 60, false));
        c.insert((0, 1), (100, 0));
        assert!(checked(&mut c, (0, 1), 500, true));
        assert_eq!(c.get(&(0, 1)), Some(&(100, 500)));
    }

    #[test]
    #[should_panic(expected = "monitor: credit: server 0 link 1: a frame of 41 bytes of flow's went with 60 out")]
    fn credit_is_red_on_a_frame_past_the_window() {
        let mut c = BTreeMap::new();
        c.insert((0, 1), (100, 0));
        checked(&mut c, (0, 1), 60, false);
        checked(&mut c, (0, 1), 41, true);
    }
}
