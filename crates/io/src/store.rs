//! The store thread's work (spec/DISK.md 2.9, spec/HEAL.md 2.3, "Wired in
//! Node and `io`"): each ask answered from the table's `start`, taken
//! first, and the store's id objects (SHAPES 6.12), each ask done whole and
//! flushed before it is answered.
//!
//! - A write: the candidate the table's `start` holds, or, with none, the
//!   one asked, marked a candidate in each group's `start` first; a kept id
//!   there answers kept.
//! - [`Store::create`]: the look at group 0's hold; then, for a root alone,
//!   the candidate, with no store; else the exclusive create: the object
//!   written under a side name that carries the root's id and this start's
//!   word, flushed, hard-linked onto `id-<name hash>` (which fails when the
//!   name is taken), the side name unlinked and the folder flushed. The
//!   answer is the id the store holds after it; a kept id in `start`
//!   answers kept with no create.
//! - A keep: the id marked kept in each group's `start`.
//! - A table dropped (spec/DROP.md 4, `gone.rs`): its id marked, looked for,
//!   and its files freed, none of which waits for its table. Every other ask
//!   looks first whether the id it is for is marked, and is answered as a
//!   look is when it is; and a take that finds a marked id frees the table,
//!   and takes the name anew.
//! - [`StoreThread`]: the store thread, one a server, which answers each
//!   kernel thread's asks once the table is taken, each to the thread that
//!   asked, as tape kind 5 (SHAPES 10.4). While a take waits for a live
//!   holder, the asking thread is told the holder's address once each time
//!   it changes (DISK 2.10).
//!
//! **A group lost** (2.6) is taken again once it is asked for: for an open
//! that waits for its id, at once, since no copy of the table runs here; for
//! a table open in the kernel, by the group's thread, when its rows are all
//! flushed (`kthread.rs`), so this start's own lines begin after every line
//! it wrote before (2.4). A keep asked before the loss is dropped: the take
//! then answers what the table holds.
//!
//! **A group given** to another start (2.14) is let go first, by the ask its
//! thread makes in the same way, and then asked for again as one lost.
//!
//! **An ask that finds no room** on the disk (2.3) waits, as a take does:
//! it is done again once a second until there is room, and its open says
//! so. A keep's does not, since its table is open.
//!
//! The name hash is SHAPES 6.1's: [`kernel::name_hash`]'s two FNV-1a 64
//! hashes over the project and the name, as 32 lowercase hex digits.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, Thread};

use kernel::opens::{StoreAsk, CREATE, FREE, GIVE, KEEP, LEAVE, LOOK, MARK, WRITE};
use rule::rule;
use wire::file::Header;
use wire::ids::{put_store_id, read_store_id, StoreId};
use wire::start::Table as Mark;

use crate::dir::Files;
use crate::disk::{found, Disk};
use crate::hold::{id_of, Waits};
use crate::kthread::Halt;
use crate::lease::live_now;
use crate::port::{Bell, PortIn, Taker};
use crate::refuse::Refused;
use crate::root::{hex, link, make_dir, word_name, LOG};
use crate::segment::{full, AGAIN};
use crate::tables::{Held, Table, Tables};

/// What a store ask may meet that is not the disk's error.
#[derive(Debug)]
pub enum Bad {
    /// The disk's error: the server stops, as the journal's does.
    Disk(io::Error),
    /// The object under the name's hash is another project's
    /// (`wrong-project`, SHAPES 6.12 field 2).
    Project(String),
    /// The file under the name's hash holds another name: a collision of
    /// the hash (SHAPES 6.10 field 4). Its refusal's name is the owner's
    /// (HEAL 7.3 item 9).
    Collision(String),
    /// A file that does not read.
    Unread(String),
    /// The table's take met this start's own disk.
    Refused(Refused),
}

impl From<io::Error> for Bad {
    fn from(e: io::Error) -> Self {
        Bad::Disk(e)
    }
}

/// A name's hash, as file names carry it.
#[must_use]
pub fn name_hash(project: &str, name: &str) -> String {
    hex(&kernel::name_hash(project, name))
}

/// The store thread's state: the tables, this start's folder, the
/// store's folder and the side names made in this start.
#[derive(Debug)]
pub struct Store {
    tables: Arc<Tables>,
    files: Files,
    /// The store's folder; none for a root alone (DISK 2.9).
    objects: Option<PathBuf>,
    project: String,
    made: u64,
    /// Whether an ask waits for room, or for another server's close.
    again: bool,
}

impl Store {
    /// The store of `project` at `objects`, none for a root alone, for the
    /// start whose folder is `files`: the folder made if it is not there,
    /// and the side names an earlier start of this root left behind
    /// unlinked, once it does not look live.
    ///
    /// # Errors
    /// The disk's error.
    pub fn open(tables: Arc<Tables>, files: Files, objects: Option<&Path>, project: &str) -> io::Result<Store> {
        let (made, again) = (0, false);
        let s = Store { tables, files, objects: objects.map(Path::to_path_buf), project: project.into(), made, again };
        let Some(objects) = objects else { return Ok(s) };
        let (d, t) = (s.files.disk(), s.tables.takes());
        make_folder(d, objects)?;
        let own = hex(&s.files.member());
        let log = t.root.join(crate::root::DATA).join(LOG);
        for name in d.list(objects)? {
            let Some(word) = side_of(&name, &own).filter(|w| *w != s.files.word()) else { continue };
            if live_now(d, &t.me, t.dials, &log.join(word_name(word)))?.is_none() {
                found(d.remove_file(&objects.join(&name)))?;
            }
        }
        Ok(s)
    }

    /// Puts in the store each of `tables`, by name, that this root holds a copy
    /// of: a root alone founds with no store, and the roots that join it later
    /// ask the store for the id (DISK 2.9). The id is the note's: a `start` may
    /// still name the candidate that lost the name to another server's.
    ///
    /// # Errors
    /// A table that the store holds under another id; the disk's error.
    pub fn join<'a>(&mut self, tables: impl IntoIterator<Item = &'a String>) -> io::Result<()> {
        let Some(objects) = self.objects.clone() else { return Ok(()) };
        for name in tables {
            let Some(id) = self.tables.takes().noted(name)? else { continue };
            let mut there = objects.join(format!("id-{}", name_hash(&self.project, name)));
            let kept = loop {
                if found(self.files.disk().file_id_of(&there))?.is_none() {
                    break self.create(name, id)?;
                }
                if let Some(kept) = self.held(&mut there, name)? {
                    break kept;
                }
            };
            if kept != id {
                let root = self.tables.takes().root.display();
                return Err(io::Error::other(format!(
                    "the table {name} was begun twice, once in {root} by a server alone in its hosts, and once by the \
                     other servers of this hosts list: {} names theirs. The rows of one are not in the other. Start \
                     this server with only its own address in hosts to read what it has, or give it an empty dir to \
                     join the others",
                    there.display()
                )));
            }
        }
        Ok(())
    }

    fn header(&self) -> Header {
        Header { epoch: self.files.word(), member: self.files.member() }
    }

    /// The exclusive create of `name` with `id`: the id the store holds
    /// after it, `id` itself when the name was free, or with no store. A name whose id is
    /// marked gone is free again at the next name in line,
    /// `id-<name hash>.<that id>`: no name is ever taken away.
    ///
    /// # Errors
    /// Another project's object or another name's; the disk's error.
    pub fn create(&mut self, name: &str, id: [u8; 16]) -> Result<[u8; 16], Bad> {
        let Some(objects) = &self.objects else { return Ok(id) };
        let mut bytes = Vec::new();
        let object = StoreId { header: self.header(), project: &self.project, name, id };
        put_store_id(&mut bytes, &object);
        let hash = name_hash(&self.project, name);
        let mut target = objects.join(format!("id-{hash}"));
        let d = self.files.disk();
        // `store-calls.1`: the object is whole before it is named. Off, it
        // is written under its own name, so a cut can leave it torn.
        if !rule!("store-calls.1", true, off = false) {
            return match d.create_new(&target) {
                Ok(h) => {
                    d.write_all_at(&h, 0, &bytes)?;
                    d.sync_all(&h)?;
                    d.sync_dir(objects)?;
                    Ok(id)
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => self.stored(&target, name),
                Err(e) => Err(e.into()),
            };
        }
        self.made += 1;
        let side = objects.join(format!(
            "id-{hash}.{}.{}.{}",
            hex(&self.files.member()),
            word_name(self.files.word()),
            self.made
        ));
        let h = d.create_new(&side)?;
        let written = d.write_all_at(&h, 0, &bytes).and_then(|()| d.sync_all(&h));
        drop(h);
        // `genesis-conditional-create.1`: the create takes only a free
        // name. Off, it is put over what the name held.
        let answer = written.map_err(Bad::from).and_then(|()| loop {
            let linked = rule!("genesis-conditional-create.1", link(d, &side, &target), off = d.rename(&side, &target));
            match linked {
                Ok(()) => break Ok(id),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => break Err(e.into()),
            }
            if let Some(held) = self.held(&mut target, name)? {
                break Ok(held);
            }
        });
        // The side name goes whatever the answer; the off form of `.1`
        // moved it already.
        found(d.remove_file(&side))?;
        d.sync_dir(objects)?;
        answer
    }

    /// The id that `target`, one of `name`'s in the store, holds; none for a
    /// table dropped, and `target` is then the next of them in line.
    fn held(&self, target: &mut PathBuf, name: &str) -> Result<Option<[u8; 16]>, Bad> {
        let id = self.stored(target, name)?;
        // `resource-drop.2`'s `io` site. Off, the name of a table dropped
        // gives its id again.
        if !rule!("resource-drop.2/name", self.tables.is_gone(id)?, off = false) {
            return Ok(Some(id));
        }
        target.set_file_name(format!("id-{}.{}", name_hash(&self.project, name), hex(&id)));
        Ok(None)
    }

    /// The id the store's object `target` holds for `name`.
    fn stored(&self, target: &Path, name: &str) -> Result<[u8; 16], Bad> {
        let d = self.files.disk();
        let bytes = d.read_all(&d.open_read(target)?)?;
        let o = read_store_id(&bytes).map_err(|e| Bad::Unread(format!("{}: {e:?}", target.display())))?;
        if o.project != self.project {
            return Err(Bad::Project(format!(
                "{} holds project {:?}, not {:?}",
                target.display(),
                o.project,
                self.project
            )));
        }
        if o.name != name {
            return Err(Bad::Collision(format!("{} holds the name {:?}, not {name:?}", target.display(), o.name)));
        }
        Ok(o.id)
    }
}

/// Whether `hosts` and the `rendezvous` address name one box
/// (`NodeOpts.one_box`; spec/HEAL.md 2.3, "The one-box check"): `io` reads
/// none of this machine's own addresses, so only a loopback host is this
/// box's (HEAL 6).
#[must_use]
pub fn one_box(hosts: &[String], rendezvous: Option<&std::net::SocketAddr>) -> bool {
    let r = rendezvous.map(ToString::to_string);
    let all: Vec<&str> = hosts.iter().map(String::as_str).chain(r.as_deref()).collect();
    kernel::found::one_box(&all, &[])
}

impl From<Bad> for io::Error {
    fn from(b: Bad) -> io::Error {
        match b {
            Bad::Disk(e) => e,
            Bad::Refused(r) => io::Error::other(r.to_string()),
            Bad::Project(why) | Bad::Collision(why) | Bad::Unread(why) => io::Error::other(why),
        }
    }
}

/// The word of a side name `id-<hash>.<member>.<word>.<n>` of member
/// `own`; none for any other name.
fn side_of(name: &str, own: &str) -> Option<u64> {
    let mut parts = name.strip_prefix("id-")?.split('.');
    let (_, member, word, n) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let whole = member == own && parts.next().is_none() && n.parse::<u64>().is_ok() && word.len() == 16;
    whole.then(|| crate::root::word_of(word)).flatten()
}

/// Makes `path` and each folder above it that is not there, and flushes
/// `path` into its parent, one found there too (see [`crate::root::make`]).
pub(crate) fn make_folder(d: &dyn Disk, path: &Path) -> io::Result<()> {
    let up = path.parent().filter(|p| !p.as_os_str().is_empty());
    match (make_dir(d, path), up) {
        (Err(e), Some(up)) if e.kind() == io::ErrorKind::NotFound => {
            make_folder(d, up)?;
            make_dir(d, path)?;
        }
        (made, _) => made?,
    }
    up.map_or(Ok(()), |up| d.sync_dir(up))
}

/// A kernel thread's ask to the store thread.
#[derive(Clone, Debug)]
pub struct Asked {
    /// What is asked; with no group said, of group 0, which says the table's id.
    ask: StoreAsk,
    /// The chain number every line of the group is below or at, for one
    /// given.
    upto: u64,
    /// Where its answer goes, and the thread's bell.
    to: Sender<Done>,
    bell: Bell,
}

/// What the store thread tells a kernel thread.
#[derive(Debug)]
pub enum Stored {
    /// An ask's answer: tape kind 5's resource, form and id.
    Id(u64, u8, [u8; 16]),
    /// The live server that holds the table an open waits for, by its
    /// address, `""` for a table that is broken or waits for room: the
    /// open's number (DISK 2.3, 2.10), as hand-off form 15.
    Holder(u64, String),
    /// The other starts of this root that live, as hand-off form 29 lists
    /// them: from the lease's thread, when they changed (DISK 2.14).
    Beside(Arc<[u8]>),
}

/// The store's answer to one ask, or what stops the server.
pub type Done = Result<Stored, Halt>;

/// The store thread: it takes each ask, has its table taken, and answers
/// it once taken, done whole and flushed. It parks between asks, unparked
/// by each ask, each end let go and each change of a table (SHELL 2.1), and
/// ends once every end of its asks is gone.
#[derive(Clone, Debug)]
pub struct StoreThread {
    tx: Option<Sender<Asked>>,
    thread: Thread,
    tables: Arc<Tables>,
}

impl StoreThread {
    /// Starts the thread on `store`.
    ///
    /// # Errors
    /// The system's error when the thread cannot start.
    pub fn start(store: Store) -> io::Result<StoreThread> {
        let (tx, rx) = mpsc::channel();
        let tables = Arc::clone(&store.tables);
        let t = thread::Builder::new().name("fero-store".into()).spawn(move || serve(store, &rx))?;
        tables.bind(Taker::Park(t.thread().clone()));
        Ok(StoreThread { tx: Some(tx), thread: t.thread().clone(), tables })
    }

    /// A kernel thread's ends: its asks, and its own queue of their
    /// answers.
    #[must_use]
    pub fn ends(&self) -> Ends {
        let (to, done) = mpsc::channel();
        let (asks, tables) = (self.tx.clone(), Arc::clone(&self.tables));
        Ends { asks, to, done: PortIn::new(done), thread: self.thread.clone(), tables }
    }

    /// The ends of the kernel thread whose bell is `bell`, which is told of the
    /// other starts that live too ([`Stored::Beside`]).
    #[must_use]
    pub fn ends_of(&self, bell: &Bell) -> Ends {
        let ends = self.ends();
        self.tables.tells(ends.to.clone(), bell);
        ends
    }
}

impl Drop for StoreThread {
    fn drop(&mut self) {
        self.tx = None;
        self.thread.unpark();
    }
}

/// A kernel thread's ends of the store thread.
#[derive(Debug)]
pub struct Ends {
    asks: Option<Sender<Asked>>,
    to: Sender<Done>,
    /// The answers, in the order asked.
    pub done: PortIn<Done>,
    thread: Thread,
    tables: Arc<Tables>,
}

impl Ends {
    /// Hands `ask`, of a group whose lines are none past `upto`, to the store
    /// thread, its answer rung on `bell`; false once the thread is gone. What
    /// closed here is left from now on, for the thread to let go: so a copy
    /// that opens after it finds it so.
    pub fn ask(&self, ask: StoreAsk, upto: u64, bell: &Bell) -> bool {
        if ask.form == LEAVE {
            self.tables.leave(&ask.name, ask.group, ask.resource, upto);
        }
        let asked = Asked { ask, upto, to: self.to.clone(), bell: bell.clone() };
        let sent = self.asks.as_ref().is_some_and(|tx| tx.send(asked).is_ok());
        self.thread.unpark();
        sent
    }

    /// The copy of `group` of the table `id`, or the copies of both, load here
    /// ([`Tables::loads`]).
    ///
    /// # Errors
    /// As [`Tables::want`].
    pub(crate) fn loads(&self, id: [u8; 16], group: Option<u16>) -> io::Result<()> {
        self.tables.loads(id, group)
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        self.asks = None;
        self.thread.unpark();
    }
}

/// An ask waiting for its table, and the holder its thread was told.
struct Waiting {
    asked: Asked,
    told: Option<String>,
}

/// Puts `asked` with those that wait: in the place of its thread's ask of
/// the same form and name, if one waits. A name has one open at a time, so
/// that one's was closed, and nothing waits for its answer. An ask about an
/// id, which is of no open, takes no other's place.
fn wait(waiting: &mut Vec<Waiting>, asked: Asked) {
    let same = |w: &&mut Waiting| {
        let (old, new) = (&w.asked.ask, &asked.ask);
        let of_open = !matches!(new.form, MARK | LOOK | FREE);
        of_open && old.form == new.form && old.name == new.name && w.asked.bell.is(&asked.bell)
    };
    match waiting.iter_mut().find(same) {
        Some(w) => *w = Waiting { asked, told: None },
        None => waiting.push(Waiting { asked, told: None }),
    }
}

/// Tells the thread that asked, and rings its bell.
fn tell(asked: &Asked, done: Done) {
    if asked.to.send(done).is_ok() {
        asked.bell.ring();
    }
}

/// The thread's loop: each ask's table wanted, and each ask answered once
/// its table is taken; meanwhile its thread told the holder. An ask that
/// fails answers what stops the server, and the thread stops, so no later
/// ask is done.
fn serve(mut store: Store, rx: &Receiver<Asked>) {
    let mut waiting: Vec<Waiting> = Vec::new();
    loop {
        let mut gone = false;
        loop {
            match rx.try_recv() {
                Ok(mut asked) => {
                    if asked.ask.form == GIVE {
                        if let Err(e) = store.tables.give(&asked.ask.name, asked.ask.group.unwrap_or(0), asked.upto) {
                            return tell(&asked, Err(Bad::Disk(e).halt()));
                        }
                        asked.ask.form = WRITE;
                    }
                    wait(&mut waiting, asked);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    gone = true;
                    break;
                }
            }
        }
        if gone {
            return;
        }
        let mut k = 0;
        while k < waiting.len() {
            let w = &mut waiting[k];
            let ask = &w.asked.ask;
            match store.step(&w.asked, &mut w.told) {
                Step::Wait => k += 1,
                Step::Told(address) => {
                    tell(&w.asked, Ok(Stored::Holder(ask.resource, address)));
                    k += 1;
                }
                Step::Broken => {
                    tell(&w.asked, Ok(Stored::Holder(ask.resource, String::new())));
                    waiting.remove(k);
                }
                Step::Over => {
                    waiting.remove(k);
                }
                Step::Lost if ask.form == KEEP => {
                    waiting.remove(k);
                }
                Step::Lost => {
                    if let Err(e) = store.tables.retake(&ask.name, ask.group.unwrap_or(0)) {
                        return tell(&w.asked, Err(Bad::Disk(e).halt()));
                    }
                    k += 1;
                }
                Step::Done(done) => {
                    let done = done.map(|(form, id)| Stored::Id(ask.resource, form, id)).map_err(Bad::halt);
                    let stop = done.is_err();
                    tell(&waiting.remove(k).asked, done);
                    if stop {
                        return;
                    }
                }
            }
        }
        match std::mem::take(&mut store.again) {
            true => thread::park_timeout(AGAIN),
            false => thread::park(),
        }
    }
}

/// Where an ask stands.
enum Step {
    /// Its table's take runs, its holder told already or none.
    Wait,
    /// Its table's take waits for this holder, or, with `""`, it or its
    /// table waits for room: told.
    Told(String),
    /// Its table is lost.
    Lost,
    /// Done, with no answer.
    Over,
    /// Its table is broken, for the life of this start.
    Broken,
    /// Answered: the answer's form and id, or what stops the server.
    Done(Result<(u8, [u8; 16]), Bad>),
}

/// An ask waits for the live server at `address`, if one is known: told
/// once each time it changes.
fn holder(told: &mut Option<String>, address: Option<String>) -> Step {
    if *told == address {
        return Step::Wait;
    }
    told.clone_from(&address);
    address.map_or(Step::Wait, Step::Told)
}

impl Store {
    /// Ask `w`, as far as its group's take has come.
    fn step(&mut self, w: &Asked, told: &mut Option<String>) -> Step {
        let (a, g) = (&w.ask, w.ask.group.unwrap_or(0));
        if matches!(a.form, MARK | LOOK | FREE | LEAVE) {
            return self.closed(a, w.upto);
        }
        let tables = Arc::clone(&self.tables);
        match tables.is_gone(a.id) {
            Ok(true) => return Step::Done(Ok((LOOK, a.id))),
            looked => match looked.and_then(|_| tables.opens(&a.name, a.resource)) {
                Ok(true) => {}
                Ok(false) => return Step::Over,
                Err(e) => return Step::Done(Err(e.into())),
            },
        }
        let held = tables.with(&a.name, g, |t| {
            Err(match t {
                Table::Taking(Some(Waits { follows: Some(id), .. })) => Step::Done(Ok((KEEP, *id))),
                Table::Taking(w) => holder(told, w.as_ref().map(|w| w.address.clone())),
                Table::Broken(_) => Step::Broken,
                Table::Stopped(r) => Step::Done(Err(Bad::Refused(r.clone()))),
                Table::Lost => Step::Lost,
                Table::Left(_) => Step::Over,
                Table::Held(h) => return Ok(Arc::clone(h)),
            })
        });
        let held = held.unwrap_or(Err(Step::Wait));
        let named = match &held {
            Ok(held) => id_of(held.hold().start.table),
            Err(Step::Done(Ok((_, id)))) => Some(*id),
            Err(_) => None,
        };
        match named.map_or(Ok(None), |id| self.freed(a, id)) {
            Ok(None) => {}
            Ok(Some(address)) => return holder(told, address),
            Err(e) => return self.failed(a, e.into(), told),
        }
        let done = match held {
            Ok(held) => self.ask(a, &held),
            Err(step) => return step,
        };
        match done {
            Ok(done) => {
                tables.full(&a.name, None);
                if let Some((_, id)) = &done {
                    tables.note(*id, &a.name);
                }
                done.map_or(Step::Lost, |done| Step::Done(Ok(done)))
            }
            Err(e) => self.failed(a, e, told),
        }
    }

    /// Ask `a` met `e`: it waits for room, told to an open, or the server
    /// stops.
    fn failed(&mut self, a: &StoreAsk, e: Bad, told: &mut Option<String>) -> Step {
        match e {
            Bad::Disk(e) if full(&e) => {
                self.tables.full(&a.name, Some(&e));
                self.again = true;
                if a.form == KEEP {
                    return Step::Wait;
                }
                holder(told, Some(String::new()))
            }
            e => Step::Done(Err(e)),
        }
    }

    /// Frees the table `a` asks for once its id `id` is marked gone: its last
    /// holder ended before it did. The name is taken anew, or waits for the
    /// live start that holds a group of it still, by its address, `None`
    /// when none is known. Nothing for a table not gone.
    fn freed(&mut self, a: &StoreAsk, id: [u8; 16]) -> io::Result<Option<Option<String>>> {
        if !self.tables.is_gone(id)? {
            return Ok(None);
        }
        let address = self.tables.free(&a.name, id, 0)?;
        match address {
            Some(_) => self.again = true,
            None => _ = self.tables.opens(&a.name, a.resource)?,
        }
        Ok(Some(address))
    }

    /// An ask of a table that closed here, or is being dropped: to let it go, to
    /// mark it, to look whether it is marked, or to free its files; with `upto`
    /// as for one given.
    fn closed(&mut self, a: &StoreAsk, upto: u64) -> Step {
        let done = match a.form {
            MARK => self.tables.takes().mark_gone(a.id).map(|()| Some(a.id)),
            LOOK => self.tables.is_gone(a.id).map(|gone| Some(if gone { a.id } else { [0; 16] })),
            LEAVE => self.tables.let_left(&a.name).map(|()| None),
            // One that holds a group of it still frees it at its own close.
            _ => self.tables.free(&a.name, a.id, upto).map(|_| None),
        };
        match done {
            Ok(id) => id.map_or(Step::Over, |id| Step::Done(Ok((a.form, id)))),
            Err(e) if full(&e) => {
                self.again = true;
                Step::Wait
            }
            Err(e) => Step::Done(Err(e.into())),
        }
    }

    /// One ask of a kernel thread, of a group this start holds: the form and
    /// id its answer names (the module's page), or `None` when a create's
    /// look at the hold (DISK 2.9), or one after a mark that failed, finds
    /// the group lost.
    ///
    /// # Errors
    /// As [`Store::create`], and the disk's error for a mark.
    fn ask(&mut self, a: &StoreAsk, held: &Held) -> Result<Option<(u8, [u8; 16])>, Bad> {
        let tables = Arc::clone(&self.tables);
        let takes = tables.takes();
        let mark = held.hold().start.table;
        let answer = match (a.form, mark) {
            (WRITE | CREATE, Mark::Kept(id)) => (KEEP, id),
            (WRITE, Mark::Candidate(c)) => (WRITE, c),
            (WRITE, Mark::None) => {
                if !tables.mark(&a.name, Mark::Candidate(a.id))? {
                    return Ok(None);
                }
                (WRITE, a.id)
            }
            (CREATE, _) => {
                if !held.hold().eye.holds(&*takes.disk)? {
                    return Ok(None);
                }
                let id = self.create(&a.name, a.id)?;
                // Before the answer opens a copy under the id.
                if !takes.note_copy(&a.name, &held.hold(), id)? {
                    return Ok(None);
                }
                (CREATE, id)
            }
            (KEEP, _) => {
                if !tables.mark(&a.name, Mark::Kept(a.id))? {
                    return Ok(None);
                }
                (KEEP, a.id)
            }
            (form, _) => return Err(Bad::Unread(format!("a store ask of form {form}"))),
        };
        Ok(Some(answer))
    }
}

impl Bad {
    /// What stops the server: a disk error as the journal's does
    /// (`dir-condemned`); an object of another project or name, whose
    /// refusal's name is the owner's (HEAL 7.3 item 9), with no name.
    fn halt(self) -> Halt {
        match self {
            Bad::Disk(e) => Halt::Refused(Refused::dir_condemned(format!("the store: {e}"))),
            Bad::Refused(r) => Halt::Refused(r),
            Bad::Project(why) | Bad::Collision(why) | Bad::Unread(why) => Halt::Unnamed(format!("the store: {why}")),
        }
    }
}
