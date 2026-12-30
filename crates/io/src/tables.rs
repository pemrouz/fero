//! The tables this server start holds (spec/DISK.md 2.3, 2.9, 2.10): each
//! taken once, whole, group 0 first, on a thread of its own, so a take
//! that waits for a live holder holds up no other. The store's thread and
//! the reader's ask for a table by its name and are woken at each change:
//! its holder named, its take done, or failed. A take's rows wait here,
//! each group's, for the restore that takes them; the offsets of its
//! groups go to the journal's thread, for a cut row's field 1.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};

use kernel::Row;

use crate::hold::{id_of, Hold, Takes};
use crate::journal::{Feed, Offsets};
use crate::lease::Error;
use crate::Refused;

/// A table as this start has it.
#[derive(Debug)]
pub enum Table {
    /// Its take runs: the live holder it waits for, once one is judged.
    Taking(Option<String>),
    /// Held, each group's hold, and the rows the take read that no
    /// restore took yet, each group's.
    Held(Vec<Hold>, [Option<Vec<Row>>; 2]),
    /// Its take failed: what stops the server.
    Failed(Refused),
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
        self.state().ids.insert(id, String::from(name));
    }

    /// Starts `name`'s take, unless it is under way, held or failed.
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

    /// Runs `f` on `name`'s table, if this start has it.
    pub fn with<T>(&self, name: &str, f: impl FnOnce(&mut Table) -> T) -> Option<T> {
        self.state().tables.get_mut(name).map(f)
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
                if let Some(id) = taken.holds.first().and_then(|h| id_of(h.start.table)) {
                    self.note(id, name);
                }
                Table::Held(taken.holds, [Some(g0), Some(g1)])
            }
            Err(Error::Refused(r)) => Table::Failed(r),
            Err(Error::Disk(e)) => Table::Failed(Refused::dir_condemned(format!("the take of the table {name}: {e}"))),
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
            if let Table::Held(holds, _) = t {
                for h in holds {
                    let r = self.takes.let_go(h, upto);
                    if first.is_ok() {
                        first = r;
                    }
                }
            }
        }
        first
    }
}
