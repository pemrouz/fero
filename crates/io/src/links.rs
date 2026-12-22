//! The link threads (spec/SHELL.md 2.7, "As built at H5").
//!
//! A server holds its links on 1, 2 or 4 link threads, each waiting in its
//! own readiness loop (`mio`, epoll on Linux) and woken by a `mio` waker
//! when the kernel side hands it something. Thread 0 holds the one listener,
//! on this server's own entry of `hosts`, which must be a loopback address
//! unless the test setting opens it (`links.6`); each link it accepts goes
//! to the thread holding the fewest links. Each member this server dials
//! (its name is the lower, `names`) has a slot on one thread, which dials
//! it at the start and again `redial_ms` after each link to it ends.
//!
//! Link thread `t` of `n` numbers its links `t + 1`, `t + 1 + n` and so on,
//! so a link's thread is `(link - 1) mod n` ([`thread_of`]). On every link
//! it writes this server's `HELLO` first. Each link's bytes go through its
//! [`Inbound`] (`link.rs`): whole frames cut by length, the peer's `HELLO`
//! checked, each later frame read into its parts. The link's up, its frames
//! and its down go, in that order, on the inbox of the link's kind (the
//! member inbox or the ask inbox), each with `try_send`; what does not fit
//! waits on the link, which is not read until it goes, and the thread tries
//! again within `retry_ms`. The bytes the socket took of the kernel's
//! frames go up as `Sent` on the returns once a pass.
//!
//! The kernel side sends each thread whole frames and closes through a
//! [`PortOut`] ([`ToLinks`]). A frame is its own bytes with shared parts in
//! gaps, written in place by one vectored write of up to 64 pieces. A close
//! writes what is queued for the link first, then shuts it.
//!
//! A member link that reads no byte for 10 x `ping_ms`, and a link whose
//! peer's `HELLO` has not come in that time, is closed for silence; a
//! client link after its `HELLO` never is. A member link whose queued bytes
//! pass `member_cap` is closed and dialled again.

use std::collections::{BTreeMap, VecDeque};
use std::io::{ErrorKind, IoSlice, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError, TrySendError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::hub::{tagged, Routed, Router, FRONT};
use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token, Waker};
use rule::rule;
use wire::answer::{answer, DONE};
use wire::ask::AskKind;
use wire::crc;
use wire::frame;
use wire::link::Role;
use wire::parts::Parts;
use wire::tape::{put_rising, Hand};
use wire::Keys;

use crate::clock;
use crate::link::{Came, Got, Inbound, Why};
use crate::names::Cluster;
use crate::port::{Bell, Gone, PortOut, Taker, Weigh};
use crate::sock::{self, Sock};
use crate::timing::AskTimes;
use crate::Refused;

/// The link threads' dials, each with its first value (SHELL 2.1, 2.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// The link threads: 1, 2 or 4.
    pub threads: u32,
    /// Node's `ping_ms`: a link is silent after 10 times it.
    pub ping_ms: u64,
    /// The wait before a member is dialled again.
    pub redial_ms: u64,
    /// The most a link waits before its held items are tried again.
    pub retry_ms: u64,
    /// The items each link thread's queue in holds.
    pub queue: usize,
    /// The cap of each queue in's outbox, in bytes.
    pub outbox: usize,
    /// The bytes a member link may have queued before it is closed.
    pub member_cap: usize,
    /// The most bytes one read call takes.
    pub read: usize,
    /// The most bytes one link reads in a pass.
    pub pass: usize,
}

impl Default for Dials {
    fn default() -> Self {
        Dials {
            threads: 2,
            ping_ms: 100,
            redial_ms: 100,
            retry_ms: 1,
            queue: 1024,
            outbox: 8 << 20,
            member_cap: 64 << 20,
            read: 64 << 10,
            pass: 1 << 20,
        }
    }
}

/// What a server's links start with.
#[derive(Clone, Debug)]
pub struct Opts {
    /// The cluster, as `hosts` gives it.
    pub cluster: Cluster,
    /// The test setting: listen on any address `hosts` gives, not only a
    /// loopback one (slice 7's door).
    pub open: bool,
    /// The life's 16 bytes, each `HELLO`'s nonce made from them.
    pub seed: [u8; 16],
    /// The dials.
    pub dials: Dials,
    /// A test's timing of each client ask inside the server
    /// ([`AskTimes`]); `None` in the product.
    pub asks: Option<Arc<AskTimes>>,
    /// The test feature `tls-timing`'s keys (2.11, "`tls-timing`: the
    /// picks"): each link taken answers as a TLS server and each member
    /// dialled is a TLS client. `None` in the product, where every link is
    /// the socket itself.
    pub keys: Option<sock::Keys>,
}

/// Something a link brought, on the inbox of the link's kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrived {
    /// A link up: the peer's `HELLO` body (`LinkUp`).
    Up {
        /// The link's number.
        link: u32,
        /// The `HELLO`'s body.
        hello: Vec<u8>,
    },
    /// A whole frame, read into its parts.
    Frame {
        /// The link's number.
        link: u32,
        /// The frame's bytes.
        frame: Vec<u8>,
        /// Its parts.
        parts: Parts,
    },
    /// A link the link thread closed (`LinkDown`), after its frames.
    Down {
        /// The link's number.
        link: u32,
    },
    /// Under `group`, a frame of which this thread takes the messages at
    /// the places `list` names, a rising list (kind 25; spec/SHELL.md 2.15,
    /// as built at HT4, pick 7).
    Part {
        /// The link's number.
        link: u32,
        /// The places, as the tape writes them.
        list: Vec<u8>,
        /// The frame, whole, shared by every thread it goes to.
        frame: Arc<[u8]>,
        /// The frame's parts, as this link thread read it: the thread's
        /// Node walks them and reads no frame again (`links.8`;
        /// spec/SHELL.md 2.15, HT4's review fixes, pick 5).
        parts: Parts,
    },
    /// Under `group`, a hand-off's kind 23 body from a link thread: form 9,
    /// a sub dropped (pick 9).
    Hand(Vec<u8>),
}

/// Something that answers what the kernel sent, on the returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Returned {
    /// Bytes a link's socket took of the kernel's frames (`Sent`).
    Sent {
        /// The link's number.
        link: u32,
        /// How many bytes.
        count: u64,
    },
}

/// Where the link threads put what they bring.
#[derive(Clone, Debug)]
pub struct Ups {
    /// The member inbox.
    pub members: SyncSender<Arrived>,
    /// The ask inbox.
    pub asks: SyncSender<Arrived>,
    /// The returns.
    pub returns: Sender<Returned>,
    /// The kernel thread's bell: each item sent is counted, and the thread
    /// unparked once a pass, if one is named.
    pub kernel: Option<Bell>,
}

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
    fn pieces<'a>(&'a self, mut each: impl FnMut(&'a [u8]) -> bool) {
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

/// What the kernel side sends a link thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// A whole frame for a link.
    Frame {
        /// The link's number.
        link: u32,
        /// The frame.
        frame: Outgoing,
    },
    /// Close a link once what is queued for it is written (Node's
    /// `closed`). The code is Node's, on its tape; the peer sees its link
    /// end.
    Close {
        /// The link's number.
        link: u32,
        /// The code, of SHAPES 11.7.
        code: u8,
    },
    /// Under `group`, a whole frame from kernel thread `thread`, whose
    /// `Sent` it is.
    Sealed {
        /// The kernel thread.
        thread: u64,
        /// The link's number.
        link: u32,
        /// The frame.
        frame: Outgoing,
    },
    /// Under `group`, a thread's form 9 back (pick 9): the sub is dropped,
    /// behind every frame that thread sealed before.
    Dropped {
        /// The link's number.
        link: u32,
        /// The sub's number.
        sub: u64,
    },
}

impl Out {
    /// The link it is for.
    #[must_use]
    pub const fn link(&self) -> u32 {
        match self {
            Out::Frame { link, .. }
            | Out::Close { link, .. }
            | Out::Sealed { link, .. }
            | Out::Dropped { link, .. } => *link,
        }
    }
}

impl Weigh for Out {
    fn weight(&self) -> usize {
        match self {
            Out::Frame { frame, .. } | Out::Sealed { frame, .. } => frame.len(),
            Out::Close { .. } | Out::Dropped { .. } => 0,
        }
    }
}

/// What the hub tells each link thread under `group` (pick 7), each
/// answered on `back`, the hub's thread unparked after.
#[derive(Debug)]
pub enum Ctl {
    /// A kernel thread made: its inboxes and returns. The answer is each
    /// link up now, with its `HELLO`, and each member link's last `PING`
    /// frame, for the new thread's line queue before its open.
    Thread {
        /// Its number.
        thread: u64,
        /// Its inboxes and returns.
        ups: Ups,
    },
    /// A resource opened: the table's copy takes it.
    Open {
        /// Its number.
        number: u64,
        /// Its id.
        id: [u8; 16],
        /// Its name.
        name: String,
        /// Group 0's thread and group 1's.
        threads: [u64; 2],
    },
    /// A resource closed: out of the table's copy.
    Close {
        /// Its number.
        number: u64,
    },
    /// The server stops: the thread accepts, dials and reads nothing more.
    /// Answered, with nothing, once no link of it holds a part of a frame
    /// it cut ([`Links::quiet`]).
    Quiet,
}

/// A [`Ctl`] with where its answer goes.
#[derive(Debug)]
struct Told {
    ctl: Ctl,
    back: Sender<Vec<Arrived>>,
    hub: thread::Thread,
}

/// The link thread of `link` when there are `threads`.
#[must_use]
pub fn thread_of(link: u32, threads: u32) -> usize {
    usize::try_from(link.wrapping_sub(1) % threads.max(1)).unwrap_or(0)
}

/// The kernel side's ends of the link threads' queues in.
#[derive(Debug)]
pub struct ToLinks {
    outs: Vec<PortOut<Out>>,
}

impl ToLinks {
    /// Sends `out` to its link's thread, without waiting: what its queue
    /// has no room for waits in that thread's outbox.
    ///
    /// # Errors
    /// [`Gone`] when that thread stopped.
    pub fn try_send(&mut self, out: Out) -> Result<(), Gone> {
        let n = u32::try_from(self.outs.len()).unwrap_or(1);
        let t = thread_of(out.link(), n);
        self.outs[t].try_send(out)
    }

    /// Another kernel thread's ends of the same queues, each with an
    /// outbox of its own (spec/SHELL.md 2.15, as built at HT4, pick 3).
    #[must_use]
    pub fn another(&self) -> ToLinks {
        ToLinks { outs: self.outs.iter().map(PortOut::another).collect() }
    }

    /// Tries every outbox in order. True when all are empty.
    ///
    /// # Errors
    /// [`Gone`] when a thread stopped.
    pub fn flush(&mut self) -> Result<bool, Gone> {
        let mut empty = true;
        for o in &mut self.outs {
            empty &= o.flush()?;
        }
        Ok(empty)
    }

    /// Whether any outbox is past its cap.
    #[must_use]
    pub fn over(&self) -> bool {
        self.outs.iter().any(PortOut::over)
    }

    /// Whether every outbox is at half its cap or under.
    #[must_use]
    pub fn under_half(&self) -> bool {
        self.outs.iter().all(PortOut::under_half)
    }
}

/// Why a link thread ended a link, each counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Close {
    /// `bad-shape` (5): a frame or a `HELLO` that did not read.
    Shape,
    /// `too-large` (11): a frame or a batch past its cap.
    TooLarge,
    /// `wrong-project` (123).
    Project,
    /// `wrong-cluster` (124).
    Cluster,
    /// Silence: no byte for 10 x `ping_ms`, or no `HELLO` in that time.
    Silent,
    /// The peer's end, a failed read or write, or a dial that failed.
    Ended,
    /// The kernel's word (Node's `closed`).
    Kernel,
    /// A member link's queued bytes past `member_cap`.
    Cap,
}

const CLOSES: usize = 8;

impl Close {
    const fn ix(self) -> usize {
        self as usize
    }
}

impl From<Why> for Close {
    fn from(w: Why) -> Close {
        match w {
            Why::Shape => Close::Shape,
            Why::TooLarge => Close::TooLarge,
            Why::Project => Close::Project,
            Why::Cluster => Close::Cluster,
        }
    }
}

/// What the threads share: counts for tests and H11's sheet.
#[derive(Debug)]
struct Counts {
    closes: [AtomicU64; CLOSES],
    /// The links each thread holds.
    links: Vec<AtomicUsize>,
    /// The dials made.
    dials: AtomicU64,
    /// Outside asks marked `forbidden`: a write or a call in stream 0.
    forbidden: AtomicU64,
    /// A test's hold: while set, no link thread takes what the hub tells
    /// it ([`Links::hold`]).
    hold: AtomicBool,
}

/// A server's link threads, running.
#[derive(Debug)]
pub struct Links {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    wakers: Vec<Arc<Waker>>,
    threads: Vec<JoinHandle<()>>,
    counts: Arc<Counts>,
    /// Under `group`, each thread's queue of what the hub tells it.
    ctls: Vec<Sender<Told>>,
    /// The links' silence, 10 x `ping_ms`, in nanoseconds.
    silence_ns: u64,
}

impl Links {
    /// Starts the link threads: binds the listener, dials the members this
    /// server dials, and hands back the kernel side's ends of their queues.
    ///
    /// # Errors
    /// `config` (120): a thread count other than 1, 2 or 4; this server's
    /// address not a loopback one without the test setting; a port taken
    /// or an address that cannot be bound; a poll or a waker the system
    /// refuses.
    pub fn start(opts: Opts, ups: Ups) -> Result<(Links, ToLinks), Refused> {
        Links::start_with(opts, ups, false)
    }

    /// [`Links::start`] under `group` (spec/SHELL.md 2.15, as built at
    /// HT4, pick 7): each link thread routes what it reads by its copy of
    /// the table, `ups` being the front's, and joins the frames queued on a
    /// client link.
    ///
    /// # Errors
    /// As [`Links::start`].
    pub fn start_routed(opts: Opts, ups: Ups) -> Result<(Links, ToLinks), Refused> {
        Links::start_with(opts, ups, true)
    }

    /// What the hub tells every link thread, each answer waited for by a
    /// spin and then parks of a millisecond, never in a channel; the
    /// answers, in thread order. None when a link thread has stopped.
    pub fn tell(&self, ctl: impl Fn() -> Ctl) -> Option<Vec<Vec<Arrived>>> {
        self.tell_by(ctl, u64::MAX)
    }

    /// The links' reads ended, before a stop ends the kernel threads
    /// (spec/SHELL.md 2.15, "The clean stop: the picks", 1 and 2): every
    /// frame a link thread cut is handed out to its last message, the
    /// kernel threads running on meanwhile. Waited for at most the links'
    /// silence, so a kernel thread that hangs holds no stop here. Whether
    /// all was handed out.
    pub fn quiet(&self) -> bool {
        self.tell_by(|| Ctl::Quiet, clock::steady_ns().saturating_add(self.silence_ns)).is_some()
    }

    /// [`Links::tell`], given up at `until` on the steady clock.
    fn tell_by(&self, ctl: impl Fn() -> Ctl, until: u64) -> Option<Vec<Vec<Arrived>>> {
        let (tx, rx) = mpsc::channel();
        for (t, c) in self.ctls.iter().enumerate() {
            // A thread that has ended drops its word, and with it its end
            // of `rx`: the others are told and waited for, then none.
            let _ = c.send(Told { ctl: ctl(), back: tx.clone(), hub: thread::current() });
            let _ = self.wakers[t].wake();
        }
        drop(tx);
        let mut out = Vec::with_capacity(self.ctls.len());
        let mut spins = 0u32;
        while out.len() < self.ctls.len() {
            match rx.try_recv() {
                Ok(a) => out.push(a),
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) if spins < 2_000 => {
                    spins += 1;
                    std::hint::spin_loop();
                }
                Err(TryRecvError::Empty) if clock::steady_ns() >= until => return None,
                Err(TryRecvError::Empty) => thread::park_timeout(Duration::from_millis(1)),
            }
        }
        Some(out)
    }

    fn start_with(opts: Opts, ups: Ups, routed: bool) -> Result<(Links, ToLinks), Refused> {
        let d = opts.dials;
        if !matches!(d.threads, 1 | 2 | 4) {
            return Err(Refused::config(format!("link threads: {}, not 1, 2 or 4", d.threads)));
        }
        let me = opts.cluster.mine().address;
        if !opts.open && !me.ip().is_loopback() {
            return Err(Refused::config(format!(
                "hosts: {me} is not this machine's own address; another address opens at slice 7's door"
            )));
        }
        // `links.6`: one port, on this server's own address alone. Off, it
        // listens on every address at the same port.
        let bind = if rule!("links.6", true, off = false) { me } else { SocketAddr::new(any(me.ip()), me.port()) };
        let system = |what: &str, e: std::io::Error| Refused::config(format!("{what}: {e}"));
        let mut listener = TcpListener::bind(bind).map_err(|e| system(&format!("hosts: {bind}"), e))?;
        let addr = listener.local_addr().map_err(|e| system("the listener", e))?;
        let n = d.threads;
        let silence_ns = d.ping_ms.saturating_mul(10 * 1_000_000);
        let threads = usize::try_from(n).unwrap_or(1);
        let counts = Arc::new(Counts {
            closes: Default::default(),
            links: (0..threads).map(|_| AtomicUsize::new(0)).collect(),
            dials: AtomicU64::new(0),
            forbidden: AtomicU64::new(0),
            hold: AtomicBool::new(false),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let cluster = Arc::new(opts.cluster);
        let mut polls = Vec::with_capacity(threads);
        let mut wakers = Vec::with_capacity(threads);
        for _ in 0..threads {
            let poll = Poll::new().map_err(|e| system("a link thread's poll", e))?;
            let waker = Waker::new(poll.registry(), WAKER).map_err(|e| system("a link thread's waker", e))?;
            polls.push(poll);
            wakers.push(Arc::new(waker));
        }
        polls[0]
            .registry()
            .register(&mut listener, LISTENER, Interest::READABLE)
            .map_err(|e| system("the listener", e))?;
        let (hand_tx, hand_rx): (Vec<_>, Vec<_>) = (0..threads).map(|_| mpsc::channel::<TcpStream>()).unzip();
        let peers: Vec<Peer> =
            hand_tx.into_iter().zip(&wakers).map(|(tx, w)| Peer { tx, waker: Arc::clone(w) }).collect();
        let mut outs = Vec::with_capacity(threads);
        let mut workers = Vec::with_capacity(threads);
        let dialled: Vec<usize> = (0..cluster.members.len()).filter(|&k| cluster.dials(k)).collect();
        let mut listener = Some(listener);
        let mut ctls = Vec::new();
        for (t, (poll, handed)) in polls.into_iter().zip(hand_rx).enumerate() {
            let routing = routed.then(|| {
                let (tx, told) = mpsc::channel();
                ctls.push(tx);
                Routing { router: Router::new(), threads: BTreeMap::from([(0, ups.clone())]), told }
            });
            let (tx, from_kernel) = mpsc::sync_channel(d.queue);
            outs.push(PortOut::new(tx, d.outbox, Some(Taker::Poll(Arc::clone(&wakers[t])))));
            let slots = dialled
                .iter()
                .enumerate()
                .filter(|(j, _)| j % threads == t)
                .map(|(_, &member)| Slot { member, link: None, at: 0 })
                .collect();
            workers.push(Worker {
                t: u32::try_from(t).unwrap_or(0),
                n,
                poll,
                listener: if t == 0 { listener.take() } else { None },
                peers: peers.clone(),
                handed,
                from_kernel,
                ups: ups.clone(),
                cluster: Arc::clone(&cluster),
                seed: opts.seed,
                dials: d,
                counts: Arc::clone(&counts),
                stop: Arc::clone(&stop),
                taken: 0,
                conns: BTreeMap::new(),
                slots,
                woke: false,
                asks: opts.asks.clone(),
                keys: opts.keys.clone(),
                accept_again: false,
                quiet: false,
                quieted: None,
                routing,
                woken: Vec::new(),
            });
        }
        let mut handles = Vec::with_capacity(threads);
        for (t, w) in workers.into_iter().enumerate() {
            let spawned = thread::Builder::new().name(format!("link-{t}")).spawn(move || w.run());
            match spawned {
                Ok(h) => handles.push(h),
                Err(e) => {
                    let mut started = Links { addr, stop, wakers, threads: handles, counts, ctls, silence_ns };
                    started.halt();
                    return Err(system("a link thread", e));
                }
            }
        }
        Ok((Links { addr, stop, wakers, threads: handles, counts, ctls, silence_ns }, ToLinks { outs }))
    }

    /// The address the listener is bound to.
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// How many links the link threads closed for `why`.
    #[must_use]
    pub fn closes(&self, why: Close) -> u64 {
        self.counts.closes[why.ix()].load(Ordering::Relaxed)
    }

    /// The links each thread holds now.
    #[must_use]
    pub fn held(&self) -> Vec<usize> {
        self.counts.links.iter().map(|c| c.load(Ordering::Relaxed)).collect()
    }

    /// The dials made, first and again.
    #[must_use]
    pub fn dials(&self) -> u64 {
        self.counts.dials.load(Ordering::Relaxed)
    }

    /// The outside asks marked `forbidden`, a write or a call in stream 0
    /// (SHELL 2.14), counted for tests and H11's sheet; Node judges each
    /// from its parts (SHELL 2.2, "H6's review fixes").
    #[must_use]
    pub fn forbidden(&self) -> u64 {
        self.counts.forbidden.load(Ordering::Relaxed)
    }

    /// A test's switch (spec/SHELL.md 2.15, HT4's review fixes, pick 7):
    /// while `on`, no link thread takes what the hub tells it, so a row
    /// can see that call 8 returns only once every link thread holds the
    /// table. Each thread is woken when the hold is let go.
    pub fn hold(&self, on: bool) {
        self.counts.hold.store(on, Ordering::Release);
        if !on {
            for w in &self.wakers {
                let _ = w.wake();
            }
        }
    }

    /// Stops every link thread and closes its links: true when each ended
    /// without a panic.
    pub fn stop(mut self) -> bool {
        self.halt()
    }

    fn halt(&mut self) -> bool {
        self.stop.store(true, Ordering::Relaxed);
        for w in &self.wakers {
            let _ = w.wake();
        }
        let mut clean = true;
        for h in self.threads.drain(..) {
            clean &= h.join().is_ok();
        }
        clean
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        self.halt();
    }
}

/// The unspecified address of `ip`'s family.
fn any(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    }
}

const WAKER: Token = Token(0);
const LISTENER: Token = Token(1);

/// Node's bit for a local link (bit 31), which no link here carries.
const LOCAL: u32 = 1 << 31;

fn token(link: u32) -> Token {
    Token(usize::try_from(link).unwrap_or(usize::MAX - 1) + 2)
}

fn link_of(t: Token) -> Option<u32> {
    t.0.checked_sub(2).and_then(|l| u32::try_from(l).ok())
}

/// The steady clock in milliseconds.
fn now_ms() -> u64 {
    clock::steady_ns() / 1_000_000
}

/// Another thread, for a link handed over.
#[derive(Clone, Debug)]
struct Peer {
    tx: Sender<TcpStream>,
    waker: Arc<Waker>,
}

/// A member this thread dials.
#[derive(Debug)]
struct Slot {
    /// Its place in `hosts`.
    member: usize,
    /// Its link now, if one is open.
    link: Option<u32>,
    /// When it is dialled next, while no link is open.
    at: u64,
}

/// A link's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Open: read and written.
    Open,
    /// The kernel closed it: its queue is written, then it is shut, by
    /// this time at the latest.
    Closing(u64),
    /// Shut; its held items still go up.
    Shut,
}

/// A frame queued on a link, and whether it is the link thread's own.
#[derive(Debug)]
struct Queued {
    frame: Outgoing,
    own: bool,
    /// The kernel thread whose frame it is.
    from: u64,
    /// Under `group`, a joined frame's parts: each thread and its frame's
    /// length, counted to its `Sent` once the joined frame is written.
    owners: Vec<(u64, u64)>,
}

/// Under `group`, a frame held at a `SUB` whose number is live at another
/// thread, until that thread's form 9 comes back (pick 9).
#[derive(Debug)]
struct Waiting {
    frame: Vec<u8>,
    parts: Parts,
    /// The place of the `SUB`.
    at: usize,
    /// The sub's number.
    sub: u64,
}

/// A link thread's routing under `group` (pick 7).
#[derive(Debug)]
struct Routing {
    router: Router,
    /// Each kernel thread's inboxes and returns, by its number.
    threads: BTreeMap<u64, Ups>,
    /// What the hub tells this thread.
    told: Receiver<Told>,
}

/// One link.
#[derive(Debug)]
struct Conn {
    stream: Sock,
    inbound: Inbound,
    /// The slot it was dialled for.
    slot: Option<usize>,
    /// A dial's connect has come up (a link taken has).
    connected: bool,
    born: u64,
    heard: u64,
    readable: bool,
    writable: bool,
    queue: VecDeque<Queued>,
    /// The bytes queued, less those written.
    queued: usize,
    /// The bytes of the first queued frame written.
    done: usize,
    /// The bytes of the kernel's frames written since the last `Sent`, by
    /// the kernel thread whose frames they were.
    sent: Vec<(u64, u64)>,
    /// What waits for room on its thread's inbox, in order.
    held: VecDeque<(u64, Arrived)>,
    /// Under `group`, the peer's `HELLO`, for a thread made later.
    hello: Option<Vec<u8>>,
    /// Under `group`, a member link's last frame with a `PING`, for a
    /// thread made later: whole when it holds only `PING`s, else its
    /// `PING`s' places in it (kind 25).
    ping: Option<Arrived>,
    /// Under `group`, the ask number of the last call read on the link
    /// (`links.3`'s second site, pick 8): on a client link one, by thread
    /// 0; on a member link one for each of the peer's threads, by the
    /// number's bits from 40, since each numbers its own forwards (HT4's
    /// review fixes, pick 1).
    last_call: Vec<(u64, u64)>,
    /// Under `group`, a frame held at a `SUB` (pick 9).
    waiting: Option<Waiting>,
    /// The peer's kind, once its `HELLO` passed and its up was queued.
    up: Option<Role>,
    state: State,
    /// With [`AskTimes`] on: each ask read here and not yet answered, by
    /// its number, with the steady time its frame was cut.
    asked: BTreeMap<u64, u64>,
}

/// One link thread.
#[derive(Debug)]
struct Worker {
    t: u32,
    n: u32,
    poll: Poll,
    listener: Option<TcpListener>,
    peers: Vec<Peer>,
    handed: Receiver<TcpStream>,
    from_kernel: Receiver<Out>,
    ups: Ups,
    cluster: Arc<Cluster>,
    seed: [u8; 16],
    dials: Dials,
    counts: Arc<Counts>,
    stop: Arc<AtomicBool>,
    /// The link numbers taken so far.
    taken: u64,
    conns: BTreeMap<u32, Conn>,
    slots: Vec<Slot>,
    /// Something went up this pass: the kernel threads are unparked.
    woke: bool,
    /// Under `group`, the routing; none under `one`.
    routing: Option<Routing>,
    /// The kernel threads something went up to this pass.
    woken: Vec<u64>,
    /// A test's timing of client asks.
    asks: Option<Arc<AskTimes>>,
    /// The test feature's keys, if its links run under TLS.
    keys: Option<sock::Keys>,
    /// The listener's last accept failed but with `WouldBlock`: it is
    /// tried again within `retry_ms`, with no event of its own.
    accept_again: bool,
    /// The server stops: this thread accepts, dials and reads no more
    /// ([`Ctl::Quiet`]).
    quiet: bool,
    /// The stop's word, not yet answered.
    quieted: Option<Told>,
}

/// The thread must stop: the kernel side hung up, or a poll failed.
#[derive(Debug)]
struct Halt;

impl Worker {
    fn run(mut self) {
        let mut events = Events::with_capacity(256);
        let mut wait = Some(Duration::ZERO);
        while !self.stop.load(Ordering::Relaxed) {
            match self.poll.poll(&mut events, wait) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
            let mut accept = false;
            for e in &events {
                if e.token() == LISTENER {
                    accept = true;
                } else if let Some(c) = link_of(e.token()).and_then(|l| self.conns.get_mut(&l)) {
                    c.readable |= e.is_readable() || e.is_read_closed() || e.is_error();
                    c.writable |= e.is_writable() || e.is_write_closed() || e.is_error();
                }
            }
            match self.pass(accept) {
                Ok(next) => wait = next,
                Err(Halt) => break,
            }
        }
        for c in self.conns.values() {
            let _ = c.stream.tcp().shutdown(Shutdown::Both);
        }
        let held = self.conns.len();
        self.counts.links[self.ix()].fetch_sub(held, Ordering::Relaxed);
    }

    fn ix(&self) -> usize {
        usize::try_from(self.t).unwrap_or(0)
    }

    /// One pass: what the kernel sent, links handed over or accepted, the
    /// dials due, then each link. Gives how long the loop may wait.
    fn pass(&mut self, accept: bool) -> Result<Option<Duration>, Halt> {
        let now = now_ms();
        self.take_told();
        self.take_kernels(now)?;
        if !self.quiet {
            while let Ok(s) = self.handed.try_recv() {
                // Counted by the thread that took it.
                self.adopt(s, now, true);
            }
            if accept || self.accept_again {
                self.accept(now);
            }
            self.dial(now);
        }
        let links: Vec<u32> = self.conns.keys().copied().collect();
        for link in links {
            self.serve(link, now)?;
        }
        self.post()?;
        self.give_quiet();
        Ok(self.next_wait(now_ms()))
    }

    /// The stop's word answered, once every frame cut is handed out: no
    /// link holds an item, and none has a frame that waits at a `SUB`.
    fn give_quiet(&mut self) {
        if self.quieted.is_none() || self.conns.values().any(|c| !c.held.is_empty() || c.waiting.is_some()) {
            return;
        }
        if let Some(t) = self.quieted.take() {
            let _ = t.back.send(Vec::new());
            t.hub.unpark();
        }
    }

    /// Moves every frame and close the kernel sent onto its link.
    fn take_kernels(&mut self, now: u64) -> Result<(), Halt> {
        loop {
            let out = match self.from_kernel.try_recv() {
                Ok(out) => out,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(Halt),
            };
            let silence = self.silence();
            let link = out.link();
            // Under `group`, form 9 back may route the frame that waits for
            // it, which needs the link out of the map; anything else is
            // taken in place, no allocation under `one` (HT4's review fixes,
            // pick 8).
            if let Out::Dropped { sub, .. } = out {
                let Some(mut c) = self.conns.remove(&link) else { continue };
                if let Some(w) = c.waiting.take_if(|w| w.sub == sub) {
                    self.route(link, &mut c, w.frame, w.parts, w.at);
                }
                self.conns.insert(link, c);
                continue;
            }
            let Some(c) = self.conns.get_mut(&link) else { continue };
            match out {
                Out::Frame { frame, .. } if c.state != State::Shut => {
                    c.queued += frame.len();
                    c.queue.push_back(Queued { frame, own: false, from: 0, owners: Vec::new() });
                }
                Out::Sealed { thread, frame, .. } if c.state != State::Shut => {
                    if c.up == Some(Role::Client) {
                        join_onto(c, thread, frame);
                    } else {
                        c.queued += frame.len();
                        c.queue.push_back(Queued { frame, own: false, from: thread, owners: Vec::new() });
                    }
                }
                Out::Close { .. } if c.state == State::Open => {
                    c.state = State::Closing(now + silence);
                    self.counts.closes[Close::Kernel.ix()].fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
        }
    }

    /// Under `group`, what the hub told this thread, each answered.
    fn take_told(&mut self) {
        if self.counts.hold.load(Ordering::Acquire) {
            return;
        }
        let Some(r) = self.routing.as_mut() else { return };
        while let Ok(t) = r.told.try_recv() {
            if matches!(t.ctl, Ctl::Quiet) {
                self.quiet = true;
                self.quieted = Some(t);
                continue;
            }
            let mut answer = Vec::new();
            match t.ctl {
                Ctl::Thread { thread, ups } => {
                    for (&link, c) in &self.conns {
                        if c.state == State::Shut {
                            continue;
                        }
                        if let Some(hello) = &c.hello {
                            answer.push(Arrived::Up { link, hello: hello.clone() });
                        }
                        if let Some(p) = &c.ping {
                            answer.push(p.clone());
                        }
                    }
                    r.threads.insert(thread, ups);
                }
                Ctl::Open { number, id, name, threads } => r.router.open(number, id, &name, threads),
                Ctl::Close { number } => r.router.close(number),
                Ctl::Quiet => {}
            }
            let _ = t.back.send(answer);
            t.hub.unpark();
        }
    }

    /// 10 x `ping_ms`.
    const fn silence(&self) -> u64 {
        self.dials.ping_ms.saturating_mul(10)
    }

    /// The next link number, if one is left below 2^31.
    fn number(&mut self) -> Option<u32> {
        let link = u64::from(self.t) + 1 + self.taken * u64::from(self.n);
        let link = u32::try_from(link).ok().filter(|l| l & LOCAL == 0)?;
        self.taken += 1;
        Some(link)
    }

    /// Takes every link waiting at the listener, each to the thread with
    /// the fewest links. An accept that fails but with `WouldBlock` (no
    /// handle left in the process or the system, no memory, a link aborted
    /// first) leaves the backlog as it was, and the edge-triggered loop
    /// brings no new event for it, so the listener is tried again within
    /// `retry_ms` until a drain ends at `WouldBlock` (SHELL 7.2, found at
    /// H5).
    fn accept(&mut self, now: u64) {
        let mut taken = Vec::new();
        if let Some(l) = &self.listener {
            loop {
                match l.accept() {
                    Ok((s, _)) => taken.push(s),
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        self.accept_again = false;
                        break;
                    }
                    Err(_) => {
                        self.accept_again = true;
                        break;
                    }
                }
            }
        }
        for s in taken {
            let fewest =
                (0..self.peers.len()).min_by_key(|&t| self.counts.links[t].load(Ordering::Relaxed)).unwrap_or(0);
            if fewest == self.ix() {
                self.adopt(s, now, false);
            } else {
                let p = &self.peers[fewest];
                // Taken by the other thread when it adopts it.
                self.counts.links[fewest].fetch_add(1, Ordering::Relaxed);
                if p.tx.send(s).is_ok() {
                    let _ = p.waker.wake();
                } else {
                    self.counts.links[fewest].fetch_sub(1, Ordering::Relaxed);
                }
            }
        }
    }

    /// A link taken, on this thread; `counted` when the thread that took
    /// it counted it here.
    fn adopt(&mut self, s: TcpStream, now: u64, counted: bool) {
        if !counted {
            self.counts.links[self.ix()].fetch_add(1, Ordering::Relaxed);
        }
        if self.open(s, Came::Taken, None, now).is_none() {
            self.counts.links[self.ix()].fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Dials each member whose time has come.
    fn dial(&mut self, now: u64) {
        for k in 0..self.slots.len() {
            let slot = &self.slots[k];
            if slot.link.is_some() || slot.at > now {
                continue;
            }
            let m = &self.cluster.members[slot.member];
            let (address, name) = (m.address, m.name);
            self.counts.dials.fetch_add(1, Ordering::Relaxed);
            self.slots[k].at = now + self.dials.redial_ms;
            let Ok(s) = TcpStream::connect(address) else { continue };
            self.counts.links[self.ix()].fetch_add(1, Ordering::Relaxed);
            match self.open(s, Came::Dialled(name), Some(k), now) {
                Some(link) => self.slots[k].link = Some(link),
                None => {
                    self.counts.links[self.ix()].fetch_sub(1, Ordering::Relaxed);
                }
            }
        }
    }

    /// A new link on this thread: numbered, registered, this server's
    /// `HELLO` queued first. Under the test feature's keys, a link taken
    /// answers as a TLS server and a member dialled is a TLS client that
    /// names the member by its address.
    fn open(&mut self, s: TcpStream, came: Came, slot: Option<usize>, now: u64) -> Option<u32> {
        let _ = s.set_nodelay(true);
        let keys = self.keys.as_ref();
        let mut s = match slot.map(|k| self.cluster.members[self.slots[k].member].address.ip()) {
            None => Sock::taken(s, keys),
            Some(ip) => Sock::dialled(s, keys, ip),
        }
        .ok()?;
        let link = self.number()?;
        self.poll.registry().register(s.tcp_mut(), token(link), Interest::READABLE | Interest::WRITABLE).ok()?;
        let mut hello = Vec::new();
        crate::link::hello(&self.cluster, &self.seed, link, &mut hello);
        let len = hello.len();
        let mut queue = VecDeque::new();
        queue.push_back(Queued { frame: Outgoing::whole(hello), own: true, from: 0, owners: Vec::new() });
        let c = Conn {
            stream: s,
            inbound: Inbound::new(came),
            slot,
            connected: came == Came::Taken,
            born: now,
            heard: now,
            readable: false,
            writable: false,
            queue,
            queued: len,
            done: 0,
            sent: Vec::new(),
            held: VecDeque::new(),
            hello: None,
            ping: None,
            last_call: Vec::new(),
            waiting: None,
            up: None,
            state: State::Open,
            asked: BTreeMap::new(),
        };
        self.conns.insert(link, c);
        Some(link)
    }

    /// One link's pass: its held items, its reads, its writes, its
    /// deadlines.
    fn serve(&mut self, link: u32, now: u64) -> Result<(), Halt> {
        let silence = self.silence();
        let Some(mut c) = self.conns.remove(&link) else { return Ok(()) };
        let mut end = None;
        self.lift(&mut c)?;
        if c.state == State::Open && !c.connected && c.writable {
            match c.stream.tcp().take_error() {
                Ok(None) => match c.stream.tcp().peer_addr() {
                    Ok(_) => c.connected = true,
                    Err(e) if e.kind() == ErrorKind::NotConnected => c.writable = false,
                    Err(_) => end = Some(Close::Ended),
                },
                _ => end = Some(Close::Ended),
            }
        }
        // This server's `HELLO` goes whole before anything is read (2.7),
        // so a peer closed at its own `HELLO` still hears this server's.
        if end.is_none() && c.state == State::Open && c.connected && c.writable && greeting(&c) {
            end = write(&mut c, self.asks.as_deref());
        }
        if end.is_none() && c.state == State::Open && c.connected && !greeting(&c) && !self.quiet {
            end = self.read(link, &mut c, now)?;
        }
        if end.is_none() && c.state != State::Shut && c.connected && c.writable {
            end = write(&mut c, self.asks.as_deref());
        }
        match c.state {
            State::Open if end.is_none() => {
                let hello_late = c.up.is_none() && now >= c.born + silence;
                let quiet = c.up == Some(Role::Member) && now >= c.heard + silence;
                if hello_late || quiet {
                    end = Some(Close::Silent);
                } else if c.up == Some(Role::Member) && c.queued > self.dials.member_cap {
                    end = Some(Close::Cap);
                }
            }
            State::Closing(until) if c.queue.is_empty() || now >= until || end.is_some() => {
                // The kernel's close: no `LinkDown`, since Node closed it.
                // Under `group` one thread's Node closed it, and every
                // thread hears its down; the closer's changes nothing.
                // What waits for the others goes up before it: they did not
                // close the link, and one may hold a frame's other part
                // (spec/SHELL.md 2.15, "The clean stop: the picks", 7).
                self.shut(&mut c);
                self.post_sent(link, &mut c)?;
                end = None;
                if self.routing.is_none() {
                    c.held.clear();
                } else if c.up.is_some() {
                    self.downs(link, &mut c);
                    self.lift(&mut c)?;
                }
            }
            _ => {}
        }
        if let Some(why) = end {
            self.counts.closes[why.ix()].fetch_add(1, Ordering::Relaxed);
            self.shut(&mut c);
            self.post_sent(link, &mut c)?;
            if c.up.is_some() {
                self.downs(link, &mut c);
            }
            self.lift(&mut c)?;
        }
        if c.state == State::Shut && c.held.is_empty() {
            if let Some(k) = c.slot {
                self.slots[k].link = None;
                self.slots[k].at = now + self.dials.redial_ms;
            }
            self.counts.links[self.ix()].fetch_sub(1, Ordering::Relaxed);
            return Ok(());
        }
        self.conns.insert(link, c);
        Ok(())
    }

    /// Shuts a link: no more reads or writes.
    fn shut(&self, c: &mut Conn) {
        let _ = self.poll.registry().deregister(c.stream.tcp_mut());
        let _ = c.stream.tcp().shutdown(Shutdown::Both);
        c.state = State::Shut;
        c.queue.clear();
        c.queued = 0;
    }

    /// Reads the link, at most `pass` bytes, while nothing of it waits for
    /// its inbox, and cuts what came into frames. Gives why it ends, if it
    /// does.
    fn read(&mut self, link: u32, c: &mut Conn, now: u64) -> Result<Option<Close>, Halt> {
        let mut budget = self.dials.pass;
        while c.readable && c.held.is_empty() && c.waiting.is_none() && budget > 0 {
            let most = self.dials.read.min(budget);
            match c.inbound.read_from(&mut c.stream, most) {
                Ok(0) => return Ok(Some(Close::Ended)),
                Ok(k) => {
                    budget = budget.saturating_sub(k);
                    c.heard = now;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => c.readable = false,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Ok(Some(Close::Ended)),
            }
            loop {
                match c.inbound.next(&self.cluster) {
                    Ok(None) => break,
                    Ok(Some(Got::Up { hello, role })) => {
                        c.up = Some(role);
                        match self.routing.as_mut() {
                            None => c.held.push_back((0, Arrived::Up { link, hello })),
                            Some(r) => {
                                r.router.up(link, role == Role::Member);
                                for &t in r.threads.keys() {
                                    c.held.push_back((t, Arrived::Up { link, hello: hello.clone() }));
                                }
                                c.hello = Some(hello);
                            }
                        }
                    }
                    Ok(Some(Got::Frame { frame, parts, forbidden })) => {
                        if c.up == Some(Role::Client) && self.asks.as_deref().is_some_and(AskTimes::on) {
                            let at = clock::steady_ns();
                            for p in parts.messages.iter().filter(|p| p.ask.is_some()) {
                                c.asked.insert(p.number, at);
                            }
                        }
                        let marked = u64::try_from(forbidden.len()).unwrap_or(u64::MAX);
                        self.counts.forbidden.fetch_add(marked, Ordering::Relaxed);
                        if self.routing.is_none() {
                            c.held.push_back((0, Arrived::Frame { link, frame, parts }));
                        } else {
                            if rule!("links.3", !calls_rise(c, &parts), off = false) {
                                self.lift(c)?;
                                return Ok(Some(Close::Shape));
                            }
                            self.route(link, c, frame, parts, 0);
                            if c.waiting.is_some() {
                                // Frames behind it may be here already, so
                                // the link is read again after the wait.
                                c.readable = true;
                                break;
                            }
                        }
                    }
                    Err(why) => {
                        self.lift(c)?;
                        return Ok(Some(why.into()));
                    }
                }
            }
            self.lift(c)?;
        }
        Ok(None)
    }

    /// Puts a link's held items on its inbox, in order, until one does not
    /// fit.
    fn lift(&mut self, c: &mut Conn) -> Result<(), Halt> {
        let Some(role) = c.up else { return Ok(()) };
        while let Some((t, item)) = c.held.pop_front() {
            let ups = self.ups_of(t);
            let inbox = if role == Role::Member { &ups.members } else { &ups.asks };
            match inbox.try_send(item) {
                Ok(()) => {
                    if let Some(b) = &ups.kernel {
                        b.count();
                    }
                    self.woke = true;
                    wake_once(&mut self.woken, t);
                }
                Err(TrySendError::Full(back)) => {
                    c.held.push_front((t, back));
                    break;
                }
                // Under `group` a thread that ended takes nothing more; the
                // process is halting.
                Err(TrySendError::Disconnected(_)) if t != 0 => {}
                Err(TrySendError::Disconnected(_)) => return Err(Halt),
            }
        }
        Ok(())
    }

    /// Kernel thread `t`'s inboxes and returns: the front's under `one`
    /// and for a thread this one does not know.
    fn ups_of(&self, t: u64) -> &Ups {
        self.routing.as_ref().and_then(|r| r.threads.get(&t)).unwrap_or(&self.ups)
    }

    /// A link's down, on every kernel thread's inbox; out of the router.
    /// Under `group`, first the rest of a frame that waits at a `SUB`,
    /// though its hand-off is not back: nothing more goes out on the link,
    /// so no two subs of one number can be heard on it (spec/SHELL.md 2.15,
    /// "The clean stop: the picks", 7).
    fn downs(&mut self, link: u32, c: &mut Conn) {
        while let Some(w) = c.waiting.take() {
            self.route(link, c, w.frame, w.parts, w.at);
        }
        match self.routing.as_mut() {
            None => c.held.push_back((0, Arrived::Down { link })),
            Some(r) => {
                r.router.down(link);
                for &t in r.threads.keys() {
                    c.held.push_back((t, Arrived::Down { link }));
                }
            }
        }
    }

    /// Under `group`, a frame read on `link` routed by the table's copy
    /// (pick 7), its messages from place `from` on: whole to its one
    /// thread, or in part to each thread with its places (kind 25); a
    /// `PING` to every thread. At a `SUB` whose number is live at another
    /// thread, that thread is handed form 9 and the rest of the frame waits
    /// (pick 9).
    fn route(&mut self, link: u32, c: &mut Conn, frame: Vec<u8>, parts: Parts, from: usize) {
        let Some(r) = self.routing.as_mut() else { return };
        let mut to: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut pings = Vec::new();
        let mut again = None;
        for (i, p) in parts.messages.iter().enumerate().skip(from) {
            let place = u64::try_from(i).unwrap_or(u64::MAX);
            let body = parts.body(&frame, p);
            match r.router.route(link, p.verb, p.flags, body) {
                Routed::To(t) => to.entry(if r.threads.contains_key(&t) { t } else { FRONT }).or_default().push(place),
                Routed::Every => {
                    for &t in r.threads.keys() {
                        to.entry(t).or_default().push(place);
                    }
                    if p.verb == frame::PING {
                        pings.push(place);
                    }
                }
                Routed::Again { held, .. } => {
                    let sub = wire::flow::sub(body).map_or(0, |s| s.sub);
                    again = Some((i, held, sub));
                    break;
                }
            }
        }
        let all = parts.messages.len();
        let whole = again.is_none() && from == 0 && to.len() == 1 && to.values().all(|v| v.len() == all);
        let keep = !pings.is_empty() && c.up == Some(Role::Member);
        if keep {
            // A copy only of a frame with a `PING`: one each `ping_ms` at
            // most on a member link.
            c.ping = Some(if pings.len() == all {
                Arrived::Frame { link, frame: frame.clone(), parts: parts.clone() }
            } else {
                let mut list = Vec::new();
                put_rising(&mut list, &pings);
                Arrived::Part { link, list, frame: Arc::from(frame.as_slice()), parts: parts.clone() }
            });
        }
        if whole {
            if let Some(&t) = to.keys().next() {
                c.held.push_back((t, Arrived::Frame { link, frame, parts }));
            }
            return;
        }
        let shared: Arc<[u8]> = Arc::from(frame.as_slice());
        // Each thread takes a copy of the parts, the last the parts
        // themselves, unless the frame waits at a `SUB` with them.
        let mut parts = Some(parts);
        let last = to.len();
        for (k, (t, places)) in to.into_iter().enumerate() {
            let copy = again.is_some() || k + 1 < last;
            let mine = if copy { parts.clone() } else { parts.take() }.unwrap_or_default();
            // A thread that takes every message of the frame takes it
            // whole, as kind 1 (SHAPES 10.4, kind 25): a `PING` alone, or
            // a `PING` beside asks all of its own group.
            if from == 0 && again.is_none() && places.len() == all {
                let whole = Arrived::Frame { link, frame: frame.clone(), parts: mine };
                c.held.push_back((t, whole));
                continue;
            }
            let mut list = Vec::new();
            put_rising(&mut list, &places);
            c.held.push_back((t, Arrived::Part { link, list, frame: Arc::clone(&shared), parts: mine }));
        }
        if let (Some((at, held, sub)), Some(parts)) = (again, parts) {
            let mut b = Vec::new();
            wire::tape::put_hand(&mut b, &Hand::Dropped { link, sub });
            c.held.push_back((held, Arrived::Hand(b)));
            c.waiting = Some(Waiting { frame, parts, at, sub });
        }
    }

    /// Posts a link's `Sent`, if its socket took any of the kernel's
    /// bytes since the last.
    fn post_sent(&mut self, link: u32, c: &mut Conn) -> Result<(), Halt> {
        let posted = self.post_counts(link, &c.sent);
        // Cleared, its room kept: no allocation a pass under `one`.
        c.sent.clear();
        posted
    }

    /// Each thread's count of `Sent` on `link`, posted.
    fn post_counts(&mut self, link: u32, sent: &[(u64, u64)]) -> Result<(), Halt> {
        for &(t, count) in sent {
            if count == 0 {
                continue;
            }
            let ups = self.ups_of(t);
            match ups.returns.send(Returned::Sent { link, count }) {
                Ok(()) => {}
                // Under `group` a thread that ended takes nothing more.
                Err(_) if t != 0 => continue,
                Err(_) => return Err(Halt),
            }
            if let Some(b) = &ups.kernel {
                b.count();
            }
            self.woke = true;
            wake_once(&mut self.woken, t);
        }
        Ok(())
    }

    /// Posts each link's `Sent`, then unparks the kernel thread if
    /// anything went up.
    fn post(&mut self) -> Result<(), Halt> {
        let mut conns = std::mem::take(&mut self.conns);
        let posted = conns.iter_mut().try_for_each(|(&link, c)| self.post_sent(link, c));
        self.conns = conns;
        posted?;
        if std::mem::take(&mut self.woke) {
            for &t in &self.woken {
                if let Some(b) = &self.ups_of(t).kernel {
                    b.wake();
                }
            }
        }
        // Cleared, its room kept: no allocation a pass under `one`.
        self.woken.clear();
        Ok(())
    }

    /// How long the loop may wait: until the next deadline, at once if a
    /// link may read on, `retry_ms` if one holds items.
    fn next_wait(&self, now: u64) -> Option<Duration> {
        let silence = self.silence();
        let mut next: Option<u64> = None;
        let mut at = |t: u64| next = Some(next.map_or(t, |n| n.min(t)));
        if self.accept_again && !self.quiet {
            at(now + self.dials.retry_ms);
        }
        for c in self.conns.values() {
            if !c.held.is_empty() {
                at(now + self.dials.retry_ms);
            }
            match c.state {
                State::Open => {
                    let more = c.readable && c.connected && c.held.is_empty() && c.waiting.is_none();
                    if more && !greeting(c) && !self.quiet {
                        at(now);
                    }
                    if c.up.is_none() {
                        at(c.born + silence);
                    } else if c.up == Some(Role::Member) {
                        at(c.heard + silence);
                    }
                }
                State::Closing(until) => at(until),
                State::Shut => {}
            }
        }
        for s in &self.slots {
            if s.link.is_none() && !self.quiet {
                at(s.at);
            }
        }
        next.map(|t| Duration::from_millis(t.saturating_sub(now)))
    }
}

/// `links.3`'s second site under `group` (pick 8), once a frame, as it is
/// read: whether each call's ask number rises, on a client link across
/// every thread, and on a member link for each of the peer's threads.
fn calls_rise(c: &mut Conn, parts: &Parts) -> bool {
    let member = c.up == Some(Role::Member);
    for p in &parts.messages {
        if p.verb == frame::ASK && matches!(p.ask, Some((AskKind::Call, _))) {
            let peer = if member { tagged(p.number) } else { 0 };
            match c.last_call.iter_mut().find(|(t, _)| *t == peer) {
                Some((_, n)) if p.number <= *n => return false,
                Some((_, n)) => *n = p.number,
                None => c.last_call.push((peer, p.number)),
            }
        }
    }
    true
}

/// Whether a link's own `HELLO`, always queued first, is not yet written
/// whole: until it is, the link is not read.
fn greeting(c: &Conn) -> bool {
    c.queue.front().is_some_and(|q| q.own)
}

/// Writes a link's queued frames until the socket takes no more, each
/// write one vectored write of up to 64 pieces; with `times`, each answer
/// to an ask timed on this link is counted once its frame is taken. Gives
/// why the link ends, if it does.
fn write(c: &mut Conn, times: Option<&AskTimes>) -> Option<Close> {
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
            Ok(n) => took(c, n, times),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                c.writable = false;
                return None;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Some(Close::Ended),
        }
    }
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

/// Thread `t`'s `n` bytes more on a link's count since its last `Sent`.
fn add_sent(sent: &mut Vec<(u64, u64)>, t: u64, n: u64) {
    match sent.iter_mut().find(|(k, _)| *k == t) {
        Some((_, at)) => *at += n,
        None => sent.push((t, n)),
    }
}

/// Thread `t` woken this pass, once.
fn wake_once(woken: &mut Vec<u64>, t: u64) {
    if !woken.contains(&t) {
        woken.push(t);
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
fn join_onto(c: &mut Conn, thread: u64, f: Outgoing) {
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
    a.bytes[1] = rule!("cluster-version.1", a.bytes[1], off = 0);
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
    fn a_links_thread_is_its_number_less_one_mod_n() {
        for n in [1, 2, 4] {
            for t in 0..n {
                for k in 0..5 {
                    assert_eq!(thread_of(t + 1 + k * n, n), usize::try_from(t).unwrap());
                }
            }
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
