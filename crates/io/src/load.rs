//! `load`: a client of one session over real sockets (spec/SHELL.md 2.2,
//! "As built at H6"), for `three.rs`, the thread hop and `bin/load.rs`.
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

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kernel::resource_id;
use wire::answer::{answer, DONE};
use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{put_key, Step, Type};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, HELLO, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::value::{put_value, Value};
use wire::Keys;

use crate::clock;

/// SHAPES 11.7's codes a write may meet for now: it goes again.
const UNKNOWN: u8 = 91;
const NO_LEADER: u8 = 140;
const MOVED: u8 = 141;
const RETRY: u8 = 142;
const GAP: u8 = 144;

/// The wait before a refused write goes again when its answer names none.
const AGAIN_MS: u64 = 5;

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
        }
    }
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
        .find(|p| wire::slot::slot_of(p.as_bytes(), 4095) < 2048)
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
    /// Each latest copy's ask number, to its write's number.
    asks: BTreeMap<u64, u64>,
    /// The ask numbers' count on the links.
    ask: u64,
    /// Each slot's last number sent.
    last: Vec<u64>,
    /// Each write answered, in the order answered: its number and whether
    /// it was answered skipped.
    done: Vec<(u64, bool)>,
    link: Option<TcpStream>,
    at: usize,
    /// Bytes read and not yet a whole frame.
    inb: Vec<u8>,
    /// Steady nanoseconds before which nothing goes again.
    hold: u64,
    /// When the first ask went, for the rate.
    began: u64,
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
            asks: BTreeMap::new(),
            ask: 0,
            last: vec![0; 4096],
            done: Vec::new(),
            link: None,
            at,
            inb: Vec::new(),
            hold: 0,
            began: 0,
            shown: Arc::new(Shown::default()),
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
            if clock::steady_ns() >= self.hold {
                let more = !stopping && self.next <= writes;
                self.send(more);
            }
            self.read()?;
        }
    }

    /// Makes a link to the server at `at`, with its `HELLO`; every write
    /// not answered is to go again. Whether it was made.
    fn connect(&mut self) -> bool {
        let addr: Option<SocketAddr> = self.o.hosts.get(self.at).and_then(|h| h.parse().ok());
        let made = addr.and_then(|a| TcpStream::connect_timeout(&a, Duration::from_millis(200)).ok());
        let Some(mut s) = made else {
            self.next_server();
            std::thread::sleep(Duration::from_millis(20));
            return false;
        };
        let _ = s.set_nodelay(true);
        let _ = s.set_read_timeout(Some(Duration::from_millis(2)));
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
        self.link = Some(s);
        true
    }

    fn next_server(&mut self) {
        self.link = None;
        self.at = (self.at + 1) % self.o.hosts.len().max(1);
    }

    /// Sends, in one frame, every write to go again, then new writes up to
    /// the window when `more`.
    fn send(&mut self, more: bool) {
        let mut f = Vec::new();
        begin(&mut f);
        let again: Vec<u64> = self.pending.iter().filter(|(_, p)| p.ask.is_none()).map(|(n, _)| *n).collect();
        let mut wrote = false;
        for n in again {
            self.shown.again.fetch_add(1, Ordering::Relaxed);
            self.put(&mut f, n);
            wrote = true;
        }
        if self.began == 0 {
            self.began = clock::steady_ns();
        }
        let allowed = if self.o.rate == 0 {
            u64::MAX
        } else {
            let ns = u128::from(clock::steady_ns().saturating_sub(self.began));
            u64::try_from(ns * u128::from(self.o.rate) / 1_000_000_000).unwrap_or(u64::MAX).saturating_add(1)
        };
        while more && self.pending.len() < self.o.window && self.next <= allowed {
            let n = self.next;
            self.next += 1;
            let slot = wire::slot::slot_of(self.part_of(n).as_bytes(), 4095);
            let before = std::mem::replace(&mut self.last[usize::from(slot)], n);
            self.pending.insert(n, Pending { copy: 0, went: false, ask: None, slot, before });
            self.put(&mut f, n);
            wrote = true;
        }
        if !wrote {
            return;
        }
        if seal(&mut f, VERSION, &[]).is_err() {
            return;
        }
        let ok = self.link.as_mut().is_some_and(|s| s.write_all(&f).is_ok());
        if !ok {
            self.next_server();
        }
    }

    /// Write `n`'s partition.
    fn part_of(&self, n: u64) -> String {
        if self.o.spread && self.o.rows > 0 {
            format!("p{}", n % self.o.rows)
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
        let floor = self.pending.iter().find(|(_, p)| p.slot == slot).map_or(n, |(m, _)| *m);
        let Some(p) = self.pending.get_mut(&n) else { return };
        let copy = if p.went { p.copy + 1 } else { 0 };
        p.copy = copy;
        p.went = true;
        p.ask = Some(ask);
        self.asks.insert(ask, n);
        let part = self.part_of(n);
        let row = if self.o.rows == 0 || self.o.spread { "r".to_string() } else { format!("r{}", n % self.o.rows) };
        let rows = [Step::Text(&part), Step::Text(&row)];
        let call = (n * 37) % 100 < self.o.calls;
        let mut path = Vec::new();
        if call {
            put_key(&mut path, &rows, &[]);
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
        put_value(&mut v, &Value::Text(token(self.o.stream, n)));
        if call {
            put_call(f, "m", &v);
        } else {
            put_ask_write(f, Type::Update, &rows, &[], None, Some(&v), Guard::None);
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
        for (ask, code, skipped, retry, moved) in taken {
            let Some(n) = self.asks.remove(&ask) else { continue };
            if self.pending.get(&n).is_none_or(|p| p.ask != Some(ask)) {
                continue;
            }
            if code == DONE {
                self.pending.remove(&n);
                self.done.push((n, skipped));
                self.shown.answered.fetch_add(1, Ordering::Release);
                continue;
            }
            let again = matches!(code, UNKNOWN | NO_LEADER | RETRY | GAP | MOVED) || (70..=89).contains(&code);
            if !again {
                return Err(format!("load: write {n} refused with code {code}"));
            }
            if let Some(p) = self.pending.get_mut(&n) {
                p.ask = None;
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
        Ok(())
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
