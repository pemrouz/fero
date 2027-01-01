//! L5 (spec/LOG.md pick 5): `io` serves every read of the log, in its
//! journal reader.
//!
//! - `each_ask_reads_across_segments_as_the_journal_holds_it`: on segments
//!   of 1 KiB, entries of two groups between them, and a cut: the feed as
//!   built from the log's first index, a feed again from its next, the
//!   entry at an index, the top part below an index, nothing below 1, and
//!   none for an index the journal does not hold. A member change's entry
//!   is read as any other, with no bytes, the log's first among them.
//! - `each_piece_is_at_most_a_mebibyte`: entries of 300 KiB, so three fit
//!   in 1 MiB and four do not: a feed comes in pieces of three, each read
//!   from the next; a top part is the three below its index; one entry is
//!   one. Plants: a top part an entry short; a piece past 1 MiB.
//! - `random_logs_read_as_the_journal_holds_them`: seeded rows of two
//!   groups over two lives, cuts and member changes among them, each read
//!   of the log and each read-back against the rows themselves. Plants: a
//!   read that stops before the last cut; an older segment's entries kept
//!   past a newer one's cut, up and down; a read-back that never starts
//!   further back; a segment looked over once and not as it grows.
//! - `a_long_log_is_read_about_once_whatever_its_pieces`: 16 MiB in one
//!   segment, fed up a piece at a time and read back down the same way: the
//!   disk's calls. Plant: each piece read from the segment's start.
//! - `a_sub_s_credit_goes_on_and_a_link_s_stops`: the link thread's row
//!   (`common/lrows/credit.rs`). Plant: a sub's `CREDIT` stopped.
//! - `a_real_servers_reader_from_each_start` and `..._below_the_ring`: a
//!   server's readers over a link from each start, on a row and below it,
//!   with the ring holding every batch and with it holding the last alone,
//!   so each read of the log goes through the journal reader; again once the
//!   server started anew; and each server start replayed.
//! - `a_table_lost_and_taken_again_is_read_whole_and_replays`: the log then
//!   holds a server's own rows with another's between them; its readers have
//!   every entry, before the loss and after, and its tape replays.
//! - `a_grown_groups_reader_from_each_start` and `..._below_the_ring`: the
//!   same on three servers that start together, whose log begins with the
//!   member changes that grew it.
//! - `a_write_sent_again_is_told_its_first_answer_from_the_journal`: the
//!   feed of one entry that a repeat's answer takes (SURFACE.md 5.8 pick
//!   16), on a server and on its next life.
//! - `a_reader_behind_a_log_that_is_written_comes_forward`: a server whose
//!   ring holds the last batch alone, so each write moves the end of what
//!   the reader is owed from the disk while it is read. Plants: what was
//!   read before the end moved dropped; a feed asked again from its start.

mod common;

use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ::io::journal::{Dials as JDials, Journal, Start as Begin};
use ::io::kthread::Call;
use ::io::parts::BackRead;
use ::io::reader::{JournalReader, LogAsk};
use ::io::room::Room;
use ::io::server::Server;
use ::io::tables::Tables;
use common::client::{head, hello, part, sealed, write_under, Client, Frames};
use common::fault::{FaultDisk, Op as Touch};
use common::jr::{mark, send, Machine, Opened, Rows, GA, GB, TABLES};
use common::replay::{replay_dir, Replayed};
use common::server::{halted, leads, open, opts, ports, turn_all, Halts};
use common::Scratch;
use kernel::flow::Ask;
use kernel::{Back, Feed, Row, RowBody};
use rule::plants::red;
use wire::ask::{begin_ask, put_ask_op_write, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::flow::{delta, end, put_log_read, snap, At, Start, Until};
use wire::frame::{self, end_message, CAP, DELTA, END, SNAP};
use wire::line::health;
use wire::op::Op;
use wire::start::Table;
use wire::value::{equals, put_value, Value};
use wire::{Keys, Reader, Version};

/// Segments of 1 KiB: a few rows each.
const TINY: JDials = JDials { segment: 1 << 10, margin: 384, cap: 256, row: 128, piece: 256, save: 64 << 20 };

/// Segments of 4 MiB, for rows of 300 KiB.
const BIG: JDials =
    JDials { segment: 4 << 20, margin: 1 << 20, cap: 512 << 10, row: 600 << 10, piece: 1 << 20, save: 64 << 20 };

/// A feed of group 0 for sub 1 on link 0, as Node holds it.
fn feed(ask: Ask, to: u64, next: Option<u64>) -> LogAsk {
    let feed = Feed { link: 0, sub: 1, resource: 1, group: 0, to, next, owed: next.is_none(), ask };
    LogAsk { feed, group: GA }
}

/// A piece's indexes and batches.
fn got(read: &BackRead) -> Vec<(u64, Vec<u8>)> {
    let got: Vec<_> = read.rows.iter().map(|r| r.entry().expect("an entry's row")).collect();
    assert!(got.first().is_none_or(|e| e.0 == read.first), "the first is the first fed");
    got.iter().map(|e| (e.0, e.2.to_vec())).collect()
}

/// Group `GA`'s entries of `rows` from `from` to `to`, by index.
fn want(rows: &[Row], from: u64, to: u64) -> Vec<(u64, Vec<u8>)> {
    let mut by: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.group == GA) {
        match &r.body {
            RowBody::Entry { index, batch, .. } => drop(by.insert(*index, batch.clone())),
            RowBody::Member { index, .. } => drop(by.insert(*index, Vec::new())),
            RowBody::Cut { from } => drop(by.split_off(from)),
            _ => {}
        }
    }
    by.range(from..=to).map(|(i, b)| (*i, b.clone())).collect()
}

/// The next life's disk and root, its journal on `dials`, and the reader of
/// its table `a`, taken, and its id kept, before a row of it is written.
fn reader(m: &mut Machine, dials: JDials) -> (Arc<FaultDisk>, Opened, Journal, JournalReader) {
    let (disk, o) = m.life().unwrap();
    let j = Journal::start(o.files(), Begin { next: o.next, ..Begin::default() }, dials).unwrap();
    let (name, id) = TABLES[0];
    let tables = Tables::new(o.takes.clone(), j.feed(), &[(name.into(), id)]);
    tables.want(name).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while (0..2).any(|g| tables.held(name, g).is_none()) {
        assert!(Instant::now() < end, "the table's take never ended");
        thread::sleep(Duration::from_millis(1));
    }
    tables.mark(name, Table::Kept(id)).unwrap();
    (disk, o, j, JournalReader::new(tables, dials.piece))
}

/// One read of the log, its table held.
fn log(r: &JournalReader, a: &LogAsk, mark: u64) -> Option<BackRead> {
    r.log(a, mark).unwrap().expect("the table is held")
}

/// One read-back of `GA`, its table held.
fn back(r: &JournalReader, first: u64, last: u64, mark: u64) -> Option<BackRead> {
    r.back(&Back { group: GA, voter: 1, first, last }, mark).unwrap().expect("the table is held")
}

#[test]
fn each_ask_reads_across_segments_as_the_journal_holds_it() {
    let mut m = Machine::new();
    let (_d, _o, j, r) = reader(&mut m, TINY);
    let mut rows = Rows::from(1);
    let mut all = Vec::new();
    for k in 0..20 {
        for g in [GA, GB] {
            // The log's first entry and one more of `GA`'s, 1 and 21, and
            // the last below its cut, 34, are a member change's.
            let b = match (g == GA, k) {
                (true, 0 | 10) => [vec![rows.member(g)], rows.entries(g, 1, 60)].concat(),
                (true, 16) => [rows.entries(g, 1, 60), vec![rows.member(g)]].concat(),
                _ => rows.entries(g, 2, 60),
            };
            send(&j, b.clone(), true).unwrap();
            all.extend(b);
        }
    }
    // A cut from 35, and 35 to 40 again.
    let mut again = vec![rows.cut(GA, 35)];
    again.extend(rows.entries(GA, 6, 70));
    send(&j, again.clone(), true).unwrap();
    all.extend(again);
    let mark = *mark(&j, rows.next - 1).unwrap().last().unwrap();
    // The feed as built: from the log's first index, all of 1 to 40.
    let read = log(&r, &feed(Ask::From(0), 41, None), mark).expect("1 to 40 are held");
    assert_eq!(got(&read), want(&all, 1, 40));
    // Again from its next.
    let read = log(&r, &feed(Ask::From(0), 41, Some(17)), mark).unwrap();
    assert_eq!(got(&read), want(&all, 17, 40));
    // From its next too where its end rose since, so that a `LogFrom` is
    // owed again: what it was fed is not read a second time.
    let mut risen = feed(Ask::From(3), 41, Some(17));
    risen.feed.owed = true;
    let read = log(&r, &risen, mark).expect("17 on is held");
    assert_eq!(got(&read), want(&all, 17, 40));
    // From an index: 30 to 33, the feed's end.
    let read = log(&r, &feed(Ask::From(30), 34, None), mark).unwrap();
    assert_eq!(got(&read), want(&all, 30, 33));
    // The entry at an index: the cut's own, one before it, and a member
    // change's, the log's first among them.
    for at in [36, 9, 34, 21, 1] {
        let read = log(&r, &feed(Ask::From(at), at + 1, None), mark).unwrap();
        assert_eq!(got(&read), want(&all, at, at), "the entry at {at}");
    }
    // The top part below 38: all of 1 to 37, under 1 MiB.
    let read = log(&r, &feed(Ask::Top, 38, None), mark).unwrap();
    assert_eq!(got(&read), want(&all, 1, 37));
    // Below 1 the log holds nothing: an empty piece whose first is 1.
    let read = log(&r, &feed(Ask::Top, 1, None), mark).unwrap();
    assert_eq!((read.first, read.rows.len()), (1, 0));
    // Past the log's end, none is held.
    assert_eq!(log(&r, &feed(Ask::From(0), 60, Some(45)), mark), None);
    j.stop();
}

#[test]
fn each_piece_is_at_most_a_mebibyte() {
    let mut m = Machine::new();
    let (_d, _o, j, r) = reader(&mut m, BIG);
    let mut rows = Rows::from(1);
    let mut all = Vec::new();
    for _ in 0..8 {
        let b = rows.entries(GA, 1, 300 << 10);
        send(&j, b.clone(), true).unwrap();
        all.extend(b);
    }
    let mark = *mark(&j, 8).unwrap().last().unwrap();
    // The feed: 1 to 3, then from each next, 4 to 6 and 7 to 8.
    let read = log(&r, &feed(Ask::From(0), 9, None), mark).unwrap();
    assert_eq!(got(&read), want(&all, 1, 3), "three of 300 KiB in the first piece");
    for (next, last) in [(4, 6), (7, 8)] {
        let read = log(&r, &feed(Ask::From(0), 9, Some(next)), mark).unwrap();
        assert_eq!(got(&read), want(&all, next, last), "the piece from {next}");
    }
    // The top part below 9: 6 to 8, three again.
    let read = log(&r, &feed(Ask::Top, 9, None), mark).unwrap();
    assert_eq!(got(&read), want(&all, 6, 8), "the top part below 9");
    let read = log(&r, &feed(Ask::Top, 3, None), mark).unwrap();
    assert_eq!(got(&read), want(&all, 1, 2), "the top part below 3");
    // The entry at 5, alone.
    let read = log(&r, &feed(Ask::From(5), 6, None), mark).unwrap();
    assert_eq!(got(&read), want(&all, 5, 5));
    j.stop();
}

/// A seeded run's draws, so a red seed runs the same again.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// How many of `sizes` a piece holds: one, and more while they are at most
/// 1 MiB together.
fn fits(sizes: impl Iterator<Item = usize>) -> usize {
    let mut sum = 0;
    let most = sizes.take_while(|n| {
        sum += n;
        sum <= 1 << 20
    });
    most.count().max(1)
}

/// One read of `GA`'s log or one read-back, drawn, against the rows.
fn ask_once(r: &JournalReader, all: &[Row], mark: u64, draw: &mut Draw) {
    let Some(last) = want(all, 1, u64::MAX).last().map(|e| e.0) else { return };
    // Half from the log's start, and one in four to past its end.
    let first = if draw.below(2) == 0 { 1 } else { 1 + draw.below(last) };
    let past = if draw.below(4) == 0 { 1 + draw.below(12) } else { 0 };
    let to = first + 1 + if past > 0 { last - first + past } else { draw.below(last - first + 1) };
    let kind = draw.below(4);
    let whole = want(all, if kind == 2 { 1 } else { first }, to - 1);
    let read = match kind {
        0 => log(r, &feed(Ask::From(first), to, None), mark),
        1 => log(r, &feed(Ask::From(1), to, Some(first)), mark),
        2 => log(r, &feed(Ask::Top, to, None), mark),
        _ => back(r, first, to - 1, mark),
    };
    if kind > 1 && past > 0 {
        return assert_eq!(read, None, "ask {kind} of {first} to {to} past {last}");
    }
    let read = read.unwrap_or_else(|| panic!("ask {kind} of {first} to {to}, its last {last}, under {mark}: none"));
    // Up, a piece may end sooner, where entries an older segment held of a
    // tail cut since filled it.
    let piece = if kind < 2 {
        &whole[..fits(whole.iter().map(|e| e.1.len())).min(read.rows.len().max(1))]
    } else {
        &whole[whole.len() - fits(whole.iter().rev().map(|e| e.1.len()))..]
    };
    assert!(got(&read) == piece, "ask {kind} of {first} to {to}: not the {} from {}", piece.len(), piece[0].0);
}

#[test]
fn random_logs_read_as_the_journal_holds_them() {
    for seed in 1..=8 {
        let (mut m, mut draw) = (Machine::new(), Draw(seed));
        let (mut rows, mut all) = (Rows::from(1), Vec::new());
        for _ in 0..2 {
            let (_d, o, j, r) = reader(&mut m, BIG);
            rows.next = o.next;
            for _ in 0..40 {
                let last = want(&all, 1, u64::MAX).last().map_or(0, |e| e.0);
                let g = if draw.below(4) == 0 { GB } else { GA };
                let b = match draw.below(8) {
                    0 if last > 0 => vec![rows.cut(GA, last - draw.below(last.min(12)))],
                    // The last again and one more, small ones.
                    2 if last > 0 => [vec![rows.cut(GA, last)], rows.entries(GA, 2, 1 << 10)].concat(),
                    1 => vec![rows.member(g)],
                    n => rows.entries(g, 1 + usize::from(n > 4), 1 + usize::try_from(draw.below(150 << 10)).unwrap()),
                };
                send(&j, b.clone(), true).unwrap();
                all.extend(b);
                let mark = *mark(&j, rows.next - 1).unwrap().last().unwrap();
                for _ in 0..draw.below(4) {
                    ask_once(&r, &all, mark, &mut draw);
                }
            }
            j.stop();
        }
    }
}

#[test]
fn a_long_log_is_read_about_once_whatever_its_pieces() {
    const LONG: JDials = JDials { segment: 20 << 20, ..BIG };
    let mut m = Machine::new();
    let (disk, _o, j, r) = reader(&mut m, LONG);
    let mut rows = Rows::from(1);
    for _ in 0..40 {
        send(&j, rows.entries(GA, 4, 100 << 10), true).unwrap();
        mark(&j, rows.next - 1).unwrap();
    }
    let calls = |up: bool| {
        let (before, mut pieces) = (disk.log().len(), 0);
        let (mut next, mut last) = (1, 160);
        while next <= last {
            let read = match up {
                true => log(&r, &feed(Ask::From(1), 161, Some(next)), 160),
                false => back(&r, 1, last, 160),
            };
            let n = wire::num::len64(&read.unwrap().rows);
            (next, last) = if up { (next + n, last) } else { (next, last - n) };
            pieces += 1;
        }
        assert_eq!(pieces, 16, "ten entries of 100 KiB a piece");
        // The table's hold is kept beside them, by the clock.
        disk.log()[before..].iter().filter(|c| !matches!(c.op, Touch::ReadSmall | Touch::SetModified)).count()
    };
    let (up, down) = (calls(true), calls(false));
    // The look over it is a call a megabyte, and a piece three.
    assert!(up <= 80 && down <= 80, "{up} calls up, {down} down");
    j.stop();
}

#[test]
fn a_sub_s_credit_goes_on_and_a_link_s_stops() {
    let rows = common::lrows::credit::CREDIT_ROWS.iter().copied();
    let red = red(rows.filter(|r| r.0 == "a_sub_s_credit_goes_on_and_a_link_s_stops"));
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}

/// A row a `SNAP` holds: its key's list, its sequence and its value.
type SnapRow = (Vec<u8>, u64, Vec<u8>);

/// What a reader link had, by sub: each `SNAP` as its rows and its place
/// in the lens's slot, each record's sequence in order, and each `END`'s
/// code.
#[derive(Clone, Debug, Default)]
struct Had {
    snaps: Vec<(Vec<SnapRow>, Option<u64>)>,
    seqs: Vec<u64>,
    ends: Vec<u8>,
}

/// Each sub's [`Had`] on a link, and why its reading stopped.
type Seen = Arc<Mutex<(BTreeMap<u64, Had>, Option<String>)>>;

/// Reads a link's frames on a thread of its own into `seen`, strictly:
/// a `SNAP` in parts, or with a cut row, is an error, as is a `DELTA`
/// before its sub's first `SNAP`.
fn read_link(mut sock: TcpStream, slot: u16, seen: Seen) {
    thread::spawn(move || {
        let (mut inb, mut keys) = (Frames::default(), Keys::new());
        let why = 'link: loop {
            while let Some(f) = inb.whole() {
                let Ok(read) = frame::read(&f, CAP) else { break 'link "a frame that does not read".to_string() };
                let mut s = seen.lock().unwrap();
                for m in read.messages() {
                    match m.verb {
                        SNAP => {
                            let Ok(p) = snap(m.flags, m.body, &mut keys) else { break 'link "a SNAP".into() };
                            if !(p.first && p.last) || p.cut || p.piece.is_some() {
                                break 'link format!("sub {}: a SNAP in parts", p.sub);
                            }
                            let rows = p.rows.map(|r| (r.key.bytes().to_vec(), r.version.seq(), r.value.to_vec()));
                            let at = p.place.and_then(|mut x| x.find(|x| x.0 == slot)).map(|x| x.1.seq());
                            s.0.entry(p.sub).or_default().snaps.push((rows.collect(), at));
                        }
                        DELTA => {
                            let Ok(d) = delta(m.flags, m.body, &mut keys) else { break 'link "a DELTA".into() };
                            let had = s.0.entry(d.sub).or_default();
                            if had.snaps.is_empty() {
                                break 'link format!("sub {}: a DELTA before its SNAP", d.sub);
                            }
                            had.seqs.extend(d.runs.flat_map(|r| r.records().map(|rec| rec.seq).collect::<Vec<_>>()));
                        }
                        END => {
                            let Ok(e) = end(m.flags, m.body) else { break 'link "an END".into() };
                            s.0.entry(e.sub).or_default().ends.push(e.code);
                        }
                        _ => {}
                    }
                }
            }
            match inb.more(&mut sock) {
                Ok(true) => {}
                Ok(false) => break "ended".into(),
                Err(e) => break e.to_string(),
            }
        };
        seen.lock().unwrap().1 = Some(why);
    });
}

/// A write of ask `n`, number `n` of stream 100: `value` at `path` of the
/// row `rows`.
fn put(m: &mut Vec<u8>, n: u64, rows: &[&str], path: &[&str], value: &Value) {
    let at = begin_ask(m, &head(n, AskKind::Write, 100, n, NO_PATH, 1));
    let mut v = Vec::new();
    put_value(&mut v, value);
    let rows: Vec<Step<'_>> = rows.iter().map(|k| Step::Text(k)).collect();
    let path: Vec<Step<'_>> = path.iter().map(|k| Step::Text(k)).collect();
    put_ask_write(m, Type::Update, &rows, &path, None, Some(&v), Guard::None);
    end_message(m, at, 0).unwrap();
}

/// An object of int fields.
fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Object(fields.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect())
}

/// Now, in ms since 1970, as a batch's writer time counts.
fn now_ms() -> u64 {
    u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap()
}

/// A reader: its lens's field path, its start and cursor, the first
/// sequence it is fed (to 8), and its second `SNAP`'s place, if any:
/// from `'earliest'`, each slot at the cut's place, here none, so 0
/// (LOG.md pick 2).
type Case = (&'static [&'static str], Start, Option<u64>, u64, Option<u64>);

/// Whether `is` holds of some copy of a group 0 that server `s` says it has
/// (call 4): its commit and applied indexes, its voters and its learners.
fn group_0(s: &Server, is: impl Fn(u64, u64, &[u8]) -> bool) -> bool {
    let a = s.call(Call::Health(Room::new(1 << 16)));
    let room = a.room.expect("call 4 lends its room back");
    let mut r = Reader::new(room.filled(a.line));
    while let (Ok(kind), Ok(len)) = (r.u8(), r.varint()) {
        let Ok(body) = r.take(len) else { break };
        if kind != health::GROUP || body.get(16..18) != Some(&[0, 0]) {
            continue;
        }
        let mut f = Reader::new(&body[19..]);
        let [_term, _leader, commit, applied] = [(); 4].map(|()| f.varint().unwrap());
        if is(commit, applied, f.take(2).unwrap()) {
            return true;
        }
    }
    false
}

/// The row: `n` servers that start together, their rings holding
/// `ring_cap`, their groups grown to `n` voters, so on three the log
/// begins with member changes; server 0 leads. Eight writes to
/// partition `p` of group 0, one a batch, sequences 1 to 8: 1 the row
/// `[p, r]` an object, 2 its `a` an object, 3 its `b`, 4 `a.x`, 5 `b`, 6
/// `a.x`, 7 `b`, 8 another row `[p, r2]`; a time between 4 and 5, and one
/// before the servers' first start. Then a reader link, a `SUB` of selector
/// 4 for each start: at the row as built, and below it, at `[p, r].a`, its
/// first `SNAP` the row at 7 and its feed from the last whole value at or
/// before its start, here 2. A server of one then starts again and its
/// readers have the same, from the rows its take read and its own; and each
/// server start replays `same`, its reads of the log with it.
fn each_start(ring_cap: u64, n: u8) -> Result<(), String> {
    let dirs = Scratch::cluster(n.into());
    let halts: Halts = Arc::default();
    let hosts = ports(n.into());
    let start = |(me, dir)| {
        let mut o = opts(dir, &hosts, me, &halts);
        o.flow.ring_cap = ring_cap;
        o.raft.transfer = Some((kernel::Dials::EVERY_GROUP, 0));
        Server::start(o).unwrap()
    };
    let started: Vec<Server> = (0..).zip(&dirs).map(start).collect();
    let all: Vec<&Server> = started.iter().collect();
    for s in &all {
        open(s, "orders");
    }
    let mut room = Room::new(1 << 20);
    let ready = || leads(all[0]) && group_0(all[0], |_, _, members| members == [n, 0]);
    check!(turn_all(&all, &mut room, 30_000, ready), "server 0 leads groups of {n} voters");
    let id = common::scratch::founded(dirs[0].path(), "orders");
    let p = part(0);
    let slot = wire::slot::slot_of(p.as_bytes(), wire::slot::SLOT_MASK);
    let (int, a, b) = (|n| Value::Int(n), &["a"][..], &["b"][..]);
    let writes: [(&[&str], &[&str], Value); 8] = [
        (&["r"], &[], obj(&[("a", int(1)), ("b", int(1))])),
        (&["r"], a, obj(&[("x", int(2))])),
        (&["r"], b, int(3)),
        (&["r"], &["a", "x"], int(4)),
        (&["r"], b, int(5)),
        (&["r"], &["a", "x"], int(6)),
        (&["r"], b, int(7)),
        (&["r2"], &[], int(8)),
    ];
    let mut c = Client::new(&hosts[0]);
    let mut time = 0;
    for (n, (row, path, v)) in (1u64..).zip(&writes) {
        let mut m = Vec::new();
        put(&mut m, n, &[&p, row[0]], path, v);
        c.send(&sealed(&m));
        check!(turn_all(&all, &mut room, 10_000, || !c.codes(n).is_empty()), "write {n} answered");
        check!(c.codes(n) == [0], "write {n}: {:?}", c.codes(n));
        if n == 4 {
            // A batch is stamped with its thread's last tick, 5 ms back or
            // more on a busy box, so the time stands well clear of both.
            thread::sleep(Duration::from_millis(100));
            time = now_ms();
            thread::sleep(Duration::from_millis(100));
        }
    }
    // A leader answers once two of three disks hold a write, and applies it
    // once its own does, so now is the last write only from then on.
    let behind = || group_0(all[0], |commit, applied, _| applied < commit);
    check!(turn_all(&all, &mut room, 10_000, || !behind()), "server 0 has applied every write");
    let v = |q| Start::Version(Version::new(0, q).unwrap());
    let cases: [Case; 12] = [
        (&[], Start::Place, Some(4), 5, None),
        (&[], Start::Earliest, None, 1, Some(0)),
        (&[], Start::Back(2), None, 6, Some(5)),
        (&[], v(3), None, 3, Some(2)),
        (&[], Start::Time(time), None, 5, Some(4)),
        (&[], Start::Time(1), None, 1, Some(0)),
        (a, Start::Place, Some(4), 2, None),
        (a, Start::Earliest, None, 1, Some(0)),
        (a, Start::Back(2), None, 2, Some(3)),
        (a, v(6), None, 2, Some(5)),
        (a, Start::Time(time), None, 2, Some(4)),
        (a, Start::Time(1), None, 1, Some(0)),
    ];
    let mut m = Vec::new();
    for (sub, (path, start, cursor, ..)) in (1u64..).zip(&cases) {
        let rows = [Step::Text(&p), Step::Text("r")];
        let path: Vec<Step<'_>> = path.iter().map(|k| Step::Text(k)).collect();
        let cursor: Vec<(u16, Version)> = cursor.iter().map(|&q| (slot, Version::new(0, q).unwrap())).collect();
        put_log_read(&mut m, sub, &id, 0, At::Slots(&cursor), (&rows, &path), *start, Until::Never).unwrap();
    }
    // Each reads the row `r` alone, so the last write, `r2`'s, comes to none of them.
    let fed = |k: usize| (cases[k].3..=7).collect::<Vec<u64>>();
    let read = |servers: &[&Server], room: &mut Room| {
        let mut sock = TcpStream::connect(&hosts[0]).unwrap();
        sock.write_all(&[hello(), sealed(&m)].concat()).unwrap();
        let seen: Seen = Arc::default();
        read_link(sock.try_clone().unwrap(), slot, Arc::clone(&seen));
        let done = || {
            let s = seen.lock().unwrap();
            s.1.is_some() || (0..cases.len()).all(|k| s.0.get(&(k as u64 + 1)).is_some_and(|h| h.seqs == fed(k)))
        };
        let fed_all = turn_all(servers, room, 20_000, done);
        let (had, why) = seen.lock().unwrap().clone();
        (fed_all, had, why)
    };
    let mut reads = vec![read(&all, &mut room)];
    check!(started.into_iter().all(Server::stop), "a clean stop");
    if n == 1 {
        let s = start((0, &dirs[0]));
        open(&s, "orders");
        check!(turn_all(&[&s], &mut room, 30_000, || leads(&s)), "the server leads again");
        reads.push(read(&[&s], &mut room));
        check!(s.stop(), "a clean stop");
    }
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    // The row `[p, r]` now, at 7.
    let mut key = Vec::new();
    wire::change::put_steps(&mut key, &[Step::Text(&p), Step::Text("r")]);
    let mut now = Vec::new();
    put_value(&mut now, &obj(&[("a", obj(&[("x", int(6))])), ("b", int(7))]));
    for (fed_all, had, why) in reads {
        check!(why.is_none(), "the reader link: {why:?}");
        for (k, (path, start, _, _, second)) in cases.iter().enumerate() {
            let h = had.get(&(k as u64 + 1)).cloned().unwrap_or_default();
            let at = format!("{n} servers, ring {ring_cap}, lens path {path:?}, {start:?}");
            check!(h.ends.is_empty(), "{at}: ended {:?}", h.ends);
            check!(h.seqs == fed(k), "{at}: fed {:?}, want {:?}", h.seqs, fed(k));
            let places: Vec<Option<u64>> = h.snaps.iter().map(|x| x.1).collect();
            let mut want = vec![Some(8)];
            want.extend(second.map(Some));
            check!(places == want, "{at}: the SNAPs' places {places:?}, want {want:?}");
            let first = &h.snaps[0].0;
            let holds = first.len() == 1 && first[0].0 == key && first[0].1 == 7 && equals(&first[0].2, &now);
            check!(if path.is_empty() { first.is_empty() } else { holds }, "{at}: the first SNAP's rows {first:?}");
            check!(h.snaps.iter().skip(1).all(|x| x.0.is_empty()), "{at}: a second SNAP of rows");
        }
        check!(fed_all, "not every reader was fed");
    }
    for (life, r) in dirs.iter().flat_map(|d| replay_dir(d.path()).unwrap()) {
        check!(matches!(r, Replayed::Same(k) if k > 0), "{n} servers, ring {ring_cap}, start {life}: {r:?}");
    }
    Ok(())
}

/// A write a batch on the row `r` of partition `p`, one after another, with
/// no rest; after the first 40, a reader of the whole log from
/// `'earliest'`, which must have had those 40 while the writes go on.
#[test]
fn a_reader_behind_a_log_that_is_written_comes_forward() {
    let dirs = Scratch::cluster(1);
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let mut o = opts(&dirs[0], &hosts, 0, &halts);
    o.flow.ring_cap = 1;
    let server = Server::start(o).unwrap();
    open(&server, "orders");
    let mut room = Room::new(1 << 20);
    assert!(turn_all(&[&server], &mut room, 30_000, || leads(&server)), "it leads its groups");
    let id = common::scratch::founded(dirs[0].path(), "orders");
    let (p, seen) = (part(0), Seen::default());
    let mut c = Client::new(&hosts[0]);
    let mut link = None;
    let until = now_ms() + 10_000;
    let had = || seen.lock().unwrap().0.get(&1).map_or(0, |h| h.seqs.len());
    let mut n = 0;
    while had() < 40 && now_ms() < until {
        n += 1;
        let mut m = Vec::new();
        put(&mut m, n, &[&p, "r"], &[], &Value::Int(1));
        c.send(&sealed(&m));
        assert!(turn_all(&[&server], &mut room, 10_000, || !c.codes(n).is_empty()), "write {n} answered");
        if n == 40 {
            let mut m = Vec::new();
            put_log_read(&mut m, 1, &id, 0, At::Slots(&[]), (&[], &[]), Start::Earliest, Until::Never).unwrap();
            let mut sock = TcpStream::connect(&hosts[0]).unwrap();
            sock.write_all(&[hello(), sealed(&m)].concat()).unwrap();
            read_link(sock.try_clone().unwrap(), 0, Arc::clone(&seen));
            link = Some(sock);
        }
    }
    let (had, why) = seen.lock().unwrap().clone();
    drop(link);
    assert!(server.stop(), "a clean stop");
    assert!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    assert_eq!(why, None, "the reader link");
    let seqs = had.get(&1).map(|h| h.seqs.clone()).unwrap_or_default();
    assert!(seqs.len() >= 40, "{} entries after {n} writes", seqs.len());
    assert!(seqs.iter().zip(1..).all(|(s, at)| *s == at), "each entry once, in order: {seqs:?}");
}

/// What ask `n`, the bytes `m`, is told by `server` on a link of its own:
/// its code, its version and its result.
fn told(server: &Server, room: &mut Room, host: &str, n: u64, m: &[u8]) -> (u8, Option<u64>, Option<Vec<u8>>) {
    let mut sock = TcpStream::connect(host).unwrap();
    sock.write_all(&[hello(), sealed(m)].concat()).unwrap();
    let reader = thread::spawn(move || {
        let mut inb = Frames::default();
        loop {
            while let Some(f) = inb.whole() {
                for m in frame::read(&f, CAP).unwrap().messages().filter(|m| m.verb == frame::ANSWER) {
                    let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                    if a.ask == n {
                        return (a.code, a.version.map(|v| v.seq()), a.result.map(<[u8]>::to_vec));
                    }
                }
            }
            assert!(inb.more(&mut sock).unwrap(), "the link ended before ask {n}'s answer");
        }
    });
    assert!(turn_all(&[server], room, 10_000, || reader.is_finished()), "ask {n} answered");
    reader.join().unwrap()
}

/// A batch and an op, each sent again once the ring has let go of its
/// entry, and again to a new life of the server: each copy is told what the
/// first was, read back from the journal (spec/SURFACE.md 5.8 pick 16).
/// Plant: the kept answer alone.
#[test]
fn a_write_sent_again_is_told_its_first_answer_from_the_journal() {
    let dirs = Scratch::cluster(1);
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let start = || {
        let mut o = opts(&dirs[0], &hosts, 0, &halts);
        o.flow.ring_cap = 1;
        let s = Server::start(o).unwrap();
        open(&s, "orders");
        assert!(turn_all(&[&s], &mut Room::new(1 << 20), 30_000, || leads(&s)), "it leads its groups");
        s
    };
    let p = part(0);
    let rows = [Step::Text(&p), Step::Text("r")];
    let bytes = |v: &Value| {
        let mut b = Vec::new();
        put_value(&mut b, v);
        b
    };
    let (one, two) = (bytes(&Value::Int(1)), bytes(&Value::Array(vec![Value::Int(1), Value::Int(2)])));
    // Number 1 a batch of two, a push and an add; number 2 an add alone.
    let ask = |n: u64, number: u64, copy: u64| {
        let mut m = Vec::new();
        let count = if number == 1 { 2 } else { 1 };
        let h = head(n, AskKind::Write, 100, number, NO_PATH, count);
        let at = begin_ask(&mut m, &AskHead { copy, floor: 1, ..h });
        if number == 1 {
            put_ask_op_write(&mut m, false, &rows, &[Step::Text("list")], &two, Guard::None, Op::Push);
        }
        put_ask_op_write(&mut m, false, &rows, &[Step::Text("n")], &one, Guard::None, Op::Add);
        end_message(&mut m, at, 0).unwrap();
        m
    };
    let (mut room, mut s) = (Room::new(1 << 20), start());
    let mut m = Vec::new();
    write_under(&mut m, &head(1, AskKind::Write, 200, 1, NO_PATH, 1), &[&p, "r"], Some(&obj(&[])), Guard::None);
    told(&s, &mut room, &hosts[0], 1, &m);
    let first = [1, 2].map(|k| told(&s, &mut room, &hosts[0], 1 + k, &ask(1 + k, k, 0)));
    assert!(first.iter().all(|f| f.0 == 0 && f.2.is_some()), "each done, with a result: {first:?}");
    for (life, n) in [(1, 10), (2, 20)] {
        // Past the ring, which holds the last entry alone.
        let mut m = Vec::new();
        write_under(
            &mut m,
            &head(n, AskKind::Write, 200, life + 1, NO_PATH, 1),
            &[&p, "s"],
            Some(&Value::Int(1)),
            Guard::None,
        );
        told(&s, &mut room, &hosts[0], n, &m);
        let again = [1, 2].map(|k| told(&s, &mut room, &hosts[0], n + k, &ask(n + k, k, life)));
        assert_eq!(again, first, "life {life}");
        assert!(s.stop(), "a clean stop");
        if life == 1 {
            s = start();
        } else {
            break;
        }
    }
    assert!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
}

#[test]
fn a_real_servers_reader_from_each_start() {
    each_start(kernel::flow::RING_CAP, 1).unwrap();
}

#[test]
fn a_real_servers_reader_from_each_start_below_the_ring() {
    each_start(1, 1).unwrap();
}

#[test]
fn a_grown_groups_reader_from_each_start() {
    each_start(kernel::flow::RING_CAP, 3).unwrap();
}

#[test]
fn a_grown_groups_reader_from_each_start_below_the_ring() {
    each_start(1, 3).unwrap();
}

/// A server that loses a table to another of its root and takes it again
/// (spec/DISK.md 2.6) has its own rows on both sides of the other's, and all
/// of them past a start's before it. A reader from the log's first entry,
/// before the loss and after, is fed each write once, the ring holding none;
/// and each start's tape replays `same`, its restores and its reads of the
/// log with it: the numbers they gave name the same rows (2.3 step 5).
#[test]
fn a_table_lost_and_taken_again_is_read_whole_and_replays() {
    let (dir, hosts, halts) = (Scratch::new(), ports(2), Halts::default());
    let mut room = Room::new(1 << 20);
    // Each server's own list names itself alone, so one root may be both's.
    let start = |k: usize| {
        let mut o = opts(&dir, &hosts[k..=k], 0, &halts);
        o.flow.ring_cap = 1;
        Server::start(o).unwrap()
    };
    let led = |s: &Server, room: &mut Room| assert!(turn_all(&[s], room, 30_000, || leads(s)), "the table is led");
    let p = part(0);
    let slot = wire::slot::slot_of(p.as_bytes(), wire::slot::SLOT_MASK);
    let writes = |s: &Server, k: usize, of: [u64; 2], room: &mut Room| {
        let mut c = Client::new(&hosts[k]);
        for n in of {
            let mut m = Vec::new();
            put(&mut m, n, &[&p, "r"], &[], &Value::Int(i32::try_from(n).unwrap()));
            c.send(&sealed(&m));
            assert!(turn_all(&[s], room, 10_000, || !c.codes(n).is_empty()), "write {n} answered");
            assert_eq!(c.codes(n), [0], "write {n}");
        }
    };
    let read = |s: &Server, to: u64, room: &mut Room| {
        let id = common::scratch::founded(dir.path(), "orders");
        let mut m = Vec::new();
        put_log_read(&mut m, 1, &id, 0, At::Slots(&[]), (&[Step::Text(&p)], &[]), Start::Earliest, Until::Never)
            .unwrap();
        let mut sock = TcpStream::connect(&hosts[0]).unwrap();
        sock.write_all(&[hello(), sealed(&m)].concat()).unwrap();
        let seen: Seen = Arc::default();
        read_link(sock.try_clone().unwrap(), slot, Arc::clone(&seen));
        let fed = || seen.lock().unwrap().0.get(&1).map(|h| h.seqs.clone()).unwrap_or_default();
        turn_all(&[s], room, 20_000, || fed().len() as u64 >= to);
        assert_eq!(fed(), (1..=to).collect::<Vec<_>>());
    };
    let first = start(0);
    open(&first, "orders");
    led(&first, &mut room);
    writes(&first, 0, [1, 2], &mut room);
    assert!(first.stop(), "a clean stop");
    let (own, other) = (start(0), start(1));
    open(&own, "orders");
    led(&own, &mut room);
    writes(&own, 0, [3, 4], &mut room);
    read(&own, 4, &mut room);
    // The other's hold of each group above, as a take makes it: a look at
    // rest tells this one that it lost them, and it asks for them again.
    let hold = |g: u16, n: u64| dir.path().join(format!("data/orders/{g}/hold-{n}"));
    for g in 0..2 {
        std::fs::write(hold(g, 3), format!("fero-hold 1 word={:016x} made=1\n", other.word())).unwrap();
    }
    assert!(turn_all(&[&own], &mut room, 10_000, || own.why("orders").is_some()), "it never lost the table");
    open(&other, "orders");
    led(&other, &mut room);
    writes(&other, 1, [5, 6], &mut room);
    assert!(other.stop(), "a clean stop");
    assert!(turn_all(&[&own], &mut room, 10_000, || own.why("orders").is_none()), "it never held it again");
    led(&own, &mut room);
    writes(&own, 0, [7, 8], &mut room);
    read(&own, 8, &mut room);
    assert!(own.stop(), "a clean stop");
    assert!((0..2).all(|g| hold(g, 5).exists()), "the table was not taken again");
    assert!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let lives = replay_dir(dir.path()).unwrap();
    assert!(lives.iter().all(|l| matches!(l.1, Replayed::Same(k) if k > 0)), "{lives:?}");
}
