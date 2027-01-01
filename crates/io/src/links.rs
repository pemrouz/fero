//! The link threads (spec/SHELL.md 2.7).
//!
//! A server holds its links on 1, 2 or 4 link threads, each waiting in its
//! own readiness loop (`mio`, epoll on Linux) and woken by a `mio` waker
//! when the kernel side hands it something. Thread 0 holds the one listener,
//! on this server's own entry of `hosts`, which must be a loopback address
//! unless the test setting opens it (`links.6`); each link it accepts goes
//! to the thread holding the fewest links. Each member this server dials
//! (its name is the lower, `names`) has a slot on one thread, which dials
//! it at the start and again `redial_ms` after each link to it ends.
//! Thread 0 dials each `rendezvous` address the same way, with a caller's
//! `HELLO` of role 3, on a link numbered with Node's `DIRECTORY` bit
//! (spec/HEAL.md 2.13); its ends and its up are counted for the directory
//! host ([`crate::dirhost::Watch`]). Whom each thread dials, and the root's
//! other starts among them, is in `links/dial.rs`.
//!
//! Link thread `t` of `n` numbers a link `t + 1 + k * n`, `k` the links the
//! server opened before it, so a link's thread is `(link - 1) mod n`
//! ([`thread_of`]) and a newer link has the higher number. On every link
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
//! client or directory link after its `HELLO` never is, nor one with
//! another start of this server's root, which sends no `PING`. A member link
//! whose queued bytes pass `member_cap` is closed and dialled again.

use std::collections::{BTreeMap, VecDeque};
use std::io::{ErrorKind, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError, TrySendError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::hub::Router;
use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token, Waker};
use rule::rule;
use wire::link::Role;
use wire::parts::Parts;
use wire::raft_heal::LOST;
use wire::tape::Group;

use crate::clock;
use crate::fill::Filling;
use crate::link::{Came, Got, Inbound, Why};
use crate::names::Cluster;
use crate::port::{Bell, Gone, PortOut, Taker, Weigh};
use crate::saver::ToSaver;
use crate::sock::{self, Sock};
use crate::timing::AskTimes;
use crate::Refused;

mod credit;
mod dial;
mod route;
mod write;

pub use dial::Siblings;
pub use route::Ctl;
pub use write::{Outgoing, Shared};

/// A test build's most bytes held (the feature `peaks`): by a credited
/// client link on its link thread, its queue and its waits; and by any
/// link in a kernel thread's `flow`, read at each tick.
#[cfg(feature = "peaks")]
pub static PEAK: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

use dial::{Slot, To};
use route::{calls_rise, Routing, Told, Waiting};
use write::{deliveries, greeting, join_onto, write, Queued};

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
    /// The most bytes of saved rows sent a second, on all links together
    /// (`bulk-rate-cap.1`).
    pub bulk: u64,
    /// How long a client link's deliveries may wait after its last write,
    /// in nanoseconds; 0, none. 5 ms (V5-92; client DESIGN 2.10, "The
    /// wait before a frame").
    pub wait_ns: u64,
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
            bulk: 64 << 20,
            wait_ns: 5_000_000,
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
    /// This server's disk id, which each `HELLO` names (SHAPES 7.3 field
    /// 7).
    pub disk: [u8; 16],
    /// The dials.
    pub dials: Dials,
    /// A test's timing of each client ask inside the server
    /// ([`AskTimes`]); `None` in the product.
    pub asks: Option<Arc<AskTimes>>,
    /// The test feature `tls-timing`'s keys (2.11): each link taken
    /// answers as a TLS server and each member dialled is a TLS client.
    /// `None` in the product, where every link is the socket itself.
    pub keys: Option<sock::Keys>,
    /// The `rendezvous` addresses thread 0 dials (spec/HEAL.md 2.13); none
    /// when this server runs no directory.
    pub rendezvous: Vec<SocketAddr>,
    /// What the directory host is told of those links.
    pub watch: Option<Arc<crate::dirhost::Watch>>,
    /// The root's other starts thread 0 dials (spec/DISK.md 2.13).
    pub siblings: Arc<Siblings>,
    /// The saver, which takes the saved rows that come on a member link
    /// (spec/DISK.md 2.15); without it none do.
    pub saver: Option<ToSaver>,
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
    /// the places `list` names, a rising list (kind 25; spec/SHELL.md
    /// 2.15).
    Part {
        /// The link's number.
        link: u32,
        /// The places, as the tape writes them.
        list: Vec<u8>,
        /// The frame, whole, shared by every thread it goes to.
        frame: Arc<[u8]>,
        /// The frame's parts, as this link thread read it: the thread's
        /// Node walks them and reads no frame again (`links.8`;
        /// spec/SHELL.md 2.15).
        parts: Parts,
    },
    /// Under `group`, a hand-off's kind 23 body from a link thread: form 9,
    /// a sub dropped.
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
    /// The saver's word to Node of saved rows, as a frame that came on a
    /// member link (spec/DISK.md 2.15).
    Came {
        /// The link's number.
        link: u32,
        /// The group it is for.
        group: Group,
        /// The frame.
        frame: Vec<u8>,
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
            | Out::Dropped { link, .. }
            | Out::Came { link, .. } => *link,
        }
    }
}

impl Weigh for Out {
    fn weight(&self) -> usize {
        match self {
            Out::Frame { frame, .. } | Out::Sealed { frame, .. } => frame.len(),
            Out::Close { .. } | Out::Dropped { .. } | Out::Came { .. } => 0,
        }
    }
}

/// The number, as a kernel thread's is, under which the saver's frames go:
/// their `Sent` is its own.
pub(crate) const SAVER: u64 = u64::MAX;

/// The link thread of `link` when there are `threads`.
#[must_use]
pub fn thread_of(link: u32, threads: u32) -> usize {
    usize::try_from((link & !kernel::DIRECTORY).wrapping_sub(1) % threads.max(1)).unwrap_or(0)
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
    /// outbox of its own (spec/SHELL.md 2.15).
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
    /// The link numbers taken, over all the threads, so a link opened later
    /// has the higher number whichever threads hold the two (`links.1`).
    taken: AtomicU64,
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

    /// [`Links::start`] under `group` (spec/SHELL.md 2.15): each link
    /// thread routes what it reads by its copy of the table, `ups` being
    /// the front's, and joins the frames queued on a client link.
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
    /// (spec/SHELL.md 2.15): every frame a link thread cut is handed out
    /// to its last message, the kernel threads running on meanwhile.
    /// Waited for at most the links' silence, so a kernel thread that
    /// hangs holds no stop here. Whether all was handed out.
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
                "hosts: {me} is not a loopback address (127.0.0.1); a server on another address is not built yet"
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
            taken: AtomicU64::new(0),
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
        let (hand_tx, hand_rx): (Vec<_>, Vec<_>) = (0..threads).map(|_| mpsc::channel::<(TcpStream, u64)>()).unzip();
        let peers: Vec<Peer> =
            hand_tx.into_iter().zip(&wakers).map(|(tx, w)| Peer { tx, waker: Arc::clone(w) }).collect();
        let mut outs = Vec::with_capacity(threads);
        let mut workers = Vec::with_capacity(threads);
        let dialled: Vec<usize> = (0..cluster.members.len()).filter(|&k| cluster.dials(k)).collect();
        opts.siblings.bind(Taker::Poll(Arc::clone(&wakers[0])));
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
            let mut slots: Vec<Slot> = dialled
                .iter()
                .enumerate()
                .filter(|(j, _)| j % threads == t)
                .map(|(_, &member)| Slot::new(To::Member(member)))
                .collect();
            if t == 0 {
                slots.extend(opts.rendezvous.iter().map(|&a| Slot::new(To::Directory(a))));
            }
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
                disk: opts.disk,
                dials: d,
                counts: Arc::clone(&counts),
                stop: Arc::clone(&stop),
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
                watch: opts.watch.clone(),
                siblings: (t == 0).then(|| Arc::clone(&opts.siblings)),
                saver: opts.saver.clone(),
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
    /// from its parts (SHELL 2.2).
    #[must_use]
    pub fn forbidden(&self) -> u64 {
        self.counts.forbidden.load(Ordering::Relaxed)
    }

    /// A test's switch (spec/SHELL.md 2.15): while `on`, no link thread
    /// takes what the hub tells it, so a row can see that call 8 returns
    /// only once every link thread holds the table. Each thread is woken
    /// when the hold is let go.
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

/// Another thread, for a link handed over with its place.
#[derive(Clone, Debug)]
struct Peer {
    tx: Sender<(TcpStream, u64)>,
    waker: Arc<Waker>,
}

/// A link's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Open: read and written.
    Open,
    /// The kernel closed it: its queue is written, then it is shut, by
    /// this time at the latest.
    Closing(u64),
    /// The kernel closed it and its queue is written: the write side is
    /// shut, its held items still go up, and what the peer sends is read
    /// and dropped until the peer ends or this time. A socket closed with
    /// bytes unread resets the link, and the peer may lose what was
    /// written to it.
    Ending(u64),
    /// Shut; its held items still go up.
    Shut,
}

impl State {
    /// Whether frames may still be written.
    const fn writes(self) -> bool {
        matches!(self, State::Open | State::Closing(_))
    }
}

/// One link.
#[derive(Debug)]
struct Conn {
    stream: Sock,
    inbound: Inbound,
    /// The slot it was dialled for.
    slot: Option<usize>,
    /// Its connect came up, or its first bytes said what it is ([`Sock::meet`]).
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
    /// (`links.3`'s second site): on a client link one, by thread 0; on a
    /// member link one for each of the peer's threads, by the number's
    /// bits from 40, since each numbers its own forwards.
    last_call: Vec<(u64, u64)>,
    /// Under `group`, a frame held at a `SUB`.
    waiting: Option<Waiting>,
    /// The peer's kind, once its `HELLO` passed and its up was queued.
    up: Option<Role>,
    state: State,
    /// With [`AskTimes`] on: each ask read here and not yet answered, by
    /// its number, with the steady time its frame was cut.
    asked: BTreeMap<u64, u64>,
    /// The steady time of the last write the socket took bytes of.
    wrote_ns: u64,
    /// Whether a frame queued since the queue was last empty may not wait:
    /// one that holds anything but `DELTA`s.
    prompt: bool,
    /// A client link's credit, from its first `CREDIT`, or under `group`
    /// its first `SUB` (spec/SURFACE.md 5.19 picks 2 and 4).
    credit: Option<Box<credit::Credit>>,
}

/// One link thread.
#[derive(Debug)]
struct Worker {
    t: u32,
    n: u32,
    poll: Poll,
    listener: Option<TcpListener>,
    peers: Vec<Peer>,
    handed: Receiver<(TcpStream, u64)>,
    from_kernel: Receiver<Out>,
    ups: Ups,
    cluster: Arc<Cluster>,
    seed: [u8; 16],
    disk: [u8; 16],
    dials: Dials,
    counts: Arc<Counts>,
    stop: Arc<AtomicBool>,
    conns: BTreeMap<u32, Conn>,
    slots: Vec<Slot>,
    /// Something went up this pass: the kernel threads are unparked.
    woke: bool,
    /// Under `group`, the routing; none under `one`.
    routing: Option<Routing>,
    /// The kernel threads something went up to this pass.
    woken: Vec<u64>,
    /// What the directory host is told of this thread's directory links.
    watch: Option<Arc<crate::dirhost::Watch>>,
    /// On thread 0, the root's other starts to dial.
    siblings: Option<Arc<Siblings>>,
    /// The saver, which takes the saved rows that come.
    saver: Option<ToSaver>,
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

/// What a read that failed says of its link: whether another may give more
/// before the poll speaks, and why it ends, if it does.
fn failed(e: &std::io::Error) -> (bool, Option<Close>) {
    match e.kind() {
        ErrorKind::WouldBlock => (false, None),
        ErrorKind::Interrupted => (true, None),
        ErrorKind::InvalidData => (true, Some(Close::Shape)),
        _ => (true, Some(Close::Ended)),
    }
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
            while let Ok((s, place)) = self.handed.try_recv() {
                // Counted by the thread that took it.
                self.adopt(s, place, now, true);
            }
            if accept || self.accept_again {
                self.accept(now);
            }
            self.siblings();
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
            // taken in place, no allocation under `one`.
            if let Out::Dropped { sub, .. } = out {
                let Some(mut c) = self.conns.remove(&link) else { continue };
                if let Some(w) = c.waiting.take_if(|w| w.sub == sub) {
                    self.route(link, &mut c, w.frame, w.parts, w.at);
                }
                self.conns.insert(link, c);
                continue;
            }
            if let Out::Came { group, frame, .. } = out {
                self.brought(link, group, frame);
                continue;
            }
            let Some(c) = self.conns.get_mut(&link) else { continue };
            if self.dials.wait_ns > 0 {
                if let Out::Frame { frame, .. } | Out::Sealed { frame, .. } = &out {
                    c.prompt |= c.up != Some(Role::Client) || !deliveries(frame);
                }
            }
            match out {
                // A link with no credit queues each frame as before; one with
                // a credit may hold `flow`'s (spec/SURFACE.md 5.19 pick 2).
                Out::Frame { frame, .. } if c.state.writes() => {
                    let frame = if c.credit.is_none() { Some(frame) } else { credit::offer(c, link, 0, frame) };
                    if let Some(frame) = frame {
                        c.queued += frame.len();
                        c.queue.push_back(Queued { frame, own: false, from: 0, owners: Vec::new() });
                    }
                }
                Out::Sealed { thread, frame, .. } if c.state.writes() => {
                    if c.up == Some(Role::Client) {
                        let frame =
                            if c.credit.is_none() { Some(frame) } else { credit::offer(c, link, thread, frame) };
                        if let Some(frame) = frame {
                            join_onto(c, thread, frame);
                        }
                    } else {
                        c.queued += frame.len();
                        c.queue.push_back(Queued { frame, own: false, from: thread, owners: Vec::new() });
                    }
                }
                Out::Close { .. } if c.state == State::Open => {
                    credit::closing(c);
                    c.state = State::Closing(now + silence);
                    self.counts.closes[Close::Kernel.ix()].fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
            #[cfg(feature = "peaks")]
            credit::peak(c);
        }
    }

    /// Whether an open client link's queued frames wait (client DESIGN
    /// 2.10, "The wait before a frame"): each is deliveries alone, none is
    /// begun, and the link's last write is less than the wait old.
    fn holds(&self, c: &Conn) -> bool {
        self.dials.wait_ns > 0
            && c.state == State::Open
            && !c.prompt
            && c.done == 0
            && !c.queue.is_empty()
            && clock::steady_ns() < c.wrote_ns.saturating_add(self.dials.wait_ns)
    }

    /// 10 x `ping_ms`.
    const fn silence(&self) -> u64 {
        self.dials.ping_ms.saturating_mul(10)
    }

    /// A new link's place among the life's links.
    fn place(&self) -> u64 {
        self.counts.taken.fetch_add(1, Ordering::Relaxed)
    }

    /// The number of the link at `place`, on this thread, if it is below
    /// 2^30, under Node's `DIRECTORY` and local bits.
    fn number(&self, place: u64) -> Option<u32> {
        let link = u64::from(self.t) + 1 + place * u64::from(self.n);
        u32::try_from(link).ok().filter(|l| l & (LOCAL | kernel::DIRECTORY) == 0)
    }

    /// Takes every link waiting at the listener, each to the thread with
    /// the fewest links. An accept that fails but with `WouldBlock` (no
    /// handle left in the process or the system, no memory, a link aborted
    /// first) leaves the backlog as it was, and the edge-triggered loop
    /// brings no new event for it, so the listener is tried again within
    /// `retry_ms` until a drain ends at `WouldBlock` (SHELL 7.2).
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
            // Its place is taken here, in the listener's order: the thread it
            // goes to may open it after a later link is open (`links.1`).
            let place = self.place();
            let fewest =
                (0..self.peers.len()).min_by_key(|&t| self.counts.links[t].load(Ordering::Relaxed)).unwrap_or(0);
            if fewest == self.ix() {
                self.adopt(s, place, now, false);
            } else {
                let p = &self.peers[fewest];
                // Taken by the other thread when it adopts it.
                self.counts.links[fewest].fetch_add(1, Ordering::Relaxed);
                if p.tx.send((s, place)).is_ok() {
                    let _ = p.waker.wake();
                } else {
                    self.counts.links[fewest].fetch_sub(1, Ordering::Relaxed);
                }
            }
        }
    }

    /// A link taken, on this thread, at its `place`; `counted` when the
    /// thread that took it counted it here.
    fn adopt(&mut self, s: TcpStream, place: u64, now: u64, counted: bool) {
        if !counted {
            self.counts.links[self.ix()].fetch_add(1, Ordering::Relaxed);
        }
        if self.open(s, place, Came::Taken, None, now).is_none() {
            self.counts.links[self.ix()].fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// A new link on this thread: numbered, registered, this server's
    /// `HELLO` queued first. Under the test feature's keys, a link taken
    /// answers as a TLS server and a member dialled is a TLS client that
    /// names the member by its address.
    fn open(&mut self, s: TcpStream, place: u64, came: Came, slot: Option<usize>, now: u64) -> Option<u32> {
        let _ = s.set_nodelay(true);
        let keys = self.keys.as_ref();
        let mut s = match slot.map(|k| self.address(k).ip()) {
            None => Sock::taken(s, keys),
            Some(ip) => Sock::dialled(s, keys, ip),
        }
        .ok()?;
        let link = self.number(place)? | if came == Came::Directory { kernel::DIRECTORY } else { 0 };
        self.poll.registry().register(s.tcp_mut(), token(link), Interest::READABLE | Interest::WRITABLE).ok()?;
        let mut hello = Vec::new();
        crate::link::hello(&self.cluster, self.disk, &self.seed, link, &mut hello);
        let len = hello.len();
        let mut queue = VecDeque::new();
        queue.push_back(Queued { frame: Outgoing::whole(hello), own: true, from: 0, owners: Vec::new() });
        let c = Conn {
            stream: s,
            inbound: Inbound::new(came, self.disk),
            slot,
            connected: false,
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
            wrote_ns: 0,
            prompt: true,
            credit: None,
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
        if let State::Ending(until) = c.state {
            if now >= until || self.drained(&mut c) {
                self.shut(&mut c);
            }
        }
        if c.state == State::Open && !c.connected && c.slot.is_none() && c.readable {
            match c.stream.meet() {
                Ok(page) => {
                    c.connected = true;
                    c.inbound.met(page);
                }
                Err(e) => (c.readable, end) = failed(&e),
            }
        } else if c.state == State::Open && !c.connected && c.slot.is_some() && c.writable {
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
        if end.is_none() && c.state.writes() && c.connected && c.writable && !self.holds(&c) {
            end = write(&mut c, self.asks.as_deref());
        }
        match c.state {
            State::Open if end.is_none() => {
                let hello_late = c.up.is_none() && now >= c.born + silence;
                let quiet = c.inbound.pinged() && now >= c.heard + silence;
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
                // (spec/SHELL.md 2.15).
                if c.queue.is_empty() && end.is_none() && now < until {
                    let _ = c.stream.tcp().shutdown(Shutdown::Write);
                    c.state = State::Ending(until);
                } else {
                    self.shut(&mut c);
                }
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
        if !c.state.writes() && c.held.is_empty() {
            if let Some(k) = c.slot.take() {
                self.slots[k].link = None;
                self.slots[k].at = now + self.dials.redial_ms;
                self.ended(k);
            }
            if c.state == State::Shut {
                self.counts.links[self.ix()].fetch_sub(1, Ordering::Relaxed);
                return Ok(());
            }
        }
        self.conns.insert(link, c);
        Ok(())
    }

    /// Reads and drops what the peer of an ending link sent, at most `pass`
    /// bytes. Whether the peer ended.
    fn drained(&self, c: &mut Conn) -> bool {
        let mut room = [0; 4096];
        let mut budget = self.dials.pass;
        while c.readable && budget > 0 {
            match c.stream.read(&mut room) {
                Ok(0) => return true,
                Ok(n) => budget = budget.saturating_sub(n),
                Err(e) if e.kind() == ErrorKind::WouldBlock => c.readable = false,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return true,
            }
        }
        false
    }

    /// Shuts a link: no more reads or writes.
    fn shut(&self, c: &mut Conn) {
        let _ = self.poll.registry().deregister(c.stream.tcp_mut());
        let _ = c.stream.tcp().shutdown(Shutdown::Both);
        c.state = State::Shut;
        c.queue.clear();
        c.queued = 0;
        c.credit = None;
    }

    /// Reads the link, at most `pass` bytes, while nothing of it waits for
    /// its inbox or at a `SUB`, and cuts what came into frames. The bytes
    /// here are cut before more are read, since a wait leaves whole frames
    /// behind it: a link that waits often must not be read ahead of them,
    /// nor its peer's end lose them. Gives why it ends, if it does.
    fn read(&mut self, link: u32, c: &mut Conn, now: u64) -> Result<Option<Close>, Halt> {
        let mut budget = self.dials.pass;
        while c.held.is_empty() && c.waiting.is_none() {
            let end = self.cut(link, c);
            self.lift(c)?;
            if end.is_some() {
                return Ok(end);
            }
            if !c.readable || budget == 0 || !c.held.is_empty() || c.waiting.is_some() {
                break;
            }
            let most = self.dials.read.min(budget);
            match c.inbound.read_from(&mut c.stream, most) {
                Ok(0) => return Ok(Some(Close::Ended)),
                Ok(k) => {
                    budget = budget.saturating_sub(k);
                    c.heard = now;
                }
                Err(e) => match failed(&e) {
                    (readable, None) => c.readable = readable,
                    (_, end) => return Ok(end),
                },
            }
        }
        Ok(None)
    }

    /// Cuts the bytes a link has into frames, up to one that waits at a
    /// `SUB`. Gives why the link ends, if a frame ends it.
    fn cut(&mut self, link: u32, c: &mut Conn) -> Option<Close> {
        while c.waiting.is_none() {
            match c.inbound.next(&self.cluster) {
                Ok(None) => return None,
                Ok(Some(Got::Up { hello, role })) => {
                    c.up = Some(role);
                    if role == Role::Directory {
                        if let Some(w) = &self.watch {
                            w.up();
                        }
                    }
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
                    if c.up == Some(Role::Client) {
                        for p in parts.messages.iter().filter(|p| p.verb == wire::frame::CREDIT) {
                            credit::told(c, link, parts.body(&frame, p));
                        }
                    }
                    let marked = u64::try_from(forbidden.len()).unwrap_or(u64::MAX);
                    self.counts.forbidden.fetch_add(marked, Ordering::Relaxed);
                    // A frame of the link's `CREDIT`s alone stops here (5.19
                    // pick 2): its first made the link's credit. One with a
                    // log reader's goes on to its thread (spec/LOG.md pick 8).
                    if c.credit.as_mut().is_some_and(|cr| !core::mem::take(&mut cr.passes))
                        && parts.messages.iter().all(|p| p.verb == wire::frame::CREDIT)
                    {
                        continue;
                    }
                    if self.routing.is_some() && rule!("links.3", !calls_rise(c, &parts), off = false) {
                        return Some(Close::Shape);
                    }
                    // Saved rows are the saver's, and the word that some did
                    // not come is Node's too (spec/DISK.md 2.15).
                    let saver = self.saver.as_ref().filter(|_| c.up == Some(Role::Member));
                    if let (Some(saver), [m]) = (saver, &parts.messages[..]) {
                        if m.verb == wire::frame::SNAPSHOT {
                            if m.flags != LOST {
                                saver.fill(Filling::Came { link, frame });
                                continue;
                            }
                            saver.fill(Filling::Came { link, frame: frame.clone() });
                        }
                    }
                    self.came(link, c, frame, parts);
                }
                Err(why) => return Some(why.into()),
            }
        }
        None
    }

    /// Puts a link's held items on its inbox, in order, until one does not
    /// fit.
    fn lift(&mut self, c: &mut Conn) -> Result<(), Halt> {
        let Some(role) = c.up else { return Ok(()) };
        while let Some((t, item)) = c.held.pop_front() {
            let ups = self.ups_of(t);
            let inbox = if role == Role::Client { &ups.asks } else { &ups.members };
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
            if let Some(saver) = self.saver.as_ref().filter(|_| t == SAVER) {
                saver.fill(Filling::Wrote { link, bytes: count });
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
                    if self.holds(c) {
                        at((c.wrote_ns + self.dials.wait_ns).div_ceil(1_000_000));
                    }
                    let more = c.readable && c.connected && c.held.is_empty() && c.waiting.is_none();
                    if more && !greeting(c) && !self.quiet {
                        at(now);
                    }
                    if c.up.is_none() {
                        at(c.born + silence);
                    } else if c.inbound.pinged() {
                        at(c.heard + silence);
                    }
                }
                State::Closing(until) => at(until),
                State::Ending(until) => at(if c.readable { now } else { until }),
                State::Shut => {}
            }
        }
        for s in &self.slots {
            if s.on && s.link.is_none() && !self.quiet {
                at(s.at);
            }
        }
        next.map(|t| Duration::from_millis(t.saturating_sub(now)))
    }
}

/// Thread `t` woken this pass, once.
fn wake_once(woken: &mut Vec<u64>, t: u64) {
    if !woken.contains(&t) {
        woken.push(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
