//! One server's threads put together (spec/SHELL.md 2.2, "As built at
//! H6"): the dir and its lease, boot, the journal thread, the reader's
//! thread, the link threads and the kernel thread, with the line for a
//! main thread.
//!
//! The start, in 2.5's order: the cluster from `hosts`; the dir opened
//! (the lock, the old folder retired, the lease thread); boot's read of
//! the retired folders; the journal from boot's next chain number; the
//! reader on boot's read; the links; then Node, made with `first_chain`
//! at boot's next chain number and `restore_at_open` on, so each open
//! restores its copies from the journal, and `ping_idle` on; and the
//! kernel thread over all of them. Boot's rows are let go: each open's
//! restore reads them again (risk 5). A clean stop ends the kernel
//! thread, then the links, the reader and the journal, and releases the
//! lock.
//!
//! Since H7 (2.9, "As built at H7") the tape writer starts with the
//! journal, and stops after the kernel thread, once it has written every
//! buffer it was given; before the kernel thread starts, the life writes
//! `node-<E>`, what its Node is made with, and Node is made from that
//! record ([`Made`]), so the two cannot differ. [`panic_hook`] is the
//! binary's: a panic on any thread but the kernel thread stops the
//! process.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::{Node, Tape};
use wire::tape::{Event, Header};

use crate::boot::{self, Error as BootError};
use crate::clock;
use crate::dir::{self, Life};
use crate::disk::Disk;
use crate::hub::{Env, Halter, Hub, Kt, Template, Ticks, View};
use crate::journal::{self, Journal};
use crate::kthread::{self, Answer, Call, Grouped, Halt, Halting, Kit, Lined, Loop, Posted, Stats, Wake};
use crate::lapse::Relay;
use crate::lease::{self, Error as LeaseError, OnLost};
use crate::links::{self, Links, Ups};
use crate::meter::Meter;
use crate::names::Cluster;
use crate::port::{Bell, Lane, PortBack, PortIn};
use crate::reader::{JournalReader, ReaderThread};
use crate::room::Room;
use crate::sock;
use crate::split::{Parts, StepTimes, Sums};
use crate::tape::{self, Counts, Made, TapeWriter, Threads};
use crate::timing::AskTimes;
use crate::wake::Hook;

/// The digest's spacing on a live tape (RECORDER, event 9).
pub const DIGEST_EVERY: u32 = 1024;

/// What a server is started with.
pub struct Opts {
    /// The project.
    pub project: String,
    /// The cluster's addresses, `hosts`, in order.
    pub hosts: Vec<String>,
    /// This server's place in `hosts`.
    pub me: usize,
    /// The dir.
    pub dir: PathBuf,
    /// The disk every disk call goes through.
    pub disk: Arc<dyn Disk>,
    /// The lease's dials.
    pub lease: lease::Dials,
    /// The journal's dials.
    pub journal: journal::Dials,
    /// The links' dials.
    pub links: links::Dials,
    /// Node's Raft dials; the start sets `first_chain`, `restore_at_open`
    /// and `ping_idle`.
    pub raft: kernel::Dials,
    /// `flow`'s dials.
    pub flow: kernel::flow::Dials,
    /// The loop's dials.
    pub run: Loop,
    /// The tape's dials.
    pub tape: tape::Dials,
    /// What a wake calls: the main thread's ([`crate::kthread::unpark`]
    /// for a thread, a Node-API threadsafe function for the addon).
    pub wake: Option<Wake>,
    /// What a lost lease does (the product: the process stops `dir-held`).
    pub on_lost: OnLost,
    /// What the kernel thread does when it must stop the process.
    pub halt: Box<dyn Fn(Halt) + Send>,
    /// A test's plant of the shell's one duty (section 4): `Durable` as
    /// the rows go out. Off in the product.
    pub early: bool,
    /// A test's timing of each client ask inside the server (the server
    /// pins, spec/SHELL.md 5.5); `None` in the product.
    pub asks: Option<Arc<AskTimes>>,
    /// A test's switch for RT1 (spec/SHELL.md 5.5, "RT1"): the kernel
    /// thread's tape is `Tape::off()`, which records and folds nothing, so
    /// the tape writer is handed nothing. Off in the product.
    pub tape_off: bool,
    /// A test's switch for the hop's split (spec/SHELL.md 2.8, "The hop's
    /// cuts, before H8"): each step on the kernel thread timed by its
    /// input, and each line call's answer telling how its wait was spent.
    /// Off in the product.
    pub split: bool,
    /// The test feature `tls-timing`'s keys (spec/SHELL.md 2.11,
    /// "`tls-timing`: the picks"): every link under TLS. `None` in the
    /// product, and always without the feature.
    pub tls: Option<sock::Keys>,
    /// The meter (spec/SHELL.md 5.5, "PERF-09's look"), a test's switch:
    /// the kernel thread and the journal thread count where their time
    /// goes. `None` in the product.
    pub meter: Option<Arc<Meter>>,
    /// Where the groups run (spec/SHELL.md 2.15, as built at HT4, pick 1):
    /// `one` kernel thread, or a kernel thread a group beside the front, or
    /// at most T that the groups share (spec/SHARED.md).
    pub threads: Threads,
}

impl std::fmt::Debug for Opts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Opts").field("hosts", &self.hosts).field("me", &self.me).finish_non_exhaustive()
    }
}

/// The most a restore's piece holds, in bytes of rows, when groups share
/// the kernel threads (spec/SHARED.md picks 11 and 22).
pub const SHARED_PIECE: u64 = 64 << 10;

/// The Node a server runs: made from the life's record, `node-<E>`, as it
/// was written, so the two cannot differ. The kernel thread's closure is
/// this call and nothing else; a test makes a Node of a written record
/// through it and reads the key each group hashes by (kernel DESIGN 2.2,
/// "HK's review fixes", fix 1).
#[must_use]
pub fn node_of(made: &Made, cluster: &Cluster) -> Node {
    let members = cluster.for_node();
    Node::new(&made.opts(cluster.mine().name, &members))
}

/// The product's answer to a halt: the refusal's sentence and its code
/// (the four disk stops among them since V5-59); a gone thread, a fault
/// with no name, its sentence and status 1; a kernel fault,
/// `kernel fault: <text>` and an abort (SHELL 2.9, "As built at H7").
pub fn stop_process() -> Box<dyn Fn(Halt) + Send> {
    Box::new(|h: Halt| match h {
        Halt::Refused(r) => r.stop(),
        Halt::Unnamed(why) => {
            // The process stops either way; a sentence it cannot write is lost.
            let _ = writeln!(std::io::stderr(), "{why}");
            std::process::exit(1)
        }
        Halt::Fault(text) => {
            let _ = writeln!(std::io::stderr(), "kernel fault: {text}");
            std::process::abort()
        }
    })
}

/// Kernel thread `k`'s name, `fero-kernel-<k>` (spec/SHELL.md 2.15, as
/// built at HT4, pick 2).
#[must_use]
pub fn kernel_thread(k: u64) -> String {
    format!("fero-kernel-{k}")
}

/// Whether a panic on the thread named `name` stops the process at once:
/// on any thread but a kernel thread, whose panics unwind to its catch.
#[must_use]
pub fn aborts(name: Option<&str>) -> bool {
    !name.and_then(|n| n.strip_prefix("fero-kernel-")).is_some_and(|k| k.parse::<u64>().is_ok())
}

/// Puts in the binary's panic hook (SHELL 2.9, "As built at H7"): every
/// panic prints as Rust's own hook prints it, and one on any thread but
/// the kernel thread then aborts the process, with no tape write; under
/// `group` one inside a call of the line's hub unwinds to the hub's catch
/// as a kernel thread's does (2.15, as built at HT5, pick 6). A test's
/// process installs none, since it has panics of its own.
pub fn panic_hook() {
    let prior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        prior(info);
        if aborts(thread::current().name()) && !crate::hub::inside() {
            std::process::abort();
        }
    }));
}

/// A server running.
#[derive(Debug)]
pub struct Server {
    stop: Arc<AtomicBool>,
    bell: Bell,
    kthread: Option<JoinHandle<()>>,
    line: Sender<Lined>,
    /// Under `one`, the kernel thread's answers.
    answers: Option<Receiver<Answer>>,
    /// Under `group`, the line's hub (pick 6), and a posted call's answer.
    hub: Option<Mutex<Hub>>,
    stash: Mutex<Option<Answer>>,
    stats: Arc<Stats>,
    meter: Option<Arc<Meter>>,
    links: Option<Links>,
    reader: Option<ReaderThread>,
    journal: Option<Journal>,
    tape: Option<TapeWriter>,
    tape_counts: Arc<Counts>,
    life: Option<Life>,
    folder: PathBuf,
    epoch: u64,
    member: [u8; 16],
    first_chain: u64,
    /// The wake count the main thread last turned for.
    seen: AtomicU64,
    /// Each step's length by its input, with the hop's split on.
    steps: Option<Arc<StepTimes>>,
}

/// Why a server did not start: always a named refusal. A start that fails
/// on the system (a dir that does not exist, a disk or an operating system
/// call that fails before the server is up) is `config`, with the system's
/// words in its sentence (V5-61; SHELL 7.3 item 17).
#[derive(Debug)]
pub enum Error {
    /// A named refusal (`dir-held`, a bad `hosts`, the start's, since
    /// V5-59 boot's: `dir-condemned`, `group-tainted`, `dir-version`, and
    /// since V5-61 `config` for the system's own failure).
    Refused(crate::Refused),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Refused(r) => write!(f, "{r}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Refused(crate::Refused::config(format!("the server did not start: {e}")))
    }
}

impl From<LeaseError> for Error {
    fn from(e: LeaseError) -> Self {
        match e {
            LeaseError::Refused(r) => Error::Refused(r),
            LeaseError::Disk(e) => e.into(),
        }
    }
}

impl Server {
    /// Starts a server: see the module's page.
    ///
    /// # Errors
    /// A named refusal (among them boot's three: `dir-condemned`,
    /// `group-tainted`, `dir-version`), or, for the disk's or the system's
    /// error, `config` with the system's words.
    pub fn start(o: Opts) -> Result<Server, Error> {
        if o.threads.most().is_some_and(|t| t < 2) {
            let why = "at least 2 kernel threads share the groups: a resource's two are never on one";
            return Err(Error::Refused(crate::Refused::config(why.into())));
        }
        // A piece of a restore is one step, which a shared thread's other
        // groups wait behind (spec/SHARED.md pick 11).
        let piece = if o.threads.most().is_some() { o.journal.piece.min(SHARED_PIECE) } else { o.journal.piece };
        let refs: Vec<&str> = o.hosts.iter().map(String::as_str).collect();
        let cluster = Cluster::new(&o.project, &refs, o.me).map_err(Error::Refused)?;
        let peer = cluster.mine().peer;
        let dopts = dir::Opts { project: o.project.clone(), peer, dials: o.lease };
        let opened = dir::open(Arc::clone(&o.disk), &o.dir, &dopts, o.on_lost)?;
        let (life, retired) = (opened.life, opened.retired);
        let booted = match boot::boot(&retired, life.member(), piece) {
            Ok(b) => b,
            Err(BootError::Refused(r)) => return Err(Error::Refused(r.named())),
            Err(BootError::Disk(e)) => return Err(e.into()),
        };
        let first_chain = booted.start.next;
        let bell = Bell::new();
        let mut journal = Journal::start(life.files(), life.look()?, booted.start.clone(), o.journal)?;
        journal.tell(bell.clone());
        if let Some(m) = &o.meter {
            journal.meter(Arc::clone(m));
        }
        let jport = journal.port(o.run.outbox).ok_or_else(|| std::io::Error::other("the journal's port"))?;
        let said = journal.said_port().ok_or_else(|| std::io::Error::other("the journal's marks"))?;
        let reader = JournalReader::new(retired, &booted, life.files(), piece);
        drop(booted);
        let mut reader = ReaderThread::start(reader, bell.clone())?;
        let reads = reader.port(o.run.outbox).ok_or_else(|| std::io::Error::other("the reader's port"))?;
        let answers = reader.answers().ok_or_else(|| std::io::Error::other("the reader's answers"))?;
        let seed = clock::random16()?;
        // The life's key for its key indexes, apart from the seed, which a
        // peer may learn (kernel DESIGN 2.2, "The key index's hash, keyed").
        let key = clock::random16()?;
        let grouped = o.threads != Threads::One;
        let queue = o.links.queue;
        let (mtx, mrx) = mpsc::sync_channel(o.links.queue);
        let (atx, arx) = mpsc::sync_channel(o.links.queue);
        let (rtx, rrx) = mpsc::channel();
        let ups = Ups { members: mtx, asks: atx, returns: rtx, kernel: Some(bell.clone()) };
        let lopts = links::Opts {
            cluster: cluster.clone(),
            open: false,
            seed,
            dials: o.links,
            asks: o.asks.clone(),
            keys: o.tls.clone(),
        };
        let (links, to_links) =
            if grouped { Links::start_routed(lopts, ups) } else { Links::start(lopts, ups) }.map_err(Error::Refused)?;
        // Under `group` each thread's own rows are numbered from 1 each
        // life, the front's too (pick 2).
        let own_first = if grouped { 1 } else { first_chain };
        let raft = kernel::Dials {
            first_chain: own_first,
            held: first_chain > 1,
            restore_at_open: true,
            ping_idle: true,
            ..o.raft
        };
        let election_ms = raft.tick_ms * 10;
        let made = Made {
            every: DIGEST_EVERY,
            me: o.me,
            hosts: o.hosts.clone(),
            seed,
            key,
            raft,
            flow: o.flow,
            fresh_ms: 2 * election_ms,
            // API 9's session span, which a live client renews at a third
            // of (server/DESIGN.md 2.12, S5b's pick 4); the world gives its own.
            session_ms: 10_000,
            election_ms,
            project: o.project.clone(),
            thread: 0,
            group: if grouped { "none" } else { "all" }.into(),
            threads: o.threads,
        };
        made.write(&life.files())?;
        let writer = TapeWriter::start(life.files(), o.tape)?;
        let tape_end = writer.end(0, o.run.outbox).ok_or_else(|| std::io::Error::other("the tape writer's port"))?;
        let tape_counts = Arc::clone(writer.counts());
        let (template_made, template_cluster) = (made.clone(), cluster.clone());
        // Node holds `Rc`s, so it is made on the kernel thread, from the
        // record just written.
        let make = move || node_of(&made, &cluster);
        let mut tape = if o.tape_off {
            Tape::off()
        } else {
            Tape::new(&Header { epoch: life.epoch(), member: life.member() }, DIGEST_EVERY)
        };
        // The writer writes each file's header itself.
        tape.buf.clear();
        let (ltx, lrx) = mpsc::channel();
        let (atx, answers_rx) = mpsc::channel();
        let stats = Arc::new(Stats::default());
        let stop = Arc::new(AtomicBool::new(false));
        let touch = (!life.lease().has_thread()).then(|| life.lease().toucher());
        let steps = o.split.then(|| Arc::new(StepTimes::default()));
        let lane = Lane::new(ltx.clone(), bell.clone());
        // The server's lapses, which every kernel thread and the hub share
        // (as built at HT5, pick 7).
        let relay = Arc::new(Relay::new(lane.clone()));
        // Under `group` (picks 11, 12 and 16): the main thread's wake goes
        // through the hook, the halt through the halter, and the front
        // touches the lease only once every thread has ticked.
        let halting = Arc::new(Halting::default());
        // The front tells the hub its link downs in its own order
        // (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 6
        // (c)).
        let (front_downs, hub_downs) = crate::hub::downs();
        let (wake, halt, group, hook, halter, ticks) = if grouped {
            let hook = Arc::new(Hook::new(o.wake, Arc::clone(&stats)));
            let halter = Arc::new(Halter::new(o.halt, Arc::clone(&halting), o.tape.wait_ns));
            let ticks = Arc::new(Ticks::default());
            ticks.add(Arc::clone(&stats));
            let t = Arc::clone(&ticks);
            let ticked: Option<Box<dyn FnMut() -> bool + Send>> =
                touch.is_some().then(|| Box::new(move || t.all()) as Box<dyn FnMut() -> bool + Send>);
            let g = Grouped {
                hook: Arc::clone(&hook),
                woken: Arc::new(AtomicBool::new(false)),
                halting: Arc::clone(&halting),
                front: Arc::clone(&stats),
                peers: Vec::new(),
                relay: Arc::clone(&relay),
                shared: o.threads.most().is_some(),
                ticked,
                downs: Some(front_downs),
            };
            (None, halter.halt_for(), Some(g), Some(hook), Some(halter), Some(ticks))
        } else {
            (o.wake, o.halt, None, None, None, None)
        };
        let front_woken = group.as_ref().map(|g| Arc::clone(&g.woken));
        let links_template = grouped.then(|| to_links.another());
        let kit = Kit {
            tape,
            writer: tape_end,
            journal: jport,
            said,
            reads,
            answers,
            links: to_links,
            members: PortIn::new(mrx),
            asks: PortIn::new(arx),
            returns: PortIn::new(rrx),
            line: PortIn::new(lrx),
            answered: PortBack::new(atx.clone(), None),
            bell: bell.clone(),
            stats: Arc::clone(&stats),
            thread: 0,
            mark: own_first - 1,
            chain: first_chain - 1,
            dials: o.run,
            wake,
            touch,
            stop: Arc::clone(&stop),
            halt,
            early: o.early,
            split: steps.clone(),
            meter: o.meter.clone(),
            group,
        };
        let kthread = thread::Builder::new().name(kernel_thread(0)).spawn(move || kthread::run(make, kit))?;
        bell.bind(kthread.thread().clone());
        bell.wake();
        let (kthread, answers, hub) = match (hook, halter, ticks, links_template, front_woken) {
            (Some(hook), Some(halter), Some(ticks), Some(links_template), Some(woken)) => {
                halter.add(bell.clone());
                let template = Template {
                    made: template_made,
                    cluster: template_cluster,
                    files: life.files(),
                    header: Header { epoch: life.epoch(), member: life.member() },
                    tape_off: o.tape_off,
                    run: o.run,
                    links: links_template,
                    queue,
                    stop: Arc::clone(&stop),
                    halter,
                    hook,
                    halting,
                    front: Arc::clone(&stats),
                    ticks,
                    metered: o.meter.is_some(),
                    early: o.early,
                    chain: first_chain - 1,
                    answers: atx,
                    relay,
                    split: o.split,
                };
                let front = Kt {
                    lane,
                    woken,
                    stats: Arc::clone(&stats),
                    meter: o.meter.clone(),
                    steps: steps.clone(),
                    group: "none".into(),
                    handle: Some(kthread),
                };
                (None, None, Some(Mutex::new(Hub::new(front, answers_rx, template, &o.project, hub_downs))))
            }
            _ => (Some(kthread), Some(answers_rx), None),
        };
        Ok(Server {
            stop,
            bell,
            kthread,
            line: ltx,
            answers,
            hub,
            stash: Mutex::new(None),
            meter: o.meter,
            stats,
            links: Some(links),
            reader: Some(reader),
            journal: Some(journal),
            tape: Some(writer),
            tape_counts,
            folder: life.folder().to_path_buf(),
            epoch: life.epoch(),
            member: life.member(),
            life: Some(life),
            first_chain,
            seen: AtomicU64::new(0),
            steps,
        })
    }

    /// A line call from this thread: posted, the kernel thread rung, and
    /// its answer waited for by a spin and then parks, never in a channel.
    ///
    /// # Panics
    /// When the kernel thread has stopped: the process is stopping.
    #[must_use]
    pub fn call(&self, call: Call) -> Answer {
        if let Some(h) = &self.hub {
            return self.through(h, call);
        }
        self.post(call);
        self.answer()
    }

    /// Under `group`, a line call through the hub, inside the call, into
    /// the room it lent.
    fn through(&self, hub: &Mutex<Hub>, call: Call) -> Answer {
        let (number, input) = call.drawn();
        let (mut room, buf) = call.back();
        let into = room.as_mut().map_or(&mut [][..], Room::bytes_mut);
        let line = self.at(hub).call(self.env(), number, &input, into);
        Answer { line, room, buf, ..Answer::default() }
    }

    /// Under `group`, call `call` of SHAPES 10.1, its input as 10.1 draws
    /// it and `e` as `wire::tape::called` read it, into the caller's
    /// buffer, filled on this thread; what the call gives (spec/SHELL.md
    /// 2.15, as built at HT5, pick 4). None under `one`, where a call goes
    /// by [`Server::call`].
    ///
    /// # Panics
    /// When a kernel thread it waits on has stopped: the process is
    /// stopping; and by the caller's own fault, which halts the process.
    pub fn line(&self, e: &Event<'_>, call: u8, input: &[u8], buf: &mut [u8]) -> Option<u64> {
        self.hub.as_ref().map(|h| self.at(h).step(self.env(), e, call, input, buf))
    }

    fn at<'a>(&self, hub: &'a Mutex<Hub>) -> MutexGuard<'a, Hub> {
        hub.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the hub hands a new kernel thread to.
    fn env(&self) -> Env<'_> {
        let bad = "io: the kernel thread has stopped";
        Env {
            journal: self.journal.as_ref().expect(bad),
            reader: self.reader.as_ref().expect(bad),
            writer: self.tape.as_ref().expect(bad),
            links: self.links.as_ref().expect(bad),
        }
    }

    /// The kernel threads of open resource `number`'s groups 0 and 1: 0 for
    /// both under `one`, and none for one the hub does not hold.
    #[must_use]
    pub fn seats(&self, number: u64) -> Option<[u64; 2]> {
        match &self.hub {
            Some(h) => h.lock().unwrap_or_else(PoisonError::into_inner).seats(number),
            None => Some([0; 2]),
        }
    }

    fn stash(&self) -> MutexGuard<'_, Option<Answer>> {
        self.stash.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the groups run on threads of their own, so a line call goes
    /// by the hub ([`Server::line`]).
    #[must_use]
    pub const fn grouped(&self) -> bool {
        self.hub.is_some()
    }

    /// How many rooms the line's hub keeps at home (none under `one`), for
    /// a test ([`Hub::rooms`]).
    #[must_use]
    pub fn rooms(&self) -> usize {
        self.hub.as_ref().map_or(0, |h| self.at(h).rooms())
    }

    /// Each kernel thread's view: under `one` the one thread's, under
    /// `group` the front's and each group's, in number order.
    #[must_use]
    pub fn views(&self) -> Vec<View> {
        match &self.hub {
            Some(h) => self.at(h).views(),
            None => {
                vec![View {
                    thread: 0,
                    group: "all".into(),
                    stats: Arc::clone(&self.stats),
                    meter: self.meter.clone(),
                    steps: self.steps.clone(),
                }]
            }
        }
    }

    /// Under `group`, the line items the hub has given the kernel threads
    /// (spec/SHELL.md 2.15, "HT4's second fix round: the picks", item 2's
    /// check); none under `one`.
    #[must_use]
    pub fn given(&self) -> Option<u64> {
        self.hub.as_ref().map(|h| self.at(h).given())
    }

    /// The segments the restore passes of this life's opens read so far
    /// ([`ReaderThread::passed`]): a view for tests.
    #[must_use]
    pub fn restored(&self) -> u64 {
        self.reader.as_ref().map_or(0, ReaderThread::passed)
    }

    /// Under `group`, a hand-off's body on thread `t`'s line queue, as
    /// another thread's step puts it there: a test's, to have one come late.
    pub fn hand(&self, t: u64, body: Vec<u8>) {
        if let Some(h) = &self.hub {
            self.at(h).hand(t, body);
        }
    }

    /// Posts a line call from this thread, for a caller that times the
    /// two halves.
    ///
    /// # Panics
    /// When the kernel thread has stopped.
    pub fn post(&self, call: Call) {
        self.post_at(call, 0);
    }

    /// Posts a line call marked with its post's time `t0` on the steady
    /// clock, for the hop's split.
    ///
    /// # Panics
    /// When the kernel thread has stopped.
    pub fn post_at(&self, call: Call, t0: u64) {
        if let Some(h) = &self.hub {
            // Under `group` the hub runs the call inside it; the answer
            // waits for [`Server::answer`].
            let a = self.through(h, call);
            *self.stash() = Some(a);
            return;
        }
        self.line
            .send(Lined::Call(Posted { call, from: Some(thread::current()), posted_ns: t0 }))
            .expect("io: the kernel thread has stopped");
        self.bell.ring();
    }

    /// The counted block's plant (SHELL 5.5): a line call counted with no
    /// wake, as a sender that forgets its wake would; [`Server::wake`]
    /// gives it late. Its answer is taken with [`Server::answer`].
    ///
    /// # Panics
    /// When the kernel thread has stopped.
    pub fn post_unwoken(&self, call: Call) {
        if self.hub.is_some() {
            self.post(call);
            return;
        }
        self.line
            .send(Lined::Call(Posted { call, from: Some(thread::current()), posted_ns: 0 }))
            .expect("io: the kernel thread has stopped");
        self.bell.count();
    }

    /// The wake a [`Server::post_unwoken`] left out.
    pub fn wake(&self) {
        self.bell.wake();
    }

    /// The answer to the call this thread posted. The wait parks 10 ms at
    /// most at a time: the kernel thread unparks this thread with its
    /// answer, but a kernel thread that ends (a halt, a fault) leaves a call
    /// unanswered and wakes no one, and only a look at the queue then sees
    /// that it has ended.
    ///
    /// # Panics
    /// When the kernel thread has stopped.
    #[must_use]
    pub fn answer(&self) -> Answer {
        self.answer_parked().0
    }

    /// [`Server::answer`], and whether this thread parked for it.
    ///
    /// # Panics
    /// When the kernel thread has stopped.
    #[must_use]
    pub fn answer_parked(&self) -> (Answer, bool) {
        let Some(answers) = &self.answers else {
            return (self.stash().take().expect("io: an answer to a call posted"), false);
        };
        let mut spins = 0u32;
        loop {
            match answers.try_recv() {
                Ok(a) => return (a, spins >= 2_000),
                Err(TryRecvError::Disconnected) => panic!("io: the kernel thread has stopped"),
                Err(TryRecvError::Empty) => {}
            }
            if spins < 2_000 {
                spins += 1;
                std::hint::spin_loop();
            } else {
                thread::park_timeout(Duration::from_millis(10));
            }
        }
    }

    /// Whether a wake came since the last look: the wake count, read and
    /// kept. The main thread looks before it parks, so an unpark is never
    /// taken for a wake (H6's review, bug 1: a line call's answer unparks
    /// its caller too, and that unpark may still be unused).
    #[must_use]
    pub fn woke(&self) -> bool {
        let now = self.stats.wakes.load(Ordering::Acquire);
        self.seen.swap(now, Ordering::Relaxed) != now
    }

    /// The main thread's wait for a wake, `most` at the longest: true once
    /// one came, false when `most` ran out. Parks between looks; an unpark
    /// that is no wake (a line call's, a stop's) costs one look, never a
    /// turn. Called on the thread the server wakes ([`Opts::wake`]).
    #[must_use]
    pub fn wait_wake(&self, most: Duration) -> bool {
        let end = clock::steady_ns().saturating_add(u64::try_from(most.as_nanos()).unwrap_or(u64::MAX));
        loop {
            if self.woke() {
                return true;
            }
            let now = clock::steady_ns();
            if now >= end {
                return false;
            }
            thread::park_timeout(Duration::from_nanos(end - now));
        }
    }

    /// The stand-in main thread's turn after a wake (SHELL 2.2, "As built
    /// at H6"): takes into `room`, lent whole with each take and given
    /// back (2.8, "The hop's cuts, before H8", cut 2), until a take ends
    /// without kind 13, hands in one write for each call taken (kind
    /// 2), as its handler's end, and drops every other item. With `hop`,
    /// each call is timed from its post to its answer (2.8).
    ///
    /// # Panics
    /// When the kernel thread has stopped, or a take does not read as
    /// SHAPES 10.3's items.
    pub fn turn(&self, room: &mut Room, mut hop: Option<&mut Hop>) -> Turn {
        let mut t = Turn::default();
        let mut timed = |s: &Server, call: Call, hand: bool| match hop.as_deref_mut() {
            None => s.call(call),
            Some(h) => {
                let from = clock::steady_ns();
                let (a, parked) = if h.split.is_some() {
                    s.post_at(call, from);
                    s.answer_parked()
                } else {
                    (s.call(call), false)
                };
                let to = clock::steady_ns();
                let ns = to.saturating_sub(from);
                if hand {
                    h.add_hand(ns);
                } else {
                    h.add(ns);
                }
                if let Some(sums) = h.split.as_deref_mut() {
                    sums.add(&Parts::of(from, to, &a.split, parked));
                }
                a
            }
        };
        loop {
            let a = timed(self, Call::Take(std::mem::take(room)), false);
            *room = a.room.expect("io: a take's answer gives its room back");
            let buf = room.filled(a.line);
            let n = buf.len();
            t.takes += 1;
            let mut hands = Vec::new();
            let mut more = false;
            let mut at = 0;
            while at < n {
                let kind = buf[at];
                let len = u32::from_le_bytes([buf[at + 1], buf[at + 2], buf[at + 3], buf[at + 4]]);
                let end = at + 5 + usize::try_from(len).expect("io: an item's length");
                t.items += 1;
                t.kinds |= 1u32.checked_shl(u32::from(kind)).unwrap_or(0);
                more = kind == MORE;
                if kind == CALL {
                    t.calls += 1;
                    hand_call(&buf[at + 5..end], &mut hands);
                }
                at = end;
            }
            if !hands.is_empty() {
                t.hands += 1;
                let _ = timed(self, Call::HandIn(hands), true);
            }
            if !more {
                return t;
            }
        }
    }

    /// What the kernel thread counts.
    #[must_use]
    pub fn stats(&self) -> &Arc<Stats> {
        &self.stats
    }

    /// The links, for their counts.
    #[must_use]
    pub fn links(&self) -> Option<&Links> {
        self.links.as_ref()
    }

    /// This life's first chain number: boot's next.
    #[must_use]
    pub const fn first_chain(&self) -> u64 {
        self.first_chain
    }

    /// What the tape writer counts.
    #[must_use]
    pub fn tape_counts(&self) -> &Arc<Counts> {
        &self.tape_counts
    }

    /// This life's folder, `e<epoch>/`.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// This life's epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The dir's member id, which every file of the dir carries.
    #[must_use]
    pub const fn member(&self) -> [u8; 16] {
        self.member
    }

    /// Whether the kernel thread has ended: stopped, or halted.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.kthread.as_ref().is_none_or(JoinHandle::is_finished)
            && self.hub.as_ref().is_none_or(|h| self.at(h).ended())
    }

    /// Stops cleanly: under `group` the links' reads first, then the kernel
    /// threads, the links, the reader and the journal, then the lock
    /// released. Whether the release found its own record.
    pub fn stop(mut self) -> bool {
        self.halt_threads();
        self.life.take().is_some_and(|l| l.release().unwrap_or(false))
    }

    fn halt_threads(&mut self) {
        // Under `group` a frame is cut between threads: the links stop
        // reading first and hand out what they cut, so each kernel thread's
        // last pass has every part (spec/SHELL.md 2.15, "The clean stop:
        // the picks").
        if let (Some(_), Some(l)) = (&self.hub, &self.links) {
            l.quiet();
        }
        self.stop.store(true, Ordering::Release);
        self.bell.wake();
        if let Some(k) = self.kthread.take() {
            let _ = k.join();
        }
        if let Some(h) = self.hub.as_mut() {
            let h = h.get_mut().unwrap_or_else(PoisonError::into_inner);
            h.wake_all();
            for k in h.handles() {
                let _ = k.join();
            }
        }
        if let Some(l) = self.links.take() {
            l.stop();
        }
        if let Some(r) = self.reader.take() {
            r.stop();
        }
        if let Some(j) = self.journal.take() {
            j.stop();
        }
        if let Some(t) = self.tape.take() {
            t.stop();
        }
    }
}

/// SHAPES 10.3's item kinds the stand-in reads: a call taken, and "more".
const CALL: u8 = 2;
const MORE: u8 = 13;

/// Line calls' times, from post to answer, in 0.5 us buckets (SHELL 2.8,
/// the thread hop); the last bucket holds every time past 10 ms.
#[derive(Clone, Debug)]
pub struct Hop {
    /// Each bucket's count: bucket `i` holds times in `[500 i, 500 (i + 1))`
    /// nanoseconds.
    pub buckets: Vec<u64>,
    /// The hand-ins' share of `buckets`, kept apart to say which call a
    /// time was; the rest are takes.
    pub hands: Vec<u64>,
    /// With the hop's split on (spec/SHELL.md 2.8, "The hop's cuts"), each
    /// call's parts, summed by its time's bucket.
    pub split: Option<Box<Sums>>,
}

impl Default for Hop {
    fn default() -> Self {
        Hop { buckets: vec![0; Hop::BUCKETS], hands: vec![0; Hop::BUCKETS], split: None }
    }
}

impl Hop {
    /// A bucket's width, in nanoseconds.
    pub const WIDTH: u64 = 500;
    /// Buckets up to 10 ms, and one past.
    pub const BUCKETS: usize = 20_001;

    /// Counts one time.
    pub fn add(&mut self, ns: u64) {
        self.buckets[Hop::bucket(ns)] += 1;
    }

    /// Counts one hand-in's time.
    pub fn add_hand(&mut self, ns: u64) {
        let i = Hop::bucket(ns);
        self.buckets[i] += 1;
        self.hands[i] += 1;
    }

    fn bucket(ns: u64) -> usize {
        usize::try_from(ns / Hop::WIDTH).unwrap_or(usize::MAX).min(Hop::BUCKETS - 1)
    }

    /// The hand-ins' times alone.
    #[must_use]
    pub fn hand_ins(&self) -> Hop {
        Hop { buckets: self.hands.clone(), hands: vec![0; Hop::BUCKETS], split: None }
    }

    /// Adds another's counts.
    pub fn pool(&mut self, other: &Hop) {
        for (a, b) in self.buckets.iter_mut().zip(&other.buckets) {
            *a += b;
        }
        for (a, b) in self.hands.iter_mut().zip(&other.hands) {
            *a += b;
        }
    }

    /// How many times.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.buckets.iter().sum()
    }

    /// The top of the bucket that holds quantile `per` per million, in
    /// nanoseconds: `990_000` is the p99.
    #[must_use]
    pub fn quantile(&self, per: u64) -> u64 {
        let n = self.count();
        let want = (n * per).div_ceil(1_000_000).max(1);
        let mut seen = 0;
        for (i, c) in self.buckets.iter().enumerate() {
            seen += c;
            if seen >= want {
                return (u64::try_from(i).unwrap_or(u64::MAX) + 1) * Hop::WIDTH;
            }
        }
        0
    }
}

/// What one turn of the stand-in main thread took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// Takes made.
    pub takes: u64,
    /// Items taken, kind 13 among them.
    pub items: u64,
    /// Calls taken, each answered by a hand-in.
    pub calls: u64,
    /// Hand-ins made: one for each take that held a call.
    pub hands: u64,
    /// The kinds of the items taken, a bit each, for kinds below 32.
    pub kinds: u32,
}

/// Appends to `out` call 1's entry for a call taken (kind 2's body: the
/// link, then the whole `ASK`): its end with an undefined value, and one
/// write, of `[partition, "called"]` to the call's number, in the group its
/// partition's slot names; a root call ends with group "none" and no write.
pub fn hand_call(item: &[u8], out: &mut Vec<u8>) {
    let bad = "io: a call taken that does not read (SHAPES 10.3 kind 2)";
    let mut r = wire::Reader::new(item);
    let link = r.u32().expect(bad);
    let _verb = r.u8().expect(bad);
    let flags = r.u8().expect(bad);
    let len = r.u32().expect(bad);
    let body = r.take(u64::from(len)).expect(bad);
    let mut keys = wire::Keys::new();
    let a = wire::ask::ask(flags, body, &mut keys).expect(bad);
    let mut undefined = Vec::new();
    wire::value::put_value(&mut undefined, &wire::value::Value::Undefined);
    let mut h = Vec::new();
    match (a.rows.slot(4095), a.rows.clone().next()) {
        (Some(slot), Some(part)) => {
            let group = u16::from(slot >= 2048);
            let head = wire::hand::Head { resource: a.resource, group, link, ask: a.ask };
            wire::hand::put_hand_in(&mut h, &head, wire::hand::Outcome::Ended(&undefined), 1);
            wire::hand::put_number(&mut h, 1);
            let mut v = Vec::new();
            let number = i32::try_from(a.number).unwrap_or(i32::MAX);
            wire::value::put_value(&mut v, &wire::value::Value::Int(number));
            let rows = [part, wire::change::Step::Text("called")];
            wire::ask::put_ask_write(
                &mut h,
                wire::change::Type::Update,
                &rows,
                &[],
                None,
                Some(&v),
                wire::ask::Guard::None,
            );
        }
        _ => {
            let head = wire::hand::Head::of_no_group(link, a.ask);
            wire::hand::put_hand_in(&mut h, &head, wire::hand::Outcome::Ended(&undefined), 0);
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&u32::try_from(h.len()).expect(bad).to_le_bytes());
    out.extend_from_slice(&h);
}

impl Drop for Server {
    fn drop(&mut self) {
        self.halt_threads();
    }
}
