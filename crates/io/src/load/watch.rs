//! `load --watch`: subscribers over real sockets, for PERF-11
//! (spec/SHELL.md 5.5).
//!
//! A first link asks a hint with the resource check, again while it is
//! answered `retry`, for the id its answer names (SHAPES 7.5 fields 4 and
//! 12). Then each of `links` links sends its `HELLO` and, in the same
//! frame, two `SUB`s, sub 1 of group 0 and sub 2 of group 1, each of the whole
//! resource (selector 1) in state mode (mode 1) with no cursor, so each
//! starts with a picture. A thread a link reads its frames as they come,
//! each with `wire`'s strict reads (the frame, `SNAP`, `DELTA` with each
//! record, `END`), and counts the rows of the pictures, the records of the
//! `DELTA`s (a delivery is one record to one link) and the `END`s. An
//! `END` is never answered with a new `SUB`. A link that closes before an
//! `END` on it, a frame that does not read, or a message a subscriber is
//! not sent is a break: its thread says so on the error stream and stops.
//!
//! With `credit`, each link's first frame holds a `CREDIT` of [`WINDOW`]
//! before its `SUB`s, and the link frees each frame's bytes of `flow`'s
//! messages once it has counted the frame, in a `CREDIT` once a quarter
//! of W waits ([`owes`]) or once a read has waited [`QUIET`] for a
//! frame, as a client sends one at a quarter of W or at a tick that finds
//! no free since the one before (spec/SURFACE.md 5.19 picks 1 and 6).
//! Without, it sends none, and the server's 8 MiB cap alone bounds its
//! link.
//!
//! With [`LOG`]'s windows each `SUB` is a log reader's in their place: every
//! record of its group's log from now on, whole (selector 4; spec/LOG.md),
//! under a window of its own beside its link's, freed alike.
//!
//! Each run's records are also counted by their age as read: this
//! machine's wall clock less the run's writer time, kept a sub from the
//! time steps (SHAPES 7.6, `DELTA` field 4). Writer time is the leader's
//! tick time, up to a tick (5 ms) behind its clock, so an age is up to that
//! much more than the delivery took. The ages tell what a wait before a
//! frame costs (client DESIGN 2.10, "The wait before a frame").

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use wire::answer::{answer, DONE};
use wire::ask::{begin_ask, AskHead, AskKind, Check, NO_PATH};
use wire::code::{NO_LEADER, RETRY, UNKNOWN};
use wire::flow::{delta, end, put_credit, put_log_read, put_sub, snap, At, Start, Until, STATE, WHOLE};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, DELTA, END, HELLO, PING, SNAP, VERSION};
use wire::link::{put_hello, Hello};
use wire::Keys;

use crate::clock;
use crate::disk::{Disk, RealDisk};
use crate::load::page::Page;
use crate::sock::{self, ClientLink};

/// What the subscribers are started with.
#[derive(Clone, Debug)]
pub struct Opts {
    /// The project.
    pub project: String,
    /// The one server dialled.
    pub host: String,
    /// The resource's name.
    pub resource: String,
    /// The links, each with its two subscriptions.
    pub links: usize,
    /// The test feature `tls-timing`'s keys (spec/SHELL.md 2.11): each
    /// link under TLS. `None`: plain.
    pub tls: Option<sock::Keys>,
    /// The windows each link sends, then frees as it reads: its own, then
    /// each sub's. `[0; 3]`: none; [`CREDIT`] or [`LOG`].
    pub windows: [u64; 3],
    /// Each link is a page's, a WebSocket (`load --ws`).
    pub ws: bool,
}

/// A client's window: the most of `flow`'s messages a frame holds, so a
/// frame always fits an empty one (spec/SURFACE.md 5.19 pick 1).
pub const WINDOW: u64 = 2 << 20;

/// The windows of links that pace state subs (`load --credit`).
pub const CREDIT: [u64; 3] = [WINDOW, 0, 0];

/// The windows of links whose subs read the log (`load --log`): a log
/// reader's is a client's unset one (spec/LOG.md pick 8).
pub const LOG: [u64; 3] = [WINDOW, 1 << 20, 1 << 20];

/// How long a credited link's read waits before it sends what it freed
/// below a quarter of its window: a client's tick.
pub const QUIET: Duration = Duration::from_millis(10);

/// Whether a link, or a log reader, that freed `owed` bytes of its `window`
/// and has not sent them sends a `CREDIT` now, as a client does: once they
/// reach a quarter of it, or any once `quiet`; with no window, never.
#[must_use]
pub const fn owes(owed: u64, window: u64, quiet: bool) -> bool {
    owed > 0 && window > 0 && (quiet || owed >= window / 4)
}

/// What the subscribers count, for another thread.
#[derive(Debug, Default)]
pub struct Watched {
    /// Records delivered, each one record to one link.
    pub delivered: AtomicU64,
    /// `END`s.
    pub ended: AtomicU64,
    /// Rows of pictures.
    pub rows: AtomicU64,
    /// Bytes of pictures' `SNAP`s, verb to end.
    pub picture_bytes: AtomicU64,
    /// Links that have had the last part of both pictures.
    pub pictured: AtomicU64,
    /// The steady clock at the first delivery: 0 before it.
    pub first: AtomicU64,
    /// Links broken: closed before an `END`, or sent what does not read.
    pub broken: AtomicU64,
    /// Deliveries by their age in milliseconds, the last one of
    /// [`MOST_AGE`] ms or more.
    pub ages: Ages,
}

/// The oldest age counted on its own, in milliseconds.
pub const MOST_AGE: usize = 1000;

/// Deliveries by their age, one count a millisecond.
#[derive(Debug)]
pub struct Ages(Box<[AtomicU64]>);

impl Default for Ages {
    fn default() -> Ages {
        Ages((0..=MOST_AGE).map(|_| AtomicU64::new(0)).collect())
    }
}

impl Ages {
    /// The counts now.
    #[must_use]
    pub fn counts(&self) -> Vec<u64> {
        self.0.iter().map(|a| a.load(Ordering::Acquire)).collect()
    }

    fn add(&self, ms: u64, n: u64) {
        let at = usize::try_from(ms).unwrap_or(MOST_AGE).min(MOST_AGE);
        self.0[at].fetch_add(n, Ordering::Relaxed);
    }
}

/// `p50 <ms> p99 <ms> most <ms> of <n> deliveries` over counts by age,
/// each the least age at or below which that share of them is, or `none`.
#[must_use]
pub fn ages_said(counts: &[u64]) -> String {
    let n: u64 = counts.iter().sum();
    if n == 0 {
        return "none".into();
    }
    let at = |share: u64| {
        let want = (n * share).div_ceil(100).max(1);
        let mut sum = 0;
        counts.iter().position(|c| {
            sum += c;
            sum >= want
        })
    };
    let most = counts.iter().rposition(|&c| c > 0);
    let ms = |p: Option<usize>| p.map_or_else(|| "-".into(), |p| p.to_string());
    format!("p50 {} p99 {} most {} of {n} deliveries", ms(at(50)), ms(at(99)), ms(most))
}

/// The first frame of a link: its `HELLO`, its window if it has one, then
/// its two `SUB`s, each a log reader's if it has a window, which follows it.
#[must_use]
pub fn first_frame(project: &str, id: &[u8; 16], nonce: [u8; 16], windows: [u64; 3]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    let _ = put_hello(&mut f, &Hello::client(project, VERSION, nonce));
    let [own, readers @ ..] = windows;
    if own > 0 {
        let _ = put_credit(&mut f, 0, own);
    }
    for (group, window) in (0..2u16).zip(readers) {
        let sub = u64::from(group) + 1;
        if window > 0 {
            let _ = put_log_read(&mut f, sub, id, group, At::Slots(&[]), (&[], &[]), Start::Place, Until::Never);
            let _ = put_credit(&mut f, sub, window);
        } else {
            let _ = put_sub(&mut f, sub, id, WHOLE, STATE, group, &[], None);
        }
    }
    let _ = seal(&mut f, VERSION, &[]);
    f
}

/// Dials every link and sends its first frame, then starts a thread a
/// link that reads it.
///
/// # Errors
/// A link that could not be made or written, by its place.
pub fn start(o: &Opts) -> Result<(Arc<Watched>, Vec<JoinHandle<()>>), String> {
    let addr: SocketAddr = o.host.parse().map_err(|_| format!("load: watch: no address {}", o.host))?;
    let id = id_of(o, addr)?;
    let w = Arc::new(Watched::default());
    let mut threads = Vec::with_capacity(o.links);
    for k in 0..o.links {
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
            .map_err(|e| format!("load: watch link {k}: {e}"))?;
        let _ = s.set_nodelay(true);
        // Under TLS the handshake runs here, with two seconds for it; the
        // reads after it wait as long as they must.
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        let mut s = ClientLink::new(s, o.tls.as_ref(), addr.ip())
            .and_then(|s| Page::new(s, o.ws))
            .map_err(|e| format!("load: watch link {k}: {e}"))?;
        let _ = s.under.tcp().set_read_timeout((o.windows[0] > 0).then_some(QUIET));
        let nonce = clock::random16().unwrap_or([9; 16]);
        s.write_all(&first_frame(&o.project, &id, nonce, o.windows))
            .map_err(|e| format!("load: watch link {k}: {e}"))?;
        let w2 = Arc::clone(&w);
        let windows = o.windows;
        threads.push(thread::spawn(move || {
            if let Err(e) = Link::new(k, windows).serve(&mut s, &w2) {
                w2.broken.fetch_add(1, Ordering::AcqRel);
                let _ = writeln!(std::io::stderr(), "{e}");
            }
        }));
    }
    Ok((w, threads))
}

/// The resource's id, by a hint with its check on a link of its own:
/// asked again after `retry` and the other codes a server not yet open,
/// or with no leader yet, answers, for up to 30 seconds.
fn id_of(o: &Opts, addr: SocketAddr) -> Result<[u8; 16], String> {
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| format!("load: watch: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut s = ClientLink::new(s, o.tls.as_ref(), addr.ip()).map_err(|e| format!("load: watch: {e}"))?;
    let mut f = Vec::new();
    begin(&mut f);
    let _ = put_hello(&mut f, &Hello::client(&o.project, VERSION, clock::random16().unwrap_or([9; 16])));
    let check = Some(Check { name: &o.resource, version: VERSION, incarnation: 0 });
    let end_at = clock::steady_ns() + 30_000_000_000;
    let (mut buf, mut inb) = (vec![0u8; 64 << 10], Vec::new());
    let mut ask = 0;
    loop {
        ask += 1;
        let head = AskHead {
            ask,
            kind: AskKind::Hint,
            resource: [0; 16],
            check,
            stream: 0,
            number: 0,
            floor: 0,
            copy: 0,
            call_id: 0,
            time_left: 5_000,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 0,
        };
        let at = begin_ask(&mut f, &head);
        let _ = end_message(&mut f, at, 0);
        let _ = seal(&mut f, VERSION, &[]);
        s.write_all(&f).map_err(|e| format!("load: watch: {e}"))?;
        f.clear();
        begin(&mut f);
        let (code, wait) = loop {
            if clock::steady_ns() > end_at {
                return Err(String::from("load: watch: no answer named the resource's id"));
            }
            if let Some(end) = whole(&inb) {
                let fr: Vec<u8> = inb.drain(..end).collect();
                let read = frame::read(&fr, CAP).map_err(|e| format!("load: watch: a frame: {e:?}"))?;
                let mut got = None;
                for m in read.messages().filter(|m| m.verb == ANSWER) {
                    let a = answer(m.flags, m.body, &mut Keys::new()).map_err(|e| format!("load: watch: {e:?}"))?;
                    if let Some(c) = a.check.filter(|_| a.code == DONE) {
                        return Ok(c.resource);
                    }
                    got = (a.ask == ask).then_some((a.code, a.retry_after.unwrap_or(20)));
                }
                if let Some(g) = got {
                    break g;
                }
                continue;
            }
            match s.read(&mut buf) {
                Ok(0) => return Err(String::from("load: watch: the link closed before the id")),
                Ok(n) => inb.extend_from_slice(&buf[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(e) => return Err(format!("load: watch: {e}")),
            }
        };
        if !matches!(code, RETRY | NO_LEADER | UNKNOWN) {
            return Err(format!("load: watch: the hint was refused with code {code}"));
        }
        thread::sleep(Duration::from_millis(wait));
    }
}

/// One link's reader.
struct Link {
    k: usize,
    keys: Keys,
    /// Each sub's picture has had its last part.
    last: [bool; 2],
    /// An `END` came on this link.
    ended: bool,
    /// Each sub's last writer time, milliseconds since 1970; 0 before its
    /// first run.
    time: [u64; 2],
    /// Its windows, and the bytes of each freed and not sent in a `CREDIT`.
    windows: [u64; 3],
    owed: [u64; 3],
}

impl Link {
    fn new(k: usize, windows: [u64; 3]) -> Link {
        Link { k, keys: Keys::new(), last: [false; 2], ended: false, time: [0; 2], windows, owed: [0; 3] }
    }

    /// Reads until the link closes: whole frames by their head's length.
    fn serve(&mut self, s: &mut Page<ClientLink>, w: &Watched) -> Result<(), String> {
        let mut buf = vec![0u8; 256 << 10];
        let mut inb: Vec<u8> = Vec::with_capacity(1 << 20);
        loop {
            let n = match s.read(&mut buf) {
                Ok(0) if self.ended => return Ok(()),
                Ok(0) => return Err(format!("load: watch link {} closed before an END", self.k)),
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                // A quiet link: what it freed goes now.
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    self.free(s, true)?;
                    continue;
                }
                Err(_) if self.ended => return Ok(()),
                Err(e) => return Err(format!("load: watch link {}: {e}", self.k)),
            };
            inb.extend_from_slice(&buf[..n]);
            let mut at = 0;
            while let Some(end) = whole(&inb[at..]) {
                self.frame(&inb[at..at + end], w)?;
                at += end;
            }
            inb.drain(..at);
            self.free(s, false)?;
        }
    }

    /// Sends what it freed, read whole and counted, in a `CREDIT` each once
    /// it [`owes`] it.
    fn free(&mut self, s: &mut Page<ClientLink>, quiet: bool) -> Result<(), String> {
        let mut f = Vec::new();
        begin(&mut f);
        let none = f.len();
        for ((sub, owed), window) in (0..).zip(&mut self.owed).zip(self.windows) {
            if owes(*owed, window, quiet) {
                let _ = put_credit(&mut f, sub, std::mem::take(owed));
            }
        }
        if f.len() == none {
            return Ok(());
        }
        let _ = seal(&mut f, VERSION, &[]);
        s.write_all(&f).map_err(|e| format!("load: watch link {}: a CREDIT: {e}", self.k))
    }

    /// One frame's messages, each read strictly and counted, the bytes of
    /// `flow`'s, verb to end, as freed.
    fn frame(&mut self, f: &[u8], w: &Watched) -> Result<(), String> {
        let k = self.k;
        let read =
            frame::read(f, CAP).map_err(|e| format!("load: watch link {k}: a frame that does not read: {e:?}"))?;
        let now = clock::wall_ms();
        for m in read.messages() {
            let bytes = u64::from(frame::MESSAGE_HEAD) + m.body.len() as u64;
            self.owed[0] += if matches!(m.verb, SNAP | DELTA | END) { bytes } else { 0 };
            match m.verb {
                HELLO | PING => {}
                SNAP => {
                    let s = snap(m.flags, m.body, &mut self.keys)
                        .map_err(|e| format!("load: watch link {k}: a SNAP: {e:?}"))?;
                    let ix = sub_ix(s.sub).ok_or_else(|| format!("load: watch link {k}: a SNAP of sub {}", s.sub))?;
                    w.rows.fetch_add(s.rows.left(), Ordering::Relaxed);
                    self.owed[ix + 1] += bytes;
                    w.picture_bytes.fetch_add(bytes, Ordering::Relaxed);
                    if s.last && !self.last[ix] {
                        self.last[ix] = true;
                        if self.last == [true; 2] {
                            w.pictured.fetch_add(1, Ordering::AcqRel);
                        }
                    }
                }
                DELTA => {
                    let d = delta(m.flags, m.body, &mut self.keys)
                        .map_err(|e| format!("load: watch link {k}: a DELTA: {e:?}"))?;
                    let ix = sub_ix(d.sub).ok_or_else(|| format!("load: watch link {k}: a DELTA of sub {}", d.sub))?;
                    if !self.last[ix] {
                        return Err(format!("load: watch link {k}: a DELTA of sub {} before its picture", d.sub));
                    }
                    self.owed[ix + 1] += bytes;
                    let mut n = 0;
                    for r in d.runs {
                        self.time[ix] += r.time_step;
                        w.ages.add(now.saturating_sub(self.time[ix]), r.count);
                        n += r.count;
                    }
                    if w.first.load(Ordering::Acquire) == 0 {
                        let _ =
                            w.first.compare_exchange(0, clock::steady_ns().max(1), Ordering::AcqRel, Ordering::Acquire);
                    }
                    w.delivered.fetch_add(n, Ordering::Release);
                }
                END => {
                    let e = end(m.flags, m.body).map_err(|e| format!("load: watch link {k}: an END: {e:?}"))?;
                    let _ = writeln!(std::io::stderr(), "load: watch link {k}: END of sub {} code {}", e.sub, e.code);
                    self.ended = true;
                    w.ended.fetch_add(1, Ordering::AcqRel);
                }
                v => return Err(format!("load: watch link {k}: a message of verb {v:#04x}")),
            }
        }
        Ok(())
    }
}

/// The place of sub 1 or 2 among a link's two.
fn sub_ix(sub: u64) -> Option<usize> {
    match sub {
        1 => Some(0),
        2 => Some(1),
        _ => None,
    }
}

/// The length of the whole frame at the start of `bytes`, by its head, if
/// it is all there.
pub(super) fn whole(bytes: &[u8]) -> Option<usize> {
    let len = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    let end = 12usize.checked_add(usize::try_from(len).ok()?)?;
    (bytes.len() >= end).then_some(end)
}

/// A process's user and system time in clock ticks, every thread's:
/// `/proc/<pid>/stat`'s fields 14 and 15, read through the disk seam.
#[must_use]
pub fn cpu_ticks(pid: u32) -> Option<u64> {
    ticks_of(&RealDisk.read_small(&PathBuf::from(format!("/proc/{pid}/stat"))).ok()?)
}

/// Fields 14 and 15 of a `/proc/<pid>/stat` line, summed. The name, field
/// 2, may hold spaces and brackets, so the fields are counted from after
/// its last `)`: field 3 is the first there.
#[must_use]
pub fn ticks_of(stat: &[u8]) -> Option<u64> {
    let text = core::str::from_utf8(stat).ok()?;
    let rest = text.get(text.rfind(')')? + 1..)?;
    let mut f = rest.split_whitespace().skip(11);
    let user: u64 = f.next()?.parse().ok()?;
    let system: u64 = f.next()?.parse().ok()?;
    user.checked_add(system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_frame_is_a_hello_then_two_whole_state_subs() {
        let id = [0x5a; 16];
        let f = first_frame("shop", &id, [3; 16], [0; 3]);
        let read = frame::read(&f, CAP).unwrap();
        let m: Vec<_> = read.messages().collect();
        assert_eq!(m.iter().map(|m| m.verb).collect::<Vec<_>>(), vec![HELLO, frame::SUB, frame::SUB]);
        let h = wire::link::hello(m[0].body).unwrap();
        assert_eq!((h.project, h.role), ("shop", wire::link::Role::Client));
        for (g, m) in (0u16..).zip(&m[1..]) {
            let s = wire::flow::sub(m.flags, m.body).unwrap();
            assert_eq!((s.sub, s.resource, s.selector, s.mode, s.group), (u64::from(g) + 1, id, WHOLE, STATE, g));
            assert_eq!(s.cursor.left(), 0, "no cursor: a picture first");
            assert!(s.key.is_none());
        }
        assert_eq!(whole(&f), Some(f.len()));
        assert_eq!(whole(&f[..f.len() - 1]), None, "a frame not all there");
        assert_eq!(whole(&f[..7]), None, "a head not all there");
    }

    #[test]
    fn ages_are_said_by_the_least_age_that_holds_the_share() {
        let mut c = vec![0u64; MOST_AGE + 1];
        assert_eq!(ages_said(&c), "none");
        c[2] = 50;
        c[3] = 49;
        c[40] = 1;
        assert_eq!(ages_said(&c), "p50 2 p99 3 most 40 of 100 deliveries");
        c[MOST_AGE] = 1;
        assert_eq!(ages_said(&c), "p50 3 p99 40 most 1000 of 101 deliveries");
        let a = Ages::default();
        a.add(7, 2);
        a.add(u64::MAX, 1);
        let got = a.counts();
        assert_eq!((got[7], got[MOST_AGE], got.iter().sum::<u64>()), (2, 1, 3));
    }

    #[test]
    fn ticks_are_fields_14_and_15_counted_past_the_name() {
        let line = b"4242 (a b) (c)) S 1 4242 4242 0 -1 4194560 100 0 0 0 1234 567 0 0 20 0 9 0 1000 0 0\n";
        assert_eq!(ticks_of(line), Some(1234 + 567));
        assert_eq!(ticks_of(b"4242 (x) S 1 2"), None, "too few fields");
        assert_eq!(ticks_of(b"no name here"), None);
        let me = ticks_of(&RealDisk.read_small(&PathBuf::from("/proc/self/stat")).unwrap());
        assert!(me.is_some(), "this process's own line reads");
    }
}
