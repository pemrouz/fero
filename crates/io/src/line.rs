//! The addon's safe half (spec/SHELL.md 2.8, "As built at H8"): one server
//! for a Node process, its settings, each line call's input read into an
//! `io` call, and the two rooms. The `node` crate is the boundary alone: it
//! hands this module bytes and buffers and gives JavaScript the answers,
//! so all that can be safe Rust is here, tested with no Node.
//!
//! - **The settings** (pick 2) are one SHAPES 4 object, `{ project, hosts,
//!   me, dir }`, each of its type and no other key, else `config`. Every
//!   dial is the shell's, as `bare` runs with no switch.
//! - **A call** (pick 3) is its tape kind and its input in SHAPES 10.1's
//!   bytes, read as one tape event with `wire`'s reader, whole, so the
//!   addon reads what the world's line writes. Kind 15, the drain, is
//!   refused: the shell's tape goes to its writer thread (2.9).
//! - **The rooms** (pick 4): the take room, one for the process, made at
//!   its first start and kept home here between its servers, which
//!   JavaScript reads through one external buffer and which a take whose
//!   buffer is that view fills in place; and the read room, a server's
//!   own, made anew and larger when a call asks more than it holds,
//!   through which reads, health and any take into another buffer go,
//!   copied out. A read never goes into the take room: `data`'s backing
//!   reads while a take's items are still being told.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use wire::num::put_varint;
use wire::tape::{kind, Event};
use wire::value::Value;
use wire::Reader;

use crate::disk::{Disk, RealDisk};
use crate::kthread::{Call, Loop, Wake};
use crate::room::Room;
use crate::server::{self, Error, Opts, Server};
use crate::{journal, lease, links, tape, Refused};

/// The take room's length: the main thread's 1 MiB (server/DESIGN.md 2.8,
/// pick 13).
pub const TAKE_ROOM: usize = 1 << 20;

/// The process's take room while no server holds it (spec/SHELL.md 2.8,
/// pick 4, and "H8's review fixes", fix 2): made at the first start, then
/// home here between servers, so every server of the process takes into
/// the same bytes and a restart makes no second room.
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
            return Err(Error::Io(std::io::Error::other(
                "io: another server of this process holds the take room: one server for a Node process",
            )));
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
    /// the product's stops (pick 6).
    fn opts(self, wake: Wake) -> Opts {
        let disk: Arc<dyn Disk> = Arc::new(RealDisk);
        Opts {
            project: self.project,
            hosts: self.hosts,
            me: self.me,
            dir: self.dir,
            disk,
            lease: lease::Dials::SHELL,
            journal: journal::Dials::SHELL,
            links: links::Dials::default(),
            raft: kernel::Dials::default(),
            flow: kernel::flow::Dials::default(),
            run: Loop::SHELL,
            tape: tape::Dials::SHELL,
            wake: Some(wake),
            on_lost: lease::stop_process(),
            halt: server::stop_process(),
            early: false,
            asks: None,
            tape_off: false,
            split: false,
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
    /// The read room.
    read: Room,
}

impl Shell {
    /// Starts the server: the start's check, then the dir, boot and the
    /// threads, as `bare` does; `wake` is what the kernel thread calls.
    ///
    /// # Errors
    /// As [`Server::start`]: a named refusal, boot's, or the disk's; and,
    /// before the server starts, another shell of the process holding the
    /// take room.
    pub fn start(settings: Settings, wake: Wake) -> Result<Shell, Error> {
        crate::start::check().map_err(Error::Refused)?;
        let take = Held::take()?;
        let server = Server::start(settings.opts(wake))?;
        Ok(Shell { server, take, read: Room::new(0) })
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
        let mut event = Vec::with_capacity(input.len() + 11);
        event.push(kind);
        put_varint(&mut event, u64::try_from(input.len()).expect("io: a length fits a u64"));
        event.extend_from_slice(input);
        let mut r = Reader::new(&event);
        let e = r.tape_event().map_err(|b| Refusal(format!("an input the tape's reader refuses ({b:?})")))?;
        if !r.is_done() {
            return Err(Refusal("bytes after the input".into()));
        }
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
        let call = match e {
            Event::HandIn(b) => Call::HandIn(b.to_vec()),
            Event::Take { .. } if in_place => {
                let mut room = std::mem::take(&mut self.take.0);
                room.ask(size);
                Call::Take(room)
            }
            Event::Take { .. } => Call::Take(self.lend_read(size)),
            Event::Health { .. } => Call::Health(self.lend_read(size)),
            Event::Read { resource, form, operands, .. } => {
                Call::Read { resource, form, operands: operands.to_vec(), room: self.lend_read(size) }
            }
            Event::Listen { resource, on, fields } => Call::Listen { resource, on, fields: fields.to_vec() },
            Event::Open { name, options } => Call::Open { name: name.into(), options: options.to_vec() },
            Event::Close { resource } => Call::Close { resource },
            Event::Fresh { resource } => Call::Fresh { resource },
            Event::Sub { link, message } => Call::Sub { link, message: message.to_vec() },
            Event::Drain { .. } => {
                return Err(Refusal("a drain of the tape: the shell's tape goes to its writer thread".into()))
            }
            _ => return Err(Refusal(format!("kind {kind}, which is no line call"))),
        };
        let a = self.server.call(call);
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
    pub fn stop(self) -> bool {
        self.server.stop()
    }
}

/// The tape kinds the line takes (SHAPES 11.10): the line's calls but the
/// drain.
pub const KINDS: [u8; 8] =
    [kind::HAND_IN, kind::TAKE, kind::LISTEN, kind::READ, kind::OPEN, kind::HEALTH, kind::SUB, kind::FRESH];
