//! The tables this server start opened (spec/DISK.md 2.3, 2.9, 2.10, 2.14),
//! each group of each as this start has it: a table's groups are taken on a
//! thread of its own, each as it comes free, so one that waits for a live
//! holder holds up no other. The store's thread and the reader's ask for a
//! group by its table's name and are woken at each change: its holder named,
//! its take done, or failed. A take's rows wait here, each group's, for the
//! restore that takes them; the offsets of its groups go to the journal's
//! thread, for a cut row's field 1, and so do its looks (`look.rs`), by the
//! table's id.
//!
//! A group the journal's thread lost (2.6) is let go of as it stands, its
//! hold closed. It is taken again once its thread asks, when every row it
//! wrote is flushed (2.4, `store.rs`). Under the test setting `one` a table
//! is held whole: its groups are lost, and taken again, together.
//!
//! Which start takes a group that is free, and which asks a live holder for
//! one, is the share's to say ([`crate::share`], 2.14).
//!
//! A group whose take is refused, or whose lines do not read while it is
//! held, is broken (2.3): it stays so for the life of this start, its thread
//! is told it is lost, and the others go on. A take that finds no room on
//! the disk begins again once a second.
//!
//! A table that was dropped is forgotten, its holds let go and its files
//! freed (`gone.rs`), and its id is known as gone from then on, so a read of
//! it asked before finds no newer table of the name.
//!
//! **No disk call is made under the tables' lock** (2.5): the lease's
//! thread takes it at each touch, and the main thread to say why an open
//! waits, so one slow flush there would make this start look hung. What the
//! disk calls of a group held need is in [`Held`], under locks of its own,
//! which only the store's, the reader's and the saver's threads wait for.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;

use crate::clock;
use crate::disk;
use crate::hold::{id_of, Hold, Log, Says, Taken, Takes, Waits};
use crate::journal::Feed;
use crate::lease::{live_starts, Error};
use crate::look::Watch;
use crate::naps::Pace;
use crate::offsets::Offsets;
use crate::port::{Bell, Taker};
use crate::root::word_of;
use crate::saves::SavedRows;
use crate::seen::Seen;
use crate::segment::{full, AGAIN};
use crate::share::{asks, share, Evens, Of};
use crate::store::{Done, Stored};
use crate::Refused;

use wire::start::Table as Mark;
use wire::tape::{put_addresses, Group};

/// A group of a table as this start has it.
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
    /// It closed here (DISK 2.6): held until the store's thread lets it go,
    /// and where its own lines stop.
    Left(Option<(Arc<Held>, u64)>),
}

/// A group this start holds.
#[derive(Debug)]
pub struct Held {
    hold: Mutex<Hold>,
    log: Mutex<Log>,
    /// The looks at it, one for both groups of a table held whole.
    pub watch: Arc<Watch>,
}

impl Held {
    /// Its hold: the store's thread's and the saver's, and the stop's after
    /// them.
    pub fn hold(&self) -> MutexGuard<'_, Hold> {
        self.hold.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Its log: the reader's thread's.
    pub fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Each group of a table.
type Groups = [Table; 2];

/// Group `g`'s of two.
pub(crate) fn of(g: u16) -> usize {
    usize::from(g.min(1))
}

#[derive(Debug, Default)]
struct State {
    tables: BTreeMap<String, Groups>,
    /// The tables whose thread runs, which takes each group that waits.
    takers: BTreeSet<String>,
    /// The groups being let go now: no take of them runs meanwhile.
    ending: BTreeSet<Of>,
    /// The last open of each table that asked the store's thread for it, and
    /// the last that closed, by their numbers.
    opens: BTreeMap<String, (u64, u64)>,
    /// Each table's id, as its `start` or the store names it.
    ids: BTreeMap<[u8; 16], String>,
    /// The ids of the tables dropped, as far as this start heard.
    gone: BTreeSet<[u8; 16]>,
    /// The tables that wait for room on the disk, and the system's words.
    full: BTreeMap<String, String>,
    /// The groups whose holder's lines did not read here: their takes wait,
    /// and nothing follows them.
    unread: BTreeSet<Of>,
    /// What the follower knows of each group it follows, for its take.
    seen: BTreeMap<Of, Weak<Mutex<Seen>>>,
    /// The starts the share was last worked out for (DISK 2.14).
    starts: Vec<(u64, String)>,
    /// Where it sends each group that had no holder then and has none yet.
    named: BTreeMap<Of, u64>,
    /// The ask for a group a live start holds.
    evens: Evens,
    /// The threads woken at each change.
    bells: Vec<Taker>,
    /// The addresses of the other starts that live, as hand-off form 29 lists
    /// them, and the kernel threads told.
    beside: Arc<[u8]>,
    told: Vec<(Sender<Done>, Bell)>,
}

impl State {
    /// Each kernel thread is told which other starts live; one that ended is
    /// forgotten.
    fn tell(&mut self) {
        let beside = &self.beside;
        self.told.retain(|(to, bell)| {
            let told = to.send(Ok(Stored::Beside(Arc::clone(beside)))).is_ok();
            bell.ring();
            told
        });
    }

    /// The table `id` was dropped: no name is its.
    fn went(&mut self, id: [u8; 16]) {
        self.gone.insert(id);
        self.ids.remove(&id);
    }

    /// Group `g` of `name` closed here, and was held by `held`: nothing waits
    /// for it any more, and nothing follows it.
    fn left(&mut self, name: &str, g: u16, held: Option<(Arc<Held>, u64)>) {
        if let Some(t) = self.tables.get_mut(name) {
            t[of(g)] = Table::Left(held);
        }
        let group = (String::from(name), g);
        self.unread.remove(&group);
        self.seen.remove(&group);
        self.named.remove(&group);
        self.evens.taken(&group);
    }

    /// Each group whose lines are not known to be broken, and the word of the
    /// live start of `starts` that holds it; `me` is this start.
    fn holders<'a>(&'a self, starts: &'a [(u64, String)], me: u64) -> impl Iterator<Item = (Of, Option<u64>)> + 'a {
        let holder = move |t: &Table| match t {
            Table::Held(h) if !h.watch.lost() => Some(Some(me)),
            Table::Broken(_) | Table::Stopped(_) | Table::Left(_) => None,
            Table::Taking(Some(w)) => Some(starts.iter().find(|(_, address)| *address == w.address).map(|s| s.0)),
            _ => Some(None),
        };
        let each = self.tables.iter().flat_map(|(name, t)| (0..).zip(t).map(move |(g, t)| (name, g, t)));
        each.filter_map(move |(name, g, t)| Some(((name.clone(), g), holder(t)?)))
    }

    /// Whether a live start known to hold groups has two more than this one,
    /// with no disk call.
    fn uneven(&self) -> bool {
        let (mut mine, mut theirs) = (0, BTreeMap::<&str, usize>::new());
        for t in self.tables.values().flatten() {
            match t {
                Table::Held(h) if !h.watch.lost() => mine += 1,
                Table::Taking(Some(w)) if !w.address.is_empty() => *theirs.entry(&w.address).or_default() += 1,
                _ => {}
            }
        }
        theirs.values().any(|n| *n >= mine + 2)
    }

    /// The start of `starts` that the share names for `group`, which is free;
    /// `me` is this start. The share is worked out once the starts are others
    /// or `group` is one it does not know, for every free group at once and
    /// from the holders known before, so that each start comes to the same
    /// one whichever group it finds free first (DISK 2.14).
    fn named(&mut self, mut starts: Vec<(u64, String)>, group: Of, me: u64) -> Option<u64> {
        // A live holder that let a group go is about to stop.
        if let Some(Table::Taking(Some(w))) = self.tables.get(&group.0).map(|t| &t[of(group.1)]) {
            starts.retain(|(_, address)| *address != w.address);
        }
        if self.starts != starts || !self.named.contains_key(&group) {
            let words: Vec<u64> = starts.iter().map(|s| s.0).collect();
            // On their way to those named for them before.
            let mut named = std::mem::take(&mut self.named);
            named.retain(|_, word| words.contains(word));
            let to = |(of, h): (Of, Option<u64>)| {
                let h = h.or_else(|| named.get(&of).copied());
                (of, h)
            };
            let more = share(&words, self.holders(&starts, me).map(to));
            named.extend(more);
            (self.starts, self.named) = (starts, named);
        }
        self.named.get(&group).copied()
    }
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

    /// Of group `g` and its table's other, those that are taken and lost with
    /// it: itself, or both where a table is held whole.
    fn with_it(&self, g: u16) -> Vec<u16> {
        if self.takes.apart {
            vec![g]
        } else {
            vec![0, 1]
        }
    }

    /// The table whose id is `id`, if known.
    #[must_use]
    pub fn name_of(&self, id: [u8; 16]) -> Option<String> {
        let st = self.state();
        st.ids.get(&id).filter(|_| !st.gone.contains(&id)).cloned()
    }

    /// Whether this start heard that the table `id` was dropped.
    #[must_use]
    pub fn gone(&self, id: [u8; 16]) -> bool {
        self.state().gone.contains(&id)
    }

    /// Whether the table `id` was dropped, by what this start heard or the
    /// store holds.
    ///
    /// # Errors
    /// The disk's error.
    pub fn is_gone(&self, id: [u8; 16]) -> io::Result<bool> {
        let gone = self.gone(id) || self.takes.is_marked(id)?;
        if gone {
            self.state().went(id);
        }
        Ok(gone)
    }

    /// The table `name`, whose id is `id`, was dropped and is not open here:
    /// each group of it held here is let go, with `upto` the chain number
    /// where this start's own lines stop, and its files are freed; or, while
    /// another live start holds a group, that one's address ([`Takes::free`]).
    /// A newer table of the name stays.
    ///
    /// # Errors
    /// The disk's error.
    pub fn free(&self, name: &str, id: [u8; 16], upto: u64) -> io::Result<Option<String>> {
        let here = |t: &Table| match t {
            Table::Held(h) | Table::Left(Some((h, _))) => Some(Arc::clone(h)),
            _ => None,
        };
        let here = self.state().tables.get(name).map_or([None, None], |t| t.each_ref().map(here));
        let mut held: Vec<(u16, Arc<Held>)> = (0..).zip(here).filter_map(|(g, h)| Some((g, h?))).collect();
        held.retain(|(_, h)| id_of(h.hold().start.table) == Some(id));
        {
            let st = &mut *self.state();
            st.went(id);
            for (g, _) in &held {
                st.left(name, *g, None);
            }
            if st.tables.get(name).is_some_and(|t| t.iter().all(|t| matches!(t, Table::Left(None)))) {
                st.tables.remove(name);
            }
        }
        self.let_go(name, &held, upto)?;
        self.takes.naps.wake();
        self.takes.free(name, id)
    }

    /// The copies of `name` that open `number` had here closed, of `group` or
    /// of each, their lines none past `upto`: no take of them waits any more,
    /// and the store's thread lets them go ([`Tables::let_left`]). Nothing
    /// where a later open asked for the table already.
    pub fn leave(&self, name: &str, group: Option<u16>, number: u64, upto: u64) {
        let st = &mut *self.state();
        let (asked, closed) = st.opens.entry(String::from(name)).or_default();
        *closed = number.max(*closed);
        if *asked > number {
            return;
        }
        st.full.remove(name);
        for g in group.map_or(0..2, |g| g..g + 1) {
            let held = match st.tables.get(name).map(|t| &t[of(g)]) {
                Some(Table::Held(h)) if !h.watch.lost() => Some((Arc::clone(h), upto)),
                Some(Table::Held(_) | Table::Taking(_) | Table::Lost) => None,
                _ => continue,
            };
            st.left(name, g, held);
        }
    }

    /// Lets go of the groups of `name` that closed here, once none is held
    /// open: both at once, so an open after it takes both at once. One opened
    /// again meanwhile is taken again after it.
    ///
    /// # Errors
    /// The disk's error; as [`Tables::want`].
    pub fn let_left(self: &Arc<Self>, name: &str) -> io::Result<()> {
        let mut held = Vec::new();
        {
            let st = &mut *self.state();
            let Some(t) = st.tables.get_mut(name) else { return Ok(()) };
            if t.iter().any(|t| matches!(t, Table::Held(h) if !h.watch.lost())) {
                return Ok(());
            }
            for (g, t) in (0u16..).zip(t) {
                let Table::Left(left) = t else { continue };
                if let Some((h, upto)) = left.take() {
                    st.ending.insert((String::from(name), g));
                    held.push(([(g, h)], upto));
                }
            }
        }
        let done = held.iter().map(|(h, upto)| self.let_go(name, h, *upto)).fold(Ok(()), io::Result::and);
        let mut st = self.state();
        let mut again = false;
        for ([(g, _)], _) in held {
            st.ending.remove(&(String::from(name), g));
            again |= st.tables.get(name).is_some_and(|t| matches!(t[of(g)], Table::Taking(_)));
        }
        if again {
            self.taker(st, name)?;
        }
        done
    }

    /// Lets go of each of `held`, groups of `name` with no copy here: no look
    /// tells their loss from here, and no save of them is named.
    fn let_go(&self, name: &str, held: &[(u16, Arc<Held>)], upto: u64) -> io::Result<()> {
        self.feed.left(name, held.iter().map(|(g, _)| *g));
        for (_, h) in held {
            let hold = h.hold();
            h.watch.lose(|| ());
            self.feed.unwatch(&h.watch);
            match self.takes.let_go([&*hold], upto.max(hold.start.own_from - 1)) {
                // With no room to say so, they go with this start's end.
                Err(e) if full(&e) => {}
                done => done?,
            }
        }
        Ok(())
    }

    /// Notes that `name`'s id is `id`.
    pub fn note(&self, id: [u8; 16], name: &str) {
        self.state().ids.insert(id, String::from(name));
        for held in (0..2).filter_map(|g| self.held(name, g)) {
            self.watched(name, &held.watch);
        }
    }

    /// Has the journal's thread look at the groups of `name` this start
    /// holds by `w`, for every id the table is known by: before a row of them
    /// is written.
    fn watched(&self, name: &str, w: &Arc<Watch>) {
        for (&resource, _) in self.state().ids.iter().filter(|(_, n)| *n == name) {
            w.groups().for_each(|group| self.feed.watch(Group { resource, group }, Arc::clone(w)));
        }
    }

    /// Starts the take of `name`'s groups, unless they were wanted before.
    ///
    /// # Errors
    /// The system's error when its thread cannot start.
    pub fn want(self: &Arc<Self>, name: &str) -> io::Result<()> {
        let mut st = self.state();
        if st.tables.contains_key(name) {
            return Ok(());
        }
        st.tables.insert(String::from(name), [Table::Taking(None), Table::Taking(None)]);
        self.taker(st, name)
    }

    /// Open `number` asks for `name`: its groups that closed here are wanted
    /// again too, and one not let go yet is held on to. False, and nothing,
    /// for an open that closed since.
    ///
    /// # Errors
    /// As [`Tables::want`].
    pub fn opens(self: &Arc<Self>, name: &str, number: u64) -> io::Result<bool> {
        let mut st = self.state();
        if let Some((asked, closed)) = st.opens.get_mut(name) {
            if number <= *closed {
                return Ok(false);
            }
            *asked = number.max(*asked);
        } else {
            st.opens.insert(String::from(name), (number, 0));
        }
        self.again(st, name, [0, 1]).map(|()| true)
    }

    /// The copy of `group` of the table `id`, or the copies of both, load
    /// here: as [`Tables::opens`].
    ///
    /// # Errors
    /// As [`Tables::want`].
    pub(crate) fn loads(self: &Arc<Self>, id: [u8; 16], group: Option<u16>) -> io::Result<()> {
        match self.name_of(id) {
            Some(name) => self.again(self.state(), &name, group.map_or(vec![0, 1], |g| self.with_it(g))),
            None => Ok(()),
        }
    }

    /// Those of `groups` of `name` that closed here are wanted again.
    fn again(
        self: &Arc<Self>,
        mut st: MutexGuard<'_, State>,
        name: &str,
        groups: impl IntoIterator<Item = u16>,
    ) -> io::Result<()> {
        let Some(tables) = st.tables.get_mut(name) else {
            drop(st);
            return self.want(name);
        };
        let mut takes = false;
        for g in groups {
            if let Table::Left(held) = &mut tables[of(g)] {
                let held = held.take();
                takes |= held.is_none();
                tables[of(g)] = held.map_or(Table::Taking(None), |(h, _)| Table::Held(h));
            }
        }
        if takes {
            return self.taker(st, name);
        }
        Ok(())
    }

    /// Takes group `g` of `name` again, once lost.
    ///
    /// # Errors
    /// As [`Tables::want`].
    pub fn retake(self: &Arc<Self>, name: &str, g: u16) -> io::Result<()> {
        let mut st = self.state();
        let Some(t) = st.tables.get_mut(name) else { return Ok(()) };
        self.with_it(g).into_iter().for_each(|g| t[of(g)] = Table::Taking(None));
        self.taker(st, name)
    }

    /// Starts the thread that takes `name`'s groups, unless it runs: then it
    /// looks at once.
    fn taker(self: &Arc<Self>, mut st: MutexGuard<'_, State>, name: &str) -> io::Result<()> {
        if !st.takers.insert(String::from(name)) {
            drop(st);
            self.takes.naps.wake();
            return Ok(());
        }
        drop(st);
        let (me, n) = (Arc::clone(self), String::from(name));
        thread::Builder::new().name("fero-take".into()).spawn(move || me.take(&n))?;
        Ok(())
    }

    /// A read of the lines of group `g` of `name` failed with `why` while it
    /// was held. A look says whether it is broken, `true`, or lost, which the
    /// journal's thread then finds and tells ([`Feed::suspect`]).
    pub fn unread(&self, name: &str, g: u16, why: Error) -> bool {
        let why = match why {
            Error::Refused(r) | Error::Group(_, r) => r,
            Error::Disk(e) => Refused::journal_unreadable(format!("the table {name} does not read: {e}")),
        };
        let held = self.held(name, g);
        let stands = held.as_ref().is_some_and(|h| h.watch.groups().all(|g| h.watch.holds(g)));
        let broken = self.with(name, g, |t| match (&*t, &held) {
            (Table::Held(now), Some(h)) if Arc::ptr_eq(now, h) => {
                if !stands {
                    self.feed.suspect(Arc::clone(&h.watch));
                }
                stands
            }
            _ => matches!(t, Table::Broken(_)),
        });
        if broken == Some(true) && held.is_some() {
            let _ = self.put(name, self.with_it(g).into_iter().map(|g| (g, Table::Broken(why.clone()))));
        }
        broken.unwrap_or(false)
    }

    /// The live start that the take of group `g` of `name` waits for, by its
    /// address; `""` when none is seen.
    pub(crate) fn holder(&self, name: &str, g: u16) -> String {
        match self.state().tables.get(name).map(|t| &t[of(g)]) {
            Some(Table::Taking(Some(w))) => w.address.clone(),
            _ => String::new(),
        }
    }

    /// Group `g` of `name` is followed, and `seen` is what its follower knows
    /// of it, for as long as it follows.
    pub(crate) fn follows(&self, name: &str, g: u16, seen: &Arc<Mutex<Seen>>) {
        self.state().seen.insert((String::from(name), g), Arc::downgrade(seen));
    }

    /// What the follower of group `g` of `name` knows of it now.
    fn seen(&self, name: &str, g: u16) -> Option<Seen> {
        let seen = self.state().seen.get(&(String::from(name), g))?.upgrade()?;
        let seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
        Some(seen.clone())
    }

    /// The lines of the live start that holds group `g` of `name` do not
    /// read here: its take goes on waiting, and judges them once it holds
    /// the group. That start's address.
    pub(crate) fn unfollow(&self, name: &str, g: u16) -> String {
        let State { tables, unread, .. } = &mut *self.state();
        // A take done meanwhile has judged them.
        let Some(Table::Taking(Some(w))) = tables.get_mut(name).map(|t| &mut t[of(g)]) else { return String::new() };
        unread.insert((String::from(name), g));
        w.follows = None;
        w.address.clone()
    }

    /// A kernel thread, whose bell is `bell`, is told by `to` of the other
    /// starts that live, from now on.
    pub(crate) fn tells(&self, to: Sender<Done>, bell: &Bell) {
        let st = &mut *self.state();
        st.told.push((to, bell.clone()));
        if !st.beside.is_empty() {
            st.tell();
        }
    }

    /// Reads which other starts live, and tells the kernel threads when they
    /// are others than before (DISK 2.14).
    pub fn heed(&self) {
        // Starts that do not read now are read at the next touch.
        let Ok(starts) = self.starts() else { return };
        let mut all: Vec<String> = starts.into_iter().filter(|s| s.0 != self.takes.word).map(|s| s.1).collect();
        all.sort_unstable();
        all.dedup();
        let mut list = Vec::new();
        put_addresses(&mut list, &all);
        let st = &mut *self.state();
        if *st.beside != *list && !(st.beside.is_empty() && all.is_empty()) {
            st.beside = list.into();
            st.tell();
        }
    }

    /// One look at the hold of each group held, group 0's alone of a table
    /// held whole, which a taker makes first. The journal's thread looks
    /// again at one that fails, and tells.
    pub fn look(&self) {
        let first = |w: &Watch| w.groups().next().is_some_and(|g| w.holds(g));
        self.all_held().iter().filter(|h| !first(&h.watch)).for_each(|h| self.feed.suspect(Arc::clone(&h.watch)));
    }

    /// Each group held and not lost.
    fn all_held(&self) -> Vec<Arc<Held>> {
        let held = |t: &Table| match t {
            Table::Held(h) if !h.watch.lost() => Some(Arc::clone(h)),
            _ => None,
        };
        self.state().tables.values().flatten().filter_map(held).collect()
    }

    /// Group `g` of `name`, if this start holds it.
    #[must_use]
    pub fn held(&self, name: &str, g: u16) -> Option<Arc<Held>> {
        self.with(name, g, |t| match t {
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
        let broken = |t: &mut Table| match t {
            Table::Broken(r) => Some(said("broken", r.name, &r.why)),
            _ => None,
        };
        if let Some(why) = (0..2).find_map(|g| self.with(name, g, broken)?) {
            return Some(why);
        }
        (0..2).find_map(|g| {
            self.with(name, g, |t| matches!(t, Table::Taking(_))).filter(|taking| *taking)?;
            let h = self.takes.holder(name, g)?;
            let follows = !self.state().unread.contains(&(String::from(name), g)) && self.takes.beside(&h.record);
            let state = if follows { "followed" } else { "held" };
            Some(format!("{state}\n{}\n{}\n{}", h.address, h.machine, h.record.display()))
        })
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

    /// Runs `f` on group `g` of `name`, if this start opened the table, under
    /// the tables' lock: `f` calls no disk.
    pub fn with<T>(&self, name: &str, g: u16, f: impl FnOnce(&mut Table) -> T) -> Option<T> {
        let mut st = self.state();
        let t = &mut st.tables.get_mut(name)?[of(g)];
        if matches!(t, Table::Held(h) if h.watch.lost()) {
            *t = Table::Lost;
        }
        Some(f(t))
    }

    /// Notes what the takes of `name`'s groups came to, at once, and wakes
    /// who waits. Those that no copy here wants any more.
    fn put(&self, name: &str, groups: impl IntoIterator<Item = (u16, Table)>) -> Vec<u16> {
        let (mut st, mut left) = (self.state(), Vec::new());
        st.full.remove(name);
        for (g, t) in groups {
            let group = (String::from(name), g);
            st.unread.remove(&group);
            st.named.remove(&group);
            st.evens.taken(&group);
            match st.tables.get_mut(name).map(|groups| &mut groups[of(g)]) {
                // What it held of it before, this take is above.
                Some(Table::Left(held)) => {
                    *held = None;
                    left.push(g);
                }
                None => left.push(g),
                Some(was) => *was = t,
            }
        }
        st.bells.iter().for_each(Taker::wake);
        left
    }

    /// The groups of `name` whose take runs; with none, its thread ends.
    fn taking(&self, name: &str) -> Vec<u16> {
        let State { tables, takers, ending, .. } = &mut *self.state();
        let taking = |g: &u16| {
            tables.get(name).is_some_and(|t| matches!(t[of(*g)], Table::Taking(_)))
                && !ending.contains(&(String::from(name), *g))
        };
        let groups: Vec<u16> = (0..2).filter(taking).collect();
        if groups.is_empty() {
            takers.remove(name);
        }
        groups
    }

    /// What the take of group `g` of `name` waits for now, told to who waits.
    fn waits(&self, name: &str, g: u16, now: Option<Waits>) {
        let group = (String::from(name), g);
        // Another start holds it now: the share of all that its last holder
        // left is worked out while that is known.
        let was = self.holder(name, g);
        if !was.is_empty() && now.as_ref().is_some_and(|w| !w.address.is_empty() && w.address != was) {
            self.mine(name, g);
        }
        let mut st = self.state();
        if now.is_none() {
            st.named.insert(group.clone(), self.takes.word);
        } else {
            st.named.remove(&group);
        }
        match &now {
            // It waits for room until it is held, or a holder is met.
            None if st.full.contains_key(name) => return,
            Some(w) if !w.address.is_empty() => {
                st.full.remove(name);
                st.evens.met(&group, clock::steady_ns(), self.takes.dials.settle_ns);
            }
            _ => {}
        }
        let unread = st.unread.contains(&group);
        let now = now.map(|w| Waits { follows: w.follows.filter(|_| !unread), ..w });
        // Made since this start read the root's ids, it is known by its
        // holder's `start` alone.
        st.ids.extend(now.as_ref().and_then(|w| w.follows).map(|id| (id, String::from(name))));
        if let Some(Table::Taking(was)) = st.tables.get_mut(name).map(|t| &mut t[of(g)]) {
            if *was != now {
                *was = now;
                st.bells.iter().for_each(Taker::wake);
            }
        }
    }

    /// The live starts that share this one's groups, each its word and its
    /// address, by their words.
    fn starts(&self) -> io::Result<Vec<(u64, String)>> {
        let t = &self.takes;
        let live = live_starts(&*t.disk, &t.me, t.dials, &t.log())?;
        let beside = live.into_iter().filter(|(_, h)| t.beside(&h.record));
        Ok(beside.map(|(word, h)| (word, h.address)).collect())
    }

    /// Gives the disk back the room that each start whose process is gone had
    /// reserved in its log files and never wrote (DISK 2.8).
    ///
    /// # Errors
    /// The disk's error, where the folder cannot be read. A file whose room
    /// does not go back keeps it.
    pub(crate) fn give_back(&self) -> io::Result<()> {
        let (d, log) = (&*self.takes.disk, self.takes.log());
        let files = d.list(&log)?.into_iter().filter(|name| name.split_once('-').and_then(|n| word_of(n.0)).is_some());
        for name in files {
            // Its writer's while that lives: one that only looks dead may yet
            // write here.
            let _ = d.open_write(&log.join(name)).and_then(|h| match d.hold(&h)? {
                true => disk::give_back(d, &h),
                false => Ok(()),
            });
        }
        Ok(())
    }

    /// Whether group `g` of `name`, which is free, is this start's to take: it
    /// asked for it, or the share names it (DISK 2.14).
    fn mine(&self, name: &str, g: u16) -> bool {
        let group = (String::from(name), g);
        if self.state().evens.out() == Some(&group) {
            return true;
        }
        // With no starts to read, whoever finds it free takes it.
        let Ok(starts) = self.starts() else { return true };
        let named = self.state().named(starts, group, self.takes.word);
        named.is_none_or(|word| word == self.takes.word)
    }

    /// The group this start asks its live holder for, as at `now` (DISK 2.14):
    /// of those in `read`, each with its holder's word, which it follows and
    /// has read to their end, the next of the start with the most.
    pub(crate) fn wants(&self, now: u64, read: impl Iterator<Item = (u64, Of)>) -> Option<Of> {
        let settle = self.takes.dials.settle_ns;
        {
            let mut st = self.state();
            if !st.uneven() {
                st.evens.even();
                return None;
            }
            if st.evens.out().is_some() {
                return None;
            }
        }
        let (starts, me) = (self.starts().ok()?, self.takes.word);
        let words: Vec<u64> = starts.iter().map(|s| s.0).collect();
        let st = &mut *self.state();
        let (from, turn) = asks(&words, st.holders(&starts, me).map(|(_, h)| h), me)?;
        if !st.evens.due(words, turn, now, settle) {
            return None;
        }
        st.evens.ask(read.filter(|(word, _)| *word == from).map(|(_, group)| group), now)
    }

    /// Group `g` of `name`, which has no row of this start's on its way, goes
    /// to the start that asked for it (DISK 2.14): let go, with `upto` the
    /// chain number where this start's own lines stop, and waited for again.
    ///
    /// # Errors
    /// The disk's error; as [`Tables::want`].
    pub fn give(self: &Arc<Self>, name: &str, g: u16, upto: u64) -> io::Result<()> {
        let Some(held) = self.held(name, g) else { return Ok(()) };
        {
            let hold = held.hold();
            // No look tells its loss from here, and no save of it is named.
            held.watch.lose(|| ());
            match self.takes.let_go([&*hold], upto.max(hold.start.own_from - 1)) {
                // With no room to say so, it takes the group back.
                Err(e) if full(&e) => {}
                done => done?,
            }
        }
        self.feed.left(name, [g].into_iter());
        drop(held);
        self.retake(name, g)
    }

    /// The takes of `name`'s groups, on its own thread, until none waits or
    /// the server stopped: each one's holder told while it waits, or that it
    /// waits for room, then what it came to.
    fn take(&self, name: &str) {
        let place = || self.feed.place();
        let waiting = |g: u16, now: Option<Waits>| self.waits(name, g, now);
        let mine = |g: u16| self.mine(name, g);
        let seen = |g: u16| self.seen(name, g);
        let says = Says { own_from: &place, waiting: &waiting, mine: &mine, seen: &seen };
        let mut pace = Pace::default();
        loop {
            let groups = self.taking(name);
            if groups.is_empty() {
                return;
            }
            match self.takes.take(name, &groups, &mut pace, says) {
                Ok(None) => {}
                Ok(Some(taken)) => self.taken(name, taken),
                Err(Error::Disk(e)) if full(&e) => {
                    self.full(name, Some(&e));
                    let free = groups.iter().filter(|&&g| self.takes.holder(name, g).is_none());
                    free.for_each(|&g| waiting(g, Some(Waits::default())));
                    thread::sleep(AGAIN);
                }
                Err(Error::Refused(r)) => _ = self.put(name, groups.iter().map(|&g| (g, Table::Broken(r.clone())))),
                // The next pass goes on with its table's other, where the
                // table is founded and its id, which group 0 keeps, reads.
                Err(Error::Group(g, r)) => {
                    let whole = !self.takes.apart || !matches!(self.takes.kept(name), Ok(Some(_)));
                    let broken = if whole { vec![0, 1] } else { vec![g] };
                    self.put(name, broken.into_iter().map(|g| (g, Table::Broken(r.clone()))));
                }
                Err(Error::Disk(e)) => {
                    let r = Refused::dir_condemned(format!("the take of the table {name}: {e}"));
                    self.put(name, groups.iter().map(|&g| (g, Table::Stopped(r.clone()))));
                }
            }
        }
    }

    /// The groups of `name` a take holds, each one's watch set before its
    /// first row is written.
    fn taken(&self, name: &str, Taken { holds, logs }: Taken) {
        self.read_once();
        self.feed.add(Offsets::of(&logs));
        logs.iter().filter_map(|log| log.saved.as_deref()).for_each(|rows| self.feed.sized(name, rows));
        let id = holds.first().and_then(|h| id_of(h.start.table));
        self.state().ids.extend(id.map(|id| (id, String::from(name))));
        let watch = |holds: &[&Hold]| {
            let eyes = holds.iter().map(|h| (h.group, h.eye.clone())).collect();
            Arc::new(Watch::new(self.takes.clone(), name, eyes))
        };
        let both = (!self.takes.apart).then(|| watch(&holds.iter().collect::<Vec<_>>()));
        let held = |(hold, log): (Hold, Log)| {
            let watch = both.clone().unwrap_or_else(|| watch(&[&hold]));
            self.watched(name, &watch);
            (hold.group, Arc::new(Held { hold: Mutex::new(hold), log: Mutex::new(log), watch }))
        };
        let mut held: Vec<(u16, Arc<Held>)> = holds.into_iter().zip(logs).map(held).collect();
        let left = self.put(name, held.iter().map(|(g, h)| (*g, Table::Held(Arc::clone(h)))));
        held.retain(|(g, _)| left.contains(g));
        if !held.is_empty() {
            // Closed or freed while the take ran, or the server stops: a hold
            // that stands at this start's end goes with it.
            let _ = self.let_go(name, &held, 0);
        }
    }

    /// Marks the table's id `t` in the `start` of each group of `name` held
    /// here (DISK 2.9), group 0's first, which says it for the table; false
    /// when a look finds group 0 lost.
    ///
    /// # Errors
    /// As [`Takes::mark`].
    pub fn mark(&self, name: &str, t: Mark) -> io::Result<bool> {
        for g in 0..2 {
            let Some(held) = self.held(name, g) else { continue };
            if !self.takes.mark(name, &mut held.hold(), t)? && g == 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `name`'s `start` names the saved rows `rows`, which later reads of the
    /// group then load; nothing for a save of a hold that is over.
    ///
    /// # Errors
    /// The disk's error, on a group still held.
    pub(crate) fn saved(&self, name: &str, rows: SavedRows, hard: (u64, u64)) -> io::Result<()> {
        let Some(held) = self.held(name, rows.group.group) else { return Ok(()) };
        let mut hold = held.hold();
        if !held.watch.lost() && self.takes.saved(name, &mut hold, &rows, hard)? {
            self.feed.sized(name, &rows);
            held.log().saved = Some(Arc::new(rows));
        }
        Ok(())
    }

    /// The server stops: its takes end, in a process that may live on, and
    /// every group is let go, with `upto` the chain number where this start's
    /// own lines stop ([`Takes::let_go`]).
    ///
    /// # Errors
    /// The disk's error.
    pub fn stop(&self, upto: u64) -> io::Result<()> {
        let mut held = self.all_held();
        let tables = std::mem::take(&mut self.state().tables);
        held.extend(tables.into_values().flatten().filter_map(|t| {
            if let Table::Left(h) = t {
                h.map(|(h, _)| h)
            } else {
                None
            }
        }));
        self.takes.naps.wake();
        let holds: Vec<_> = held.iter().map(|h| h.hold()).collect();
        self.takes.let_go(holds.iter().map(|h| &**h), upto)
    }
}
