//! Saves made of a Node's groups beside its run, a step at a time, and the
//! life after: its groups loaded from the saves, then the rows its journal
//! holds above them, as a take gives them (spec/HEAL.md 2.10; spec/DISK.md
//! 2.7). The files are `wire`'s.

extern crate alloc;

use alloc::collections::BTreeMap;

use kernel::saves::{Save, SaveHead, HEAD, ROWS, TABLES};
use kernel::{NodeIn, Row};
use wire::file::Header;
use wire::snapshot::{head, seal, Head, Own, RowBlocks, Writer};
use wire::tape::{Ends, Group};

/// A saved rows file whole, and the last row handed out as its save began.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub bytes: Vec<u8>,
    pub mark: u64,
}

/// A file being written: its bytes so far, its writer and its mark.
type Part = (Vec<u8>, Option<Writer>, u64);

/// Every group's save under way, and its newest whole.
#[derive(Default)]
pub struct Saves {
    part: BTreeMap<([u8; 16], u16), Part>,
    pub whole: BTreeMap<([u8; 16], u16), File>,
}

impl Saves {
    /// The input that takes `g`'s save one step on, one begun when none is
    /// under way, `mark` the last row handed out.
    pub fn next(&mut self, g: Group, mark: u64) -> NodeIn<'static> {
        let key = (g.resource, g.group);
        let begins = !self.part.contains_key(&key);
        if begins {
            self.part.insert(key, (Vec::new(), None, mark));
        }
        NodeIn::Save { group: g, begins }
    }

    /// What the step gave: whether it ended a save.
    pub fn gave(&mut self, g: Group, save: Save) -> bool {
        let key = (g.resource, g.group);
        let (bytes, w, mark) = self.part.get_mut(&key).expect("a save under way");
        match save {
            Save::Waits => {}
            Save::Head(h) => *w = Some(begin(bytes, g, &h, *mark)),
            Save::Rows(p) => {
                let w = w.as_mut().expect("a head first");
                for (r, x) in p.rows() {
                    w.row(bytes, &r, &x);
                }
            }
            Save::Tables(t) => {
                let sealed = t.end(w.take().expect("a head first"), bytes);
                seal(bytes, &sealed);
                let whole = File { bytes: core::mem::take(bytes), mark: *mark };
                self.whole.insert(key, whole);
                self.part.remove(&key);
                return true;
            }
            Save::Gone => {
                self.part.remove(&key);
            }
        }
        false
    }
}

fn begin(bytes: &mut Vec<u8>, group: Group, h: &SaveHead, mark: u64) -> Writer {
    let head = Head {
        header: Header { epoch: 1, member: [9; 16] },
        own: Own { mark, term: h.hard.0, vote: h.hard.1 },
        group,
        index: h.index,
        term: h.term,
        offset: h.offset,
        voters: &h.config.voters,
        learners: &h.config.learners,
        config_at: h.config.at,
        cursor: &h.cursor,
    };
    Writer::new(bytes, &head)
}

/// The runs of `file`, each its part, its first byte and its bytes.
pub fn runs(file: &[u8]) -> [(u8, u64, &[u8]); 3] {
    let (h, len) = head(file).expect("a head reads");
    let at = usize::try_from(len).unwrap();
    let mut blocks = RowBlocks::new(&h);
    let (len, ended) = blocks.take(&file[at..]).expect("the rows read");
    assert!(ended, "every block of rows at once");
    let to = at + usize::try_from(len).unwrap();
    let place = |n: usize| u64::try_from(n).unwrap();
    [(HEAD, 0, &file[..at]), (ROWS, place(at), &file[at..to]), (TABLES, place(to), &file[to..])]
}

/// What a take gives resource `id`'s restore after its saves in `whole`:
/// every row of the `journal` above its save's mark, numbered from 1.
pub fn above(id: [u8; 16], journal: &[Row], whole: &BTreeMap<([u8; 16], u16), File>) -> Vec<Row> {
    let of = |g: &Group| whole.get(&(g.resource, g.group));
    let rest = journal.iter().filter(|r| r.group.resource == id && of(&r.group).is_none_or(|f| r.chain > f.mark));
    let mut rows: Vec<Row> = rest.cloned().collect();
    for (row, chain) in rows.iter_mut().zip(1..) {
        row.chain = chain;
    }
    rows
}

/// One save of `g` from its first step to its last, each step Node's; none
/// while it waits or no copy of the group is here.
pub fn save(g: Group, mut step: impl FnMut(NodeIn<'_>) -> Save) -> Option<File> {
    let mut own = Saves::default();
    loop {
        let s = step(own.next(g, 0));
        if matches!(s, Save::Waits | Save::Gone) {
            return None;
        }
        if own.gave(g, s) {
            return own.whole.remove(&(g.resource, g.group));
        }
    }
}

/// Gives a restore of table `id` what a take reads: each group's save in
/// `whole`, a run a part, then the rows of `journal` above it in one piece.
pub fn take(id: [u8; 16], journal: &[Row], whole: &BTreeMap<([u8; 16], u16), File>, step: impl FnMut(NodeIn<'_>)) {
    again(id, [0; 2], journal, whole, step);
}

/// The same for groups that have applied the entries to `applied`: of a save
/// no later than those, the head alone.
pub fn again(
    id: [u8; 16],
    applied: [u64; 2],
    journal: &[Row],
    whole: &BTreeMap<([u8; 16], u16), File>,
    mut step: impl FnMut(NodeIn<'_>),
) {
    for (group, applied) in (0..2).zip(applied) {
        let Some(f) = whole.get(&(id, group)) else { continue };
        let all = head(&f.bytes).expect("a head reads").0.index > applied;
        for (part, at, bytes) in runs(&f.bytes).into_iter().take(if all { 3 } else { 1 }) {
            step(NodeIn::Load { group: Group { resource: id, group }, file: (1, 1, 1), part, at, bytes });
        }
    }
    let rows = above(id, journal, whole);
    step(NodeIn::Boot {
        group: Group { resource: id, group: 0 },
        first: 1,
        last: wire::num::len64(&rows),
        end: Ends::Last,
        rows: &rows,
    });
}
