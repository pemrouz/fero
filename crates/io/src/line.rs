//! The addon's safe half (spec/SHELL.md 2.8): one server for a Node
//! process, its settings, each line call's input read into an `io` call,
//! and the two rooms. The `node` crate is the boundary alone: it hands
//! this module bytes and buffers and gives JavaScript the answers, so all
//! that can be safe Rust is here, tested with no Node.
//!
//! - **The settings** are one SHAPES 4 object, `{ project, hosts, me, dir
//!   }`, each of its type and no other key, else `config`. Every dial is
//!   the shell's, as `bare` runs with no switch.
//! - **A call** (pick 3) is its tape kind and its input in SHAPES 10.1's
//!   bytes, read as one tape event with `wire`'s reader, whole, so the
//!   addon reads what the world's line writes. Kind 15, the drain, is
//!   refused: the shell's tape goes to its writer thread (2.9).
//! - **The threads** (2.15): a server's groups share a fixed set of kernel
//!   threads, so a call goes by the line's hub, which fills the caller's
//!   buffer on the calling thread. `one`, a single kernel thread, is a
//!   test's: there the kernel thread fills the rooms below.
//! - **The rooms** (pick 4): the take room, one for the process, made at
//!   its first start and kept home here between its servers, which
//!   JavaScript reads through one external buffer and which a take whose
//!   buffer is that view fills in place; and the read room, a server's
//!   own, made anew and larger when a call asks more than it holds,
//!   through which, under `one`, reads, health and any take into another
//!   buffer go, copied out. A read never goes into the take room: `data`'s
//!   backing reads while a take's items are still being told.
//! - **A test build's switches** (spec/SHELL.md 5.5, "The rows on the
//!   addon"): only with the cargo feature `pins`, which no build that
//!   ships has, the start reads `FERO_PINS_LEAD=<k>`, `FERO_PINS_STEPS=1`,
//!   `FERO_PINS_REPORT=1` and `FERO_PINS_THREADS=one|group|shared` from
//!   the environment ([`Pins`]).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use wire::tape::{called, kind, kind_call, Event};
use wire::value::Value;
use wire::Reader;

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::dials::Dials;
use crate::disk::{Disk, RealDisk};
use crate::hub::View;
use crate::kthread::{Call, Loop, Stats, Wake};
use crate::room::Room;
use crate::server::{self, Error, Opts, Server};
use crate::steps::{self, Times};
use crate::tape::Threads;
use crate::{journal, lease, links, tape, Refused};

/// The take room's length: the main thread's 1 MiB (server/DESIGN.md 2.8).
pub const TAKE_ROOM: usize = 1 << 20;

/// Call 5's number (SHAPES 10.1), the drain, which the shell refuses.
const DRAIN: u8 = 5;

/// The process's take room while no server holds it (spec/SHELL.md 2.8,
/// fix 2): made at the first start, then home here between servers, so
/// every server of the process takes into the same bytes and a restart
/// makes no second room.
static HOME: Mutex<Option<Room>> = Mutex::new(None);

/// Where the take room is and how long, from when it is made: the same
/// for the whole process.
static PLACE: OnceLock<(usize, usize)> = OnceLock::new();

fn home() -> MutexGuard<'static, Option<Room>> {
    HOME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the process's take room is and how long, once its first server
/// has started: a buffer there is the room itself. It never moves, so a
/// look at it needs no lock and cannot go stale between a call's look and
/// its step.
#[must_use]
pub fn take_room_place() -> Option<(usize, usize)> {
    PLACE.get().copied()
}

/// The take room while a [`Shell`] holds it: home again when the shell
/// stops or is dropped.
#[derive(Debug)]
struct Held(Room);

impl Held {
    /// The room from its home, made the first time.
    ///
    /// # Errors
    /// Another shell of the process holds it: one server for a Node process.
    fn take() -> Result<Held, Error> {
        let mut home = home();
        if let Some(room) = home.take() {
            return Ok(Held(room));
        }
        if PLACE.get().is_some() {
            return Err(std::io::Error::other(
                "io: another server of this process holds the take room: one server for a Node process",
            )
            .into());
        }
        let room = Room::kept(TAKE_ROOM);
        let _ = PLACE.set((room.addr(), room.len()));
        Ok(Held(room))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // A room still out in a call (a caller that panicked mid-call) is
        // not home: the process is stopping.
        let room = std::mem::take(&mut self.0);
        if !room.is_empty() {
            *home() = Some(room);
        }
    }
}

/// A test build's switches (spec/SHELL.md 5.5, "The rows on the addon"):
/// who leads, each kernel step timed, and a report at stop. Read from the
/// environment only with the cargo feature `pins`; in every other build
/// they are all off, and the switches' names are not in the binary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pins {
    /// `FERO_PINS_LEAD=<k>`: every group a copy gains handed to server `k`
    /// (the transfer's test setting, as `bare`'s `FERO_BARE_LEAD`).
    pub lead: Option<u32>,
    /// `FERO_PINS_STEPS=1`: each kernel step timed by its input
    /// (`server::Opts.time_steps`).
    pub time_steps: bool,
    /// `FERO_PINS_REPORT=1`: at stop, the report on the error stream
    /// ([`Pins::report`]).
    pub report: bool,
    /// `FERO_PINS_THREADS=one|group|shared`: where the groups run, the
    /// product's `shared` when unset (spec/SHELL.md 2.15).
    pub threads: Option<Threads>,
    /// `FERO_PINS_DIALS=<name>=<value>,...`: the dials, as `bare`'s
    /// `FERO_BARE_DIALS` sets them ([`Dials::read`]); the shell's when
    /// unset.
    pub dials: Option<Dials>,
}

impl Pins {
    /// The switches, from the environment.
    ///
    /// # Errors
    /// `config` when `FERO_PINS_THREADS` names no setting, or when
    /// `FERO_PINS_DIALS` is refused.
    #[cfg(feature = "pins")]
    pub fn read() -> Result<Pins, Refused> {
        Pins::read_from(&|name| std::env::var(name).ok())
    }

    /// [`Pins::read`] over a source of the switches' values: the
    /// environment's, or a test's.
    ///
    /// # Errors
    /// As [`Pins::read`].
    #[cfg(feature = "pins")]
    pub fn read_from(var: &dyn Fn(&str) -> Option<String>) -> Result<Pins, Refused> {
        let on = |name: &str| var(name).is_some_and(|v| v == "1");
        let threads = var("FERO_PINS_THREADS").map(|v| {
            let why = || Refused::config(format!("FERO_PINS_THREADS is `one`, `group` or `shared`, not `{v}`"));
            Threads::of(&v).ok_or_else(why)
        });
        let dials = var("FERO_PINS_DIALS")
            .map(|v| Dials::read(&v).map_err(|e| Refused::config(format!("FERO_PINS_DIALS: {e}"))));
        Ok(Pins {
            lead: var("FERO_PINS_LEAD").and_then(|v| v.parse().ok()),
            time_steps: on("FERO_PINS_STEPS"),
            report: on("FERO_PINS_REPORT"),
            threads: threads.transpose()?,
            dials: dials.transpose()?,
        })
    }

    /// No switch: a build without the feature `pins`.
    ///
    /// # Errors
    /// None.
    #[cfg(not(feature = "pins"))]
    pub const fn read() -> Result<Pins, Refused> {
        Ok(Pins { lead: None, time_steps: false, report: false, threads: None, dials: None })
    }

    /// The report's lines, as `bare` says them, each count summed over the
    /// kernel threads `views`: each input's steps and all of them together
    /// with their 0.5 us buckets (when the steps were timed), the wakes,
    /// `flow`'s counts, and the `stopped` line.
    #[must_use]
    pub fn report(views: &[View], lost: u64, released: bool) -> Vec<String> {
        let mut out = Vec::new();
        let line = |name: &str, h: &Times| {
            format!(
                "steps {name} {} {} {} {}",
                h.count(),
                h.quantile(500_000),
                h.quantile(990_000),
                h.quantile(1_000_000)
            )
        };
        let times: Vec<_> = views.iter().filter_map(|v| v.steps.as_deref()).collect();
        if !times.is_empty() {
            let mut all = Times::default();
            for (name, h) in steps::pooled(&times) {
                all.pool(&h);
                out.push(line(name, &h));
            }
            out.push(line("all", &all));
            let mut b = String::from("step-buckets");
            for (i, c) in all.buckets.iter().enumerate().filter(|(_, c)| **c > 0) {
                b.push_str(&format!(" {i}:{c}"));
            }
            out.push(b);
        }
        let sum = |f: &dyn Fn(&Stats) -> &AtomicU64| -> u64 {
            views.iter().map(|v| f(&v.stats).load(Ordering::Acquire)).sum()
        };
        out.push(format!("wakes {} steps {}", sum(&|s| &s.wakes), sum(&|s| &s.steps)));
        out.push(format!("flow {} {} {}", sum(&|s| &s.flow[0]), sum(&|s| &s.flow[1]), sum(&|s| &s.flow[2])));
        let pauses: Vec<String> = (0..4).map(|i| sum(&|s| &s.pauses[i]).to_string()).collect();
        out.push(format!(
            "stopped {released} blocks {} pauses {} tape-lost {lost}",
            sum(&|s| &s.blocks),
            pauses.join("/")
        ));
        out
    }
}

/// The founding settings a Node process starts its server with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The project's name.
    pub project: String,
    /// The cluster's addresses, in order.
    pub hosts: Vec<String>,
    /// This server's place in `hosts`.
    pub me: usize,
    /// The dir.
    pub dir: PathBuf,
}

impl Settings {
    /// Reads the settings from one SHAPES 4 value.
    ///
    /// # Errors
    /// `config` when the bytes are not one object of exactly the four keys,
    /// each of its type: `project` and `dir` texts, `hosts` an array of
    /// texts, at least one, and `me` an int that is a place in it.
    pub fn read(bytes: &[u8]) -> Result<Settings, Refused> {
        let bad = |why: &str| Refused::config(format!("the server's settings: {why}"));
        let mut r = Reader::new(bytes);
        let v = r.value_tree().map_err(|e| bad(&format!("not one value ({e:?})")))?;
        if !r.is_done() {
            return Err(bad("bytes after the value"));
        }
        let Value::Object(fields) = v else { return Err(bad("not an object")) };
        let (mut project, mut hosts, mut me, mut dir) = (None, None, None, None);
        for (k, v) in fields {
            match (k.as_str(), v) {
                ("project", Value::Text(t)) if project.is_none() => project = Some(t),
                ("dir", Value::Text(t)) if dir.is_none() => dir = Some(PathBuf::from(t)),
                ("me", Value::Int(n)) if me.is_none() => {
                    me = Some(usize::try_from(n).map_err(|_| bad("me below 0"))?);
                }
                ("hosts", Value::Array(items)) if hosts.is_none() => {
                    let mut list = Vec::with_capacity(items.len());
                    for i in items {
                        let Value::Text(t) = i else { return Err(bad("a host that is not a text")) };
                        list.push(t);
                    }
                    hosts = Some(list);
                }
                (k, _) => {
                    return Err(bad(&format!(
                        "the key {k}, of the wrong type, twice, or not one of project, hosts, me and dir"
                    )))
                }
            }
        }
        let (Some(project), Some(hosts), Some(me), Some(dir)) = (project, hosts, me, dir) else {
            return Err(bad("project, hosts, me and dir are each needed"));
        };
        if hosts.is_empty() {
            return Err(bad("no host"));
        }
        if me >= hosts.len() {
            return Err(bad(&format!("me {me}, not a place among {} hosts", hosts.len())));
        }
        Ok(Settings { project, hosts, me, dir })
    }

    /// The server's options: these settings and the shell's dials, with
    /// the product's stops (pick 6), and a test build's switches.
    fn opts(self, wake: Wake, pins: Pins, threads: Threads) -> Opts {
        let disk: Arc<dyn Disk> = Arc::new(RealDisk);
        let mut links = links::Dials::default();
        let mut raft =
            kernel::Dials { transfer: pins.lead.map(|k| (kernel::Dials::EVERY_GROUP, k)), ..kernel::Dials::default() };
        let mut run = Loop::SHELL;
        if let Some(d) = pins.dials {
            d.set(&mut links, &mut raft, &mut run);
        }
        Opts {
            project: self.project,
            hosts: self.hosts,
            me: self.me,
            dir: self.dir,
            disk,
            lease: lease::Dials::SHELL,
            journal: journal::Dials::SHELL,
            links,
            raft,
            flow: kernel::flow::Dials::default(),
            run,
            tape: tape::Dials::SHELL,
            wake: Some(wake),
            on_lost: lease::stop_process(),
            halt: server::stop_process(),
            early: false,
            asks: None,
            tape_off: false,
            time_steps: pins.time_steps,
            tls: None,
            meter: None,
            threads,
        }
    }
}

/// The buffer a call fills, as the caller gave it.
#[derive(Debug)]
pub enum Buf<'a> {
    /// No buffer: a call that fills none.
    None,
    /// The take room itself, as JavaScript's view of it: filled in place.
    Room,
    /// A buffer of the caller's own: filled through the read room, copied.
    Own(&'a mut [u8]),
}

/// Why a call was refused before it was an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

/// One server for a Node process, and its rooms.
#[derive(Debug)]
pub struct Shell {
    server: Server,
    /// The process's take room, held while this server runs.
    take: Held,
    /// The read room, under `one`.
    read: Room,
    /// A test build's switches, read at the start.
    pins: Pins,
    /// The dials this server runs with, which the report says first.
    dials: Dials,
}

impl Shell {
    /// Starts the server: the start's check, then the dir, boot and the
    /// threads, as `bare` does, the groups on a fixed set of kernel
    /// threads that they share ([`Threads::shared`]); `wake` is what wakes
    /// the main thread: a kernel thread calls it, one at a time, or the
    /// main thread itself at the end of a take.
    ///
    /// # Errors
    /// As [`Server::start`]: a named refusal, boot's, or the disk's; and,
    /// before the server starts, another shell of the process holding the
    /// take room.
    pub fn start(settings: Settings, wake: Wake) -> Result<Shell, Error> {
        let threads = Pins::read().map_err(Error::Refused)?.threads.unwrap_or_else(Threads::shared);
        Shell::start_on(settings, wake, threads)
    }

    /// [`Shell::start`] with the groups on `threads`: a test's, and a test
    /// build's by its switch.
    ///
    /// # Errors
    /// As [`Shell::start`].
    pub fn start_on(settings: Settings, wake: Wake, threads: Threads) -> Result<Shell, Error> {
        crate::start::check().map_err(Error::Refused)?;
        let take = Held::take()?;
        let pins = Pins::read().map_err(Error::Refused)?;
        let opts = settings.opts(wake, pins, threads);
        let dials = Dials::of(&opts.links, &opts.raft, &opts.run);
        let server = Server::start(opts)?;
        Ok(Shell { server, take, read: Room::new(0), pins, dials })
    }

    /// The take room's first byte and its length, for the addon's one
    /// external buffer over it: the process's, the same at every start.
    pub fn take_room(&mut self) -> (*mut u8, usize) {
        (self.take.0.as_mut_ptr(), self.take.0.len())
    }

    /// One line call: its tape kind and its input in SHAPES 10.1's bytes,
    /// and the buffer it fills. Node's word for it: for a call that fills a
    /// buffer, the bytes filled.
    ///
    /// # Errors
    /// A kind the line has no call of, an input that does not read whole
    /// as that kind's event, a buffer missing or given where none is
    /// filled, or a buffer of another size than the input says.
    ///
    /// # Panics
    /// When the kernel thread has stopped (the process is stopping).
    pub fn step(&mut self, kind: u8, input: &[u8], buf: Buf<'_>) -> Result<u64, Refusal> {
        let number = match kind_call(kind) {
            Some(DRAIN) => {
                return Err(Refusal("a drain of the tape: the shell's tape goes to its writer thread".into()))
            }
            Some(n) => n,
            None => return Err(Refusal(format!("kind {kind}, which is no line call"))),
        };
        let e = called(number, input).map_err(|b| Refusal(format!("an input the tape's reader refuses ({b:?})")))?;
        let fills = matches!(e, Event::Take { .. } | Event::Read { .. } | Event::Health { .. });
        let size = match (&e, &buf) {
            (Event::Take { room } | Event::Read { room, .. } | Event::Health { room }, Buf::Room | Buf::Own(_)) => {
                usize::try_from(*room).map_err(|_| Refusal("a buffer past the address space".into()))?
            }
            (_, Buf::None) if !fills => 0,
            _ => {
                return Err(Refusal(format!("a call of kind {kind} given a buffer it does not fill, or none it does")))
            }
        };
        let held = match &buf {
            Buf::None => 0,
            Buf::Room => self.take.0.len(),
            Buf::Own(b) => b.len(),
        };
        if fills && size != held {
            return Err(Refusal(format!("an input that asks {size} bytes of a buffer of {held}")));
        }
        let in_place = matches!(buf, Buf::Room);
        if in_place && !matches!(e, Event::Take { .. }) {
            return Err(Refusal(
                "a read or a read of health into the take room, which a take's items may still fill".into(),
            ));
        }
        if self.server.grouped() {
            // The hub fills the caller's buffer on this thread
            // (spec/SHELL.md 2.15).
            let out = match buf {
                Buf::None => &mut [][..],
                Buf::Room => {
                    self.take.0.ask(size);
                    self.take.0.bytes_mut()
                }
                Buf::Own(b) => b,
            };
            return Ok(self.server.line(&e, number, input, out).expect("io: a server under `group` has a hub"));
        }
        let room = match (&e, in_place) {
            (Event::Take { .. }, true) => {
                let mut room = std::mem::take(&mut self.take.0);
                room.ask(size);
                room
            }
            _ if fills => self.lend_read(size),
            _ => Room::default(),
        };
        let a = self.server.call(Call::of(&e, room).expect("io: a line kind is a line call"));
        if let Some(room) = a.room {
            if in_place {
                self.take.0 = room;
            } else {
                if let Buf::Own(b) = buf {
                    let n = usize::try_from(a.line).expect("io: a call's length fits a usize");
                    b[..n].copy_from_slice(room.filled(a.line));
                }
                self.read = room;
            }
        }
        Ok(a.line)
    }

    /// The read room, grown to at least `size` bytes, asking `size`.
    fn lend_read(&mut self, size: usize) -> Room {
        let mut room = std::mem::take(&mut self.read);
        if room.len() < size {
            room = Room::new(size);
        }
        room.ask(size);
        room
    }

    /// The first `n` bytes of the take room: what a take filled in place,
    /// for a reader in Rust (the tests); JavaScript reads them through its
    /// view.
    #[must_use]
    pub fn taken(&self, n: u64) -> &[u8] {
        self.take.0.filled(n)
    }

    /// The server's first chain number, boot's last plus 1.
    #[must_use]
    pub fn first_chain(&self) -> u64 {
        self.server.first_chain()
    }

    /// Stops the server cleanly, as `bare`'s end of input does: whether
    /// the lock's release found its own record. The take room goes home
    /// after the server has stopped, its memory kept, so a view of it never
    /// dangles and the next start takes into it again.
    ///
    /// With a test build's `FERO_PINS_REPORT=1`, the report then goes on
    /// the error stream: the dials it ran with ([`Dials::said`]), then
    /// [`Pins::report`].
    pub fn stop(self) -> bool {
        if !self.pins.report {
            return self.server.stop();
        }
        let views = self.server.views();
        let tape = Arc::clone(self.server.tape_counts());
        let released = self.server.stop();
        let lines = Pins::report(&views, tape.lost.load(Ordering::Acquire), released);
        let mut err = std::io::stderr().lock();
        let _ = writeln!(err, "{}", self.dials.said());
        for l in lines {
            let _ = writeln!(err, "{l}");
        }
        released
    }
}

/// The tape kinds the line takes (SHAPES 11.10): the line's calls but the
/// drain.
pub const KINDS: [u8; 8] =
    [kind::HAND_IN, kind::TAKE, kind::LISTEN, kind::READ, kind::OPEN, kind::HEALTH, kind::SUB, kind::FRESH];
