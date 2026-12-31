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
//! thread that holds it is told it is lost, and the other tables go on.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};

use kernel::Row;

use crate::hold::{id_of, Hold, Takes};
use crate::journal::{Feed, Offsets};
use crate::lease::Error;
use crate::look::Watch;
use crate::Refused;

/// A table as this start has it.
#[derive(Debug)]
pub enum Table {
    /// Its take runs: the live holder it waits for, once one is judged.
    Taking(Option<String>),
    /// Held, each group's hold, the rows the take read that no restore
    /// took yet, each group's, and the journal's looks at it.
    Held(Vec<Hold>, [Option<Vec<Row>>; 2], Arc<Watch>),
    /// Lost: another server start took it, or its folder went.
    Lost,
    /// Broken, and why.
    Broken(Refused),
    /// Its take met this start's own disk: what stops the server.
    Stopped(Refused),
}

#[derive(Debug, Default)]
struct State {
    tables: BTreeMap<String, Table>,
    /// Each table's id, as its `start` or the store names it.
    ids: BTreeMap<[u8; 16], String>,
    /// The threads woken at each change.
    bells: Vec<Thread>,
}

/// The tables of one server start.
#[derive(Debug)]
pub struct Tables {
    takes: Takes,
    /// The journal's: where this start's own lines begin next (DISK 2.4's
    /// `own_from`), and where a take's offsets go.
    feed: Arc<Feed>,
    state: Mutex<State>,
    /// The reads of a table's lines so far, each a take's or a restore's
    /// or a read-back's pass: a view for tests.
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
    pub fn bind(&self, t: Thread) {
        self.state().bells.push(t);
    }

    /// The table whose id is `id`, if known.
    #[must_use]
    pub fn name_of(&self, id: [u8; 16]) -> Option<String> {
        self.state().ids.get(&id).cloned()
    }

    /// Notes that `name`'s id is `id`.
    pub fn note(&self, id: [u8; 16], name: &str) {
        let watch = self.with(name, |t| match t {
            Table::Held(_, _, w) => Some(Arc::clone(w)),
            _ => None,
        });
        match watch.flatten() {
            Some(w) => self.watched(name, Some(id), &w),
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
    pub fn want(self: &Arc<Self>, name: &str) -> std::io::Result<()> {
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
    pub fn retake(self: &Arc<Self>, name: &str) -> std::io::Result<()> {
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
        let broken = self.with(name, |t| {
            let Table::Held(holds, _, watch) = t else { return matches!(t, Table::Broken(_)) };
            if self.takes.looks(holds.iter().map(|h| &h.eye)).unwrap_or(false) {
                *t = Table::Broken(why);
                return true;
            }
            self.feed.suspect(Arc::clone(watch));
            false
        });
        broken.unwrap_or(false)
    }

    /// One look at group 0's hold, which a taker makes first, of each table
    /// held. The journal's thread looks again at one that fails, and tells.
    pub fn look(&self) {
        let held = |t: &Table| match t {
            Table::Held(_, _, w) if !w.lost() => Some(Arc::clone(w)),
            _ => None,
        };
        let watches: Vec<Arc<Watch>> = self.state().tables.values().filter_map(held).collect();
        watches.into_iter().filter(|w| !w.holds(0)).for_each(|w| self.feed.suspect(w));
    }

    /// Why `name`'s open waits (spec/SHELL.md 2.8), in four lines: `held`,
    /// its live holder's address, machine id and record; or `broken`, the
    /// refusal's name, the table's folder and the refusal's words. `None`
    /// for neither.
    #[must_use]
    pub fn why(&self, name: &str) -> Option<String> {
        let broken = self.with(name, |t| match t {
            Table::Taking(_) => Some(None),
            Table::Broken(r) => Some(Some((r.name, r.why.replace('\n', " ")))),
            _ => None,
        })??;
        Some(match broken {
            Some((code, why)) => {
                format!("broken\n{code}\n{}\n{why}", self.takes.table(name).display())
            }
            None => {
                let h = self.takes.holder(name)?;
                format!("held\n{}\n{}\n{}", h.address, h.machine, h.record.display())
            }
        })
    }

    /// Runs `f` on `name`'s table, if this start has it.
    pub fn with<T>(&self, name: &str, f: impl FnOnce(&mut Table) -> T) -> Option<T> {
        let mut st = self.state();
        let t = st.tables.get_mut(name)?;
        if matches!(t, Table::Held(_, _, w) if w.lost()) {
            *t = Table::Lost;
        }
        Some(f(t))
    }

    /// The take of `name`, on its own thread: its holder told while it
    /// waits, then what it came to.
    fn take(&self, name: &str) {
        let place = || self.feed.place();
        let waiting = |holder: Option<&str>| {
            let mut st = self.state();
            if let Some(Table::Taking(h)) = st.tables.get_mut(name) {
                if h.as_deref() != holder {
                    *h = holder.map(String::from);
                    st.bells.iter().for_each(Thread::unpark);
                }
            }
        };
        let t = match self.takes.take(name, &place, &waiting) {
            Ok(taken) => {
                self.read_once();
                let mut offsets = Offsets::default();
                taken.rows.iter().for_each(|r| offsets.see(r));
                self.feed.add(offsets);
                let (g0, g1): (Vec<Row>, Vec<Row>) = taken.rows.into_iter().partition(|r| r.group.group == 0);
                let eyes = taken.holds.iter().map(|h| h.eye.clone()).collect();
                let watch = Arc::new(Watch::new(self.takes.clone(), name, eyes));
                self.watched(name, taken.holds.first().and_then(|h| id_of(h.start.table)), &watch);
                Table::Held(taken.holds, [Some(g0), Some(g1)], watch)
            }
            Err(Error::Refused(r)) => Table::Broken(r),
            Err(Error::Disk(e)) => Table::Stopped(Refused::dir_condemned(format!("the take of the table {name}: {e}"))),
        };
        let mut st = self.state();
        st.tables.insert(String::from(name), t);
        st.bells.iter().for_each(Thread::unpark);
    }

    /// Lets every table go (DISK 2.6): each hold's `let-go` line, with
    /// `upto` the chain number where this start's own lines stop, each
    /// flushed. The first error is given, once each hold was tried.
    ///
    /// # Errors
    /// The disk's error.
    pub fn let_go(&self, upto: u64) -> std::io::Result<()> {
        let st = self.state();
        let mut first = Ok(());
        for t in st.tables.values() {
            let Table::Held(holds, _, watch) = t else { continue };
            for h in holds.iter().filter(|_| !watch.lost()) {
                let r = self.takes.let_go(h, upto);
                if first.is_ok() {
                    first = r;
                }
            }
        }
        first
    }
}
