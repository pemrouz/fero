//! One server's threads put together (spec/SHELL.md 2.2, spec/DISK.md
//! 2.2): the root and the start's record, the journal thread, the tables'
//! takes, the store's and the reader's threads, the link threads and the
//! kernel thread, with the line for a main thread.
//!
//! The start, in order: the cluster from `hosts`; the root opened (the
//! start's word and record, its lease thread); the hosts' disk ids; the
//! journal from chain 1; the ids each table's newest `start` marks, for
//! the opener (DISK 2.9); the store and the reader over the tables; the
//! links; then Node, made with `first_chain` 1 and `held`, so each open
//! restores its copies from its table's take, and `ping_idle` on; and the
//! kernel thread over all of them. A table is taken at its first open, by
//! the store's ask or the reader's restore, whichever comes first. A clean
//! stop ends the kernel thread, then the links, the reader and the
//! journal, lets each table go with the chain number where this start's
//! own lines stop, and deletes the record last (DISK 2.6).
//!
//! The tape writer (2.9) starts with the journal, and stops after the
//! kernel thread, once it has written every buffer it was given; before
//! the kernel thread starts, the life writes `node-<k>`, what its Node is
//! made with, and Node is made from that record ([`Made`]), so the two
//! cannot differ. [`panic_hook`] is the binary's: a panic on any thread
//! but the kernel thread stops the process.

use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kernel::found::{Dir, Held};
use kernel::{Node, Tape};
use wire::start::Table as Mark;
use wire::tape::{Event, Header};

use crate::clock;
use crate::dir::{self, Life};
use crate::disk::{Disk, RealDisk};
use crate::hold::Takes;
use crate::hosts::Kept;
use crate::hub::{Env, Halter, Hub, Kt, Template, Ticks, View};
use crate::journal::{self, Journal};
use crate::kthread::{self, Answer, Call, Grouped, Halt, Halting, Kit, Lined, Loop, Posted, Stats, Wake};
use crate::lapse::Relay;
use crate::lease::{self, OnLost};
use crate::links::{self, Links, Ups};
use crate::meter::Meter;
use crate::names::Cluster;
use crate::port::{Bell, Lane, PortBack, PortIn};
use crate::reader::{JournalReader, ReaderThread};
use crate::refuse::Refused;
use crate::room::Room;
use crate::saver::Saver;
use crate::sock;
use crate::steps::StepTimes;
use crate::tables::Tables;
use crate::tape::{self, Counts, Id, Made, TapeWriter, Threads};
use crate::timing::AskTimes;
use crate::wake::Hook;

mod standin;

pub use standin::Turn;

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
    /// Node's Raft dials; the start sets `first_chain`, `held` and
    /// `ping_idle`.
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
    /// A test's switch for RT1 (spec/SHELL.md 5.5): the kernel thread's
    /// tape is `Tape::off()`, which records and folds nothing, so the tape
    /// writer is handed nothing. Off in the product.
    pub tape_off: bool,
    /// A test's switch (spec/SHELL.md 5.5): each kernel step timed by its
    /// input. Off in the product.
    pub time_steps: bool,
    /// The test feature `tls-timing`'s keys (spec/SHELL.md 2.11): every
    /// link under TLS. `None` in the product, and always without the
    /// feature.
    pub tls: Option<sock::Keys>,
    /// The meter (spec/SHELL.md 5.5, "PERF-09's look"), a test's switch:
    /// the kernel thread and the journal thread count where their time
    /// goes. `None` in the product.
    pub meter: Option<Arc<Meter>>,
    /// Where the groups run (spec/SHELL.md 2.15): `one` kernel thread, or
    /// a kernel thread a group beside the front, or at most T that the
    /// groups share (spec/SHELL.md 2.15).
    pub threads: Threads,
    /// The box's `rendezvous` address (spec/HEAL.md 2.13): this server
    /// links and announces to it, and when it is a loopback address tries
    /// to host the soft directory there and takes the host's place when it
    /// stops. `None`: no directory.
    pub rendezvous: Option<SocketAddr>,
    /// The store's folder (spec/HEAL.md 2.3, step 3): by default `objects`
    /// beside the dir, so the dirs of one folder share one store. `None`,
    /// the default with one host: a root alone founds with no store
    /// (spec/DISK.md 2.9).
    pub objects: Option<PathBuf>,
}

impl Opts {
    /// What ships, for server `me` of `hosts` on `dir`: the real disk, the
    /// shell's dials, the calling thread woken, the stops that end the
    /// process, the kernel threads shared, and every test's switch off. A
    /// caller that wants one thing else names that field alone.
    #[must_use]
    pub fn new(project: String, hosts: Vec<String>, me: usize, dir: PathBuf) -> Opts {
        let objects = (hosts.len() > 1).then(|| dir.parent().unwrap_or(&dir).join("objects"));
        Opts {
            project,
            hosts,
            me,
            dir,
            disk: Arc::new(RealDisk),
            lease: lease::Dials::SHELL,
            journal: journal::Dials::SHELL,
            links: links::Dials::default(),
            raft: kernel::Dials::default(),
            flow: kernel::flow::Dials::default(),
            run: Loop::SHELL,
            tape: tape::Dials::SHELL,
            wake: Some(kthread::unpark(thread::current())),
            on_lost: lease::stop_process(),
            halt: stop_process(),
            early: false,
            asks: None,
            tape_off: false,
            time_steps: false,
            tls: None,
            meter: None,
            threads: Threads::shared(),
            rendezvous: None,
            objects,
        }
    }
}

impl std::fmt::Debug for Opts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Opts").field("hosts", &self.hosts).field("me", &self.me).finish_non_exhaustive()
    }
}

/// The most a restore's piece holds, in bytes of rows, when groups share
/// the kernel threads (spec/SHELL.md 2.15).
pub const SHARED_PIECE: u64 = 64 << 10;

/// The Node a server runs: made from the life's record, `node-<k>`, as it
/// was written, so the two cannot differ. The kernel thread's closure is
/// this call and nothing else; a test makes a Node of a written record
/// through it and reads the key each group hashes by (kernel DESIGN 2.2,
/// fix 1).
#[must_use]
pub fn node_of(made: &Made, cluster: &Cluster, disk: [u8; 16]) -> Node {
    let members = cluster.for_node(&disk, &made.disks);
    let ids = made.known();
    Node::new(&made.opts(cluster.mine().name, disk, &members, &ids))
}

/// The product's answer to a halt: the refusal's sentence and its code
/// (the four disk stops among them since V5-59); a gone thread, a fault
/// with no name, its sentence and status 1; a kernel fault,
/// `kernel fault: <text>` and an abort (SHELL 2.9).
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

/// Kernel thread `k`'s name, `fero-kernel-<k>` (spec/SHELL.md 2.15).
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

/// Puts in the binary's panic hook (SHELL 2.9): every panic prints as
/// Rust's own hook prints it, and one on any thread but the kernel thread
/// then aborts the process, with no tape write; under `group` one inside a
/// call of the line's hub unwinds to the hub's catch as a kernel thread's
/// does (2.15). A test's process installs none, since it has panics of its
/// own.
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
    /// Under `group`, the line's hub, and a posted call's answer.
    hub: Option<Mutex<Hub>>,
    stash: Mutex<Option<Answer>>,
    stats: Arc<Stats>,
    meter: Option<Arc<Meter>>,
    links: Option<Links>,
    /// The directory host's thread, when `rendezvous` is set.
    dirhost: Option<JoinHandle<()>>,
    /// What it shows.
    watch: Option<Arc<crate::dirhost::Watch>>,
    reader: Option<ReaderThread>,
    saver: Option<Saver>,
    journal: Option<Journal>,
    tape: Option<TapeWriter>,
    tape_counts: Arc<Counts>,
    life: Option<Life>,
    /// The tables this start took.
    tables: Option<Arc<Tables>>,
    folder: PathBuf,
    runs: PathBuf,
    word: u64,
    member: [u8; 16],
    first_chain: u64,
    /// The wake count the main thread last turned for.
    seen: AtomicU64,
    /// What the stand-in main thread knows of the opens.
    opened: Mutex<standin::Opened>,
    /// Each step's length by its input, with [`Opts::time_steps`] on.
    steps: Option<Arc<StepTimes>>,
}

impl Server {
    /// Starts a server: see the module's page.
    ///
    /// # Errors
    /// A named refusal (among them boot's three: `dir-condemned`,
    /// `group-tainted`, `dir-version`), or, for the disk's or the system's
    /// error, `config` with the system's words.
    pub fn start(mut o: Opts) -> Result<Server, Refused> {
        if o.threads.most().is_some_and(|t| t < 2) {
            let why = "at least 2 kernel threads share the groups: a resource's two are never on one";
            return Err(Refused::config(why.into()));
        }
        let refs: Vec<&str> = o.hosts.iter().map(String::as_str).collect();
        let cluster = Cluster::new(&o.project, &refs, o.me)?;
        let dopts = dir::Opts { project: o.project.clone(), address: cluster.mine().text.clone(), dials: o.lease };
        let on_lost = std::mem::replace(&mut o.on_lost, Box::new(|_| {}));
        let life = dir::open(Arc::clone(&o.disk), &o.dir, &dopts, on_lost)?;
        let mut tables = None;
        match Server::start_in(o, cluster, &life, &mut tables) {
            Ok(mut s) => {
                s.life = Some(life);
                Ok(s)
            }
            Err(r) => {
                // The process may live on and start again, so what the start
                // took is let go and its record goes (spec/DISK.md 2.6).
                if let Some(t) = tables {
                    let _ = t.stop(0);
                }
                let _ = life.release();
                Err(r)
            }
        }
    }

    /// The start's steps after the root is open. The server it gives has
    /// no `life` yet; `tables` holds the tables once they can be taken, so
    /// a start that fails lets go what it took.
    fn start_in(o: Opts, cluster: Cluster, life: &Life, tables: &mut Option<Arc<Tables>>) -> Result<Server, Refused> {
        crate::hosts::alone(&cluster, life, &o.dir, o.lease)?;
        // A piece of a restore is one step, which a shared thread's other
        // groups wait behind (spec/SHELL.md 2.15).
        let piece = if o.threads.most().is_some() { o.journal.piece.min(SHARED_PIECE) } else { o.journal.piece };
        let kept = Arc::new(Kept::open(&cluster, life.files(), life.member())?);
        // Chain numbers start at 1 each server start (spec/DISK.md 2.2).
        let first_chain = 1;
        let mut journal = Journal::start(life.files(), journal::Start { next: 1, ..Default::default() }, o.journal)?;
        let takes = Takes {
            disk: Arc::clone(&o.disk),
            root: o.dir.clone(),
            objects: o.objects.clone(),
            word: life.word(),
            member: life.member(),
            me: life.lease().record().who.clone(),
            dials: o.lease,
            apart: o.threads != Threads::One,
            held: Arc::default(),
            noted: Arc::default(),
            naps: Arc::default(),
        };
        // The ids this start knows at boot, from each table's newest start
        // (DISK 2.9); what the take then finds answers the opener. None of a
        // table dropped, whose files go first (spec/DROP.md 4).
        let known = takes.boot()?;
        takes.sweep();
        let ids: Vec<Id> = known
            .iter()
            .filter_map(|(name, mark)| {
                let dir = match *mark {
                    Mark::None => return None,
                    Mark::Candidate(c) => Dir::Candidate(c),
                    Mark::Kept(id) => Dir::Id(id),
                };
                Some(Id { name: name.clone(), dir, home: Held::Nothing })
            })
            .collect();
        let named: Vec<(String, [u8; 16])> =
            known.iter().filter_map(|(n, m)| crate::hold::id_of(*m).map(|id| (n.clone(), id))).collect();
        let t = Tables::new(takes, journal.feed(), &named);
        *tables = Some(Arc::clone(&t));
        life.lease().looks_at(&t);
        t.heed();
        let mut store = crate::store::Store::open(Arc::clone(&t), life.files(), o.objects.as_deref(), &o.project)?;
        store.join(known.iter().map(|(name, _)| name))?;
        let store = crate::store::StoreThread::start(store)?;
        let saver = Saver::start(Arc::clone(&t))?;
        let bell = Bell::new();
        journal.tell(bell.clone());
        if let Some(m) = &o.meter {
            journal.meter(Arc::clone(m));
        }
        let jport = journal.port(o.run.outbox).ok_or_else(|| std::io::Error::other("the journal's port"))?;
        let said = journal.said_port().ok_or_else(|| std::io::Error::other("the journal's marks"))?;
        let siblings = Arc::new(links::Siblings::default());
        let reader = JournalReader::new(Arc::clone(&t), piece);
        let mut reader = ReaderThread::start(reader, bell.clone(), Arc::clone(&siblings))?;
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
        let watch = o.rendezvous.map(|_| Arc::new(crate::dirhost::Watch::default()));
        let lopts = links::Opts {
            cluster: cluster.clone(),
            open: false,
            seed,
            disk: life.member(),
            dials: o.links,
            asks: o.asks.clone(),
            keys: o.tls.clone(),
            rendezvous: o.rendezvous.into_iter().collect(),
            watch: watch.clone(),
            siblings,
        };
        let started = if grouped { Links::start_routed(lopts, ups) } else { Links::start(lopts, ups) };
        // Often a port in use, and an app may try again until it is free: the
        // segment this life named, with no row in it, must not stay behind
        // each try. A folder with no segment is passed over (spec/SHELL.md
        // 2.5).
        let (links, to_links) = match started {
            Ok(l) => l,
            Err(r) => {
                journal.stop();
                let files = life.files();
                if files.remove(&files.name(&first_chain.to_string())).is_ok() {
                    let _ = files.sync();
                }
                return Err(r);
            }
        };
        // Every open restores by its take, its rows numbered from 1 (DISK
        // 2.3 step 5), and every thread's own rows are numbered from 1.
        let own_first = 1;
        let raft = kernel::Dials { first_chain: own_first, held: true, ping_idle: true, ..o.raft };
        let election_ms = raft.tick_ms * 10;
        let made = Made {
            every: DIGEST_EVERY,
            me: o.me,
            hosts: o.hosts.clone(),
            disks: kept.disks(),
            seed,
            key,
            raft,
            one_box: crate::store::one_box(&o.hosts, o.rendezvous.as_ref()),
            ids,
            flow: o.flow,
            fresh_ms: 2 * election_ms,
            // API 9's session span, which a live client renews at a third
            // of (server/DESIGN.md 2.12); the world gives its own.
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
        // A thread that holds groups is made with no ids: the front answers
        // every check of a name not open, and opens each.
        let template_made = Made { ids: Vec::new(), ..made.clone() };
        let template_cluster = cluster.clone();
        // Node holds `Rc`s, so it is made on the kernel thread, from the
        // record just written.
        let disk = life.member();
        let front_made = made.clone();
        let make = move || node_of(&made, &cluster, disk);
        let mut tape = if o.tape_off {
            Tape::off()
        } else {
            Tape::new(&Header { epoch: life.word(), member: life.member() }, DIGEST_EVERY)
        };
        // The writer writes each file's header itself.
        tape.buf.clear();
        let (ltx, lrx) = mpsc::channel();
        let (atx, answers_rx) = mpsc::channel();
        let stats = Arc::new(Stats::default());
        let stop = Arc::new(AtomicBool::new(false));
        let touch = (!life.lease().has_thread()).then(|| life.lease().toucher());
        let steps = o.time_steps.then(|| Arc::new(StepTimes::default()));
        let lane = Lane::new(ltx.clone(), bell.clone());
        // The server's lapses, which every kernel thread and the hub
        // share.
        let relay = Arc::new(Relay::new(lane.clone()));
        // Under `group`: the main thread's wake goes through the hook, the
        // halt through the halter, and the front touches the lease only
        // once every thread has ticked.
        let halting = Arc::new(Halting::default());
        // The front tells the hub its link downs in its own order
        // (spec/SHELL.md 2.15).
        let (front_downs, hub_downs) = crate::hub::downs();
        // The front's takes made ahead, to the hub (spec/ROWSTORE.md part 2).
        let (ahead_tx, ahead) = mpsc::channel();
        let (wake, halt, group, hook, halter, ticks) = if grouped {
            let hook = Arc::new(Hook::new(o.wake, Arc::clone(&stats)));
            let halter = Arc::new(Halter::new(o.halt, Arc::clone(&halting), o.tape.wait_ns));
            let ticks = Arc::new(Ticks::default());
            ticks.add(Arc::clone(&stats));
            let t = Arc::clone(&ticks);
            let ticked: Option<Box<dyn FnMut() -> bool + Send>> =
                touch.is_some().then(|| Box::new(move || t.all()) as Box<dyn FnMut() -> bool + Send>);
            let g = Grouped {
                ahead: PortBack::new(ahead_tx, None),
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
            steps: steps.clone(),
            meter: o.meter.clone(),
            group,
            kept: Arc::clone(&kept),
            store: store.ends_of(&bell),
            saves: saver.way().saves(0),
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
                    kept,
                    files: life.files(),
                    header: Header { epoch: life.word(), member: life.member() },
                    tape_off: o.tape_off,
                    window: o.tape.window,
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
                    time_steps: o.time_steps,
                    store,
                    saver: saver.way(),
                };
                let front = Kt {
                    ahead,
                    lane,
                    woken,
                    stats: Arc::clone(&stats),
                    meter: o.meter.clone(),
                    steps: steps.clone(),
                    group: "none".into(),
                    handle: Some(kthread),
                };
                (None, None, Some(Mutex::new(Hub::new(front, answers_rx, template, &front_made, hub_downs))))
            }
            _ => (Some(kthread), Some(answers_rx), None),
        };
        // Only a loopback `rendezvous` is this box's to host (spec/HEAL.md
        // 2.13, "The take-over").
        let dirhost = match (o.rendezvous, &watch) {
            (Some(rendezvous), Some(w)) if rendezvous.ip().is_loopback() => {
                let d = crate::dirhost::Opts { rendezvous, beat_ms: o.raft.ping_ms, seed, key, dials: o.links };
                Some(crate::dirhost::start(d, Arc::clone(w), Arc::clone(&stop))?)
            }
            _ => None,
        };
        Ok(Server {
            dirhost,
            watch,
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
            saver: Some(saver),
            journal: Some(journal),
            tape: Some(writer),
            tape_counts,
            folder: life.folder().to_path_buf(),
            runs: life.runs().to_path_buf(),
            word: life.word(),
            tables: Some(t),
            member: life.member(),
            life: None,
            first_chain,
            seen: AtomicU64::new(0),
            opened: Mutex::default(),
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
        let name = if let Call::Open { name, .. } = &call { Some(name.clone()) } else { None };
        if let Call::Close { resource } | Call::Dropped { resource } = &call {
            self.opened.lock().unwrap_or_else(PoisonError::into_inner).names.remove(resource);
        }
        let a = if let Some(h) = &self.hub {
            self.through(h, call)
        } else {
            self.post(call);
            self.answer()
        };
        if let Some(name) = name {
            self.opened.lock().unwrap_or_else(PoisonError::into_inner).names.insert(a.line, name);
        }
        a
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
    /// 2.15). None under `one`, where a call goes by [`Server::call`].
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
    /// (spec/SHELL.md 2.15's check); none under `one`.
    #[must_use]
    pub fn given(&self) -> Option<u64> {
        self.hub.as_ref().map(|h| self.at(h).given())
    }

    /// The passes over its tables' lines this start made so far, each a
    /// take's or a restore's or a read-back's ([`Tables::reads`]): a view
    /// for tests.
    #[must_use]
    pub fn reads(&self) -> u64 {
        self.tables.as_ref().map_or(0, |t| t.reads())
    }

    /// Why the table `name`'s open waits ([`Tables::why`]).
    #[must_use]
    pub fn why(&self, name: &str) -> Option<String> {
        self.tables.as_ref()?.why(name)
    }

    /// Under `group`, a hand-off's body on thread `t`'s line queue, as
    /// another thread's step puts it there: a test's, to have one come late.
    pub fn hand(&self, t: u64, body: Vec<u8>) {
        if let Some(h) = &self.hub {
            self.at(h).hand(t, body);
        }
    }

    /// Posts a line call from this thread; [`Server::answer`] takes its
    /// answer.
    ///
    /// # Panics
    /// When the kernel thread has stopped.
    pub fn post(&self, call: Call) {
        if self.lined(call) {
            self.bell.ring();
        }
    }

    /// Puts a call on the line, true; or, under `group`, has the hub run
    /// it inside it, its answer waiting for [`Server::answer`], false.
    fn lined(&self, call: Call) -> bool {
        if let Some(h) = &self.hub {
            let a = self.through(h, call);
            *self.stash() = Some(a);
            return false;
        }
        self.line
            .send(Lined::Call(Posted { call, from: Some(thread::current()) }))
            .expect("io: the kernel thread has stopped");
        true
    }

    /// The counted block's plant (SHELL 5.5): a line call counted with no
    /// wake, as a sender that forgets its wake would; [`Server::wake`]
    /// gives it late. Its answer is taken with [`Server::answer`].
    ///
    /// # Panics
    /// When the kernel thread has stopped.
    pub fn post_unwoken(&self, call: Call) {
        if self.lined(call) {
            self.bell.count();
        }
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
        let Some(answers) = &self.answers else {
            return self.stash().take().expect("io: an answer to a call posted");
        };
        let mut spins = 0u32;
        loop {
            match answers.try_recv() {
                Ok(a) => return a,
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

    /// Whether this server hosts its box's soft directory (spec/HEAL.md
    /// 2.13).
    #[must_use]
    pub fn hosting(&self) -> bool {
        self.watch.as_ref().is_some_and(|w| w.hosting())
    }

    /// What the directory this server hosts holds, while it hosts
    /// (spec/HEAL.md 2.13, "Health").
    #[must_use]
    pub fn hosted(&self) -> Option<crate::dirhost::Hosted> {
        self.watch.as_ref().and_then(|w| w.hosted())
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

    /// The folder of this start's files, `data/#log/`.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// This start's recording folder, `runs/<time>/`.
    #[must_use]
    pub fn runs(&self) -> &Path {
        &self.runs
    }

    /// This start's word, which every name it makes carries.
    #[must_use]
    pub const fn word(&self) -> u64 {
        self.word
    }

    /// The root's id, which every file of the root carries.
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

    /// Stops cleanly (spec/DISK.md 2.6): under `group` the links' reads
    /// first, then the kernel threads, the links, the reader and the
    /// journal; then each table's holds let go, with the chain number
    /// where this start's own lines stop, flushed; then the record deleted,
    /// last. Whether the stop let go every hold and found its own record.
    pub fn stop(mut self) -> bool {
        let upto = self.halt_threads();
        let let_go = self.tables.take().is_none_or(|t| t.stop(upto).is_ok());
        let_go && self.life.take().is_some_and(|l| l.release().unwrap_or(false))
    }

    /// Stops every thread; the journal's durable mark it left.
    fn halt_threads(&mut self) -> u64 {
        // Under `group` a frame is cut between threads: the links stop
        // reading first and hand out what they cut, so each kernel thread's
        // last pass has every part (spec/SHELL.md 2.15).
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
        if let Some(d) = self.dirhost.take() {
            if let Some(w) = &self.watch {
                w.wake();
            }
            let _ = d.join();
        }
        // Each stops as it drops, in this order.
        self.reader = None;
        self.saver = None;
        let upto = self.journal.take().map_or(0, Journal::stopped);
        self.tape = None;
        upto
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.halt_threads();
    }
}
