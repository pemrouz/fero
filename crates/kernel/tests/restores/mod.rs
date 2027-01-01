//! The D30 rows of the raft door (spec/SHELL.md 5.1): a life on a
//! journal, or the disk form's take, restores each copy at its open.

use super::*;

/// The rows a life hands out before it ends: a vote for PEER in term 1,
/// then entries 1 and 2 with 1 committed, each flushed.
pub(super) fn a_life_before() -> Vec<Row> {
    let mut t = T::usual();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (0, 0), 1, Kind::Entries, &[1, 1]));
    let last = *t.journal.keys().last().unwrap();
    t.durable(last);
    t.journal.values().cloned().collect()
}

/// This server in a life on a journal of `rows`, whose first chain number
/// is `first_chain`, restoring each open, `NAME` opened; the restores the
/// open asked.
pub(super) fn a_life_after(rows: &[Row], first_chain: u64) -> (T, Vec<Restore>) {
    common::arm();
    let d = Dials { first_chain, held: true, ..dials() };
    let mut t = T {
        node: Node::new(&opts(ME, &MEMBERS, d)),
        tape: Tape::new(&Header { epoch: 2, member: ME }, 1),
        out: NodeOut::default(),
        journal: rows.iter().map(|r| (r.chain, r.clone())).collect(),
    };
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: IN_GROUPS }));
    let asked = t.out.restores.clone();
    assert_eq!(t.up(TO_PEER, Role::Member, PEER), []);
    assert_eq!(t.up(TO_OTHER, Role::Member, OTHER), []);
    (t, asked)
}

/// D30 (spec/SHELL.md 5.1): a life that began on a journal holding rows restores its copies at the open, as a reopen
/// does: no copy before the restore's last piece, which `Node::copy` shows as
/// far as its restore came, then the copy keeps its vote, its term, its
/// entries and its commit, and `Node::copy` shows it so.
#[test]
fn d30_a_life_on_a_journal_restores_its_copies_at_the_open() {
    let rows = a_life_before();
    let last = rows.last().unwrap().chain;
    let (mut t, asked) = a_life_after(&rows, last + 1);
    assert_eq!(asked, [Restore { resource: id(), last, group: None, applied: [0; 2] }]);
    let none = kernel::CopyView { term: 0, leader: None, leads: false, commit: 0, applied: 0, told: (0, None) };
    assert_eq!((t.node.kept(1, 0), t.node.copy(1, 0)), (None, Some(none)), "no copy before the restore's last piece");
    t.step(NodeIn::Boot { group: asked[0].named(), first: 1, last, end: Ends::Last, rows: &rows });
    assert_eq!(t.node.kept(1, 0), Some((2, 2)), "applied 1, entry 2 above it");
    let want = kernel::CopyView { term: 1, leader: None, leads: false, commit: 1, applied: 1, told: (1, None) };
    assert_eq!(t.node.copy(1, 0), Some(want));
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 1);
    // OTHER's vote in the same term is refused: the copy voted for PEER.
    let s = t.heard(TO_OTHER, &vote(OTHER_ID, ME_ID, 1, (1, 2), false));
    assert_eq!(s, [(TO_OTHER, V::Voted { from: ME_ID, to: OTHER_ID, term: 1, pre: false, refused: true })]);
    // The next row follows the journal's last.
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (1, 2), 2, Kind::Entries, &[1]));
    assert_eq!(t.rows().0.first(), Some(&entry(last + 1, 3, 1)));
}

/// D30 on the disk form (spec/DISK.md 2.3 step 5): this life's own chain
/// numbers start at 1, and the take's rows come numbered from 1 and
/// restore the copy as a life on a journal does; a take that read no row
/// gives one empty last piece, and the copy starts empty.
#[test]
fn d30_a_take_s_rows_come_numbered_from_1() {
    let rows = a_life_before();
    let last = rows.last().unwrap().chain;
    let (mut t, asked) = a_life_after(&rows, 1);
    assert_eq!(asked, [Restore { resource: id(), last: 0, group: None, applied: [0; 2] }], "no row of this life yet");
    t.step(NodeIn::Boot { group: asked[0].named(), first: 1, last, end: Ends::Last, rows: &rows });
    assert_eq!(t.node.kept(1, 0), Some((2, 2)), "applied 1, entry 2 above it");
    let want = kernel::CopyView { term: 1, leader: None, leads: false, commit: 1, applied: 1, told: (1, None) };
    assert_eq!(t.node.copy(1, 0), Some(want));
    let (mut t, asked) = a_life_after(&[], 1);
    assert_eq!(t.node.kept(1, 0), None, "no copy before the restore's last piece");
    t.step(NodeIn::Boot { group: asked[0].named(), first: 1, last: 0, end: Ends::Last, rows: &[] });
    let want = kernel::CopyView { term: 0, leader: None, leads: false, commit: 0, applied: 0, told: (0, None) };
    assert_eq!(t.node.copy(1, 0), Some(want));
}

/// D30: a life on a new journal starts its copies empty at the open and
/// asks no restore.
#[test]
fn d30_on_a_new_journal_the_copies_start_empty() {
    common::arm();
    let mut t = T::new(dials());
    assert_eq!(t.node.kept(1, 0), Some((1, 0)), "first chain 1: nothing to restore");
    t.step(NodeIn::Line(LineCall::Open { name: "totals", options: IN_GROUPS }));
    assert_eq!(t.out.restores, []);
}
