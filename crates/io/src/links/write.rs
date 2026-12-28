//! The write side of a link: the frames queued on it, written in place by
//! vectored writes, and under `group` several threads' frames joined into
//! one (spec/SHELL.md 2.7, 2.15).

use std::collections::BTreeMap;
use std::io::{ErrorKind, IoSlice, Write};
use std::sync::Arc;

use rule::rule;
use wire::answer::{answer, DONE};
use wire::crc;
use wire::frame;
use wire::Keys;

use super::{Close, Conn};
use crate::clock;
use crate::timing::AskTimes;

/// A part several frames share, which goes at byte `at` of a frame's own
/// bytes (`wire::frame::Splice`'s place).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// Where it goes in the frame's own bytes.
    pub at: u64,
    /// Its bytes.
    pub bytes: Arc<[u8]>,
}

/// A whole frame to write: its own bytes, and its shared parts in their
/// places, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outgoing {
    /// The frame's own bytes.
    pub bytes: Vec<u8>,
    /// The shared parts, their places rising.
    pub parts: Vec<Shared>,
}

impl Outgoing {
    /// A frame of its own bytes alone.
    #[must_use]
    pub fn whole(bytes: Vec<u8>) -> Outgoing {
        Outgoing { bytes, parts: Vec::new() }
    }

    /// The frame's length on the wire.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len() + self.parts.iter().map(|p| p.bytes.len()).sum::<usize>()
    }

    /// Whether the frame has no byte.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Each piece of the frame in order: its own bytes cut at each part's
    /// place, the part between.
    pub(super) fn pieces<'a>(&'a self, mut each: impl FnMut(&'a [u8]) -> bool) {
        let mut from = 0;
        for p in &self.parts {
            let at = usize::try_from(p.at).unwrap_or(usize::MAX).clamp(from, self.bytes.len());
            if !each(&self.bytes[from..at]) || !each(&p.bytes) {
                return;
            }
            from = at;
        }
        each(&self.bytes[from..]);
    }
}

/// A frame queued on a link, and whether it is the link thread's own.
#[derive(Debug)]
pub(super) struct Queued {
    pub(super) frame: Outgoing,
    pub(super) own: bool,
    /// The kernel thread whose frame it is.
    pub(super) from: u64,
    /// Under `group`, a joined frame's parts: each thread and its frame's
    /// length, counted to its `Sent` once the joined frame is written.
    pub(super) owners: Vec<(u64, u64)>,
}

/// Whether a link's own `HELLO`, always queued first, is not yet written
/// whole: until it is, the link is not read.
pub(super) fn greeting(c: &Conn) -> bool {
    c.queue.front().is_some_and(|q| q.own)
}

/// Writes a link's queued frames until the socket takes no more, each
/// write one vectored write of up to 64 pieces; with `times`, each answer
/// to an ask timed on this link is counted once its frame is taken. Gives
/// why the link ends, if it does.
pub(super) fn write(c: &mut Conn, times: Option<&AskTimes>) -> Option<Close> {
    while !c.queue.is_empty() {
        let mut slices = [IoSlice::new(&[]); 64];
        let mut k = 0;
        let mut skip = c.done;
        for q in &c.queue {
            q.frame.pieces(|p| {
                let p = if skip >= p.len() {
                    skip -= p.len();
                    return true;
                } else {
                    let p = &p[skip..];
                    skip = 0;
                    p
                };
                slices[k] = IoSlice::new(p);
                k += 1;
                k < slices.len()
            });
            if k == slices.len() {
                break;
            }
        }
        match c.stream.write_vectored(&slices[..k]) {
            Ok(0) => return Some(Close::Ended),
            Ok(n) => {
                c.wrote_ns = clock::steady_ns();
                took(c, n, times);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                c.writable = false;
                return None;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Some(Close::Ended),
        }
    }
    c.prompt = false;
    // Under TLS the connection may still hold records the socket has not
    // taken; they go now, on this writable pass. A plain socket holds none.
    match c.stream.push() {
        Ok(false) => None,
        Ok(true) => {
            c.writable = false;
            None
        }
        Err(_) => Some(Close::Ended),
    }
}

/// Whether a frame Node made holds deliveries alone, each message a
/// `DELTA`, read by the messages' heads across its shared parts: a client
/// link may hold such a frame a while (client DESIGN 2.10, "The wait before
/// a frame").
pub(super) fn deliveries(f: &Outgoing) -> bool {
    let len = u64::try_from(f.len()).unwrap_or(u64::MAX);
    let mut at = u64::from(frame::HEAD);
    if at >= len {
        return false;
    }
    while at < len {
        let mut head = [0u8; 6];
        for (k, b) in head.iter_mut().enumerate() {
            match byte_at(f, at + k as u64) {
                Some(v) => *b = v,
                None => return false,
            }
        }
        if head[0] != frame::DELTA {
            return false;
        }
        at += u64::from(frame::MESSAGE_HEAD) + u64::from(u32::from_le_bytes([head[2], head[3], head[4], head[5]]));
    }
    at == len
}

/// The byte at `at` of a frame as written, its shared parts in their places.
pub(super) fn byte_at(f: &Outgoing, at: u64) -> Option<u8> {
    let mut before = 0u64;
    for p in &f.parts {
        let start = p.at + before;
        if at < start {
            break;
        }
        let n = p.bytes.len() as u64;
        if at < start + n {
            return p.bytes.get(usize::try_from(at - start).ok()?).copied();
        }
        before += n;
    }
    f.bytes.get(usize::try_from(at - before).ok()?).copied()
}

/// Thread `t`'s `n` bytes more on a link's count since its last `Sent`.
fn add_sent(sent: &mut Vec<(u64, u64)>, t: u64, n: u64) {
    match sent.iter_mut().find(|(k, _)| *k == t) {
        Some((_, at)) => *at += n,
        None => sent.push((t, n)),
    }
}

/// The socket took `n` bytes from the front of the link's queue.
fn took(c: &mut Conn, mut n: usize, times: Option<&AskTimes>) {
    while n > 0 {
        let Some(q) = c.queue.front() else { return };
        let len = q.frame.len();
        let part = n.min(len - c.done);
        if !q.own && q.owners.is_empty() {
            add_sent(&mut c.sent, q.from, u64::try_from(part).unwrap_or(u64::MAX));
        }
        c.done += part;
        n -= part;
        if c.done == len {
            for &(t, n) in &q.owners {
                add_sent(&mut c.sent, t, n);
            }
            if let Some(t) = times.filter(|_| !q.own && !c.asked.is_empty()) {
                answered(&q.frame, &mut c.asked, t);
            }
            c.queue.pop_front();
            c.queued -= len;
            c.done = 0;
        }
    }
}

/// Under `group`, a kernel thread's frame for a client link (pick 10):
/// joined onto the last frame queued, when that one is a kernel's and not
/// begun and the joined body fits the frame cap; else queued apart.
pub(super) fn join_onto(c: &mut Conn, thread: u64, f: Outgoing) {
    let head = usize::try_from(frame::HEAD).unwrap_or(12);
    let cap = usize::try_from(frame::CAP).unwrap_or(usize::MAX);
    let begun = c.queue.len() == 1 && c.done > 0;
    let fits = c
        .queue
        .back()
        .is_some_and(|b| !b.own && !begun && f.bytes.len() >= head && b.frame.len() + f.len() <= cap + 2 * head);
    match c.queue.back_mut() {
        Some(b) if fits => {
            if b.owners.is_empty() {
                b.owners.push((b.from, u64::try_from(b.frame.len()).unwrap_or(u64::MAX)));
            }
            b.owners.push((thread, u64::try_from(f.len()).unwrap_or(u64::MAX)));
            c.queued += f.len() - head;
            join(&mut b.frame, f);
        }
        _ => {
            c.queued += f.len();
            c.queue.push_back(Queued { frame: f, own: false, from: thread, owners: Vec::new() });
        }
    }
}

/// Frame `b` joined onto frame `a`: one header, of `a`'s version
/// (`cluster-version.1`'s `io` site; off, 0), its body `a`'s then `b`'s,
/// its checksum made from the two frames' own, so no body byte is read
/// again. A client frame holds no batch the checksum leaves out.
///
/// A header's checksum covers its first eight bytes, H, and then the body.
/// With s(x, n) for x carried past n bytes ([`crc::combine`] is s(x, n)
/// with the next checksum put in), a frame's is s(H, n) ^ body, and s keeps
/// sums and lengths apart, so the joined one's, s(H, la + lb) ^
/// s(`a`'s body, lb) ^ `b`'s body, is s(H ^ Ha, la + lb) ^ s(fa ^ Hb, lb)
/// ^ fb, `fa` and `fb` the two headers': two carries in place of four.
fn join(a: &mut Outgoing, b: Outgoing) {
    let head = usize::try_from(frame::HEAD).unwrap_or(12);
    let (la, lb) = (len64(a.len() - head), len64(b.len() - head));
    let (ha, fa) = checks(&a.bytes);
    let (hb, fb) = checks(&b.bytes);
    let base = len64(a.bytes.len()) - u64::from(frame::HEAD);
    a.bytes.extend_from_slice(&b.bytes[head..]);
    a.parts.extend(b.parts.into_iter().map(|p| Shared { at: p.at + base, bytes: p.bytes }));
    let version = rule!("cluster-version.1", a.bytes[1], off = 0);
    a.bytes[1] = version;
    let len = u32::try_from(la + lb).unwrap_or(u32::MAX);
    a.bytes[4..8].copy_from_slice(&len.to_le_bytes());
    let h = crc::crc32(&a.bytes[..8]);
    let crc = crc::combine(h ^ ha, crc::combine(fa ^ hb, fb, lb), la + lb);
    a.bytes[8..12].copy_from_slice(&crc.to_le_bytes());
}

/// The checksum of a frame's first eight bytes, and its header's own.
fn checks(f: &[u8]) -> (u32, u32) {
    (crc::crc32(&f[..8]), u32::from_le_bytes([f[8], f[9], f[10], f[11]]))
}

fn len64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Counts the time of each ask a taken frame answers `done`, if it was
/// timed on this link, and each such ask refused apart (a refusal is no
/// write's time: the write goes again as another ask). An answer is a
/// client's frame of whole bytes; a frame with shared parts carries none.
fn answered(f: &Outgoing, asked: &mut BTreeMap<u64, u64>, t: &AskTimes) {
    if !f.parts.is_empty() {
        return;
    }
    let now = clock::steady_ns();
    let Ok(read) = frame::read(&f.bytes, frame::CAP) else { return };
    let mut keys = Keys::new();
    for m in read.messages().filter(|m| m.verb == frame::ANSWER) {
        let Ok(a) = answer(m.flags, m.body, &mut keys) else { continue };
        if let Some(at) = asked.remove(&a.ask) {
            if a.code == DONE {
                t.add(now.saturating_sub(at));
            } else {
                t.refused();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of the kernel's holding one `ANSWER` to each `(ask, code)`.
    fn answers(of: &[(u64, u8)]) -> Outgoing {
        let mut f = Vec::new();
        frame::begin(&mut f);
        for &(ask, code) in of {
            let a = wire::answer::Answer {
                ask,
                stage: 0,
                code,
                version: None,
                skipped: false,
                retry_after: None,
                moved_to: None,
                current: None,
                reason: None,
                result: None,
                methods: 0,
                check: None,
                home: None,
            };
            wire::answer::put_answer(&mut f, &a).unwrap();
        }
        frame::seal(&mut f, frame::VERSION, &[]).unwrap();
        Outgoing::whole(f)
    }

    /// The asks' timing (spec/SHELL.md 5.5, "The server pins"): an ask
    /// noted on the link and answered `done` is timed once; one refused is
    /// counted apart and never timed; an answer to an ask not noted counts
    /// nothing.
    #[test]
    fn only_an_ask_answered_done_is_timed() {
        let t = AskTimes::default();
        let mut asked: BTreeMap<u64, u64> = [(1, 0), (2, 0), (3, 0)].into_iter().collect();
        // 140 is `no-leader`.
        answered(&answers(&[(1, DONE), (2, 140), (9, DONE)]), &mut asked, &t);
        assert_eq!(t.count(), 1, "the done answer alone is timed");
        assert_eq!(t.refusals(), 1, "the refusal counted apart");
        assert_eq!(asked.keys().copied().collect::<Vec<_>>(), [3], "each answered ask forgotten");
        answered(&answers(&[(1, DONE)]), &mut asked, &t);
        assert_eq!(t.count(), 1, "an ask is timed once");
    }

    /// Frames joined one after another are the frame made whole of all
    /// their messages, header and checksum with it, whether a body's bytes
    /// are its own or shared.
    #[test]
    fn frames_joined_are_the_frame_made_whole() {
        let of = [(1, DONE), (2, 140), (300, DONE), (70_000, 140), (5, DONE), (6, DONE)];
        // The bytes from the 13th to the last but two, shared.
        let cut = |f: Outgoing| {
            let end = f.bytes.len() - 2;
            let bytes = [&f.bytes[..13], &f.bytes[end..]].concat();
            Outgoing { bytes, parts: vec![Shared { at: 13, bytes: Arc::from(&f.bytes[13..end]) }] }
        };
        for shared in 0..8 {
            let mut frames = [&of[..2], &of[2..3], &of[3..]].into_iter().enumerate().map(|(k, f)| {
                let f = answers(f);
                if shared >> k & 1 == 1 {
                    cut(f)
                } else {
                    f
                }
            });
            let mut a = frames.next().unwrap();
            for b in frames {
                join(&mut a, b);
            }
            let mut all = Vec::new();
            a.pieces(|p| {
                all.extend_from_slice(p);
                true
            });
            assert_eq!(all, answers(&of).bytes, "shared {shared:b}");
        }
    }

    #[test]
    fn a_frames_pieces_put_its_shared_parts_in_place() {
        let shared: Arc<[u8]> = Arc::from(&b"PART"[..]);
        let f = Outgoing {
            bytes: b"abcdef".to_vec(),
            parts: vec![Shared { at: 2, bytes: Arc::clone(&shared) }, Shared { at: 6, bytes: shared }],
        };
        let mut all = Vec::new();
        f.pieces(|p| {
            all.extend_from_slice(p);
            true
        });
        assert_eq!(all, b"abPARTcdefPART");
        assert_eq!(f.len(), all.len());
    }
}
