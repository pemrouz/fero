//! A client link's credit (spec/SURFACE.md 5.19 picks 2 and 4): `out`,
//! the bytes of `flow`'s messages the socket was given and the client has
//! not freed; the frames of `flow`'s that wait for room in the window, W;
//! and forms 13 and 14 to each kernel thread with a sub on the link.
//!
//! A link has a credit from its first `CREDIT`, its window; each later
//! one frees bytes. A link with none holds nothing back, and `flow`'s cap
//! and cut alone bound it (`subscribe.31`); under `group` its first `SUB`
//! makes its credit too, with no window, to note its threads. What counts is each of
//! `flow`'s messages, verb to end: a frame's bytes past its header.

use std::collections::VecDeque;

use rule::rule;
use wire::frame::{self, DELTA, END, SNAP};
use wire::tape::{put_hand, Hand};

use super::write::{byte_at, Outgoing, Queued};
use super::{Arrived, Conn, State};

/// A frame's header, as a count.
const HEAD: u64 = frame::HEAD as u64;

/// A link's credit.
#[derive(Debug, Default)]
pub(super) struct Credit {
    /// Whether its first `CREDIT` came: with none, it paces nothing.
    windowed: bool,
    /// W: the link's first `CREDIT`.
    window: u64,
    /// The bytes of `flow`'s messages given to the socket and not freed.
    out: u64,
    /// `flow`'s frames that wait, in order: each with its kernel thread
    /// and the bytes of its messages gone already.
    waits: VecDeque<(Outgoing, u64, u64)>,
    /// Form 13 went to the threads, and 14 not yet.
    paused: bool,
    /// The frame read last held a log reader's own `CREDIT`, so it goes on
    /// to the sub's thread (spec/LOG.md pick 8); taken at its stop check.
    pub(super) passes: bool,
    /// Under `group`, the kernel threads handed a `SUB` of the link, each
    /// with its count of subs not ended: those that take forms 13 and 14
    /// (pick 4). With none, as under `one`, thread 0 takes them.
    subs: Vec<(u64, u32)>,
}

/// A frame Node made for link `link`, from kernel thread `from`: given
/// back to go on the socket's queue as before, unless it is `flow`'s, on
/// an open link with a credit, and either a frame waits already or `out`
/// and its bytes pass W. Then it waits, but for the messages that fit.
pub(super) fn offer(c: &mut Conn, link: u32, from: u64, f: Outgoing) -> Option<Outgoing> {
    let Some(cr) = c.credit.as_mut().filter(|cr| cr.windowed) else { return Some(f) };
    if !matches!(byte_at(&f, HEAD), Some(SNAP | DELTA | END)) {
        return Some(f);
    }
    // From the kernel's close on, a frame's `END`s alone go.
    if c.state != State::Open {
        ends(c, &f, from, 0);
        return None;
    }
    let n = body(&f);
    // Off, a frame goes past the window.
    if cr.waits.is_empty() && rule!("subscribe.33", cr.out.saturating_add(n) <= cr.window, off = true) {
        cr.out += n;
        return Some(f);
    }
    cr.waits.push_back((f, from, 0));
    if cr.waits.len() == 1 {
        drain(c, link);
    }
    None
}

/// A `CREDIT` read on the link, by its body: the link's first is its
/// window; each later one frees bytes, one past `out` setting it to 0, and
/// what then fits goes. A log reader's own is no link's: its frame goes on
/// to the sub's thread (spec/LOG.md pick 8).
pub(super) fn told(c: &mut Conn, link: u32, body: &[u8]) {
    let cr = c.credit.get_or_insert_with(Box::default);
    let Ok((0, bytes)) = wire::flow::sub_credit(body) else {
        cr.passes = true;
        return;
    };
    if !cr.windowed {
        (cr.windowed, cr.window) = (true, bytes);
        return;
    }
    cr.out = cr.out.saturating_sub(bytes);
    drain(c, link);
}

/// Under `group`, kernel thread `t` was handed a `SUB` of the link, or
/// with `ends` an `END` of a sub it held. Noted with no window too, so a
/// window that comes after a `SUB` finds its thread. A thread with a sub
/// takes the forms, form 13 at once while a frame waits, before the
/// `SUB`, which the caller hands on after; one whose last sub ended takes
/// none, but for its form 14 when it ended while the link was paused.
pub(super) fn subbed(c: &mut Conn, link: u32, t: u64, ends: bool) {
    let cr = c.credit.get_or_insert_with(Box::default);
    match cr.subs.iter_mut().find(|s| s.0 == t) {
        Some(s) => s.1 = if ends { s.1.saturating_sub(1) } else { s.1 + 1 },
        None if ends => {}
        None => {
            cr.subs.push((t, 1));
            if cr.paused {
                c.held.push_back((t, form(link, true)));
            }
        }
    }
    cr.subs.retain(|s| cr.paused || s.1 > 0);
}

/// The kernel closed the link: of the frames that wait, the `END`s alone
/// go on the socket's queue, past W, before the close; their `SNAP`s and
/// `DELTA`s are dropped, since the client takes each sub up again from
/// its cursor (spec/SURFACE.md 5.19 pick 2).
pub(super) fn closing(c: &mut Conn) {
    let Some(cr) = c.credit.as_mut() else { return };
    for (f, from, at) in core::mem::take(&mut cr.waits) {
        ends(c, &f, from, at);
    }
}

/// What fits of the frames that wait goes, the last cut at a message's
/// end; at `out` 0 one message goes alone, so a grant admits a record.
/// Form 13 to each thread with a sub once a frame is left waiting, form
/// 14 once none is.
fn drain(c: &mut Conn, link: u32) {
    let Some(cr) = c.credit.as_mut() else { return };
    while let Some((f, from, at)) = cr.waits.front_mut() {
        let (from, at, total) = (*from, *at, body(f));
        let to = fits(f, at, cr.window.saturating_sub(cr.out), cr.out == 0);
        if to == at {
            break;
        }
        cr.out += to - at;
        let q = if at == 0 && to == total {
            let Some((f, ..)) = cr.waits.pop_front() else { break };
            Queued { frame: f, own: false, from, owners: Vec::new() }
        } else {
            let q = piece(f, from, (at, to));
            if to == total {
                cr.waits.pop_front();
            } else if let Some(w) = cr.waits.front_mut() {
                w.2 = to;
            }
            q
        };
        // What waited for the client's credit waits no more.
        c.prompt = true;
        c.queued += q.frame.len();
        c.queue.push_back(q);
        if to < total {
            break;
        }
    }
    let waits = !cr.waits.is_empty();
    if waits != cr.paused {
        cr.paused = waits;
        for t in cr.subs.iter().map(|s| s.0).chain(cr.subs.is_empty().then_some(0)) {
            c.held.push_back((t, form(link, waits)));
        }
        // Only an unpause finds a thread with none left: while not paused
        // one goes at its last `END`.
        cr.subs.retain(|s| s.1 > 0);
    }
}

/// The bytes of a frame's messages.
fn body(f: &Outgoing) -> u64 {
    u64::try_from(f.len()).unwrap_or(u64::MAX).saturating_sub(HEAD)
}

/// Where in a frame's messages the ones from `at` that fit `room` end;
/// with `alone`, at least one goes.
fn fits(f: &Outgoing, at: u64, room: u64, alone: bool) -> u64 {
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

/// The length of the message at `at` of a frame's messages, its head too.
fn message_len(f: &Outgoing, at: u64) -> Option<u64> {
    let b = |k: u64| byte_at(f, HEAD + at + 2 + k);
    Some(u64::from(frame::MESSAGE_HEAD) + u64::from(u32::from_le_bytes([b(0)?, b(1)?, b(2)?, b(3)?])))
}

/// The `END`s of a frame's messages from `at` on, each a frame of its own
/// on the socket's queue, past W.
fn ends(c: &mut Conn, f: &Outgoing, from: u64, mut at: u64) {
    while at < body(f) {
        let len = message_len(f, at).unwrap_or(body(f) - at);
        if byte_at(f, HEAD + at) == Some(END) {
            c.queue.push_back(piece(f, from, (at, at + len)));
            c.queued += c.queue.back().map_or(0, |q| q.frame.len());
        }
        at += len;
    }
}

/// Bytes `at` to `to` of a frame's messages as a frame of their own, of
/// the frame's version: a copy, which counts its share of the frame's
/// `Sent` once written, the first share with the header, so the shares
/// sum to what Node handed.
fn piece(f: &Outgoing, from: u64, (at, to): (u64, u64)) -> Queued {
    let (start, end) = (usize::try_from(HEAD + at).unwrap_or(usize::MAX), usize::try_from(HEAD + to).unwrap_or(0));
    let mut bytes = Vec::with_capacity(end.saturating_sub(start) + frame::HEAD as usize);
    frame::begin(&mut bytes);
    let mut place = 0;
    f.pieces(|p| {
        let (s, e) = (place, place + p.len());
        if e > start && s < end {
            bytes.extend_from_slice(&p[start.max(s) - s..end.min(e) - s]);
        }
        place = e;
        place < end
    });
    let _ = frame::seal(&mut bytes, f.bytes.get(1).copied().unwrap_or(frame::VERSION), &[]);
    let share = to - at + if at == 0 { HEAD } else { 0 };
    Queued { frame: Outgoing::whole(bytes), own: false, from, owners: vec![(from, share)] }
}

/// A test build's note of what a credited link holds, its queue and its
/// waits, after each frame Node made for it (the feature `peaks`).
#[cfg(feature = "peaks")]
pub(super) fn peak(c: &Conn) {
    if let Some(cr) = c.credit.as_ref().filter(|cr| cr.windowed) {
        let held = c.queued + cr.waits.iter().map(|w| w.0.len()).sum::<usize>();
        super::PEAK[0].fetch_max(u64::try_from(held).unwrap_or(u64::MAX), std::sync::atomic::Ordering::Relaxed);
    }
}

/// Form 13 for `link` when `paused`, else form 14, as a thread's inbox
/// takes it.
fn form(link: u32, paused: bool) -> Arrived {
    let mut b = Vec::new();
    put_hand(&mut b, &if paused { Hand::Paused { link } } else { Hand::Go { link } });
    Arrived::Hand(b)
}
