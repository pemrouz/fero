//! A table lost (spec/DISK.md 2.6): another server took its folder, or the
//! folder went. `io`'s look finds it and hands form 15 to each thread that
//! holds the table, before the durable mark of the flush the look followed.
//!
//! The copies here close, so nothing that waited for their rows is ever
//! said. The table stays open to the main thread, its rows as they stand,
//! with no leader: a write judged and not answered is `unknown`, and an ask
//! is told `moved`, to the server that holds the table now, as each
//! subscription a client's link has of it is.
//!
//! The open the app was given still stands, so the step that loses the
//! table asks the store thread for it again, as a first open does. `io`
//! gives that ask once this thread's rows are flushed, and it is answered
//! once `io` holds the table; then the copies come back from its log, the
//! entries the groups here had applied passed over (`consensus/replay.rs`).
//!
//! **Followed** (2.13): the ask may also be answered while another server
//! holds the table, whose log `io` then reads as it grows. Its restore goes
//! on for as long, and form 27 names the holder: reads and subscriptions
//! here, a client's too, are served from the rows, which its pieces bring
//! up to date, and every ask of a row goes to the holder. The restore's last piece ends
//! it, once `io` took the table.
//!
//! **Taken and given** (2.14; `give.rs`). Once `io` holds the group of a table
//! followed it says so, by form 27 with no holder: the restore goes on, and
//! asks wait for it here. A group this server let another start take is asked
//! for again as one lost is, but its rows here are its holder's to the last.
//! What reads either's rows goes on, and so do the table's root calls.
//!
//! **Filled** (2.15). A copy far behind another computer's is replaced by the
//! rows its leader saved: it closes as a lost one does, `io` holds the folder
//! throughout, and the restore begins at those rows.

use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use wire::tape::Group;

use crate::consensus::Fill;
use crate::found::{name_hash, Dir};
use crate::lead::UNKNOWN;
use crate::node::{Fact, Node, NodeOut, IN};
use crate::opens::{Founds, StoreAsk, GIVE, KEEP, WRITE};
use crate::resource::made;

/// A table lost or followed, until a copy of it speaks again.
#[derive(Debug)]
pub(crate) struct Lost {
    /// The live server that holds it, `""` when none is known.
    holder: String,
    stage: Stage,
    /// The wall time of the loss.
    wall: u64,
    /// Whether its rows here go on as its holder's do: it is followed, or was
    /// given (`give.rs`), and not lost.
    goes_on: bool,
}

/// What a table lost waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The store thread's answer.
    Asked,
    /// Its restore, `io` holding it again.
    Held,
    /// The end of its restore, which reads the log of the server of this
    /// member name.
    Follows([u8; 16]),
}

impl Lost {
    /// Whether the store thread's answer is out: no file of it is read here.
    pub(crate) fn asked(&self) -> bool {
        self.stage == Stage::Asked
    }

    /// Whether its rows here go on as its holder's do. With no holder known
    /// one is on its way then: this server, or who it was given to.
    pub(crate) fn goes_on(&self) -> bool {
        self.goes_on
    }
}

impl Node {
    /// Form 15: the live server at `address` holds the table numbered
    /// `number`, `""` when none does. An open that waits for the table says
    /// so (spec/DISK.md 2.10); a table open here is lost, and asked for
    /// again at once. From then on the form says what the ask waits for:
    /// the holder, or, with `""`, nothing more, since the table is broken
    /// (2.3). The home group's Node says so each time, the loss too
    /// (kind 15), so the main thread ends the table's root calls' runs. Of a
    /// group given, the holder's name is all that is news.
    pub(crate) fn holder(&mut self, number: u64, address: &str, out: &mut NodeOut) {
        let Some(r) = self.resources.get_mut(&number) else {
            return self.opens.held_by(number, address);
        };
        let waits = r.lost.as_mut().filter(|l| l.stage == Stage::Asked);
        let wall = match waits {
            Some(l) if l.goes_on && !address.is_empty() => return l.holder = String::from(address),
            waits => waits.map(|l| l.wall),
        };
        let asked = wall.is_some();
        let wall = wall.unwrap_or(self.wall);
        r.lost = Some(Lost { holder: String::from(address), stage: Stage::Asked, wall, goes_on: false });
        if r.holds(0) {
            self.opens.said.push((number, wall));
        }
        self.subs_moved(number, address, out);
        if !asked {
            self.asks_again(number, WRITE, out);
            self.parted(number, out);
        }
        self.roots_unknown(number, out);
    }

    /// The group of table `number` here is the next holder's from here
    /// (`give.rs`).
    pub(crate) fn given(&mut self, number: u64, out: &mut NodeOut) {
        let r = self.resources.get_mut(&number).expect(IN);
        r.lost = Some(Lost { holder: String::new(), stage: Stage::Asked, wall: self.wall, goes_on: true });
        self.asks_again(number, GIVE, out);
        self.parted(number, out);
    }

    /// The store thread is asked for the table numbered `number` again, by
    /// `form`.
    fn asks_again(&self, number: u64, form: u8, out: &mut NodeOut) {
        let r = &self.resources[&number];
        out.stores.push(StoreAsk { resource: number, form, name: r.name.clone(), id: r.id });
    }

    /// The copies here of the table numbered `number` close.
    fn parted(&mut self, number: u64, out: &mut NodeOut) {
        let r = &self.resources[&number];
        let id = r.id;
        let led = r.groups.each_ref().map(|h| h.as_ref().map(|h| h.term.is_some()));
        self.drive.as_mut().expect(IN).close(id);
        self.unkept(number);
        let r = self.resources.get_mut(&number).expect(IN);
        for (group, h) in (0u16..).zip(&mut r.groups) {
            let Some(h) = h else { continue };
            h.save = None;
            // One half loaded holds the save's index with part of its rows:
            // it is made again, to begin at a save or at the whole log, with
            // what the open gave it.
            if h.load.is_some() {
                let rows = h.g.keeps_rows();
                mem::replace(h, made(id, group, &self.index_key)).g.leave(&mut r.chunks);
                h.g.keep_rows(rows);
            }
        }
        self.sessions_opened(number);
        self.set_level(number);
        for (group, led) in (0u16..).zip(led) {
            let Some(led) = led else { continue };
            if led {
                self.fact(None, &id, group, &Fact::Lost, out);
            }
            self.fact(None, &id, group, &Fact::Leader { leader: None }, out);
        }
    }

    /// Form 27: the restore of the table numbered `number` goes on with the
    /// lines of the live server at `address`, or, with `""`, to its end, since
    /// `io` holds the table. For a table with no restore under way, as one
    /// closed or lost since, it says nothing.
    pub(crate) fn follows(&mut self, number: u64, address: &str, out: &mut NodeOut) {
        let Some(r) = self.resources.get_mut(&number) else { return };
        if !self.drive.as_ref().expect(IN).restores(&r.id) {
            return;
        }
        let follows = || Stage::Follows(name_hash(&self.project, address));
        let stage = if address.is_empty() { Stage::Held } else { follows() };
        r.lost = Some(Lost { holder: String::from(address), stage, wall: self.wall, goes_on: true });
        // The reads stand, and a fresh one that waits goes to the holder.
        if let Some(to) = self.moved_to(address) {
            self.rounds_over(number, None, Some(to), out);
        }
        self.indexes_again(number, out);
    }

    /// The live server that holds the table numbered `number`, lost or
    /// followed here, if one is known. The holder followed is none from when
    /// the link to it ends: it may have ended too, and the next one's `start`
    /// is read soon, or that link is up again (spec/DISK.md 2.14).
    pub(crate) fn holder_of(&self, number: u64) -> Option<&str> {
        let l = self.resources[&number].lost.as_ref()?;
        let gone = match l.stage {
            Stage::Asked => false,
            Stage::Held => true,
            Stage::Follows(name) => self.links.sibling_fell(&name),
        };
        (!gone && !l.holder.is_empty()).then_some(&l.holder)
    }

    /// The link to the server whose log the table numbered `number` follows
    /// here, while one is up.
    pub(crate) fn followed_on(&self, number: u64) -> Option<u32> {
        let Stage::Follows(name) = self.resources[&number].lost.as_ref()?.stage else { return None };
        self.links.sibling(&name)
    }

    /// Each root call of the table `number`, which this server says it
    /// waits for (kind 15), is answered `unknown`: no loss of a group ends
    /// one, and its run's own asks could wait here for good. The main
    /// thread ends the run. A call not handed up yet goes up no more; the
    /// end of one that was may be on its way, and is dropped.
    pub(crate) fn roots_unknown(&mut self, number: u64, out: &mut NodeOut) {
        let gone: Vec<_> = self.roots.iter().filter(|(_, &(n, _))| n == number).map(|(&at, &(_, o))| (at, o)).collect();
        self.roots.retain(|_, &mut (n, _)| n != number);
        self.opens.root_ended |= !gone.is_empty();
        for ((link, ask), owed) in gone {
            self.going.retain(|g| (g.1, g.2) != (link, ask));
            self.answer_code(link, ask, UNKNOWN, owed.then_some(number), out);
        }
    }

    /// The open resource whose id is `id`, but one lost that waits for its
    /// folder: a restore of it that finds the folder not held says it is
    /// lost. A view.
    #[must_use]
    pub fn held(&self, id: &[u8; 16]) -> Option<u64> {
        self.ids.get(id).copied().filter(|n| self.resources[n].lost.as_ref().is_none_or(|l| !l.asked()))
    }

    /// The store's answer of `form` to [`Node::holder`]'s ask: `io`
    /// holds the table, whose id is `id`. A folder that is another table's
    /// by now stays lost. The answer to a founder's keep, made before the
    /// loss and read after it, cannot be told from it, and need not be: the
    /// restore it asks too early finds the table not held, and `io` says it
    /// is lost, so it is asked for once more.
    pub(crate) fn taken_again(&mut self, number: u64, form: u8, id: [u8; 16]) {
        let Some(r) = self.resources.get_mut(&number) else { return };
        let Some(lost) = r.lost.as_mut().filter(|l| l.stage == Stage::Asked && r.id == id) else { return };
        lost.stage = Stage::Held;
        // Another server may have founded it meanwhile.
        if form == KEEP {
            r.founds = Founds::No;
            self.opens.holds(&r.name, Dir::Id(id));
        }
        let founds = matches!(r.founds, Founds::First(_));
        let (group, applied) = r.stands();
        self.drive.as_mut().expect(IN).open(id, group, (!founds, founds), applied);
        // The home entry that says this server makes a group applies once in
        // a life, and the group's first line may be lost with the table.
        self.grow_makes(number);
        self.touch(number);
    }

    /// Saved rows of group `of` that came whole from its leader replace the
    /// copy here (spec/DISK.md 2.15). The table waits for its restore as one
    /// taken again does, and its rows stand as its holder's do.
    pub(crate) fn filled(&mut self, of: Group, index: u64, hard: (u64, u64), out: &mut NodeOut) {
        let (id, number) = (of.resource, self.ids[&of.resource]);
        self.parted(number, out);
        let r = self.resources.get_mut(&number).expect(IN);
        r.lost = Some(Lost { holder: String::new(), stage: Stage::Held, wall: self.wall, goes_on: true });
        let (held, applied) = r.stands();
        self.drive.as_mut().expect(IN).restore(id, held, true, applied);
        out.fills.push(Fill::Take { group: of, index, hard });
        self.touch(number);
    }
}
