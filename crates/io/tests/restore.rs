//! The restore table (spec/SHELL.md 2.5 and 2.6, "As built at H3"): the
//! journal reader's side of a reopen's restore, against the kernel's own
//! input, the kernel unchanged.
//!
//! Node under `Inside` runs over this crate's journal thread: each step's
//! rows go to the journal, and each mark comes back as `Durable`. A dir
//! that had a life before holds that life's rows, of another resource.
//! The resource closed and opened again asks a restore
//! (`NodeOut.restores`); the reader reads every row up to its last chain
//! number, the last life's segments as boot read them and then this life's
//! own across segment ends, and gives tape kind 6's pieces, which Node
//! takes as its `Boot` input: its copy keeps its vote and its entries.

mod common;

use ::io::boot::Piece;
use ::io::dir::{Life, Opened};
use ::io::journal::{Buffer, Dials as JDials, Journal};
use ::io::reader::JournalReader;
use common::jr::{booted, journal, mark, rows_of, send, Machine, Rows, GA, GB, GC};
use kernel::{resource_id, Consensus, Dials, LineCall, Node, NodeIn, NodeOpts, NodeOut, Restore, Row, Tape};
use wire::answer::Member;
use wire::frame;
use wire::link::{put_hello, Hello, Role};
use wire::raft::{self as rv, AppendHead, Head, Kind, Vote};
use wire::tape::{Group, Header};

/// Dials small enough that a few dozen of Node's rows cross segment ends
/// and fill several pieces: segments of 1 KiB, a margin of 384 bytes,
/// rounds of 256, rows of 128 at most, pieces of 256.
const TINY: JDials = JDials { segment: 1 << 10, margin: 384, cap: 256, row: 128, piece: 256 };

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
    resource_id("shop", NAME)
}

fn head(from: u64, to: u64, term: u64) -> Head {
    Head { group: Group { resource: id(), group: 0 }, from, to, term }
}

fn hello(member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    let h = Hello { project: "shop", version: 1, lowest: 1, role: Role::Member, member, nonce: [5; 16] };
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
        rv::put_entry(&mut m, 1, None);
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
    fn new(journal: Journal, first_chain: u64) -> Run {
        let opts = NodeOpts {
            project: "shop",
            member: ME,
            seed: [7; 16],
            index_key: kernel::index::Key::FIXED,
            members: &MEMBERS,
            dials: kernel::flow::Dials::default(),
            fresh_ms: 20,
            session_ms: 1_500,
            election_ms: 10,
            consensus: Consensus::Inside(Dials { tick_ms: 1, first_chain, held: first_chain > 1, ..Dials::default() }),
            threads: kernel::Threads::One,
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
        loop {
            self.restores.extend(self.out.restores.iter().cloned());
            let rows = std::mem::take(&mut self.out.rows);
            let Some(last) = rows.last().map(|r| r.chain) else { return };
            let flush = self.out.flush;
            self.handed.extend(rows.iter().cloned());
            send(&self.journal, rows, flush).unwrap();
            if !flush {
                return;
            }
            self.mark = *mark(&self.journal, last).unwrap().last().unwrap();
            self.node.step(NodeIn::Durable { chain: self.mark }, &mut self.tape, &mut self.out);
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

/// A life before: rows of another resource, flushed; the next life opens
/// the dir and boots over them.
fn a_life_before(m: &mut Machine) -> Vec<Row> {
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let j = journal(&o, b.start.clone()).unwrap();
    let mut r = Rows::from(b.start.next);
    let mut rows = r.entries(GA, 5, 60);
    rows.push(r.hard(GA, 3));
    send(&j, rows.clone(), true).unwrap();
    mark(&j, rows.last().unwrap().chain).unwrap();
    rows
}

/// This life: booted over the life before, its journal on the tiny dials,
/// its reader, and Node from boot's next chain number.
fn this_life(m: &mut Machine) -> (Life, JournalReader, Run, Vec<Row>) {
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), TINY).unwrap();
    let reader = JournalReader::new(retired, &b, life.files(), TINY.piece);
    let run = Run::new(j, b.start.next);
    (life, reader, run, rows_of(&b))
}

/// The pieces' rows, after checking the pieces are as `Boot` takes them:
/// each piece's rows every chain number from its first to its last, each
/// piece starting where the one before ended, only the last one marked the
/// end, and it ending at the restore's last.
fn pieces_whole(pieces: &[Piece], r: &Restore) -> Vec<Row> {
    assert!(!pieces.is_empty());
    let mut next = pieces[0].first;
    for (k, p) in pieces.iter().enumerate() {
        assert_eq!(p.first, next, "piece {k} does not start where the last ended");
        assert!(p.first <= p.last);
        assert!(p.rows.iter().map(|row| row.chain).eq(p.first..=p.last), "piece {k}'s rows are not whole");
        assert_eq!(p.end, k + 1 == pieces.len(), "piece {k}'s end");
        next = p.last + 1;
    }
    assert_eq!(pieces.last().unwrap().last, r.last);
    pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect()
}

/// The reader answers a reopen's restore with every row of the journal up
/// to the restore's last chain number, those of the life before as boot
/// read them and this life's own across three segments, in pieces that
/// Node takes as its `Boot` input: the copy keeps its vote, its entries
/// and its commit, and takes the leader's next entry after them.
#[test]
fn a_reopen_s_restore_is_answered_from_the_journal() {
    let mut m = Machine::new();
    let before = a_life_before(&mut m);
    let (o, reader, mut run, booted_rows) = this_life(&mut m);
    assert_eq!(booted_rows, before, "boot read the life before");
    let first = before.last().unwrap().chain + 1;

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
    assert_eq!(run.handed.first().unwrap().chain, first);
    let segments = o.files().list().unwrap().iter().filter(|n| n.starts_with("journal-")).count();
    assert!(segments >= 3, "this life's rows are in {segments} segments, wanted 3 or more");

    run.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    run.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
    let r = Restore { resource: id(), last, group: None };
    assert_eq!(run.restores, core::slice::from_ref(&r));
    assert_eq!(run.node.kept(2, 0), None, "no copy before the restore's last piece");

    let mark = run.marked(r.last);
    let pieces = reader.restore(&r, mark).unwrap();
    assert!(pieces.len() > 3, "{} pieces, wanted them small", pieces.len());
    let rows = pieces_whole(&pieces, &r);
    assert_eq!(rows[0].chain, 1, "the restore starts at the journal's first row");
    let (old, new) = rows.split_at(usize::try_from(first - 1).unwrap());
    assert_eq!(old, &before[..], "the life before's rows, as boot read them");
    assert_eq!(new, &run.handed[..], "this life's rows, as Node handed them out");

    for p in &pieces {
        run.step(NodeIn::Boot { first: p.first, last: p.last, end: p.end, rows: &p.rows });
    }
    assert_eq!(run.node.kept(2, 0), Some((17, 24)), "applied 16, entries 17 to 24 above it");
    assert_eq!(run.node.group(2, 0).unwrap().0.applied(), 16);

    // OTHER's vote in term 1 is refused: the copy voted for PEER. It
    // hands out no row.
    let handed = run.handed.len();
    run.heard(TO_OTHER, &vote(OTHER_ID, 1, (1, 24)));
    assert_eq!(run.handed.len(), handed, "a refused vote hands out no row");
    // PEER's next entry follows entry 24: its row follows the restore's.
    run.heard(TO_PEER, &append(24, 24, 1));
    assert!(
        matches!(run.handed.get(handed), Some(Row { chain, body: kernel::RowBody::Entry { index: 25, .. }, .. }) if *chain == last + 1),
        "{:?}",
        run.handed.get(handed)
    );
}

/// A restore past the durable mark is the caller's fault: the reader is
/// given one only once the mark reaches its last chain number.
#[test]
#[should_panic(expected = "past the durable mark")]
fn a_restore_past_the_mark_is_the_caller_s_fault() {
    let mut m = Machine::new();
    let (_o, reader, run, _) = this_life(&mut m);
    let _ = reader.restore(&Restore { resource: id(), last: run.mark + 1, group: None }, run.mark);
}

/// The buffer of no rows asking a flush, through Node: a hard state that
/// moves only the commit asks none, and the reader's wait gets its mark.
#[test]
fn rows_that_asked_no_flush_get_their_mark() {
    let mut m = Machine::new();
    let (_o, _reader, mut run, _) = this_life(&mut m);
    run.heard(TO_PEER, &vote(PEER_ID, 1, (0, 0)));
    run.heard(TO_PEER, &append(0, 0, 2));
    run.heard(TO_PEER, &append(2, 2, 0));
    let last = run.handed.last().unwrap().chain;
    assert!(run.mark < last, "the commit's hard state asked a flush");
    run.journal.send(Buffer { thread: 0, rows: Vec::new(), flush: true }).unwrap();
    assert!(mark(&run.journal, last).is_ok());
}

/// The first chain numbers of the journal segments in a folder, in order.
fn firsts(folder: &std::path::Path, epoch: u64) -> Vec<u64> {
    let mut out: Vec<u64> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok()?.strip_prefix(&format!("journal-{epoch}-"))?.parse().ok())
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

/// The review's P15, P16 and P27 (spec/SHELL.md 2.5, "H3's review
/// fixes"): Node asks a restore up to the last chain number it handed out
/// for one resource, which in real use sits below later rows of other
/// resources. Rows of three resources across segment ends, in the life
/// before and in this life; restores whose last sits inside a retired
/// segment with rows after it, at this life's first chain number, inside
/// one of this life's segments that is not its last, and at the first row
/// of one of this life's later segments: each gives exactly the rows up to
/// its last.
#[test]
fn a_restore_reads_only_to_its_last() {
    let mut m = Machine::new();
    let before = {
        let (_d, o) = m.life().unwrap();
        let b = booted(&o).unwrap();
        let j = Journal::start(o.life.files(), o.life.look().unwrap(), b.start.clone(), TINY).unwrap();
        let (rows, _) = three_resources(&j, &mut Rows::from(b.start.next), 6);
        j.stop();
        rows
    };
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    assert_eq!(rows_of(&b), before, "boot read the life before");
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), TINY).unwrap();
    let reader = JournalReader::new(retired, &b, life.files(), TINY.piece);
    let (own, mark) = three_resources(&j, &mut Rows::from(b.start.next), 9);
    let all: Vec<Row> = before.iter().chain(&own).cloned().collect();

    let old = firsts(&m.path("retired-1"), 1);
    let new = firsts(life.folder(), 2);
    assert!(old.len() >= 2 && new.len() >= 3, "segments: {old:?} before, {new:?} now");
    assert!(old[0] + 1 < old[1] - 1, "the first retired segment holds rows after its second");
    let lasts = [old[0] + 1, b.start.next, new[0] + 1, new[1]];
    for last in lasts {
        let r = Restore { resource: GA.resource, last, group: None };
        let pieces = reader.restore(&r, mark).unwrap_or_else(|e| panic!("a restore to {last}: {e}"));
        let rows: Vec<Row> = pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect();
        assert_eq!(rows, all[..usize::try_from(last).unwrap()], "a restore to {last}");
    }
    j.stop();
}

/// The restore checks each entry's batch under its own checksum, as boot
/// does (spec/SHELL.md 2.5, "H3's review fixes"): this life's own
/// segments were never read before, and a row head's checksum does not
/// cover its batch. A byte of an own row's batch flipped on disk, after
/// its mark: the restore that reaches it gives `InvalidData`.
#[test]
fn a_restore_checks_each_batch() {
    let mut m = Machine::new();
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), TINY).unwrap();
    let reader = JournalReader::new(retired, &b, life.files(), TINY.piece);
    let (rows, mark) = three_resources(&j, &mut Rows::from(b.start.next), 2);
    let r = Restore { resource: GA.resource, last: rows[1].chain, group: None };
    assert!(reader.restore(&r, mark).is_ok(), "the restore before the flip");
    let seg = life.folder().join(format!("journal-{}-{}", life.epoch(), rows[0].chain));
    let mut bytes = std::fs::read(&seg).unwrap();
    // The segment's head, the row's head, its entry's 17 bytes, then the
    // batch.
    let at = usize::try_from(::io::segment::HEAD).unwrap() + 40 + 17 + 10;
    bytes[at] ^= 0x5a;
    std::fs::write(&seg, bytes).unwrap();
    let e = reader.restore(&r, mark).expect_err("a restore over a batch that fails its checksum");
    assert_eq!(e.kind(), std::io::ErrorKind::InvalidData, "{e}");
    j.stop();
}

/// Read-backs (spec/SHELL.md 2.2, "As built at H6"): a group's entries
/// from a first index to a last, each index's last row, cuts applied,
/// across the life before and this one, the top part given; a range the
/// journal does not hold reads as none; and a second read-back opens fewer
/// segments, since each segment read whole keeps its groups' spans.
#[test]
fn a_read_back_gives_the_top_of_its_range_as_the_journal_holds_it() {
    use kernel::{Back, RowBody};
    let mut m = Machine::new();
    let mut r = Rows::from(1);
    let before = {
        let (_d, o) = m.life().unwrap();
        let b = booted(&o).unwrap();
        let j = Journal::start(o.life.files(), o.life.look().unwrap(), b.start.clone(), TINY).unwrap();
        let (rows, _) = three_resources(&j, &mut r, 9);
        j.stop();
        rows
    };
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), TINY).unwrap();
    let mut reader = JournalReader::new(retired, &b, life.files(), TINY.piece);
    assert_eq!(r.next, b.start.next);
    let (own, _) = three_resources(&j, &mut r, 9);
    // GA's entries so far: 6 in each life. A cut from index 10 and two
    // entries at 10 and 11 again, of another term.
    let ga = |rows: &[Row]| -> Vec<(u64, u64, Vec<u8>, u64)> {
        rows.iter()
            .filter(|row| row.group == GA)
            .filter_map(|row| match &row.body {
                RowBody::Entry { index, term, batch } => Some((*index, *term, batch.clone(), row.chain)),
                _ => None,
            })
            .collect()
    };
    let mut held = ga(&before);
    held.extend(ga(&own));
    assert_eq!(held.iter().map(|e| e.0).collect::<Vec<_>>(), (1..=12).collect::<Vec<_>>());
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
    let mut rows = vec![cut];
    rows.extend(again.iter().cloned());
    send(&j, rows, true).unwrap();
    let mark = *mark(&j, again[1].chain).unwrap().last().unwrap();
    held.truncate(9);
    held.extend(ga(&again));
    // The whole of 3 to 11: entries of both lives, the cut's two again.
    let back = |first, last| Back { group: GA, voter: 1, first, last };
    let read = reader.back(&back(3, 11), mark).unwrap().expect("3 to 11 is held");
    let want: Vec<_> = held[2..11].to_vec();
    assert_eq!(read.first, 3);
    assert_eq!(read.entries, want.iter().map(|e| (e.0, e.1, e.2.clone())).collect::<Vec<_>>());
    assert_eq!(read.chains, want.iter().map(|e| e.3).collect::<Vec<_>>());
    // Index 12 went with the cut and was not written again.
    assert_eq!(reader.back(&back(3, 12), mark).unwrap(), None, "12 is not held");
    assert_eq!(reader.back(&back(0, 4), mark).unwrap(), None, "index 0 is no row's");
    // A second read-back of a range in this life alone opens fewer
    // segments than the first, which read every one.
    let opened = reader.opened();
    let read = reader.back(&back(10, 11), mark).unwrap().unwrap();
    assert_eq!((read.first, read.entries.len()), (10, 2));
    let first_cost = opened;
    let second = reader.opened() - opened;
    let all = u64::try_from(firsts(&m.path("retired-1"), 1).len() + firsts(life.folder(), 2).len()).unwrap();
    assert!(second < all, "the index let the read-back pass segments: {second} of {all} opened");
    assert!(first_cost >= all, "the first read-backs read every segment: {first_cost} of {all}");
    j.stop();
}

/// A read-back's answer is the top part of its range: at most 1 MiB of
/// batches, whole entries that end at its last, and always one.
#[test]
fn a_read_back_past_a_mebibyte_gives_its_top_part() {
    use kernel::{Back, RowBody};
    const BIG: JDials = JDials { segment: 4 << 20, margin: 1 << 20, cap: 512 << 10, row: 600 << 10, piece: 1 << 20 };
    let mut m = Machine::new();
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), BIG).unwrap();
    let mut reader = JournalReader::new(retired, &b, life.files(), BIG.piece);
    let rows: Vec<Row> = (1..=5u64)
        .map(|index| Row {
            chain: index,
            group: GA,
            body: RowBody::Entry {
                index,
                term: 1,
                batch: common::jr::batch(GA, 3 * index, 3, 300 << 10, u8::try_from(index).unwrap()),
            },
        })
        .collect();
    send(&j, rows, true).unwrap();
    let mark = *mark(&j, 5).unwrap().last().unwrap();
    let read = reader.back(&Back { group: GA, voter: 1, first: 1, last: 5 }, mark).unwrap().unwrap();
    // 300 KiB each: three fit in 1 MiB, four do not.
    assert_eq!((read.first, read.chains), (3, vec![3, 4, 5]));
    let one = reader.back(&Back { group: GA, voter: 1, first: 5, last: 5 }, mark).unwrap().unwrap();
    assert_eq!(one.entries.len(), 1);
    j.stop();
}

/// SHELL 2.14's `journal-unreadable` (132, since V5-59): a read the
/// journal cannot answer comes back from the reader's thread as that
/// named stop, which the kernel thread halts on, so the process exits with
/// the name and the number. A read-back of a range the journal does not
/// hold: group A has entries 1 to 3 here, the ask is 1 to 9.
#[test]
fn a_read_the_journal_cannot_answer_is_journal_unreadable() {
    use ::io::port::Bell;
    use ::io::reader::{ReadAnswer, ReadAsk, ReaderThread};
    use kernel::Back;
    let mut m = Machine::new();
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), TINY).unwrap();
    let mut r = Rows::from(b.start.next);
    let rows = r.entries(GA, 3, 60);
    send(&j, rows.clone(), true).unwrap();
    let mark = *mark(&j, rows.last().unwrap().chain).unwrap().last().unwrap();
    let reader = JournalReader::new(retired, &b, life.files(), TINY.piece);
    let mut t = ReaderThread::start(reader, Bell::new()).unwrap();
    let mut asks = t.port(1 << 20).unwrap();
    let answers = t.answers().unwrap();
    asks.try_send(ReadAsk::Back(Back { group: GA, voter: 1, first: 1, last: 9 }, mark)).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let answer = loop {
        if let Some(a) = answers.try_recv().unwrap() {
            break a;
        }
        assert!(std::time::Instant::now() < end, "the reader's thread gave no answer");
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    match answer {
        ReadAnswer::Failed(why) => {
            assert_eq!((why.name, why.code), ("journal-unreadable", 132), "{why}");
            assert!(why.why.contains("entries 1 to 9"), "{why}");
            assert!(why.to_string().starts_with("journal-unreadable (132): "), "{why}");
        }
        other => panic!("a read-back of entries not held answered {other:?}"),
    }
    t.stop();
    j.stop();
}

/// A resource's two groups, as two kernel threads hold them under `group`.
const D0: Group = Group { resource: [0xd; 16], group: 0 };
const D1: Group = Group { resource: [0xd; 16], group: 1 };

/// Row 13's reader half (spec/SHELL.md 2.15, as built at HT2, picks 4 to
/// 6): a life before holds both groups' rows and another resource's; in
/// this life three kernel threads, one a group, each number their rows
/// from 1, the journal giving chain numbers as their buffers come, across
/// segments. The two restores one open asks, each by its thread's own last
/// row and its group, and a third by own row 0, read the journal in one
/// pass, each segment once: each is given the rows of its group alone, the
/// life before's and this life's to its thread's own last, in pieces that
/// tile the chain numbers from the journal's first to that row. Red with a
/// pass a restore, and with own numbers read as chain numbers.
#[test]
fn a_resource_s_two_restores_read_the_journal_once() {
    use ::io::journal::{Buffer, Said};
    let mut m = Machine::new();
    let before = {
        let (_d, o) = m.life().unwrap();
        let b = booted(&o).unwrap();
        let j = Journal::start(o.life.files(), o.life.look().unwrap(), b.start.clone(), TINY).unwrap();
        let mut r = Rows::from(b.start.next);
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
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let next = b.start.next;
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), TINY).unwrap();
    let mut reader = JournalReader::new(retired, &b, life.files(), TINY.piece);
    // Threads 1, 2 and 3 hold D0, GC and D1; each numbers its rows from 1.
    let mut own = [Rows::from(1), Rows::from(1), Rows::from(1)];
    let mut came: Vec<(u64, Row)> = Vec::new();
    for k in 0..15usize {
        let t = k % 3;
        let part = own[t].entries([D0, GC, D1][t], 1 + k % 2, 60);
        came.extend(part.iter().map(|r| (u64::try_from(t).unwrap() + 1, r.clone())));
        j.send(Buffer { thread: u64::try_from(t).unwrap() + 1, rows: part, flush: true }).unwrap();
    }
    let lasts = [own[0].next - 1, own[1].next - 1, own[2].next - 1];
    let mut stream = 0;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while stream < next - 1 + u64::try_from(came.len()).unwrap() && std::time::Instant::now() < end {
        match j.said() {
            Some(Said::Mark(mk)) => stream = stream.max(mk.chain),
            Some(Said::Stop(s)) => panic!("the journal stopped: {s:?}"),
            None => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
    }
    let all: Vec<Row> = (next..).zip(&came).map(|(chain, (_, r))| Row { chain, ..r.clone() }).collect();
    assert_eq!(stream, all.last().unwrap().chain, "every row marked");
    let segments = firsts(&m.path("retired-1"), 1).len() + firsts(life.folder(), 2).len();
    assert!(segments >= 4, "{segments} segments");

    // Thread 1 asks to its own row 4, thread 3 to its last, and a thread of
    // D1 that wrote nothing in this life to own row 0.
    let asks = [
        (Restore { resource: D0.resource, last: 4, group: Some(0) }, stream),
        (Restore { resource: D1.resource, last: lasts[2], group: Some(1) }, stream),
        (Restore { resource: D1.resource, last: 0, group: Some(1) }, stream),
    ];
    let answers = reader.restores(&asks);
    let one = reader.passed();
    assert!(one <= u64::try_from(segments).unwrap(), "one pass read {one} of {segments} segments");
    for ((r, _), a) in asks.iter().zip(answers) {
        let pieces = a.unwrap_or_else(|e| panic!("{r:?}: {e}"));
        let g = Group { resource: r.resource, group: r.group.unwrap() };
        let thread = if g == D0 { 1 } else { 3 };
        // The group's rows of the life before, then this life's thread's
        // rows to its own row `last`.
        let mut want: Vec<Row> = before.iter().filter(|row| row.group == g).cloned().collect();
        let mine: Vec<&Row> = all.iter().zip(&came).filter(|(_, c)| c.0 == thread).map(|(row, _)| row).collect();
        want.extend(mine.iter().take(usize::try_from(r.last).unwrap()).map(|row| (*row).clone()));
        let to = if r.last == 0 { next - 1 } else { mine[usize::try_from(r.last).unwrap() - 1].chain };
        let mut at = 1;
        for (k, p) in pieces.iter().enumerate() {
            assert_eq!(p.first, at, "{r:?}: piece {k} starts where the last ended");
            assert!(p.first <= p.last && p.rows.iter().all(|row| (p.first..=p.last).contains(&row.chain)));
            assert_eq!(p.end, k + 1 == pieces.len());
            at = p.last + 1;
        }
        assert_eq!(pieces.last().unwrap().last, to, "{r:?}: the last piece ends at its own last row's chain number");
        let got: Vec<Row> = pieces.iter().flat_map(|p| p.rows.iter().cloned()).collect();
        assert_eq!(got, want, "{r:?}: its group's rows alone");
    }
    // The same restores asked one at a time read more.
    for a in &asks {
        let _ = reader.restores(core::slice::from_ref(a));
    }
    let apart = reader.passed() - one;
    assert!(apart > one, "apart {apart} against one pass {one}");
    j.stop();
}
