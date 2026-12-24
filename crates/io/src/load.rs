//! `load`: a client of one session over real sockets (spec/SHELL.md 2.2),
//! for the tests and `bin/load.rs`.
//!
//! Each write is one item, an update of `[part, "r"]` (or of one of
//! `rows` rows, in that one partition or, with `spread`, each row in a
//! partition of its own, over both groups) to a text that names it
//! (`token`), so a journal shows each write it holds; a share of the asks
//! may be calls on the row's path (`calls`), and a rate may hold them back
//! (`rate`). Writes are numbered from 1 in one session, with a window of
//! them in flight; each is sent with the number before it in its slot's
//! stream (a session and a slot name one stream, SHAPES 5.2's field 5;
//! all earlier ones, since none is given up) and the lowest number of
//! that slot not yet answered as its floor. A write refused for now
//! (`no-leader`, `retry`, `gap`, `unknown`, the "not now" codes) goes
//! again, a new copy with the same number, once its wait is over; `moved`
//! goes to the server it names; a link that ends sends every write not
//! yet answered again, in order, on the next server. Only the answer to a
//! write's latest copy is taken. Any other refusal stops the client:
//! `load` refuses nothing a server may refuse it for.
//!
//! For the pins (spec/SHELL.md 5.5) a client may also write values of a
//! set size (`bytes`), draw each timed write's row at random (`draw`),
//! write each row once first (`fill`, at a window of [`FILL_WINDOW`],
//! before the clock), wait after each answer for the next mark of the
//! steady clock (`marks`), and put at most `frame` asks in one frame.

pub mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kernel::resource_id;
use wire::answer::{answer, DONE, WRONG_CLUSTER};
use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{put_key, Step, Type};
use wire::code::{DISK_FULL, GAP, MOVED, NO_LEADER, RETRY, UNKNOWN};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, HELLO, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::value::{put_value, Value};
use wire::Keys;

use crate::clock;
use crate::sock::{self, ClientLink};

/// The wait before a refused write goes again when its answer names none.
const AGAIN_MS: u64 = 5;

/// The window of a fill (spec/SHELL.md 5.5, "The server pins").
pub const FILL_WINDOW: usize = 256;

/// What a client is started with.
#[derive(Clone, Debug)]
pub struct Opts {
    /// The project.
    pub project: String,
    /// The servers' addresses, in `hosts` order.
    pub hosts: Vec<String>,
    /// The resource's name.
    pub resource: String,
    /// The writes in flight at most.
    pub window: usize,
    /// The session's stream id.
    pub stream: u64,
    /// The server tried first.
    pub first: usize,
    /// The rows written over: write `n` goes to row `n` mod `rows`; with 0,
    /// every write to the one row `r`.
    pub rows: u64,
    /// Of each 100 asks, how many are calls of method `m` on the row's
    /// path in place of a write.
    pub calls: u64,
    /// Asks a second at most; 0 for as many as the window lets go.
    pub rate: u64,
    /// Each of the `rows` rows in a partition of its own, `p<k>`, so a
    /// live call holds back no other row's write (`stream-numbers.16`).
    pub spread: bool,
    /// Each value a text of exactly this many bytes, the write's token
    /// padded; 0, or fewer than the token's, for the token alone.
    pub bytes: usize,
    /// With a seed other than 0, each timed write's row drawn by a seeded
    /// generator over the `rows`, not in turn.
    pub draw: u64,
    /// Each of the `rows` rows written once first, in turn, at a window of
    /// [`FILL_WINDOW`] and unpaced; timed writes start once all are answered.
    pub fill: bool,
    /// Nanoseconds: after each answer to a timed write, the next waits for
    /// the next mark of this period on the steady clock; 0 for none.
    pub marks: u64,
    /// The most asks in one frame; 0 for no cap.
    pub frame: usize,
    /// Each value the write's number below 1,000,000, an int, in place of
    /// its token, so a running sum reads the rows (spec/SHELL.md 5.5, "The
    /// rows on the addon"); a journal then no longer names each write.
    pub number: bool,
    /// Each row's key the one text step `p<k>`, spread's partition alone,
    /// as a resource's keys must be for a server's `data` to read them
    /// (SHAPES 5.1; spec/SHELL.md 5.5, "The rows on the addon"). It spreads
    /// the rows as `spread` does.
    pub one: bool,
    /// A server may be started again under this client: one whose links
    /// are up before it has opened its resources refuses a write
    /// `wrong-cluster` (spec/HEAL.md 2.13, "An open that comes too early"),
    /// and the write goes again on the next server. Without it that refusal
    /// stops the client, as every one it does not know does.
    pub early: bool,
    /// The test feature `tls-timing`'s keys (spec/SHELL.md 2.11): each
    /// link under TLS, the server checked against them. `None`: plain.
    pub tls: Option<sock::Keys>,
}

impl Opts {
    /// A client of `hosts` writing to `resource` in `project`: a window of
    /// 8, writes only, to one row, as fast as the window lets.
    #[must_use]
    pub fn new(project: &str, hosts: &[String], resource: &str, stream: u64) -> Opts {
        Opts {
            project: project.into(),
            hosts: hosts.to_vec(),
            resource: resource.into(),
            window: 8,
            stream,
            first: 0,
            rows: 0,
            calls: 0,
            rate: 0,
            spread: false,
            bytes: 0,
            draw: 0,
            fill: false,
            marks: 0,
            frame: 0,
            number: false,
            one: false,
            early: false,
            tls: None,
        }
    }
}

/// Write `n`'s value: its token, padded with dots to `bytes` bytes.
#[must_use]
pub fn value_text(stream: u64, n: u64, bytes: usize) -> String {
    let mut t = token(stream, n);
    while t.len() < bytes {
        t.push('.');
    }
    t
}

/// SplitMix64's step: a seeded draw that needs no crate.
const fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A write's text, which names it: what the journal holds for write `n`.
#[must_use]
pub fn token(stream: u64, n: u64) -> String {
    format!("load-{stream:016x}-{n:010}")
}

/// The first partition, `a` to `z`, in group 0's half of the slots.
#[must_use]
pub fn part0() -> String {
    (b'a'..=b'z')
        .map(|c| String::from(char::from(c)))
        .find(|p| wire::slot::part_group(p.as_bytes()) == 0)
        .unwrap_or_else(|| "a".into())
}

/// One write not yet answered.
#[derive(Debug)]
struct Pending {
    /// Its latest copy's number: 0 for its first send.
    copy: u64,
    /// Whether a copy of it went.
    went: bool,
    /// The ask number of its latest copy, while that copy waits.
    ask: Option<u64>,
    /// Its partition's slot.
    slot: u16,
    /// The number before it in its slot's stream, 0 for none.
    before: u64,
}

/// What a running client shows another thread.
#[derive(Debug, Default)]
pub struct Shown {
    /// Writes answered.
    pub answered: AtomicU64,
    /// Links made.
    pub links: AtomicU64,
    /// Copies sent again.
    pub again: AtomicU64,
    /// Copies refused `disk-full` (spec/HEAL.md 2.11), each sent again
    /// once its wait is over.
    pub disk_full: AtomicU64,
    /// The same, by the group of a resource's two that holds the write's
    /// slot (`wire::slot::slot_group`).
    pub disk_full_by_group: [AtomicU64; 2],
    /// Whether the fill is over (at once without one).
    pub filled: AtomicBool,
    /// The most writes in flight after any send since it was last taken
    /// (`bin/load.rs` takes it each second).
    pub most: AtomicU64,
}

/// A client of one session.
#[derive(Debug)]
pub struct Load {
    o: Opts,
    id: [u8; 16],
    part: String,
    /// The next write's number.
    next: u64,
    pending: BTreeMap<u64, Pending>,
    /// Each write in flight by its slot, so a slot's lowest is found at
    /// once, not by a walk of every write in flight.
    by_slot: BTreeSet<(u16, u64)>,
    /// The writes in flight to go again, in order.
    again: BTreeSet<u64>,
    /// Each latest copy's ask number, to its write's number.
    asks: BTreeMap<u64, u64>,
    /// The ask numbers' count on the links.
    ask: u64,
    /// Each slot's last number sent.
    last: Vec<u64>,
    /// Each write answered, in the order answered: its number and whether
    /// it was answered skipped.
    done: Vec<(u64, bool)>,
    link: Option<ClientLink>,
    at: usize,
    /// Bytes read and not yet a whole frame.
    inb: Vec<u8>,
    /// Steady nanoseconds before which nothing goes again.
    hold: u64,
    /// When the first ask went, for the rate.
    began: u64,
    /// Fill writes not yet answered.
    fill_left: u64,
    /// Steady nanoseconds before which no new timed write goes (`marks`).
    mark_at: u64,
    shown: Arc<Shown>,
}

impl Load {
    /// A client; no link is made until [`Load::run`].
    #[must_use]
    pub fn new(o: Opts) -> Load {
        let id = resource_id(&o.project, &o.resource);
        let at = o.first % o.hosts.len().max(1);
        Load {
            o,
            id,
            part: part0(),
            next: 1,
            pending: BTreeMap::new(),
            by_slot: BTreeSet::new(),
            again: BTreeSet::new(),
            asks: BTreeMap::new(),
            ask: 0,
            last: vec![0; 4096],
            done: Vec::new(),
            link: None,
            at,
            inb: Vec::new(),
            hold: 0,
            began: 0,
            fill_left: 0,
            mark_at: 0,
            shown: Arc::new(Shown::default()),
        }
        .filling()
    }

    /// Sets the fill's count, and `filled` at once when there is none.
    fn filling(mut self) -> Load {
        self.fill_left = if self.o.fill { self.o.rows } else { 0 };
        if self.fill_left == 0 {
            self.shown.filled.store(true, Ordering::Release);
        }
        self
    }

    /// Whether write `n` is one of the fill's.
    const fn is_fill(&self, n: u64) -> bool {
        self.o.fill && n <= self.o.rows
    }

    /// Write `n`'s row, of the `rows`: in turn for the fill, then drawn
    /// when `draw`, else in turn.
    fn row_of(&self, n: u64) -> u64 {
        if self.o.rows == 0 {
            0
        } else if self.is_fill(n) {
            n - 1
        } else if self.o.draw != 0 {
            mix(self.o.draw ^ mix(n)) % self.o.rows
        } else {
            n % self.o.rows
        }
    }

    /// What another thread may watch.
    #[must_use]
    pub fn shown(&self) -> Arc<Shown> {
        Arc::clone(&self.shown)
    }

    /// Each write answered, in order: its number, and whether skipped.
    #[must_use]
    pub fn done(&self) -> &[(u64, bool)] {
        &self.done
    }

    /// The stream.
    #[must_use]
    pub const fn stream(&self) -> u64 {
        self.o.stream
    }

    /// Writes until `writes` are answered or `stop` is set, whichever is
    /// first; then until those in flight are answered, when `drain`.
    ///
    /// # Errors
    /// A refusal `load` does not go again on.
    pub fn run(&mut self, writes: u64, stop: &AtomicBool, drain: bool) -> Result<(), String> {
        loop {
            let stopping = stop.load(Ordering::Acquire);
            if (self.next > writes || stopping) && (self.pending.is_empty() || !drain) {
                return Ok(());
            }
            if self.link.is_none() && !self.connect() {
                continue;
            }
            // Nothing in flight and the next mark not yet come: wait for it
            // here, not in a read that would hold the send past it.
            let now = clock::steady_ns();
            if self.pending.is_empty() && now < self.mark_at && !stopping {
                std::thread::sleep(Duration::from_nanos(self.mark_at - now));
                continue;
            }
            if clock::steady_ns() >= self.hold {
                self.send(if stopping { 0 } else { writes });
            }
            self.read()?;
        }
    }

    /// Makes a link to the server at `at`, with its `HELLO`; every write
    /// not answered is to go again. Whether it was made.
    fn connect(&mut self) -> bool {
        let addr: Option<SocketAddr> = self.o.hosts.get(self.at).and_then(|h| h.parse().ok());
        let made = addr.and_then(|a| TcpStream::connect_timeout(&a, Duration::from_millis(200)).ok());
        let Some((s, a)) = made.zip(addr) else {
            self.next_server();
            std::thread::sleep(Duration::from_millis(20));
            return false;
        };
        let _ = s.set_nodelay(true);
        // Under TLS the handshake runs here, with a second for it.
        let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
        let Ok(mut s) = ClientLink::new(s, self.o.tls.as_ref(), a.ip()) else {
            self.next_server();
            std::thread::sleep(Duration::from_millis(20));
            return false;
        };
        let _ = s.tcp().set_read_timeout(Some(Duration::from_millis(2)));
        let nonce = clock::random16().unwrap_or([9; 16]);
        let h = Hello {
            project: &self.o.project,
            version: VERSION,
            lowest: VERSION,
            role: Role::Client,
            member: [0; 16],
            nonce,
        };
        let mut m = Vec::new();
        if put_hello(&mut m, &h).is_err() || s.write_all(&framed(&m)).is_err() {
            self.next_server();
            return false;
        }
        self.shown.links.fetch_add(1, Ordering::Relaxed);
        self.inb.clear();
        self.asks.clear();
        for p in self.pending.values_mut() {
            p.ask = None;
        }
        self.again = self.pending.keys().copied().collect();
        self.link = Some(s);
        true
    }

    fn next_server(&mut self) {
        self.link = None;
        self.at = (self.at + 1) % self.o.hosts.len().max(1);
    }

    /// Sends every write to go again, then new writes up to the window
    /// and up to write `upto`, in frames of at most `frame` asks.
    fn send(&mut self, upto: u64) {
        for f in self.frames(upto) {
            let ok = self.link.as_mut().is_some_and(|s| s.write_all(&f).is_ok());
            if !ok {
                self.next_server();
                return;
            }
        }
    }

    /// The frames [`Load::send`] writes: every write to go again, then new
    /// writes up to the window and up to write `upto`; a fill's writes
    /// only until the fill is answered, then timed ones, held by the rate
    /// and the marks.
    fn frames(&mut self, upto: u64) -> Vec<Vec<u8>> {
        let cap = if self.o.frame == 0 { usize::MAX } else { self.o.frame };
        let again = std::mem::take(&mut self.again);
        let mut out = Vec::new();
        let mut f = Vec::new();
        let mut asks = 0;
        let seal_into = |f: &mut Vec<u8>, asks: &mut usize, out: &mut Vec<Vec<u8>>| {
            if *asks > 0 && seal(f, VERSION, &[]).is_ok() {
                out.push(std::mem::take(f));
            }
            f.clear();
            *asks = 0;
        };
        begin(&mut f);
        for n in again {
            if asks == cap {
                seal_into(&mut f, &mut asks, &mut out);
                begin(&mut f);
            }
            self.shown.again.fetch_add(1, Ordering::Relaxed);
            self.put(&mut f, n);
            asks += 1;
        }
        let filling = self.fill_left > 0;
        if self.began == 0 && !filling {
            self.began = clock::steady_ns();
        }
        let allowed = if self.o.rate == 0 || filling {
            u64::MAX
        } else {
            let ns = u128::from(clock::steady_ns().saturating_sub(self.began));
            let timed =
                u64::try_from(ns * u128::from(self.o.rate) / 1_000_000_000).unwrap_or(u64::MAX).saturating_add(1);
            // The rate counts timed writes, which start after the fill's.
            timed.saturating_add(if self.o.fill { self.o.rows } else { 0 })
        };
        let window = if filling { FILL_WINDOW.max(self.o.window) } else { self.o.window };
        let marked = !filling && clock::steady_ns() < self.mark_at;
        while self.next <= upto
            && !marked
            && self.pending.len() < window
            && self.next <= allowed
            && (!filling || self.is_fill(self.next))
        {
            if asks == cap {
                seal_into(&mut f, &mut asks, &mut out);
                begin(&mut f);
            }
            let n = self.next;
            self.next += 1;
            let slot = wire::slot::slot_of(self.part_of(n).as_bytes(), wire::slot::SLOT_MASK);
            let before = std::mem::replace(&mut self.last[usize::from(slot)], n);
            self.pending.insert(n, Pending { copy: 0, went: false, ask: None, slot, before });
            self.by_slot.insert((slot, n));
            self.put(&mut f, n);
            asks += 1;
            if self.o.marks > 0 && !filling {
                // One timed write a mark: the next waits for its answer's.
                self.mark_at = u64::MAX;
                break;
            }
        }
        seal_into(&mut f, &mut asks, &mut out);
        self.shown.most.fetch_max(u64::try_from(self.pending.len()).unwrap_or(u64::MAX), Ordering::Relaxed);
        out
    }

    /// Write `n`'s partition.
    fn part_of(&self, n: u64) -> String {
        if (self.o.spread || self.o.one) && self.o.rows > 0 {
            format!("p{}", self.row_of(n))
        } else {
            self.part.clone()
        }
    }

    /// Appends write `n`'s next copy.
    fn put(&mut self, f: &mut Vec<u8>, n: u64) {
        self.ask += 1;
        let ask = self.ask;
        let Some(&Pending { slot, before, .. }) = self.pending.get(&n) else { return };
        // The lowest number of its slot not yet answered: `n` at most.
        let floor = self.floor(slot, n);
        let Some(p) = self.pending.get_mut(&n) else { return };
        let copy = if p.went { p.copy + 1 } else { 0 };
        p.copy = copy;
        p.went = true;
        p.ask = Some(ask);
        self.asks.insert(ask, n);
        let part = self.part_of(n);
        let row = if self.o.rows == 0 || self.o.spread { "r".to_string() } else { format!("r{}", self.row_of(n)) };
        let both = [Step::Text(&part), Step::Text(&row)];
        let rows: &[Step<'_>] = if self.o.one && self.o.rows > 0 { &both[..1] } else { &both };
        let call = (n * 37) % 100 < self.o.calls;
        let mut path = Vec::new();
        if call {
            put_key(&mut path, rows, &[]);
        }
        let head = AskHead {
            ask,
            kind: if call { AskKind::Call } else { AskKind::Write },
            resource: self.id,
            check: None,
            stream: self.o.stream,
            number: n,
            floor,
            copy,
            call_id: n,
            time_left: 5_000,
            before,
            stage: 0,
            path: if call { &path } else { NO_PATH },
            count: u64::from(!call),
        };
        let at = begin_ask(f, &head);
        let mut v = Vec::new();
        let value = if self.o.number {
            Value::Int(i32::try_from(n % 1_000_000).unwrap_or(0))
        } else {
            Value::Text(value_text(self.o.stream, n, self.o.bytes))
        };
        put_value(&mut v, &value);
        if call {
            put_call(f, "m", &v);
        } else {
            put_ask_write(f, Type::Update, rows, &[], None, Some(&v), Guard::None);
        }
        let _ = end_message(f, at, 0);
    }

    /// Reads what came, and takes each whole frame's answers.
    fn read(&mut self) -> Result<(), String> {
        let Some(s) = self.link.as_mut() else { return Ok(()) };
        let mut buf = [0u8; 64 << 10];
        match s.read(&mut buf) {
            Ok(0) => {
                self.next_server();
                return Ok(());
            }
            Ok(n) => self.inb.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => {
                self.next_server();
                return Ok(());
            }
        }
        loop {
            if self.inb.len() < 12 {
                return Ok(());
            }
            let len = u32::from_le_bytes([self.inb[4], self.inb[5], self.inb[6], self.inb[7]]);
            let end = 12 + usize::try_from(len).unwrap_or(usize::MAX);
            if self.inb.len() < end {
                return Ok(());
            }
            let f: Vec<u8> = self.inb.drain(..end).collect();
            self.frame(&f)?;
        }
    }

    fn frame(&mut self, f: &[u8]) -> Result<(), String> {
        let read = frame::read(f, CAP).map_err(|e| format!("load: a frame that does not read: {e:?}"))?;
        let mut taken = Vec::new();
        for m in read.messages() {
            if m.verb == HELLO || m.verb != ANSWER {
                continue;
            }
            let a = answer(m.flags, m.body, &mut Keys::new()).map_err(|e| format!("load: an answer: {e:?}"))?;
            taken.push((a.ask, a.code, a.skipped, a.retry_after, a.moved_to.map(String::from)));
        }
        let mut early = false;
        for (ask, code, skipped, retry, moved) in taken {
            let Some(n) = self.asks.remove(&ask) else { continue };
            if self.pending.get(&n).is_none_or(|p| p.ask != Some(ask)) {
                continue;
            }
            if code == DONE {
                self.answered(n, skipped);
                continue;
            }
            let not_open = self.o.early && code == WRONG_CLUSTER;
            early |= not_open;
            let again =
                not_open || matches!(code, UNKNOWN | NO_LEADER | RETRY | GAP | MOVED) || (70..=89).contains(&code);
            if !again {
                return Err(format!("load: write {n} refused with code {code}"));
            }
            if code == DISK_FULL {
                self.shown.disk_full.fetch_add(1, Ordering::Relaxed);
                if let Some(p) = self.pending.get(&n) {
                    let g = usize::from(wire::slot::slot_group(p.slot));
                    self.shown.disk_full_by_group[g].fetch_add(1, Ordering::Relaxed);
                }
            }
            if let Some(p) = self.pending.get_mut(&n) {
                p.ask = None;
                self.again.insert(n);
            }
            let wait = retry.unwrap_or(AGAIN_MS).max(1);
            self.hold = self.hold.max(clock::steady_ns() + wait * 1_000_000);
            if let Some(to) = moved.and_then(|w| self.o.hosts.iter().position(|h| *h == w)) {
                if to != self.at {
                    self.at = to;
                    self.link = None;
                }
            }
        }
        if early && self.link.is_some() {
            self.next_server();
        }
        Ok(())
    }
}

impl Load {
    /// Write `n`'s latest copy is answered done: it leaves the writes in
    /// flight, and counts toward the fill, or sets the next mark.
    fn answered(&mut self, n: u64, skipped: bool) {
        if let Some(p) = self.pending.remove(&n) {
            self.by_slot.remove(&(p.slot, n));
        }
        self.done.push((n, skipped));
        self.shown.answered.fetch_add(1, Ordering::Release);
        if self.is_fill(n) {
            self.fill_left -= 1;
            if self.fill_left == 0 {
                self.shown.filled.store(true, Ordering::Release);
            }
        } else if let Some(k) = clock::steady_ns().checked_div(self.o.marks) {
            self.mark_at = (k + 1).saturating_mul(self.o.marks);
        }
    }

    /// The lowest write in flight in `slot`, `n` at most (an ask's floor).
    fn floor(&self, slot: u16, n: u64) -> u64 {
        self.by_slot.range((slot, 0)..=(slot, n)).next().map_or(n, |&(_, m)| m)
    }
}

/// One message sealed in a frame of its own.
fn framed(m: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    f.extend_from_slice(m);
    let _ = seal(&mut f, VERSION, &[]);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(f: impl FnOnce(&mut Opts)) -> Load {
        let mut o = Opts::new("shop", &["127.0.0.1:1".to_string()], "orders", 7);
        f(&mut o);
        Load::new(o)
    }

    /// The asks in each frame, each frame read whole as a server reads it.
    fn asks(frames: &[Vec<u8>]) -> Vec<usize> {
        frames.iter().map(|f| frame::read(f, u32::MAX).unwrap().messages().count()).collect()
    }

    #[test]
    fn a_value_is_its_token_padded_to_the_bytes() {
        let t = token(7, 12);
        assert_eq!(value_text(7, 12, 0), t);
        assert_eq!(value_text(7, 12, t.len() - 1), t, "fewer bytes than the token's: the token alone");
        let v = value_text(7, 12, 100);
        assert_eq!(v.len(), 100);
        assert!(v.starts_with(&t) && v[t.len()..].bytes().all(|b| b == b'.'));
    }

    #[test]
    fn a_number_write_carries_its_number_as_an_int() {
        let frame_of = |number: bool, n: u64| {
            let mut l = load(|o| o.number = number);
            l.next = n;
            l.frames(n).pop().unwrap()
        };
        let bytes = |v: &Value| {
            let mut b = Vec::new();
            put_value(&mut b, v);
            b
        };
        let holds = |f: &[u8], v: &Value| f.windows(bytes(v).len()).any(|w| w == bytes(v).as_slice());
        assert!(holds(&frame_of(true, 42), &Value::Int(42)));
        assert!(holds(&frame_of(true, 1_000_007), &Value::Int(7)), "below a million");
        assert!(!holds(&frame_of(true, 42), &Value::Text(token(7, 42))), "no token");
        assert!(holds(&frame_of(false, 42), &Value::Text(token(7, 42))), "else the token");
    }

    #[test]
    fn a_one_step_key_is_the_rows_partition_alone() {
        let frame_of = |one: bool| {
            let mut l = load(|o| {
                o.rows = 1_000;
                o.one = one;
            });
            l.next = 1_234;
            l.frames(1_234).pop().unwrap()
        };
        let key = |steps: &[Step<'_>]| {
            let mut b = Vec::new();
            put_key(&mut b, steps, &[]);
            b
        };
        let holds = |f: &[u8], k: &[u8]| f.windows(k.len()).any(|w| w == k);
        let one = key(&[Step::Text("p234")]);
        let two = key(&[Step::Text("p234"), Step::Text("r")]);
        assert!(holds(&frame_of(true), &one), "one step, the row's partition");
        assert!(!holds(&frame_of(true), &two), "no second step");
        assert!(!holds(&frame_of(false), &one), "else not that key");
    }

    #[test]
    fn a_fill_writes_each_row_once_in_turn_then_draws_are_seeded() {
        let l = load(|o| {
            o.rows = 1_000;
            o.fill = true;
            o.draw = 0x5eed;
        });
        let fill: Vec<u64> = (1..=1_000).map(|n| l.row_of(n)).collect();
        assert_eq!(fill, (0..1_000).collect::<Vec<_>>(), "the fill: each row once, in turn");
        let drawn: Vec<u64> = (1_001..21_001).map(|n| l.row_of(n)).collect();
        assert!(drawn.iter().all(|r| *r < 1_000), "every draw is a row");
        let mut seen = vec![0u32; 1_000];
        for r in &drawn {
            seen[usize::try_from(*r).unwrap()] += 1;
        }
        // 20 draws a row on average: none missed, none drawn past 3 times that.
        assert!(seen.iter().all(|c| *c > 0 && *c < 60), "spread: {:?}", seen.iter().max());
        let again = load(|o| {
            o.rows = 1_000;
            o.fill = true;
            o.draw = 0x5eed;
        });
        assert!((1_001..2_001).all(|n| again.row_of(n) == l.row_of(n)), "the same seed draws the same rows");
        let other = load(|o| {
            o.rows = 1_000;
            o.fill = true;
            o.draw = 0x5eee;
        });
        assert!((1_001..2_001).any(|n| other.row_of(n) != l.row_of(n)), "another seed draws others");
        let turn = load(|o| o.rows = 1_000);
        assert_eq!(turn.row_of(1_234), 234, "no seed: in turn, as before");
    }

    #[test]
    fn a_floor_is_the_lowest_write_in_flight_in_its_slot() {
        let mut l = load(|o| {
            o.window = 600;
            o.rows = 900;
            o.spread = true;
            o.draw = 3;
        });
        assert_eq!(asks(&l.frames(u64::MAX)), vec![600]);
        // Answer every third write, then hold each floor to a walk of all.
        for n in (1..=600).step_by(3) {
            l.answered(n, false);
        }
        let walk = |l: &Load, slot: u16, n: u64| l.pending.iter().find(|(_, p)| p.slot == slot).map_or(n, |(m, _)| *m);
        let mut shared = 0;
        for (&n, p) in &l.pending {
            assert_eq!(l.floor(p.slot, n), walk(&l, p.slot, n), "write {n}");
            shared += u32::from(l.floor(p.slot, n) < n);
        }
        assert!(shared > 0, "some slot holds two writes in flight");
    }

    #[test]
    fn a_frame_holds_at_most_its_cap_of_asks() {
        let mut l = load(|o| {
            o.window = 8;
            o.frame = 3;
        });
        let f = l.frames(u64::MAX);
        assert_eq!(asks(&f), vec![3, 3, 2]);
        assert_eq!(l.pending.len(), 8);
        // Every write goes again, in frames under the same cap.
        for (n, p) in &mut l.pending {
            p.ask = None;
            l.again.insert(*n);
        }
        assert_eq!(asks(&l.frames(0)), vec![3, 3, 2]);
        let mut few = load(|o| o.window = 8);
        assert_eq!(asks(&few.frames(5)), vec![5], "no write past the count asked for");
        assert_eq!(few.next, 6);
        assert_eq!(few.shown().most.swap(0, Ordering::Relaxed), 5, "the most in flight");
        let mut whole = load(|o| o.window = 8);
        assert_eq!(asks(&whole.frames(u64::MAX)), vec![8], "no cap: one frame");
        assert!(whole.frames(u64::MAX).is_empty(), "the window full: nothing to send");
    }

    #[test]
    fn a_fill_goes_alone_at_its_window_then_the_timed_writes_wait_their_marks() {
        let mut l = load(|o| {
            o.rows = 300;
            o.fill = true;
            o.marks = 1_000_000;
        });
        assert!(!l.shown().filled.load(Ordering::Acquire));
        assert_eq!(asks(&l.frames(u64::MAX)), vec![FILL_WINDOW], "the fill's window, the window of 1 aside");
        let mut small = load(|o| {
            o.rows = 10;
            o.fill = true;
        });
        assert_eq!(asks(&small.frames(u64::MAX)), vec![10], "no timed write while the fill is open");
        assert!(small.frames(u64::MAX).is_empty());
        // The fill answered: the first timed write goes, then no other
        // until its answer and the next mark.
        l.pending.clear();
        l.by_slot.clear();
        l.fill_left = 0;
        l.next = 301;
        assert_eq!(asks(&l.frames(u64::MAX)), vec![1]);
        assert_eq!(l.mark_at, u64::MAX);
        l.pending.clear();
        l.by_slot.clear();
        assert!(l.frames(u64::MAX).is_empty(), "held until the answer names the next mark");
        l.mark_at = clock::steady_ns() + 60_000_000_000;
        assert!(l.frames(u64::MAX).is_empty(), "held until the mark");
        l.mark_at = 0;
        assert_eq!(asks(&l.frames(u64::MAX)), vec![1]);
        let none = load(|o| o.rows = 10);
        assert!(none.shown().filled.load(Ordering::Acquire), "no fill: filled at once");
    }

    /// The answer a server gives whose links are up before it has opened
    /// the resource: the write goes again on the next server when `early`
    /// says to expect it, once for the frame; else it stops the client.
    #[test]
    fn a_write_too_early_goes_again_on_the_next_server_when_expected() {
        let refused = |l: &mut Load| {
            assert_eq!(asks(&l.frames(2)), vec![2]);
            let sock = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let to = sock.local_addr().unwrap();
            l.link = Some(ClientLink::new(TcpStream::connect(to).unwrap(), None, to.ip()).unwrap());
            let mut f = Vec::new();
            begin(&mut f);
            for ask in [1, 2] {
                let a = wire::answer::Answer {
                    ask,
                    stage: 0,
                    code: WRONG_CLUSTER,
                    version: None,
                    skipped: false,
                    retry_after: None,
                    moved_to: None,
                    current: None,
                    reason: None,
                    result: None,
                    methods: 0,
                    check: None,
                };
                wire::answer::put_answer(&mut f, &a).unwrap();
            }
            seal(&mut f, VERSION, &[]).unwrap();
            l.frame(&f)
        };
        let three = |o: &mut Opts| o.hosts = vec!["a".into(), "b".into(), "c".into()];
        let mut l = load(|o| {
            three(o);
            o.early = true;
        });
        assert_eq!(refused(&mut l), Ok(()));
        assert!(l.link.is_none(), "the link is let go");
        assert_eq!((l.at, l.again.len(), l.pending.len()), (1, 2, 2), "both go again, on the next server");
        let mut plain = load(three);
        assert_eq!(refused(&mut plain), Err("load: write 1 refused with code 124".into()));
    }
}
