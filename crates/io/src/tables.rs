//! The tables this server start holds (spec/DISK.md 2.3, 2.9, 2.10): each
//! taken once, whole, group 0 first, on a thread of its own, so a take
//! that waits for a live holder holds up no other. The store's thread and
//! the reader's ask for a table by its name and are woken at each change:
//! its holder named, its take done, or failed. A take's rows wait here,
//! each group's, for the restore that takes them; the offsets of its
//! groups go to the journal's thread, for a cut row's field 1, and so do
//! its looks (`look.rs`), by the table's id.
//!
//! A table the journal's thread lost (2.6) is let go of as it stands, its
//! holds closed. It is taken again once the threads that hold it ask, each
//! when every row it wrote is flushed (2.4, `store.rs`).
//!
//! A table whose take is refused, or whose lines do not read while it is
//! held, is broken (2.3): it stays so for the life of this start, every
//! thread that holds it is told it is lost, and the other tables go on. A
//! take that finds no room on the disk begins again once a second.
//!
//! **No disk call is made under the tables' lock** (2.5): the lease's
//! thread takes it at each touch, and the main thread to say why an open
//! waits, so one slow flush there would make this start look hung. What the
//! disk calls of a table held need is in [`Held`], under locks of its own,
//! which only the store's, the reader's and the saver's threads wait for.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use crate::hold::{id_of, Hold, Log, Takes, Waits};
use crate::journal::Feed;
use crate::lease::Error;
use crate::look::Watch;
use crate::offsets::Offsets;
use crate::port::Taker;
use crate::saves::SavedRows;
use crate::segment::{full, AGAIN};
use crate::Refused;

/// A table as this start has it.
#[derive(Debug)]
pub enum Table {
    /// Its take runs, and what it waits for: a live holder, once one is
    /// judged, or room.
    Taking(Option<Waits>),
    /// Held.
    Held(Arc<Held>),
    /// Lost: another server start took it, or its folder went.
    Lost,
    /// Broken, and why.
    Broken(Refused),
    /// Its take met this start's own disk: what stops the server.
    Stopped(Refused),
}

/// A table this start holds.
#[derive(Debug)]
pub struct Held {
    holds: Mutex<Vec<Hold>>,
    logs: Mutex<Vec<Log>>,
    /// The looks at it.
    pub watch: Arc<Watch>,
}

impl Held {
    /// Each group's hold: the store's thread's and the saver's, and the
    /// stop's after them.
    pub fn holds(&self) -> MutexGuard<'_, Vec<Hold>> {
        self.holds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Each group's log: the reader's thread's.
    pub fn logs(&self) -> MutexGuard<'_, Vec<Log>> {
        self.logs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Default)]
struct State {
    tables: BTreeMap<String, Table>,
    /// Each table's id, as its `start` or the store names it.
    ids: BTreeMap<[u8; 16], String>,
    /// The tables that wait for room on the disk, and the system's words.
    full: BTreeMap<String, String>,
    /// The tables whose holder's lines did not read here: their takes wait,
    /// and nothing follows them.
    unread: BTreeSet<String>,
    /// The threads woken at each change.
    bells: Vec<Taker>,
}

/// The tables of one server start.
#[derive(Debug)]
pub struct Tables {
    takes: Takes,
    /// The journal's: where this start's own lines begin next (DISK 2.4's
    /// `own_from`), and where a take's offsets go.
    feed: Arc<Feed>,
    state: Mutex<State>,
    /// The reads of a table's lines so far, each a take's pass or a
    /// restore's: a view for tests.
    reads: AtomicU64,
}

impl Tables {
    /// The tables of the start that takes by `takes`, the ids its boot
    /// read (`ids`) known by name.
    #[must_use]
    pub fn new(takes: Takes, feed: Arc<Feed>, ids: &[(String, [u8; 16])]) -> Arc<Tables> {
        let state = State { ids: ids.iter().map(|(n, id)| (*id, n.clone())).collect(), ..State::default() };
        Arc::new(Tables { takes, feed, state: Mutex::new(state), reads: AtomicU64::new(0) })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The takes.
    #[must_use]
    pub const fn takes(&self) -> &Takes {
        &self.takes
    }

    /// Counts one pass over a table's lines.
    pub fn read_once(&self) {
        self.reads.fetch_add(1, Ordering::Relaxed);
    }

    /// The passes over tables' lines so far ([`Tables::read_once`]).
    #[must_use]
    pub fn reads(&self) -> u64 {
        self.reads.load(Ordering::Relaxed)
    }

    /// Wakes `t` at each change.
    pub fn bind(&self, t: Taker) {
        self.state().bells.push(t);
    }

    /// The table whose id is `id`, if known.
    #[must_use]
    pub fn name_of(&self, id: [u8; 16]) -> Option<String> {
        self.state().ids.get(&id).cloned()
    }

    /// Notes that `name`'s id is `id`.
    pub fn note(&self, id: [u8; 16], name: &str) {
        match self.held(name) {
            Some(h) => self.watched(name, Some(id), &h.watch),
            None => _ = self.state().ids.insert(id, String::from(name)),
        }
    }

    /// Has the journal's thread look at `name`, which this start holds, by
    /// `w` for every id it is known by and for `id`: before a row of it is
    /// written.
    fn watched(&self, name: &str, id: Option<[u8; 16]>, w: &Arc<Watch>) {
        let mut st = self.state();
        st.ids.extend(id.map(|id| (id, String::from(name))));
        for (id, _) in st.ids.iter().filter(|(_, n)| *n == name) {
            self.feed.watch(*id, Arc::clone(w));
        }
    }

    /// Starts `name`'s take, unless it is under way, held or broken.
    ///
    /// # Errors
    /// The system's error when its thread cannot start.
    pub fn want(self: &Arc<Self>, name: &str) -> io::Result<()> {
        let mut st = self.state();
        if st.tables.contains_key(name) {
            return Ok(());
        }
        st.tables.insert(String::from(name), Table::Taking(None));
        drop(st);
        let (me, n) = (Arc::clone(self), String::from(name));
        thread::Builder::new().name("fero-take".into()).spawn(move || me.take(&n))?;
        Ok(())
    }

    /// Takes `name`'s table again, once lost.
    ///
    /// # Errors
    /// As [`Tables::want`].
    pub fn retake(self: &Arc<Self>, name: &str) -> io::Result<()> {
        self.state().tables.remove(name);
        self.takes.forget(name);
        self.want(name)
    }

    /// A read of `name`'s lines failed with `why` while it was held. A look
    /// says whether it is broken, `true`, or lost, which the journal's
    /// thread then finds and tells ([`Feed::suspect`]).
    pub fn unread(&self, name: &str, why: Error) -> bool {
        let why = match why {
            Error::Refused(r) => r,
            Error::Disk(e) => Refused::journal_unreadable(format!("the table {name} does not read: {e}")),
        };
        let held = self.held(name);
        let stands = held.as_ref().is_some_and(|h| h.watch.holds(0) && h.watch.holds(1));
        let broken = self.with(name, |t| match (&*t, held) {
            (Table::Held(now), Some(h)) if Arc::ptr_eq(now, &h) => {
                if stands {
                    *t = Table::Broken(why);
                } else {
                    self.feed.suspect(Arc::clone(&h.watch));
                }
                stands
            }
            _ => matches!(t, Table::Broken(_)),
        });
        broken.unwrap_or(false)
    }

    /// The live start that `name`'s take waits for, by its address; `""` when
    /// none is seen.
    pub(crate) fn holder(&self, name: &str) -> String {
        match self.state().tables.get(name) {
            Some(Table::Taking(Some(w))) => w.address.clone(),
            _ => String::new(),
        }
    }

    /// The lines of the live start that holds `name` do not read here: its
    /// take goes on waiting, and judges them once it holds the table. That
    /// start's address.
    pub(crate) fn unfollow(&self, name: &str) -> String {
        let State { tables, unread, .. } = &mut *self.state();
        // A take done meanwhile has judged them.
        let Some(Table::Taking(Some(w))) = tables.get_mut(name) else { return String::new() };
        unread.insert(String::from(name));
        w.follows = None;
        w.address.clone()
    }

    /// One look at group 0's hold, which a taker makes first, of each table
    /// held. The journal's thread looks again at one that fails, and tells.
    pub fn look(&self) {
        self.all_held().iter().filter(|h| !h.watch.holds(0)).for_each(|h| self.feed.suspect(Arc::clone(&h.watch)));
    }

    /// Each table held and not lost.
    fn all_held(&self) -> Vec<Arc<Held>> {
        let held = |t: &Table| match t {
            Table::Held(h) if !h.watch.lost() => Some(Arc::clone(h)),
            _ => None,
        };
        self.state().tables.values().filter_map(held).collect()
    }

    /// `name`'s table, if this start holds it.
    #[must_use]
    pub fn held(&self, name: &str) -> Option<Arc<Held>> {
        self.with(name, |t| match t {
            Table::Held(h) => Some(Arc::clone(h)),
            _ => None,
        })?
    }

    /// Why `name`'s open waits (spec/SHELL.md 2.8), in four lines: `held`,
    /// or `followed` where its rows are read along here, its live holder's
    /// address, machine id and record; or `full` or `broken`, the refusal's
    /// name, the table's folder and the words. `None` for none of them.
    #[must_use]
    pub fn why(&self, name: &str) -> Option<String> {
        let folder = self.takes.table(name);
        let said =
            |state, code, why: &str| format!("{state}\n{code}\n{}\n{}", folder.display(), why.replace('\n', " "));
        if let Some(why) = self.state().full.get(name) {
            return Some(said("full", "disk-full", why));
        }
        let taking = self.with(name, |t| match t {
            Table::Taking(_) => Ok(()),
            Table::Broken(r) => Err(Some(said("broken", r.name, &r.why))),
            _ => Err(None),
        })?;
        if let Err(broken) = taking {
            return broken;
        }
        let h = self.takes.holder(name)?;
        let follows = !self.state().unread.contains(name) && self.takes.beside(&h.record);
        let state = if follows { "followed" } else { "held" };
        Some(format!("{state}\n{}\n{}\n{}", h.address, h.machine, h.record.display()))
    }

    /// Notes whether `name` waits for room on the disk: `why`, the disk's
    /// error, until it has it.
    pub fn full(&self, name: &str, why: Option<&io::Error>) {
        let full = &mut self.state().full;
        match why {
            Some(e) => _ = full.insert(name.into(), e.to_string()),
            None => _ = full.remove(name),
        }
    }

    /// Runs `f` on `name`'s table, if this start has it, under the tables'
    /// lock: `f` calls no disk.
    pub fn with<T>(&self, name: &str, f: impl FnOnce(&mut Table) -> T) -> Option<T> {
        let mut st = self.state();
        let t = st.tables.get_mut(name)?;
        if matches!(t, Table::Held(h) if h.watch.lost()) {
            *t = Table::Lost;
        }
        Some(f(t))
    }

    /// The take of `name`, on its own thread: its holder told while it
    /// waits, or that it waits for room, then what it came to.
    fn take(&self, name: &str) {
        let place = || self.feed.place();
        let waiting = |now: Option<Waits>| {
            let mut st = self.state();
            match &now {
                // It waits for room until it is held, or a holder is met.
                None if st.full.contains_key(name) => return,
                Some(w) if !w.address.is_empty() => _ = st.full.remove(name),
                _ => {}
            }
            let now = now.map(|w| Waits { follows: w.follows.filter(|_| !st.unread.contains(name)), ..w });
            // Made since this start read the root's ids, it is known by its
            // holder's `start` alone.
            st.ids.extend(now.as_ref().and_then(|w| w.follows).map(|id| (id, String::from(name))));
            if let Some(Table::Taking(was)) = st.tables.get_mut(name) {
                if *was != now {
                    *was = now;
                    st.bells.iter().for_each(Taker::wake);
                }
            }
        };
        let taken = loop {
            match self.takes.take(name, &place, &waiting) {
                Err(Error::Disk(e)) if full(&e) => {
                    self.full(name, Some(&e));
                    waiting(Some(Waits::default()));
                    thread::sleep(AGAIN);
                }
                done => break done,
            }
        };
        let t = match taken {
            Ok(taken) => {
                self.read_once();
                self.feed.add(Offsets::of(&taken.logs));
                taken.logs.iter().filter_map(|log| log.saved.as_deref()).for_each(|rows| self.feed.sized(name, rows));
                let eyes = taken.holds.iter().map(|h| h.eye.clone()).collect();
                let watch = Arc::new(Watch::new(self.takes.clone(), name, eyes));
                self.watched(name, taken.holds.first().and_then(|h| id_of(h.start.table)), &watch);
                Table::Held(Arc::new(Held { holds: Mutex::new(taken.holds), logs: Mutex::new(taken.logs), watch }))
            }
            Err(Error::Refused(r)) => Table::Broken(r),
            Err(Error::Disk(e)) => Table::Stopped(Refused::dir_condemned(format!("the take of the table {name}: {e}"))),
        };
        let mut st = self.state();
        st.full.remove(name);
        st.unread.remove(name);
        st.tables.insert(String::from(name), t);
        st.bells.iter().for_each(Taker::wake);
    }

    /// `name`'s `start` names the saved rows `rows`, which later reads of the
    /// table then load; nothing for a save of a hold that is over.
    ///
    /// # Errors
    /// The disk's error, on a table still held.
    pub(crate) fn saved(&self, name: &str, rows: SavedRows, hard: (u64, u64)) -> io::Result<()> {
        let Some(held) = self.held(name) else { return Ok(()) };
        if self.takes.saved(name, &mut held.holds(), &rows, hard)? {
            self.feed.sized(name, &rows);
            if let Some(log) = held.logs().get_mut(usize::from(rows.group.group)) {
                log.saved = Some(Arc::new(rows));
            }
        }
        Ok(())
    }

    /// Lets every table go (DISK 2.6): each hold's `let-go` line, with
    /// `upto` the chain number where this start's own lines stop, each
    /// flushed. The first error is given, once each hold was tried.
    ///
    /// # Errors
    /// The disk's error.
    pub fn let_go(&self, upto: u64) -> io::Result<()> {
        let mut first = Ok(());
        for held in self.all_held() {
            for h in held.holds().iter() {
                let r = self.takes.let_go(h, upto);
                if first.is_ok() {
                    first = r;
                }
            }
        }
        first
    }
}
