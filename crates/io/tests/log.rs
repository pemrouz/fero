//! L5 (spec/LOG.md pick 5): `io` serves every read of the log, in its
//! journal reader.
//!
//! - `each_ask_reads_across_segments_as_the_journal_holds_it`: on segments
//!   of 1 KiB, entries of two groups between them, and a cut: the feed as
//!   built from the log's first index, a feed again from its next, the
//!   entry at an index, the top part below an index, nothing below 1, and
//!   none for an index the journal does not hold.
//! - `each_piece_is_at_most_a_mebibyte`: entries of 300 KiB, so three fit
//!   in 1 MiB and four do not: a feed comes in pieces of three, each read
//!   from the next; a top part is the three below its index; one entry is
//!   one. Plants: a top part an entry short; a piece past 1 MiB.
//! - `a_sub_s_credit_goes_on_and_a_link_s_stops`: the link thread's row
//!   (`common/lrows/credit.rs`). Plant: a sub's `CREDIT` stopped.

mod common;

use ::io::dir::Opened;
use ::io::journal::{Dials as JDials, Journal};
use ::io::reader::{BackRead, JournalReader, LogAsk};
use common::jr::{booted, mark, send, Machine, Rows, GA, GB};
use kernel::flow::Ask;
use kernel::{Feed, Row, RowBody};
use rule::plants::red;

/// Segments of 1 KiB: a few rows each.
const TINY: JDials = JDials { segment: 1 << 10, margin: 384, cap: 256, row: 128, piece: 256 };

/// Segments of 4 MiB, for rows of 300 KiB.
const BIG: JDials = JDials { segment: 4 << 20, margin: 1 << 20, cap: 512 << 10, row: 600 << 10, piece: 1 << 20 };

/// A feed of group 0 for sub 1 on link 0, as Node holds it.
fn feed(ask: Ask, to: u64, next: Option<u64>) -> LogAsk {
    let feed = Feed { link: 0, sub: 1, resource: 1, group: 0, to, next, owed: next.is_none(), ask };
    LogAsk { feed, group: GA }
}

/// A piece's indexes and batches.
fn got(read: &BackRead) -> Vec<(u64, Vec<u8>)> {
    assert_eq!(read.entries.len(), read.chains.len());
    assert!(read.entries.first().is_none_or(|e| e.0 == read.first), "the first is the first fed");
    read.entries.iter().map(|e| (e.0, e.2.clone())).collect()
}

/// Group `GA`'s entries of `rows` from `from` to `to`, by index.
fn want(rows: &[Row], from: u64, to: u64) -> Vec<(u64, Vec<u8>)> {
    let mut by: std::collections::BTreeMap<u64, Vec<u8>> = std::collections::BTreeMap::new();
    for r in rows.iter().filter(|r| r.group == GA) {
        match &r.body {
            RowBody::Entry { index, batch, .. } => drop(by.insert(*index, batch.clone())),
            RowBody::Cut { from } => drop(by.split_off(from)),
            _ => {}
        }
    }
    by.range(from..=to).map(|(i, b)| (*i, b.clone())).collect()
}

/// A journal of this life on `dials` and its reader.
fn reader(m: &mut Machine, dials: JDials) -> (Journal, JournalReader) {
    let (_d, o) = m.life().unwrap();
    let b = booted(&o).unwrap();
    let Opened { life, retired } = o;
    let j = Journal::start(life.files(), life.look().unwrap(), b.start.clone(), dials).unwrap();
    let reader = JournalReader::new(retired, &b, life.files(), dials.piece);
    (j, reader)
}

#[test]
fn each_ask_reads_across_segments_as_the_journal_holds_it() {
    let mut m = Machine::new();
    let (j, mut r) = reader(&mut m, TINY);
    let mut rows = Rows::from(1);
    let mut all = Vec::new();
    for _ in 0..20 {
        for g in [GA, GB] {
            let b = rows.entries(g, 2, 60);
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
    let read = r.log(&feed(Ask::From(0), 41, None), mark).unwrap().expect("1 to 40 are held");
    assert_eq!(got(&read), want(&all, 1, 40));
    // Again from its next.
    let read = r.log(&feed(Ask::From(0), 41, Some(17)), mark).unwrap().unwrap();
    assert_eq!(got(&read), want(&all, 17, 40));
    // From an index: 30 to 33, the feed's end.
    let read = r.log(&feed(Ask::From(30), 34, None), mark).unwrap().unwrap();
    assert_eq!(got(&read), want(&all, 30, 33));
    // The entry at an index, the cut's own and one before it.
    for at in [36, 9] {
        let read = r.log(&feed(Ask::From(at), at + 1, None), mark).unwrap().unwrap();
        assert_eq!(got(&read), want(&all, at, at), "the entry at {at}");
    }
    // The top part below 38: all of 1 to 37, under 1 MiB.
    let read = r.log(&feed(Ask::Top, 38, None), mark).unwrap().unwrap();
    assert_eq!(got(&read), want(&all, 1, 37));
    // Below 1 the log holds nothing: an empty piece whose first is 1.
    let read = r.log(&feed(Ask::Top, 1, None), mark).unwrap().unwrap();
    assert_eq!((read.first, read.entries.len()), (1, 0));
    // Past the log's end, none is held.
    assert_eq!(r.log(&feed(Ask::From(0), 60, Some(45)), mark).unwrap(), None);
    j.stop();
}

#[test]
fn each_piece_is_at_most_a_mebibyte() {
    let mut m = Machine::new();
    let (j, mut r) = reader(&mut m, BIG);
    let mut rows = Rows::from(1);
    let mut all = Vec::new();
    for _ in 0..8 {
        let b = rows.entries(GA, 1, 300 << 10);
        send(&j, b.clone(), true).unwrap();
        all.extend(b);
    }
    let mark = *mark(&j, 8).unwrap().last().unwrap();
    // The feed: 1 to 3, then from each next, 4 to 6 and 7 to 8.
    let read = r.log(&feed(Ask::From(0), 9, None), mark).unwrap().unwrap();
    assert_eq!(got(&read), want(&all, 1, 3), "three of 300 KiB in the first piece");
    for (next, last) in [(4, 6), (7, 8)] {
        let read = r.log(&feed(Ask::From(0), 9, Some(next)), mark).unwrap().unwrap();
        assert_eq!(got(&read), want(&all, next, last), "the piece from {next}");
    }
    // The top part below 9: 6 to 8, three again.
    let read = r.log(&feed(Ask::Top, 9, None), mark).unwrap().unwrap();
    assert_eq!(got(&read), want(&all, 6, 8), "the top part below 9");
    let read = r.log(&feed(Ask::Top, 3, None), mark).unwrap().unwrap();
    assert_eq!(got(&read), want(&all, 1, 2), "the top part below 3");
    // The entry at 5, alone.
    let read = r.log(&feed(Ask::From(5), 6, None), mark).unwrap().unwrap();
    assert_eq!(got(&read), want(&all, 5, 5));
    j.stop();
}

#[test]
fn a_sub_s_credit_goes_on_and_a_link_s_stops() {
    let rows = common::lrows::credit::CREDIT_ROWS.iter().copied();
    let red = red(rows.filter(|r| r.0 == "a_sub_s_credit_goes_on_and_a_link_s_stops"));
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}
