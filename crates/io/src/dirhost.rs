//! The directory host (spec/HEAL.md 2.13, "Who hosts it" and "The
//! take-over"): a thread of its own that hosts the box's soft directory at
//! its `rendezvous` address, beside this server's member port, and takes
//! the host's place when the host stops (`soft-directory.6`).
//!
//! It tries to bind the address at its start. While another server holds
//! it, this one waits: each time this server's own link there ends or its
//! dial there fails (the link threads count both in [`Watch`]), it tries
//! again after the crate's drawn wait ([`Takeover`]), and a link there that
//! comes up starts the waits again. A try that finds the address taken
//! does nothing more: this server's link threads dial whoever took it.
//!
//! Once it binds, it hosts. Each link it takes must open with a caller's
//! `HELLO` (role 3, its project named, SHAPES 7.3), which it answers with
//! the directory's own; then each message of each frame goes to the
//! crate's table ([`Directory`]), and each listing goes back in a frame of
//! its own. The table beats each `beat_ms` (`ping.ms`), so a link silent
//! for 20 beats ends. A link whose bytes do not read ends.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use directory::{Directory, Effect, Effects, Input, Takeover};
use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token};
use wire::frame::{self, CAP, HELLO, VERSION};
use wire::link::{put_hello, Hello, Role};

use crate::clock;
use crate::link::Frames;
use crate::links::Dials;

/// What the link threads tell the host's thread, and what it shows.
#[derive(Debug, Default)]
pub struct Watch {
    /// This server's links to a directory that ended, and its dials there
    /// that failed.
    fails: AtomicU64,
    /// Its links to a directory that came up.
    ups: AtomicU64,
    /// Whether this server hosts the box's directory.
    hosting: AtomicBool,
    /// While it hosts, the links the host holds and the table's entries.
    links: AtomicU64,
    entries: AtomicU64,
}

/// What the directory this server hosts holds (spec/HEAL.md 2.13,
/// "Health").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hosted {
    /// The links the host holds, up or not yet.
    pub links: u64,
    /// The table's entries, resources and machines.
    pub entries: u64,
}

impl Watch {
    /// A link to a directory ended, or a dial there failed.
    pub fn failed(&self) {
        self.fails.fetch_add(1, Ordering::Relaxed);
    }

    /// A link to a directory came up.
    pub fn up(&self) {
        self.ups.fetch_add(1, Ordering::Relaxed);
    }

    /// Whether this server hosts the box's directory.
    #[must_use]
    pub fn hosting(&self) -> bool {
        self.hosting.load(Ordering::Relaxed)
    }

    /// What the directory this server hosts holds, while it hosts.
    #[must_use]
    pub fn hosted(&self) -> Option<Hosted> {
        self.hosting().then(|| Hosted {
            links: self.links.load(Ordering::Relaxed),
            entries: self.entries.load(Ordering::Relaxed),
        })
    }
}

/// What the host's thread starts with.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    /// The box's `rendezvous` address.
    pub rendezvous: SocketAddr,
    /// The table's beat: Node's `ping.ms`.
    pub beat_ms: u64,
    /// The life's seed, which the nonce of each `HELLO` the host sends is
    /// made from, as a member link's is: a caller may learn it.
    pub seed: [u8; 16],
    /// The life's key, which no peer learns: the table's hashes take its
    /// first half, the take-over's waits its second.
    pub key: [u8; 16],
    /// The link threads' dials, whose limits a link to the host keeps too:
    /// `read` bytes at most a read.
    pub dials: Dials,
}

/// The listener's token; a link's is its number and 1.
const LISTENER: Token = Token(0);

/// The longest the thread sleeps, in ms, so a failure the link threads
/// count is seen soon.
const NAP_MS: u64 = 10;

/// The steady clock in milliseconds.
fn now_ms() -> u64 {
    clock::steady_ns() / 1_000_000
}

/// Starts the host's thread, which runs until `stop`.
///
/// # Errors
/// When the thread's poll cannot be made, or the thread cannot start.
pub fn start(o: Opts, watch: Arc<Watch>, stop: Arc<AtomicBool>) -> std::io::Result<JoinHandle<()>> {
    let poll = Poll::new()?;
    thread::Builder::new().name("fero-dirhost".into()).spawn(move || run(o, &watch, &stop, poll))
}

fn run(o: Opts, watch: &Watch, stop: &AtomicBool, mut poll: Poll) {
    let mut events = Events::with_capacity(256);
    let mut takeover = Takeover::new(half(&o.key, 1));
    let beat = o.beat_ms.max(1);
    let (mut fails, mut ups) = (0, 0);
    let mut next_try = Some(now_ms());
    let mut host: Option<Host> = None;
    let mut next_beat = now_ms() + beat;
    while !stop.load(Ordering::Relaxed) {
        let now = now_ms();
        let seen = watch.ups.load(Ordering::Relaxed);
        if seen != ups {
            ups = seen;
            takeover.up();
        }
        let seen = watch.fails.load(Ordering::Relaxed);
        if seen != fails {
            fails = seen;
            if host.is_none() && next_try.is_none() {
                next_try = takeover.failed().map(|ms| now + ms);
            }
        }
        if next_try.is_some_and(|at| at <= now) {
            next_try = None;
            if let Ok(mut l) = TcpListener::bind(o.rendezvous) {
                if poll.registry().register(&mut l, LISTENER, Interest::READABLE).is_ok() {
                    host = Some(Host::new(l, &o));
                    watch.hosting.store(true, Ordering::Relaxed);
                }
            }
        }
        if let Some(h) = host.as_mut() {
            while next_beat <= now {
                h.step(Input::Tick);
                next_beat += beat;
            }
            h.flush(&poll);
        } else {
            next_beat = now + beat;
        }
        let wake = next_try.map_or(next_beat, |t| t.min(next_beat));
        let _ = poll.poll(&mut events, Some(Duration::from_millis(wake.saturating_sub(now_ms()).min(NAP_MS))));
        let Some(h) = host.as_mut() else { continue };
        for e in &events {
            if e.token() == LISTENER {
                h.accept(&poll);
            } else if let Some(link) = e.token().0.checked_sub(1).and_then(|l| u32::try_from(l).ok()) {
                h.read(link);
            }
        }
        h.flush(&poll);
        let c = h.dir.counts();
        watch.links.store(u64::try_from(h.conns.len()).unwrap_or(u64::MAX), Ordering::Relaxed);
        watch.entries.store(c.resources + c.machines, Ordering::Relaxed);
    }
}

/// One link to the host.
#[derive(Debug)]
struct Conn {
    stream: TcpStream,
    /// The bytes come, cut into frames as `links`' are.
    frames: Frames,
    /// The bytes to write.
    out: Vec<u8>,
    /// Its caller's `HELLO` passed.
    up: bool,
    /// It ends once `out` is written.
    ending: bool,
}

/// The table and its links, while this server hosts.
#[derive(Debug)]
struct Host {
    listener: TcpListener,
    dir: Directory,
    fx: Effects,
    conns: BTreeMap<u32, Conn>,
    next: u32,
    seed: [u8; 16],
    dials: Dials,
}

impl Host {
    fn new(listener: TcpListener, o: &Opts) -> Host {
        let (dir, fx, conns) = (Directory::new(half(&o.key, 0)), Effects::new(), BTreeMap::new());
        Host { listener, dir, fx, conns, next: 1, seed: o.seed, dials: o.dials }
    }

    /// The next link number: from 1 up, below [`HOSTED`], and none a live
    /// link holds.
    fn number(&mut self) -> u32 {
        loop {
            let n = self.next;
            self.next = if n + 1 >= HOSTED { 1 } else { n + 1 };
            if !self.conns.contains_key(&n) {
                return n;
            }
        }
    }

    fn accept(&mut self, poll: &Poll) {
        loop {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let link = self.number();
                    let token = Token(usize::try_from(link).unwrap_or(usize::MAX - 1) + 1);
                    if poll.registry().register(&mut stream, token, Interest::READABLE | Interest::WRITABLE).is_ok() {
                        let _ = stream.set_nodelay(true);
                        let c = Conn { stream, frames: Frames::default(), out: Vec::new(), up: false, ending: false };
                        self.conns.insert(link, c);
                        self.read(link);
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }

    /// Reads what link `link` has, and steps the table on each whole frame,
    /// cut as `links`' are (`links.4`'s cap). A link the table ends is
    /// read no more.
    fn read(&mut self, link: u32) {
        let Some(c) = self.conns.get_mut(&link) else { return };
        let mut gone = false;
        loop {
            match c.frames.read_from(&mut c.stream, self.dials.read) {
                Ok(0) => {
                    gone = true;
                    break;
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => {
                    gone = true;
                    break;
                }
            }
        }
        // The frames are lent while the table steps on them.
        let mut frames = std::mem::take(&mut c.frames);
        while self.conns.get(&link).is_some_and(|c| !c.ending) {
            match frames.cut() {
                Ok(Some(f)) => self.frame(link, f),
                Ok(None) => break,
                Err(_) => return self.end(link),
            }
        }
        if let Some(c) = self.conns.get_mut(&link) {
            c.frames = frames;
        }
        if gone && self.conns.remove(&link).is_some() {
            self.step(Input::Down { link });
        }
    }

    /// One whole frame of `link`: its caller's `HELLO` first, then the
    /// directory's verbs, each a step of the table.
    fn frame(&mut self, link: u32, f: &[u8]) {
        let Ok(read) = frame::read(f, CAP) else { return self.end(link) };
        if read.head.version != VERSION {
            return self.end(link);
        }
        let mut messages = read.messages();
        let up = self.conns.get(&link).is_some_and(|c| c.up);
        if !up {
            let Some(first) = messages.next().filter(|m| m.verb == HELLO) else { return self.end(link) };
            let caller = wire::link::hello(first.body)
                .ok()
                .filter(|h| h.version == VERSION && h.role == Role::Directory && !h.project.is_empty());
            let Some(h) = caller else { return self.end(link) };
            let mut own = Vec::new();
            frame::begin(&mut own);
            let nonce = crate::link::nonce(&self.seed, HOSTED | link);
            let _ = put_hello(&mut own, &Hello::directory(VERSION, nonce));
            let _ = frame::seal(&mut own, VERSION, &[]);
            if let Some(c) = self.conns.get_mut(&link) {
                c.up = true;
                c.out.extend_from_slice(&own);
            }
            self.step(Input::Up { link, project: h.project });
        }
        for m in messages {
            self.step(Input::Message { link, verb: m.verb, flags: m.flags, body: m.body });
        }
    }

    /// One step of the table, and its effects on the links.
    fn step(&mut self, input: Input<'_>) {
        self.dir.step(input, &mut self.fx);
        for e in &self.fx.list {
            match *e {
                Effect::Send { link, bytes } => {
                    if let Some(c) = self.conns.get_mut(&link) {
                        let mut f = Vec::new();
                        frame::begin(&mut f);
                        f.extend_from_slice(self.fx.of(bytes));
                        let _ = frame::seal(&mut f, VERSION, &[]);
                        c.out.extend_from_slice(&f);
                    }
                }
                Effect::End { link, .. } => {
                    if let Some(c) = self.conns.get_mut(&link) {
                        c.ending = true;
                    }
                }
            }
        }
    }

    /// A link ended by the host: the table drops it.
    fn end(&mut self, link: u32) {
        self.step(Input::Down { link });
        self.conns.remove(&link);
    }

    /// Writes what each link has queued; a link the table ended goes once
    /// its queue is written.
    fn flush(&mut self, poll: &Poll) {
        let mut done = Vec::new();
        for (&link, c) in &mut self.conns {
            while !c.out.is_empty() {
                match c.stream.write(&c.out) {
                    Ok(0) => break,
                    Ok(n) => {
                        c.out.drain(..n);
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => {
                        c.out.clear();
                        c.ending = true;
                    }
                }
            }
            if c.ending && c.out.is_empty() {
                done.push(link);
            }
        }
        for link in done {
            if let Some(mut c) = self.conns.remove(&link) {
                let _ = poll.registry().deregister(&mut c.stream);
            }
        }
    }
}

/// The bit a host's link number carries in its `HELLO`'s nonce, bit 31,
/// which no link thread's number does: so no nonce of the host's is one
/// of the link threads', made from the same seed.
const HOSTED: u32 = 1 << 31;

/// Half `i` of `key`, as a number.
fn half(key: &[u8; 16], i: usize) -> u64 {
    let mut h = [0; 8];
    h.copy_from_slice(&key[i * 8..i * 8 + 8]);
    u64::from_le_bytes(h)
}
