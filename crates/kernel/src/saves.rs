//! A group's save, and one loaded (spec/HEAL.md 2.10, "What Node does" and
//! "A take loads a save"): Node's half of `snap.rs`'s cut and load.
//!
//! - *A save.* Each [`NodeIn::Save`](crate::node::NodeIn::Save) does one
//!   step of its group's save and answers with a [`Save`], so the caller
//!   gives a save its turns beside the thread's other inputs. While its cut
//!   is open each entry the group applies goes to the cut first.
//! - *A load.* Each [`NodeIn::Load`](crate::node::NodeIn::Load) is a run of
//!   a saved rows file, before the first piece of the restore that asked:
//!   its head, blocks of its rows, then its tables.

use alloc::boxed::Box;
use alloc::vec::Vec;

use wire::num::ix;
use wire::snapshot::{self, Rows};
use wire::tape::Group as TapeGroup;

use crate::node::{Node, IN};
use crate::resource::HELD;
use crate::snap::{Cut, Load, Piece, Size, Tables, PIECE};

/// What one step of a save hands out.
#[derive(Debug, PartialEq, Eq)]
pub enum Save {
    /// Nothing yet: the group has entries to apply first, its config is
    /// joint, or a lapse waits for another thread.
    Waits,
    /// Its cut is open.
    Head(Box<SaveHead>),
    /// Its next rows; often none in the cut's first pass, which only walks.
    Rows(Piece),
    /// Its tables, which end it.
    Tables(Box<Tables>),
    /// No copy of the group is here to save: its table is closed or lost.
    Gone,
}

/// A save's head: SHAPES 9 fields 4 to 6, and what its `start` holds of
/// the copy's Raft (spec/DISK.md 2.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveHead {
    /// The index the rows stand at, and the term there.
    pub index: u64,
    pub term: u64,
    /// The offset of the last record there.
    pub offset: u64,
    /// The copy's Raft term, and its vote in it.
    pub hard: (u64, u64),
    /// The group's config there, never joint.
    pub config: crate::Config,
    /// Each held slot's sequence.
    pub cursor: Vec<(u16, wire::Version)>,
}

/// A group's save under way.
#[derive(Debug)]
pub(crate) enum Saving {
    /// Its cut opens once the group applied up to this index, or to the
    /// log's end where a new leader cut that shorter: the log's last index
    /// as the save began, so every valid entry handed to the journal before
    /// then is in the cut.
    Waits(u64),
    /// Its cut, open.
    Cut(Box<Cut>),
}

/// The parts of a saved rows file a load's run may be (SHAPES 10.4, kind
/// 29): the head, one or more whole blocks of rows, the tables.
pub const HEAD: u8 = 1;
pub const ROWS: u8 = 2;
pub const TABLES: u8 = 3;

/// What a load's run that does not read breaks: the caller checked the file.
const READ: &str = "kernel: a saved rows file's run reads, as the caller's check of the file said (spec/HEAL.md 2.10)";

impl Node {
    /// One step of group `of`'s save, which `begins` one, any under way
    /// dropped.
    pub(crate) fn save(&mut self, of: TapeGroup, begins: bool) -> Save {
        let at = ix(u32::from(of.group));
        let Some(&number) = self.ids.get(&of.resource) else { return Save::Gone };
        let r = self.resources.get_mut(&number).expect("kernel: an id names an open resource");
        let Some(h) = r.groups.get_mut(at).and_then(Option::as_mut) else { return Save::Gone };
        let Some((copy, config)) = self.drive.as_ref().expect(IN).at((of.resource, of.group)) else {
            h.save = None;
            return Save::Gone;
        };
        if begins {
            h.save = Some(Saving::Waits(copy.last));
        }
        let to = match &mut h.save {
            None => return Save::Gone,
            Some(Saving::Cut(cut)) if !cut.done() => {
                let mut p = Piece::new();
                cut.piece(&h.g, &r.chunks, PIECE, &mut p);
                return Save::Rows(p);
            }
            Some(Saving::Cut(_)) => {
                let Some(Saving::Cut(cut)) = h.save.take() else { return Save::Gone };
                return Save::Tables(Box::new(cut.into_tables()));
            }
            Some(Saving::Waits(to)) => *to,
        };
        // An entry kept for a lapse is applied by Raft's count and not by
        // the group's.
        if copy.index < to.min(copy.last) || h.g.applied() < copy.index || config.joint() {
            return Save::Waits;
        }
        let mut cut = Cut::open(&h.g);
        if self.sessions.is(number) {
            self.sessions.saved(of.group, h.g.opts().held, &mut cut);
        }
        let mut records = Vec::new();
        if let Some(homes) = &r.homes {
            if of.group == 0 {
                homes.home.records(&mut records);
            }
            homes.own[at].records(&mut records);
            records.sort_by_key(|&(index, _)| index);
        }
        cut.system(records);
        let head = SaveHead {
            index: cut.index(),
            term: copy.term,
            offset: cut.offset(),
            hard: copy.hard,
            config: config.clone(),
            cursor: cut.cursor().to_vec(),
        };
        h.save = Some(Saving::Cut(Box::new(cut)));
        Save::Head(Box::new(head))
    }

    /// A run `bytes` of group `of`'s saved rows file, its part `part`. One
    /// of a resource closed since the restore was asked is passed over.
    ///
    /// # Panics
    /// The caller's fault: a run that does not read, one out of the file's
    /// order, and one for a group past the save.
    pub(crate) fn load_run(&mut self, of: TapeGroup, part: u8, bytes: &[u8]) {
        let key = (of.resource, of.group);
        let d = self.drive.as_mut().expect(IN);
        if !d.loads(key) {
            return;
        }
        let number = self.ids[&of.resource];
        let r = self.resources.get_mut(&number).expect("kernel: an id names an open resource");
        let h = r.groups[ix(u32::from(of.group))].as_mut().expect(HELD);
        if part == HEAD {
            let (head, _) = snapshot::head(bytes).expect(READ);
            assert!(h.load.is_none(), "kernel: a second save loads over one: the caller's fault");
            if d.begins_at(key, &head) {
                h.load = Some(Load::begin(&mut h.g, &head, r.opened));
                self.unload(number, of.group);
            }
            return;
        }
        let load = h.load.as_mut().expect("kernel: a save's head loads first");
        if part == ROWS {
            let all = Size { rows: u32::MAX, bytes: u32::MAX, places: 0, keys: 0 };
            load.piece(&mut h.g, &mut r.chunks, &mut Rows::new(bytes), all);
            return;
        }
        let t = snapshot::tables(bytes, load.rows()).expect(READ);
        let load = h.load.take().expect(IN);
        load.end(&mut h.g, &mut r.chunks, &t);
        // Its system records go in as its log's do, an index's together, in
        // place of those a copy replaced had.
        if let Some(homes) = &mut r.homes {
            homes.again(of.group);
        }
        let mut records = Vec::new();
        t.system(|index, record| records.push((index, record)));
        for run in records.chunk_by(|a, b| a.0 == b.0) {
            self.fx.system.clear();
            for (_, record) in run {
                self.fx.system.extend_from_slice(record);
            }
            self.system_applied(number, of.group, run[0].0);
        }
        self.fx.system.clear();
        if self.sessions.is(number) {
            self.sessions_loaded(number, of.group, &t);
        }
        self.touch(number);
    }
}
