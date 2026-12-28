//! A client link's credit in the full-stack world: the stand-in for `io`'s
//! link thread (spec/SURFACE.md 5.19 picks 2 and 4,
//! `crates/io/src/links/credit.rs`), and the monitor `credit`.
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
//! - **`Sent`** counts a frame once it went on the link: a frame that waited
//!   then, a piece its share of the frame it was cut from, the first piece
//!   with the header, so the counts sum to what Node handed. The `world`
//!   monitor is told of each wait and each share that went
//!   ([`crate::full_monitor::Monitor::hold`]).
//! - **`credit`**, the monitor: a count of its own of each credited link,
//!   read where the credit reads a `CREDIT` and where it lets a frame of
//!   `flow`'s go, holds that no such frame takes the link past its window
//!   but one of one message with nothing out, and none but at Node's close.
//!
//! The credit reads `subscribe.33`'s switch as `io`'s site does, with no
//! marker of its own (the crate's README): off, a frame goes past W.

use crate::exec::Out;
use crate::full::{FullWorld, In, Item, Msg};
use crate::num::{ix, ix64, len64};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;
use wire::frame::{self, DELTA, END, SNAP};
use wire::tape::{put_hand, Hand};

/// A frame's header, as a count.
const HEAD: u64 = frame::HEAD as u64;

/// What the world keeps of its client links beside `Link` and `Srv`: each
/// link's credit and the `credit` monitor's count, so the rest of the
/// world reads none of it.
#[derive(Debug, Default)]
pub(crate) struct Pacing {
    /// Each client link's credit, by server and Node's link, from its first
    /// `CREDIT`.
    credits: BTreeMap<(u32, u32), Credit>,
    /// The `credit` monitor's count of each credited link, by server and
    /// Node's link: its window, and the bytes of `flow`'s messages let go
    /// and not freed.
    check: BTreeMap<(u32, u32), (u64, u64)>,
}

/// What the client links' credit did, for the tests: the frames of
/// `flow`'s that waited for credit, the pieces they were cut into, and
/// those the `credit` monitor checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreditCounts {
    pub held: u64,
    pub pieces: u64,
    pub checked: u64,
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

/// A frame on its way to a client link: its bytes, the kernel thread whose
/// frame it is or was cut from, its share of that frame's `Sent`, and
/// whether it outlived the step that handed it out.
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
    /// the world: on a member link it goes at once; on a client link too,
    /// unless it is `flow`'s on a credited link and must wait.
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
            return self.went(server, nl, Going { bytes: f, from: thread, share, held: false }, out);
        };
        // Off, a frame goes past the window, as at `io`'s site.
        let fits = cr.out.saturating_add(n) <= cr.window || !rule::on(rule::hash("subscribe.33"));
        if cr.waits.is_empty() && fits {
            cr.out += n;
            if checked(&mut p.check, (server, nl), n, one_message(&f, 0, n)) {
                self.counters.credit.checked += 1;
            }
            return self.went(server, nl, Going { bytes: f, from: thread, share, held: false }, out);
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
            let to = fits(&w.frame, at, cr.window.saturating_sub(cr.out), cr.out == 0);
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
            self.went(server, nl, going, out);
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

    /// A frame goes on client link `nl`: its share counts to its thread's
    /// next `Sent`.
    fn went(&mut self, server: u32, nl: u32, g: Going, out: &mut Out<'_, Msg>) {
        let Some(&wl) = self.servers[ix(server)].ends.get(&nl) else { return };
        if let Some(t) = self.servers[ix(server)].threads.get_mut(ix(g.from)) {
            *t.sent.entry(nl).or_insert(0) += g.share;
        }
        if g.held {
            self.monitor.hold(server, g.from, nl, g.share, false);
        }
        self.send_item(wl, server, Item::Frame(g.bytes), out);
    }

    /// Node closed client link `nl` (`by` its thread), or the routing did:
    /// at Node's close what waits for the credit goes past W before the
    /// end; the routing's drops it.
    pub(crate) fn closing(&mut self, server: u32, nl: u32, by: Option<u32>, out: &mut Out<'_, Msg>) {
        let p = &mut self.pacing;
        p.check.remove(&(server, nl));
        let cr = p.credits.remove(&(server, nl));
        let Some(&wl) = self.servers[ix(server)].ends.get(&nl) else { return };
        if by.is_none() {
            return;
        }
        for w in cr.map(|c| c.waits).unwrap_or_default() {
            let b = if w.at == 0 { w.frame } else { piece(&w.frame, w.at, body(&w.frame)) };
            self.send_item(wl, server, Item::Frame(b), out);
        }
    }

    /// The other end of client link `nl` is gone: its credit goes with it.
    pub(crate) fn credit_gone(&mut self, server: u32, nl: u32) {
        self.pacing.check.remove(&(server, nl));
        self.pacing.credits.remove(&(server, nl));
    }

    /// A server's life ended: its links' credits go.
    pub(crate) fn credit_life_ends(&mut self, server: u32) {
        self.pacing.check.retain(|&(s, _), _| s != server);
        self.pacing.credits.retain(|&(s, _), _| s != server);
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
