//! The restore table (spec/SHELL.md 2.5 and 2.6, spec/DISK.md 2.3): the
//! journal reader's side of a reopen's restore and of Raft's read-backs,
//! against the kernel's own input, the kernel unchanged.
//!
//! Node runs over this crate's journal thread: each step's rows go to the
//! journal, and each mark comes back as `Durable`. A root that had a life
//! before holds that life's rows. This life takes each table as its first
//! restore or read-back asks for it; the open's restore gives the rows the
//! take read. The resource closed and opened again asks a restore
//! (`NodeOut.restores`); the reader reads the table's rows again, the
//! ranges each group's `start` names and then this life's own lines across
//! segment ends to the durable mark, and gives tape kind 6's pieces,
//! numbered from 1 in the order read, which Node takes as its `Boot`
//! input: its copy keeps its vote and its entries.

mod common;

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::RealDisk;
use ::io::journal::{Buffer, Dials as JDials, Journal, Start};
use ::io::parts::BackRead;
use ::io::reader::{JournalReader, LogAsk, Piece};
use ::io::tables::Tables;
use ::io::tape::Trace;
use ::io::Refused;
use common::jr::{boots, mark, send, Machine, Opened, Rows, GA, GB, GC};
use kernel::flow::Ask;
use kernel::{name_hash, Back, Dials, Feed, LineCall, Node, NodeIn, NodeOpts, NodeOut, Restore, Row, RowBody, Tape};
use wire::answer::Member;
use wire::frame;
use wire::link::{put_hello, Hello};
use wire::raft::{self as rv, AppendHead, Data, Head, Kind, Vote};
use wire::start::{Range, Table};
use wire::tape::{Ends, Group, Hand, Header};

/// Dials small enough that a few dozen of Node's rows cross segment ends
/// and fill several pieces: segments of 1 KiB, a margin of 384 bytes,
/// rounds of 256, rows of 128 at most, pieces of 256.
const TINY: JDials = JDials { segment: 1 << 10, margin: 384, cap: 256, row: 128, piece: 256, save: 64 << 20 };

/// This server and its two peers, as the kernel's raft-door table has them.
const ME: [u8; 16] = [1; 16];
const PEER: [u8; 16] = [9; 16];
const OTHER: [u8; 16] = [8; 16];
const ME_ID: u64 = 30;
const PEER_ID: u64 = 10;
const OTHER_ID: u64 = 20;
const MEMBERS: [Member<'static>; 3] = [
    Member { peer: ME_ID, id: ME, address: "me:1" },
    Member { peer: PEER_ID, id: PEER, address: "peer:2" },
    Member { peer: OTHER_ID, id: OTHER, address: "other:3" },
];
const TO_PEER: u32 = 2;
const TO_OTHER: u32 = 3;
const NAME: &str = "orders";

fn id() -> [u8; 16] {
    name_hash("shop", NAME)
}

/// The root's id of `NAME`, founded in an earlier life, so its open
/// restores at once (spec/HEAL.md 2.3, "Wired in Node and `io`").
const KNOWN: &[kernel::Known<'static>] = &[kernel::Known::kept(NAME, name_hash("shop", NAME))];

/// A resource's two groups, as two kernel threads hold them under `group`.
const D0: Group = Group { resource: [0xd; 16], group: 0 };
const D1: Group = Group { resource: [0xd; 16], group: 1 };

/// The tables of these rows, each its name and its id: `NAME`'s, the
/// journal tables' three, and `D0`'s.
fn tables() -> Vec<(String, [u8; 16])> {
    [(NAME, id()), ("a", GA.resource), ("b", GB.resource), ("c", GC.resource), ("d", D0.resource)]
        .map(|(n, id)| (String::from(n), id))
        .to_vec()
}

/// A life before: it takes every table and keeps its id, as the store
/// does at a founding, and starts its journal at its first chain number.
fn before(m: &mut Machine, dials: JDials) -> (Opened, Journal, Rows) {
    let (_d, o) = m.life().unwrap();
    for (name, id) in tables() {
        let mut t = common::take_table(&o.takes, &name, &|| o.own_from(), &|_| {}).unwrap();
        if t.holds[0].start.table == Table::None {
            common::mark_table(&o.takes, &name, &mut t.holds, Table::Kept(id)).unwrap();
        }
    }
    let j = Journal::start(o.files(), Start { next: o.next, ..Start::default() }, dials).unwrap();
    let r = Rows::from(o.next);
    (o, j, r)
}

/// This life: its journal on `dials` from its first chain number, and its
/// reader over its tables, each taken as a restore or a read-back first
/// asks for it.
fn this(m: &mut Machine, dials: JDials) -> (Opened, Journal, JournalReader, Arc<Tables>) {
    let (_d, o) = m.life().unwrap();
    let j = Journal::start(o.files(), Start { next: o.next, ..Start::default() }, dials).unwrap();
    let tables = Tables::new(o.takes.clone(), j.feed(), &tables());
    (o, j, JournalReader::new(Arc::clone(&tables), dials.piece), tables)
}

/// Waits out `f` while it gives `None`: a table's take that still runs.
fn waited<T>(mut f: impl FnMut() -> Result<Option<T>, Refused>) -> Result<T, Refused> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(t) = f()? {
            return Ok(t);
        }
        assert!(Instant::now() < end, "the table's take never ended");
        thread::sleep(Duration::from_millis(1));
    }
}

/// Restores asked together, answered once their table is taken.
fn restored(reader: &JournalReader, asks: &[(Restore, u64)]) -> Result<Vec<Vec<Piece>>, Refused> {
    let asks: Vec<(&Restore, u64)> = asks.iter().map(|(r, m)| (r, *m)).collect();
    Ok(common::restores(reader, &asks)?.into_iter().map(boots).collect())
}

/// One restore, answered once its table is taken.
fn restore(reader: &JournalReader, r: &Restore, mark: u64) -> Result<Vec<Piece>, Refused> {
    waited(|| reader.restore(r, mark)).map(boots)
}

/// One read-back, answered once its table is taken.
fn back(reader: &JournalReader, b: &Back, mark: u64) -> Result<Option<BackRead>, Refused> {
    waited(|| reader.back(b, mark))
}

/// The opens' restores of `groups`' resources, each both groups, before
/// this life writes a row of them: the rows each take read.
fn opened(reader: &JournalReader, groups: &[Group]) -> Vec<Vec<Row>> {
    groups
        .iter()
        .map(|g| {
            let r = Restore { resource: g.resource, last: 0, group: None, anew: true };
            let pieces = restore(reader, &r, 0).unwrap_or_else(|e| panic!("{g:?}'s open: {e}"));
            pieces.into_iter().flat_map(|p| p.rows).collect()
        })
        .collect()
}

/// `rows` numbered from 1, as a restore numbers what it read.
fn numbered<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Vec<Row> {
    (1..).zip(rows).map(|(chain, r)| Row { chain, ..r.clone() }).collect()
}

/// The rows of group `g`.
fn of(rows: &[Row], g: Group) -> Vec<&Row> {
    rows.iter().filter(|r| r.group == g).collect()
}

fn head(from: u64, to: u64, term: u64) -> Head {
    Head { group: Group { resource: id(), group: 0 }, incarnation: 0, from, to, term }
}

fn hello(member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    let h = Hello::member("shop", 1, member, [0; 16], [5; 16]);
    put_hello(&mut m, &h).unwrap();
    m[6..].to_vec()
}

fn framed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    f.extend_from_slice(messages);
    frame::seal(&mut f, 1, &[]).unwrap();
    f
}

fn vote(from: u64, term: u64, last: (u64, u64)) -> Vec<u8> {
    let mut m = Vec::new();
    let v = Vote { head: head(from, ME_ID, term), last_term: last.0, last_index: last.1, pre: false, transfer: false };
    rv::put_vote(&mut m, &v).unwrap();
    m
}

/// An `APPEND` from `PEER` in term 1 of Raft's own entries, `n` of them
/// after `prev`.
fn append(prev: u64, commit: u64, n: u64) -> Vec<u8> {
    let mut m = Vec::new();
    let a = AppendHead {
        head: head(PEER_ID, ME_ID, 1),
        prev_term: u64::from(prev > 0),
        prev_index: prev,
        commit,
        kind: Kind::Entries,
        context: None,
    };
    let at = rv::begin_append(&mut m, &a, n);
    for _ in 0..n {
        rv::put_entry(&mut m, 1, Data::Empty);
    }
    rv::end_append(&mut m, at, &a).unwrap();
    m
}

/// Node over the journal thread, and every row it handed out.
struct Run {
    node: Node,
    tape: Tape,
    out: NodeOut,
    journal: Journal,
    mark: u64,
    handed: Vec<Row>,
    restores: Vec<Restore>,
}

impl Run {
    /// Node with `NAME` open and both peers' links up. The journal holds a
    /// life before, so the open asks a restore, which `reader` answers.
    fn new(journal: Journal, reader: &JournalReader, first_chain: u64) -> Run {
        let opts = NodeOpts {
            project: "shop",
            member: ME,
            disk: ME,
            seed: [7; 16],
            index_key: kernel::index::Key::FIXED,
            members: &MEMBERS,
            disks: &[],
            dials: kernel::flow::Dials::default(),
            fresh_ms: 20,
            session_ms: 1_500,
            election_ms: 10,
            consensus: Dials { tick_ms: 1, first_chain, held: true, ..Dials::default() },
            threads: kernel::Threads::One,
            ids: KNOWN,
            one_box: true,
        };
        let mut r = Run {
            node: Node::new(&opts),
            tape: Tape::new(&Header { epoch: 1, member: ME }, 1),
            out: NodeOut::default(),
            journal,
            mark: first_chain - 1,
            handed: Vec::new(),
            restores: Vec::new(),
        };
        r.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
        for asked in std::mem::take(&mut r.restores) {
            r.boot(&restore(reader, &asked, r.mark).unwrap());
        }
        for (link, member) in [(TO_PEER, PEER), (TO_OTHER, OTHER)] {
            let h = hello(member);
            r.step(NodeIn::LinkUp { link, hello: &h });
        }
        r
    }

    /// One input; its rows to the journal, and each mark their flush needs
    /// back to Node as `Durable`, until a step hands out none that needs
    /// one.
    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        let mut looks = 0;
        loop {
            self.restores.extend(self.out.restores.iter().cloned());
            looks += u32::from(!self.out.looks.is_empty());
            let rows = std::mem::take(&mut self.out.rows);
            let (last, flush) = (rows.last().map(|r| r.chain), self.out.flush);
            if let Some(last) = last {
                self.handed.extend(rows.iter().cloned());
                send(&self.journal, rows, flush).unwrap();
                if flush {
                    self.mark = *mark(&self.journal, last).unwrap().last().unwrap();
                }
            }
            if last.is_none() || !flush {
                // A look asked, answered by the last mark again.
                if looks == 0 {
                    return;
                }
                looks -= 1;
            }
            self.node.step(NodeIn::Durable { chain: self.mark }, &mut self.tape, &mut self.out);
        }
    }

    /// A restore's pieces, each a `Boot`.
    fn boot(&mut self, pieces: &[Piece]) {
        for p in pieces {
            let group = Group { resource: id(), group: 0 };
            self.step(NodeIn::Boot { group, first: p.first, last: p.last, end: p.end, rows: &p.rows });
        }
    }

    fn heard(&mut self, link: u32, messages: &[u8]) {
        let f = framed(messages);
        self.step(NodeIn::Frame { link, bytes: &f });
    }

    /// The durable mark at `chain` at least: rows that asked no flush get
    /// one from a buffer of no rows.
    fn marked(&mut self, chain: u64) -> u64 {
        if self.mark < chain {
            send(&self.journal, Vec::new(), true).unwrap();
            self.mark = *mark(&self.journal, chain).unwrap().last().unwrap();
        }
        self.mark
    }
}

/// A life before: a hard state of `NAME` (term 1, a vote for `PEER`) and
/// rows of another table, flushed; the next life opens the root over them.
fn a_life_before(m: &mut Machine) -> Vec<Row> {
    let (_o, j, mut r) = before(m, common::jr::JD);
    let first = r.next;
    let hard = Row {
        chain: 0,
        group: Group { resource: id(), group: 0 },
        body: RowBody::Hard { term: 1, vote: PEER_ID, commit: 0 },
    };
    r.next += 1;
    let mut rows = r.entries(GA, 5, 60);
    rows.insert(2, hard);
    for (chain, row) in (first..).zip(rows.iter_mut()) {
        row.chain = chain;
    }
    rows.push(r.hard(GA, 3));
    send(&j, rows.clone(), true).unwrap();
    mark(&j, rows.last().unwrap().chain).unwrap();
    rows
}

/// This life: its journal on the tiny dials, its reader, and Node from its
/// first chain number, `NAME` open. The reader's pieces are of 128 bytes:
/// a restore gives only its table's rows, and two dozen small ones fill
/// several.
fn this_life(m: &mut Machine) -> (Opened, JournalReader, Run) {
    let (o, j, reader, _) = this(m, JDials { piece: 128, ..TINY });
    let run = Run::new(j, &reader, o.next);
    (o, reader, run)
}

/// The pieces' rows, after checking the pieces are as `Boot` takes them:
/// each piece's rows every chain number from its first to its last, from
/// 1, each piece starting where the one before ended, only the last one
/// marked the end.
fn pieces_whole(pieces: &[Piece]) -> Vec<Row> {
    assert!(!pieces.is_empty());
    let mut next = 1;
    for (k, p) in pieces.iter().enumerate() {
        assert_eq!(p.first, next, "piece {k} does not start where the last ended");
        assert!(p.first <= p.last);
        assert!(p.rows.iter().map(|row| row.chain).eq(p.first..=p.last), "piece {k}'s rows are not whole");
        assert_eq!(p.end == Ends::Last, k + 1 == pieces.len(), "piece {k}'s end");
        next = p.last + 1;
    }
    pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect()
}

/// The reader answers a reopen's restore with the table's rows, those of
/// the life before as its take read them and this life's own across three
/// segments to the mark, numbered from 1, in pieces that Node takes as its
/// `Boot` input: the copy keeps its vote, its entries and its commit, and
/// takes the leader's next entry after them. Another table's rows are not
/// among them.
#[test]
fn a_reopen_s_restore_is_answered_from_the_table() {
    let mut m = Machine::new();
    let before = a_life_before(&mut m);
    let (o, reader, mut run) = this_life(&mut m);

    // A vote for PEER in term 1, then 24 entries in appends of 4, the
    // commit one append behind: 16 at the end.
    run.heard(TO_PEER, &vote(PEER_ID, 1, (0, 0)));
    let mut prev = 0;
    for _ in 0..6 {
        run.heard(TO_PEER, &append(prev, prev.saturating_sub(4), 4));
        prev += 4;
    }
    assert_eq!(run.node.group(1, 0).unwrap().0.applied(), 16);
    let last = run.handed.last().unwrap().chain;
    assert_eq!(run.handed.first().unwrap().chain, o.next, "Node's rows from this life's first chain number");
    let segments =
        o.files().list().unwrap().iter().filter(|n| n.get(17..).is_some_and(|c| c.parse::<u64>().is_ok())).count();
    assert!(segments >= 3, "this life's rows are in {segments} segments, wanted 3 or more");

    run.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    run.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
    let r = Restore { resource: id(), last, group: None, anew: true };
    assert_eq!(run.restores, core::slice::from_ref(&r));
    assert_eq!(run.node.kept(2, 0), None, "no copy before the restore's last piece");

    let mark = run.marked(r.last);
    let pieces = restore(&reader, &r, mark).unwrap();
    assert!(pieces.len() > 3, "{} pieces, wanted them small", pieces.len());
    let rows = pieces_whole(&pieces);
    let mut want = of(&before, Group { resource: id(), group: 0 });
    assert_eq!(want.len(), 1, "the life before's hard state");
    want.extend(&run.handed);
    assert_eq!(rows, numbered(want), "the life before's row, then this life's as Node handed them out");

    run.boot(&pieces);
    assert_eq!(run.node.kept(2, 0), Some((17, 24)), "applied 16, entries 17 to 24 above it");
    assert_eq!(run.node.group(2, 0).unwrap().0.applied(), 16);

    // OTHER's vote in term 1 is refused: the copy voted for PEER. It
    // hands out no row.
    let handed = run.handed.len();
    run.heard(TO_OTHER, &vote(OTHER_ID, 1, (1, 24)));
    assert_eq!(run.handed.len(), handed, "a refused vote hands out no row");
    // PEER's next entry follows entry 24: its row follows this life's own.
    run.heard(TO_PEER, &append(24, 24, 1));
    assert!(
        matches!(run.handed.get(handed), Some(Row { chain, body: RowBody::Entry { index: 25, .. }, .. }) if *chain == last + 1),
        "{:?}",
        run.handed.get(handed)
    );
}

/// The open's restore of a table no life wrote a row of: one empty last
/// piece, and the copy starts empty.
#[test]
fn a_restore_of_a_table_with_no_row_is_one_empty_piece() {
    let mut m = Machine::new();
    let (_o, j, reader, _) = this(&mut m, TINY);
    let pieces = restore(&reader, &Restore { resource: id(), last: 0, group: None, anew: true }, 0).unwrap();
    assert_eq!(pieces, [Piece { first: 1, last: 0, end: Ends::Last, rows: Vec::new() }]);
    j.stop();
}

/// The buffer of no rows asking a flush, through Node: a hard state that
/// moves only the commit asks none, and the reader's wait gets its mark.
#[test]
fn rows_that_asked_no_flush_get_their_mark() {
    let mut m = Machine::new();
    let (_o, _reader, mut run) = this_life(&mut m);
    run.heard(TO_PEER, &vote(PEER_ID, 1, (0, 0)));
    run.heard(TO_PEER, &append(0, 0, 2));
    run.heard(TO_PEER, &append(2, 2, 0));
    let last = run.handed.last().unwrap().chain;
    assert!(run.mark < last, "the commit's hard state asked a flush");
    run.journal.send(Buffer { thread: 0, rows: Vec::new(), flush: true, ..Buffer::default() }).unwrap();
    assert!(mark(&run.journal, last).is_ok());
}

/// The first chain numbers of the journal segments in a folder, in order.
fn firsts(folder: &std::path::Path, word: u64) -> Vec<u64> {
    let mut out: Vec<u64> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok()?.strip_prefix(&format!("{word:016x}-"))?.parse().ok())
        .collect();
    out.sort_unstable();
    out
}

/// Sends rows of three resources in turn, `n` buffers of two, each asking
/// a flush, and waits for the last mark; the rows, and the mark.
fn three_resources(j: &Journal, r: &mut Rows, n: usize) -> (Vec<Row>, u64) {
    let mut rows = Vec::new();
    for k in 0..n {
        let b = r.entries([GA, GB, GC][k % 3], 2, 60);
        send(j, b.clone(), true).unwrap();
        rows.extend(b);
    }
    let marks = mark(j, rows.last().unwrap().chain).unwrap();
    (rows, *marks.last().unwrap())
}

/// DISK 2.3 step 5 and SHELL 2.6: a restore gives its table's rows alone,
/// in the order read, numbered from 1: the life before's, then this life's
/// own up to the durable mark it is given. Rows of three tables across
/// segment ends, in the life before and in this life; restores at a mark
/// below this life's first row, inside one of its segments that is not
/// its last, and at its last row: each gives exactly its table's rows to
/// that mark.
#[test]
fn a_restore_gives_its_table_s_rows_to_its_mark() {
    let mut m = Machine::new();
    let before = {
        let (_o, j, mut r) = before(&mut m, TINY);
        let (rows, _) = three_resources(&j, &mut r, 6);
        j.stop();
        rows
    };
    let (o, j, reader, _) = this(&mut m, TINY);
    let took = opened(&reader, &[GA, GB, GC]);
    assert_eq!(took[0], numbered(of(&before, GA)), "the open's restore gives what the take read");
    let (own, mark) = three_resources(&j, &mut Rows::from(o.next), 9);

    let old = firsts(o.folder(), m.words[0]);
    let new = firsts(o.folder(), o.word());
    assert!(old.len() >= 2 && new.len() >= 3, "segments: {old:?} before, {new:?} now");
    for to in [o.next - 1, new[1], mark] {
        let r = Restore { resource: GA.resource, last: to, group: None, anew: true };
        let pieces = restore(&reader, &r, to).unwrap_or_else(|e| panic!("a restore to {to}: {e}"));
        let rows = pieces_whole(&pieces);
        let mut want = of(&before, GA);
        want.extend(of(&own, GA).into_iter().filter(|row| row.chain <= to));
        assert_eq!(rows, numbered(want), "a restore to {to}");
    }
    j.stop();
}

/// The restore checks each entry's batch under its own checksum, as the
/// take does (spec/SHELL.md 2.5): this life's own lines were never read
/// before, and a row head's checksum does not cover its batch. A byte of
/// an own row's batch flipped on disk, after its mark: the table whose
/// restore, or read-back, reaches it is broken (spec/DISK.md 2.3): it gives
/// nothing, and every thread is told that the table is lost.
#[test]
fn a_read_checks_each_batch() {
    let whole = |r: &JournalReader, last, mark| {
        let read = restore(r, &Restore { resource: GA.resource, last, group: None, anew: true }, mark).unwrap();
        (!read.is_empty()).then_some(())
    };
    let part = |r: &JournalReader, _, mark| {
        back(r, &Back { group: GA, voter: 1, first: 1, last: 1 }, mark).unwrap().map(|_| ())
    };
    checks_each_batch(&whole);
    checks_each_batch(&part);
}

/// `read` of a table's rows up to a chain number, under a mark, over a row
/// whose batch fails its checksum.
fn checks_each_batch(read: &dyn Fn(&JournalReader, u64, u64) -> Option<()>) {
    let mut m = Machine::new();
    let (o, j, reader, tables) = this(&mut m, TINY);
    opened(&reader, &[GA, GB, GC]);
    let (rows, mark) = three_resources(&j, &mut Rows::from(o.next), 2);
    let r = Restore { resource: GA.resource, last: 0, group: None, anew: true };
    assert!(restore(&reader, &r, mark).is_ok(), "the restore before the flip");
    let seg = o.folder().join(format!("{:016x}-{}", o.word(), rows[0].chain));
    let mut bytes = std::fs::read(&seg).unwrap();
    // The segment's head, the row's head, its entry's 17 bytes, then the
    // batch.
    let at = usize::try_from(::io::segment::HEAD).unwrap() + 40 + 17 + 10;
    bytes[at] ^= 0x5a;
    std::fs::write(&seg, bytes).unwrap();
    assert_eq!(read(&reader, rows[1].chain, mark), None, "a read over a batch that fails its checksum");
    // Each group read over it is lost, group 0's first.
    let told = reader.tells();
    assert!(told.iter().enumerate().all(|(g, t)| *t == ("a".to_string(), u16::try_from(g).unwrap(), String::new())));
    assert!(!told.is_empty(), "nothing is said to be lost");
    let why = tables.why("a").unwrap_or_default();
    assert!(why.starts_with("broken\ngroup-tainted\n"), "{why}");
    j.stop();
}

/// Read-backs (spec/SHELL.md 2.2): a group's entries from a first index to
/// a last, each index's last row, cuts applied, across the life before and
/// this one, the top part given, each entry's row by how far it stands into
/// the lines the take read, or past them by its chain number; a range the
/// table does not hold reads as none; and a later read-back opens fewer
/// files, since each file looked over keeps what it holds of the group.
#[test]
fn a_read_back_gives_the_top_of_its_range_as_the_table_holds_it() {
    let mut m = Machine::new();
    let (before, mut r) = {
        let (_o, j, mut r) = before(&mut m, TINY);
        let (rows, _) = three_resources(&j, &mut r, 9);
        j.stop();
        (rows, r)
    };
    let (o, j, reader, _) = this(&mut m, TINY);
    opened(&reader, &[GA, GB, GC]);
    r.next = o.next;
    let (own, _) = three_resources(&j, &mut r, 9);
    // GA's entries so far: 6 in each life. A cut from index 10 and two
    // entries at 10 and 11 again, of another term.
    let cut = Row { chain: r.next, group: GA, body: RowBody::Cut { from: 10 } };
    r.next += 1;
    let again: Vec<Row> = (10..=11)
        .map(|index| {
            let chain = r.next;
            r.next += 1;
            let batch = common::jr::batch(GA, 100 + index, 1, 7, u8::try_from(index).unwrap());
            Row { chain, group: GA, body: RowBody::Entry { index, term: 2, batch } }
        })
        .collect();
    let mut rows = vec![cut.clone()];
    rows.extend(again.iter().cloned());
    send(&j, rows, true).unwrap();
    let mark = *mark(&j, again[1].chain).unwrap().last().unwrap();
    // GA's rows in the order read, each entry with its number: the life
    // before began its lines at 1, and this one's stand past the last.
    let ga = of(&before, GA).into_iter().map(|row| (row.chain, row));
    let read = before.last().unwrap().chain;
    let mine = of(&own, GA).into_iter().chain([&cut]).chain(&again).map(|row| (read + row.chain, row));
    let mut held: Vec<(u64, u64, Vec<u8>, u64)> = Vec::new();
    for (at, row) in ga.chain(mine) {
        match &row.body {
            RowBody::Entry { index, term, batch } => held.push((*index, *term, batch.clone(), at)),
            RowBody::Cut { from } => held.retain(|e| e.0 < *from),
            _ => {}
        }
    }
    assert_eq!(held.iter().map(|e| e.0).collect::<Vec<_>>(), (1..=11).collect::<Vec<_>>());
    // The whole of 3 to 11: entries of both lives, the cut's two again.
    let b = |first, last| Back { group: GA, voter: 1, first, last };
    let read = back(&reader, &b(3, 11), mark).unwrap().expect("3 to 11 is held");
    let want: Vec<_> = held[2..11].to_vec();
    assert_eq!(read.first, 3);
    assert_eq!(read.entries, want.iter().map(|e| (e.0, e.1, e.2.clone())).collect::<Vec<_>>());
    assert_eq!(read.chains, want.iter().map(|e| e.3).collect::<Vec<_>>());
    // Index 12 went with the cut and was not written again.
    assert_eq!(back(&reader, &b(3, 12), mark).unwrap(), None, "12 is not held");
    assert_eq!(back(&reader, &b(0, 4), mark).unwrap(), None, "index 0 is no row's");
    // The first two opened every file of this life, and those of the life
    // before that hold a row of the range; one of the last entries, the
    // newest alone.
    let all = |k| u64::try_from(firsts(o.folder(), m.words[k]).len()).unwrap();
    let opened = reader.opened();
    assert!(all(1) >= 3 && opened > all(1), "opened {opened} of {} and {}", all(0), all(1));
    assert_eq!(back(&reader, &b(10, 11), mark).unwrap().map(|read| read.first), Some(10));
    let second = reader.opened() - opened;
    assert!(second <= 2, "a read-back of the newest file's entries opened {second}");
    j.stop();
}

/// The table let go to another start and taken again (DISK 2.3 step 5): this
/// start's rows stand on both sides of the other's, after a dead one's. A
/// read-back, a read of the log and a restore then number the rows of four
/// ranges; a trace ([`Trace::taken`]) finds by each number the row it named.
#[test]
fn a_number_names_the_same_row_once_the_table_is_taken_again() {
    let mut m = Machine::new();
    let mut r = {
        let (_o, j, mut r) = before(&mut m, TINY);
        three_resources(&j, &mut r, 6);
        j.stop();
        r
    };
    let (o, j, reader, t) = this(&mut m, TINY);
    opened(&reader, &[GA]);
    r.next = o.next;
    let (_, mark) = three_resources(&j, &mut r, 6);
    let own = r.next;
    t.let_go(mark).unwrap();
    {
        let (o, j, reader, t) = this(&mut m, TINY);
        opened(&reader, &[GA]);
        r.next = o.next;
        let (_, mark) = three_resources(&j, &mut r, 6);
        t.let_go(mark).unwrap();
        j.stop();
    }
    (0..2).for_each(|g| t.retake("a", g).unwrap());
    opened(&reader, &[GA]);
    r.next = own;
    let (_, mark) = three_resources(&j, &mut r, 6);

    let ranges: Vec<Range> = {
        let held = t.held("a", 0).unwrap();
        let s = &held.hold().start;
        let last = Range { word: s.word, lo: s.own_from, hi: u64::MAX };
        s.ranges.iter().copied().chain([last]).collect()
    };
    let words: Vec<(u64, u64)> = (1..).zip(m.words.iter().copied()).collect();
    assert_eq!(ranges.iter().map(|r| r.word).collect::<Vec<_>>(), [1, 2, 3, 2].map(|k: usize| m.words[k - 1]));
    let journal = |&(k, w): &(u64, u64)| Trace::journal(&RealDisk, &m.log(), k, w).unwrap().unwrap();
    let journals = words.iter().map(journal).collect();
    let trace = Trace { words, journals, starts: vec![(GA, ranges)], ..Trace::default() };
    let taken = trace.taken(2).remove(0).1;
    assert!(taken.windows(2).all(|w| w[0].1 < w[1].1), "a replay finds a row by numbers that rise");
    let entry = |number: u64| {
        let (.., raw) = taken.iter().find(|r| r.1 == number).expect("a number no row has");
        let row = wire::Reader::new(raw).log_row().unwrap();
        let e = row.entry().unwrap();
        (e.index, e.term, e.batch.unwrap().to_vec())
    };
    let last = 16;
    let read = back(&reader, &Back { group: GA, voter: 1, first: 1, last }, mark).unwrap().unwrap();
    assert_eq!((read.first, read.entries.len()), (1, 16));
    assert_eq!(read.chains.iter().copied().map(entry).collect::<Vec<_>>(), read.entries);
    let feed = Feed { link: 1, sub: 1, resource: 1, group: 0, to: last + 1, next: None, owed: true, ask: Ask::From(1) };
    let fed = waited(|| reader.log(&LogAsk { feed, group: GA }, mark)).unwrap().unwrap();
    assert_eq!(fed, read, "a read of the log gives and names what a read-back does");
    let pieces =
        restore(&reader, &Restore { resource: GA.resource, last: mark, group: None, anew: true }, mark).unwrap();
    let restored: Vec<_> = pieces_whole(&pieces).into_iter().map(|row| (row.group, row.body)).collect();
    let rows: Vec<_> = taken.iter().map(|r| wire::Reader::new(r.2).log_row().unwrap()).collect();
    assert_eq!(restored.len(), rows.len());
    assert!(restored.iter().zip(&rows).all(|((g, body), row)| match body {
        RowBody::Entry { index, .. } => *g == row.group && row.entry().is_some_and(|e| e.index == *index),
        _ => false,
    }));
    j.stop();
}

/// A read-back's answer is the top part of its range: at most 1 MiB of
/// batches, whole entries that end at its last, and always one.
#[test]
fn a_read_back_past_a_mebibyte_gives_its_top_part() {
    const BIG: JDials =
        JDials { segment: 4 << 20, margin: 1 << 20, cap: 512 << 10, row: 600 << 10, piece: 1 << 20, save: 64 << 20 };
    let mut m = Machine::new();
    let (o, j, reader, _) = this(&mut m, BIG);
    opened(&reader, &[GA]);
    let rows: Vec<Row> = (o.next..o.next + 5)
        .zip(1..=5u64)
        .map(|(chain, index)| Row {
            chain,
            group: GA,
            body: RowBody::Entry {
                index,
                term: 1,
                batch: common::jr::batch(GA, 3 * index, 3, 300 << 10, u8::try_from(index).unwrap()),
            },
        })
        .collect();
    send(&j, rows, true).unwrap();
    let mark = *mark(&j, o.next + 4).unwrap().last().unwrap();
    let read = back(&reader, &Back { group: GA, voter: 1, first: 1, last: 5 }, mark).unwrap().unwrap();
    // 300 KiB each: three fit in 1 MiB, four do not.
    assert_eq!((read.first, read.chains), (3, vec![3, 4, 5]));
    let one = back(&reader, &Back { group: GA, voter: 1, first: 5, last: 5 }, mark).unwrap().unwrap();
    assert_eq!(one.entries.len(), 1);
    j.stop();
}

/// A voter far behind is asked for the top of its gap again and again
/// (spec/SHELL.md 2.6, "Read-backs"), and a log's reader for what follows
/// its last piece (spec/LOG.md pick 5). Each part opens the files that hold
/// it and the newest, not every one its range runs over, in a table taken
/// from a killed server start, whose files are of both. A feed's first part
/// opens each file no read opened yet, since a later one may cut its
/// entries: here none, since the read-backs come first, from the newest file
/// back to the oldest.
#[test]
fn a_part_of_a_long_range_opens_the_files_that_hold_it_alone() {
    const BIG: JDials =
        JDials { segment: 3 << 20, margin: 1 << 20, cap: 512 << 10, row: 600 << 10, piece: 1 << 20, save: 64 << 20 };
    /// Entries `of` of `GA`, 300 KiB each, one a flush.
    fn write(j: &Journal, next: u64, of: std::ops::RangeInclusive<u64>) {
        for (chain, index) in (next..).zip(of) {
            let batch = common::jr::batch(GA, 3 * index, 3, 300 << 10, u8::try_from(index).unwrap());
            send(j, vec![Row { chain, group: GA, body: RowBody::Entry { index, term: 1, batch } }], true).unwrap();
            mark(j, chain).unwrap();
        }
    }
    let mut m = Machine::new();
    {
        let (o, j, _) = before(&mut m, BIG);
        write(&j, o.next, 1..=20);
        j.stop();
    }
    let (o, j, reader, _) = this(&mut m, BIG);
    opened(&reader, &[GA]);
    write(&j, o.next, 21..=40);
    let to = o.next + 19;
    let all = m.words.iter().map(|w| firsts(o.folder(), *w).len()).collect::<Vec<_>>();
    assert!(all.iter().all(|n| *n >= 3), "files: {all:?}");
    let number = |index: u64| if index > 20 { 20 + o.next + index - 21 } else { index };
    // As Node asks: from the voter's place up to a floor that each part lowers.
    let (mut last, mut parts) = (40, 0);
    while last > 1 {
        let read = back(&reader, &Back { group: GA, voter: 1, first: 1, last }, to).unwrap().unwrap();
        assert_eq!(read.chains, (read.first..=last).map(number).collect::<Vec<_>>());
        (last, parts) = (read.first, parts + 1);
    }
    let down = reader.opened();
    assert!(down <= 3 * parts, "{parts} parts of {all:?} files opened {down}");
    // As `flow` asks: from the log's first, then from what follows each part.
    let (mut next, mut fed) = (None, 0);
    while next.is_none_or(|n| n <= 40) {
        let feed =
            Feed { link: 1, sub: 1, resource: 1, group: 0, to: 41, next, owed: next.is_none(), ask: Ask::From(1) };
        let read = waited(|| reader.log(&LogAsk { feed, group: GA }, to)).unwrap().unwrap();
        let end = read.first + u64::try_from(read.entries.len()).unwrap();
        assert_eq!(read.first, next.unwrap_or(1));
        assert_eq!(read.chains, (read.first..end).map(number).collect::<Vec<_>>());
        (next, fed) = (Some(end), fed + 1);
    }
    let up = reader.opened() - down;
    assert!(up <= 3 * fed, "{fed} parts of {all:?} files opened {up}");
    j.stop();
}

/// SHELL 2.14's `journal-unreadable` (132, since V5-59): a read the
/// reader cannot answer comes back from the reader's thread as that named
/// stop, which the kernel thread halts on, so the process exits with the
/// name and the number. A read-back of a range the table does not hold:
/// group A has entries 1 to 3 here, the ask is 1 to 9.
#[test]
fn a_read_the_journal_cannot_answer_is_journal_unreadable() {
    use ::io::port::Bell;
    use ::io::reader::{ReadAnswer, ReadAsk, ReaderThread};
    let mut m = Machine::new();
    let (o, j, reader, _) = this(&mut m, TINY);
    opened(&reader, &[GA]);
    let mut r = Rows::from(o.next);
    let rows = r.entries(GA, 3, 60);
    send(&j, rows.clone(), true).unwrap();
    let mark = *mark(&j, rows.last().unwrap().chain).unwrap().last().unwrap();
    let mut t = ReaderThread::start(reader, Bell::new(), Arc::default()).unwrap();
    let mut asks = t.port(1 << 20).unwrap();
    let answers = t.answers().unwrap();
    asks.try_send(ReadAsk::Back(Back { group: GA, voter: 1, first: 1, last: 9 }, mark)).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    let answer = loop {
        if let Some(a) = answers.try_recv().unwrap() {
            break a;
        }
        assert!(Instant::now() < end, "the reader's thread gave no answer");
        thread::sleep(Duration::from_millis(1));
    };
    match answer {
        ReadAnswer::Short(_, why) => {
            assert_eq!((why.name, why.code), ("journal-unreadable", 132), "{why}");
            assert!(why.why.contains("entries 1 to 9"), "{why}");
            assert!(why.to_string().starts_with("journal-unreadable (132): "), "{why}");
        }
        other => panic!("a read-back of entries not held answered {other:?}"),
    }
    t.stop();
    j.stop();
}

/// Row 13's reader half (spec/SHELL.md 2.3, 2.15): a life before holds
/// both groups' rows and another table's; in this life three kernel
/// threads, one a group, each number their rows from 1, the journal giving
/// chain numbers as their buffers come, across segments. Opened again, the
/// two restores of one resource, each by its group, read the table once
/// together: each is given the rows of its group alone, the life before's
/// and this life's to the mark, numbered from 1. Asked one at a time, they
/// read it twice. Red with a pass a restore.
#[test]
fn a_resource_s_two_restores_read_the_table_once() {
    use ::io::journal::Said;
    let mut m = Machine::new();
    let before = {
        let (_o, j, mut r) = before(&mut m, TINY);
        let mut rows = Vec::new();
        for k in 0..9 {
            let part = r.entries([D0, GC, D1][k % 3], 2, 60);
            send(&j, part.clone(), true).unwrap();
            rows.extend(part);
        }
        mark(&j, rows.last().unwrap().chain).unwrap();
        j.stop();
        rows
    };
    let (o, j, reader, tables) = this(&mut m, TINY);
    let took = opened(&reader, &[D0, GC]);
    assert_eq!(tables.reads(), 2, "two takes, and the opens read nothing more");
    let mut want0 = of(&before, D0);
    want0.extend(of(&before, D1));
    assert_eq!(took[0], numbered(want0), "the open of both groups: the take's rows, group 0's first");
    // Threads 1, 2 and 3 hold D0, GC and D1; each numbers its rows from 1.
    let mut own = [Rows::from(1), Rows::from(1), Rows::from(1)];
    let mut came: Vec<(u64, Row)> = Vec::new();
    for k in 0..15usize {
        let t = k % 3;
        let part = own[t].entries([D0, GC, D1][t], 1 + k % 2, 60);
        came.extend(part.iter().map(|r| (u64::try_from(t).unwrap() + 1, r.clone())));
        j.send(Buffer { thread: u64::try_from(t).unwrap() + 1, rows: part, flush: true, ..Buffer::default() }).unwrap();
    }
    let mut stream = 0;
    let end = Instant::now() + Duration::from_secs(3);
    let top = o.next - 1 + u64::try_from(came.len()).unwrap();
    while stream < top && Instant::now() < end {
        match j.said() {
            Some(Said::Mark(mk)) => stream = stream.max(mk.chain),
            Some(Said::Stop(s)) => panic!("the journal stopped: {s:?}"),
            Some(Said::Free(_) | Said::Looked | Said::Save(_) | Said::Lost(..)) => {}
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
    assert_eq!(stream, top, "every row marked");
    let all: Vec<Row> = (o.next..).zip(&came).map(|(chain, (_, r))| Row { chain, ..r.clone() }).collect();
    let segments = firsts(o.folder(), m.words[0]).len() + firsts(o.folder(), o.word()).len();
    assert!(segments >= 4, "{segments} segments");

    let asks = [
        (Restore { resource: D0.resource, last: own[0].next - 1, group: Some(0), anew: true }, stream),
        (Restore { resource: D1.resource, last: own[2].next - 1, group: Some(1), anew: true }, stream),
    ];
    let reads = tables.reads();
    let answers = restored(&reader, &asks).unwrap();
    assert_eq!(tables.reads() - reads, 1, "the two restores read the table once");
    for ((r, _), pieces) in asks.iter().zip(answers) {
        let g = Group { resource: r.resource, group: r.group.unwrap() };
        let mut want = of(&before, g);
        want.extend(of(&all, g));
        assert_eq!(pieces_whole(&pieces), numbered(want), "{r:?}: its group's rows alone");
    }
    // The same restores asked one at a time read twice.
    let reads = tables.reads();
    for a in &asks {
        restored(&reader, core::slice::from_ref(a)).unwrap();
    }
    assert_eq!(tables.reads() - reads, 2, "apart, a pass each");
    j.stop();
}

/// A group's first restore in a life, the open's, gives the rows its take
/// read whatever its mark: the mark covers this life's own lines, and the
/// group has none yet. Red when it reads to the mark instead. Each mark is
/// a life of its own, as only a life's first restore of the group is this.
#[test]
fn a_group_s_first_restore_gives_the_take_s_rows_whatever_its_mark() {
    for at in [|_: u64| 0, |next: u64| next - 1, |next: u64| next + 5] {
        let mut m = Machine::new();
        let before = {
            let (_o, j, mut r) = before(&mut m, TINY);
            let mut rows = Vec::new();
            for k in 0..9 {
                let part = r.entries([D0, GC, D1][k % 3], 2, 60);
                send(&j, part.clone(), true).unwrap();
                rows.extend(part);
            }
            mark(&j, rows.last().unwrap().chain).unwrap();
            j.stop();
            rows
        };
        let (o, j, reader, _) = this(&mut m, TINY);
        let want = numbered(of(&before, D0));
        assert!(want.len() >= 6, "{} rows of the group before", want.len());
        let r = Restore { resource: D0.resource, last: 0, group: Some(0), anew: true };
        let mark = at(o.next);
        let pieces = restore(&reader, &r, mark).unwrap_or_else(|e| panic!("mark {mark}: {e}"));
        assert_eq!(pieces_whole(&pieces), want, "mark {mark}: the group's rows before");
        j.stop();
    }
}

// Row 13 with Node (spec/SHELL.md 2.15).

/// The journal and the marks it gave, a thread each, shared by the
/// threads' Nodes.
struct Shared {
    journal: Journal,
    marks: std::collections::BTreeMap<u64, ::io::journal::Mark>,
}

impl Shared {
    /// Waits for thread `thread`'s mark at its own row `own` or past it;
    /// the stream's mark then.
    fn wait(&mut self, thread: u64, own: u64) -> u64 {
        let end = Instant::now() + Duration::from_secs(3);
        while self.marks.get(&thread).is_none_or(|m| m.own < own) {
            assert!(Instant::now() < end, "no mark of thread {thread} reached its row {own}");
            match self.journal.said() {
                Some(::io::journal::Said::Mark(m)) => {
                    assert!(self.marks.get(&m.thread).is_none_or(|o| o.own < m.own), "marks rise: {m:?}");
                    self.marks.insert(m.thread, m);
                }
                Some(::io::journal::Said::Stop(s)) => panic!("the journal stopped: {s:?}"),
                Some(_) => {}
                None => thread::sleep(Duration::from_millis(1)),
            }
        }
        self.marks.values().map(|m| m.chain).max().unwrap_or(0)
    }
}

/// A kernel thread's Node under `group`, over the shared journal.
struct GRun {
    thread: u64,
    node: Node,
    tape: Tape,
    out: NodeOut,
    mark: u64,
    handed: Vec<Row>,
    restores: Vec<Restore>,
}

/// The options of thread `thread`'s Node, in a life whose journal held
/// rows at boot.
fn group_opts(thread: u64) -> NodeOpts<'static> {
    NodeOpts {
        project: "shop",
        member: ME,
        disk: ME,
        seed: [7; 16],
        index_key: kernel::index::Key::FIXED,
        members: &MEMBERS,
        disks: &[],
        dials: kernel::flow::Dials::default(),
        fresh_ms: 20,
        session_ms: 1_500,
        election_ms: 10,
        consensus: Dials { tick_ms: 1, first_chain: 1, held: true, ..Dials::default() },
        threads: kernel::Threads::Group { thread },
        ids: if thread == 0 { KNOWN } else { &[] },
        one_box: true,
    }
}

impl GRun {
    /// Thread `thread`, holding group `g` of `NAME` as resource 1, its open's
    /// restore answered by `reader` from the take's rows.
    fn new(s: &mut Shared, reader: &JournalReader, mark: u64, thread: u64, g: u16) -> GRun {
        let mut r = GRun {
            thread,
            node: Node::new(&group_opts(thread)),
            tape: Tape::new(&Header { epoch: 2, member: ME }, 1),
            out: NodeOut::default(),
            mark: 0,
            handed: Vec::new(),
            restores: Vec::new(),
        };
        r.step(
            s,
            NodeIn::Hand(Hand::Open { resource: 1, group: g, id: id(), founds: false, name: NAME, options: &[8, 0] }),
        );
        let asks: Vec<_> = std::mem::take(&mut r.restores).into_iter().map(|a| (a, mark)).collect();
        for pieces in restored(reader, &asks).unwrap() {
            r.boot(s, g, &pieces);
        }
        for (link, member) in [(TO_PEER, PEER), (TO_OTHER, OTHER)] {
            let h = hello(member);
            r.step(s, NodeIn::LinkUp { link, hello: &h });
        }
        r
    }

    /// One input; its rows to the journal as this thread's, and each mark
    /// a flush needs back as `Durable`, by its own number.
    fn step(&mut self, s: &mut Shared, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        let mut looks = 0;
        loop {
            self.restores.extend(self.out.restores.iter().cloned());
            looks += u32::from(!self.out.looks.is_empty());
            let rows = std::mem::take(&mut self.out.rows);
            let (last, flush) = (rows.last().map(|r| r.chain), self.out.flush);
            if let Some(last) = last {
                self.handed.extend(rows.iter().cloned());
                s.journal.send(Buffer { thread: self.thread, rows, flush, ..Buffer::default() }).unwrap();
                if flush {
                    s.wait(self.thread, last);
                    self.mark = s.marks[&self.thread].own;
                }
            }
            if last.is_none() || !flush {
                // A look asked, answered by the last mark again.
                if looks == 0 {
                    return;
                }
                looks -= 1;
            }
            self.node.step(NodeIn::Durable { chain: self.mark }, &mut self.tape, &mut self.out);
        }
    }

    /// A restore's pieces, each a `Boot` of group `g`'s rows alone.
    fn boot(&mut self, s: &mut Shared, g: u16, pieces: &[Piece]) {
        for p in pieces {
            let group = Group { resource: id(), group: g };
            assert!(p.rows.iter().all(|row| row.group == group), "its group's rows alone");
            self.step(s, NodeIn::Boot { group, first: p.first, last: p.last, end: p.end, rows: &p.rows });
        }
    }

    /// The stream's mark once this thread's own mark reaches `own`.
    fn marked(&mut self, s: &mut Shared, own: u64) -> u64 {
        if self.mark < own {
            s.journal.send(Buffer { thread: self.thread, rows: Vec::new(), flush: true, ..Buffer::default() }).unwrap();
            s.wait(self.thread, own);
            self.mark = s.marks[&self.thread].own;
            self.node.step(NodeIn::Durable { chain: self.mark }, &mut self.tape, &mut self.out);
        }
        s.marks.values().map(|m| m.chain).max().unwrap_or(0)
    }
}

/// An `APPEND` of group `g` from `PEER` in term 1: `entries` after `prev`,
/// each a batch or Raft's own empty entry.
fn append_of(g: u16, prev: u64, commit: u64, entries: &[Option<&[u8]>]) -> Vec<u8> {
    let mut m = Vec::new();
    let a = AppendHead {
        head: Head { group: Group { resource: id(), group: g }, incarnation: 0, from: PEER_ID, to: ME_ID, term: 1 },
        prev_term: u64::from(prev > 0),
        prev_index: prev,
        commit,
        kind: Kind::Entries,
        context: None,
    };
    let at = rv::begin_append(&mut m, &a, u64::try_from(entries.len()).unwrap());
    for e in entries {
        rv::put_entry(&mut m, 1, e.map_or(Data::Empty, Data::Batch));
    }
    rv::end_append(&mut m, at, &a).unwrap();
    m
}

/// Two kernel threads hold a resource's two groups, each its own Node
/// under `group` over one journal, after a life whose rows are another
/// table's and one hard state of `NAME`. Each follows `PEER` from frames it
/// takes in part, some of their entries with batches; its rows numbered
/// from 1 by itself, its marks its own. Closed and opened again, each asks
/// a restore by its own last row and its group, both read in one pass, and
/// each copy comes back as it was. The machine and the threads.
fn two_threads() -> (Machine, [GRun; 2], Shared) {
    let mut m = Machine::new();
    a_life_before(&mut m);
    let (o, j, reader, _) = this(&mut m, TINY);
    let mut s = Shared { journal: j, marks: std::collections::BTreeMap::new() };
    let mut ts = [(1, 0), (2, 1)].map(|(t, g)| GRun::new(&mut s, &reader, 0, t, g));

    // PEER's vote in term 1, a group each.
    for (t, g) in ts.iter_mut().zip([0u16, 1]) {
        let mut v = Vec::new();
        let head =
            Head { group: Group { resource: id(), group: g }, incarnation: 0, from: PEER_ID, to: ME_ID, term: 1 };
        rv::put_vote(&mut v, &Vote { head, last_term: 0, last_index: 0, pre: false, transfer: false }).unwrap();
        t.step(&mut s, NodeIn::Frame { link: TO_PEER, bytes: &framed(&v) });
    }
    // Frames of both groups' APPENDs, each thread taking its own: empty
    // entries committed, then batches past the commit, whose rows the
    // pointer form names.
    let batches: Vec<Vec<u8>> = (0..4u8)
        .map(|k| {
            // A batch of no records, which a follower's strict read takes.
            let mut b = Vec::new();
            wire::batch::begin(&mut b);
            let head =
                wire::batch::Head { resource: id(), group: u16::from(k % 2), term: 1, base: 1, time: 1 + u64::from(k) };
            wire::batch::seal(&mut b, &head, 0).unwrap();
            b
        })
        .collect();
    let mut prev = [0u64; 2];
    for round in 0..6u64 {
        let mut msgs = Vec::new();
        for g in 0..2usize {
            let entries: Vec<Option<&[u8]>> = if round < 4 {
                vec![None; 1 + g]
            } else {
                vec![Some(batches[usize::try_from(round - 4).unwrap() * 2 + g].as_slice())]
            };
            let commit = if round < 4 { prev[g] } else { 4 * (1 + u64::try_from(g).unwrap()) };
            msgs.extend(append_of(u16::try_from(g).unwrap(), prev[g], commit.min(prev[g]), &entries));
            prev[g] += u64::try_from(entries.len()).unwrap();
        }
        let f = framed(&msgs);
        for (t, place) in ts.iter_mut().zip([0u64, 1]) {
            let mut list = Vec::new();
            wire::tape::put_rising(&mut list, &[place]);
            t.step(&mut s, NodeIn::Part { link: TO_PEER, list: &list, bytes: &f });
        }
    }
    let pointed = |t: &GRun| {
        wire::tape::read(&t.tape.buf)
            .unwrap()
            .iter()
            .filter(|e| matches!(e, wire::tape::Event::PartPointed { .. }))
            .count()
    };
    assert!(ts.iter().all(|t| pointed(t) == 2), "each thread's two frames with a batch in their pointer form");
    for t in &ts {
        assert!((1..).zip(&t.handed).all(|(own, row)| row.chain == own), "a thread numbers its rows from 1");
    }
    // A copy as a restore brings it back: its last entry, term, commit and
    // applied index, the entries past the applied one held.
    let copy = |t: &GRun, resource: u64, g: u16| {
        let (first, last) = t.node.kept(resource, g).unwrap();
        let c = t.node.copy(resource, g).unwrap();
        (first.max(c.applied + 1), last, c.term, c.commit, c.applied)
    };
    let kept: Vec<_> = ts.iter().zip([0u16, 1]).map(|(t, g)| copy(t, 1, g)).collect();
    assert_eq!(kept.iter().map(|k| (k.1, k.4)).collect::<Vec<_>>(), [(6, 4), (10, 8)], "entries past the commit");

    // Closed and opened again: two restores, read in one pass.
    let mut asks = Vec::new();
    for (t, g) in ts.iter_mut().zip([0u16, 1]) {
        let last = t.handed.last().unwrap().chain;
        t.step(&mut s, NodeIn::Hand(Hand::Close { resource: 1 }));
        let open = Hand::Open { resource: 2, group: g, id: id(), founds: false, name: NAME, options: &[8, 0] };
        t.step(&mut s, NodeIn::Hand(open));
        let r = Restore { resource: id(), last, group: Some(g), anew: true };
        assert_eq!(t.restores, core::slice::from_ref(&r), "by its own last row and its group");
        let chain = t.marked(&mut s, last);
        asks.push((r, chain));
    }
    let answers = restored(&reader, &asks).unwrap();
    for ((t, g), pieces) in ts.iter_mut().zip([0u16, 1]).zip(answers) {
        t.boot(&mut s, g, &pieces);
    }
    let again: Vec<_> = ts.iter().zip([0u16, 1]).map(|(t, g)| copy(t, 2, g)).collect();
    assert_eq!(again, kept, "each copy comes back as it was");
    drop(o);
    (m, ts, s)
}

/// Row 13 with Node (spec/SHELL.md 2.15): [`two_threads`]. Red with own
/// numbers read as chain numbers.
#[test]
fn two_threads_restore_by_own_numbers() {
    let (_m, _ts, s) = two_threads();
    s.journal.stop();
}

/// Row 13's replay: each thread's tape replays `same` on the next life's
/// own lines through the map, its restore's pieces numbering the rows its
/// take read, life 1's, from 1 (spec/DISK.md 2.3 step 5), pointer forms
/// and pieces and all. Red with the map left out, with kind 25's other
/// batches left out, and with the take's rows left out.
#[test]
fn two_threads_replay_through_the_map() {
    let (m, ts, s) = two_threads();
    s.journal.stop();
    let journal = |k: usize| Trace::journal(&RealDisk, &m.log(), 1, m.words[k - 1]).unwrap().unwrap().2;
    let (before, own) = (journal(1), journal(2));
    let view: Vec<&[u8]> = own.iter().map(Vec::as_slice).collect();
    for (t, g) in ts.iter().zip([0u16, 1]) {
        let group = Group { resource: id(), group: g };
        let of = |raw: &&Vec<u8>| wire::Reader::new(raw).log_row().is_ok_and(|r| r.group == group);
        // Its tape holds no read-back, so any rising numbers do for one.
        let rows = before.iter().map(|r| (0, r)).chain((1..).zip(&own)).filter(|r| of(&r.1));
        let taken = [(group, (1..).zip(rows).map(|(k, (c, r))| (c, k, &r[..])).collect::<Vec<_>>(), Vec::new())];
        let groups = [group];
        let made = sim::replay::Made {
            opts: group_opts(t.thread),
            every: 1,
            plant: None,
            // The view numbers its rows from 1, as a life's own lines
            // begin at 1 (DISK 2.3); these tests' journals start higher.
            own: sim::replay::Own::Groups { groups: &groups, first: 1 },
            taken: Some(&taken),
        };
        let mut at = [0; 4];
        let n = sim::replay::replay_made(&made, 2, &t.tape.buf, &view, &mut at)
            .unwrap_or_else(|e| panic!("thread {}'s replay: {e}", t.thread));
        assert!(n > 20, "thread {}: {n} inputs", t.thread);
    }
}
