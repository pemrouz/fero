//! A group's `start` (spec/DISK.md 2.4, 3): written and read back whole,
//! and each bent form refused by its name.

use wire::crc::crc32;
use wire::file::{self, Header};
use wire::num::ix64;
use wire::start::{put_start, read_start, Bad, Range, Saved, Start, Table};
use wire::Refused;

fn start() -> Start {
    Start {
        header: Header { epoch: 0x0123_4567_89ab_cdef, member: [7; 16] },
        name: String::from("orders"),
        copy: [7; 16],
        table: Table::Candidate([9; 16]),
        hold: 3,
        word: 0x0123_4567_89ab_cdef,
        term: 4,
        vote: 2,
        commit: 11,
        saved: Some(Saved { hold: 2, word: 5, index: 10, term: 3 }),
        ranges: vec![Range { word: 5, lo: 1, hi: 40 }, Range { word: 6, lo: 2, hi: 9 }],
        own_from: 17,
    }
}

#[test]
fn a_start_reads_back_whole() {
    for s in [start(), Start { table: Table::None, saved: None, ranges: vec![], ..start() }] {
        let mut out = Vec::new();
        put_start(&mut out, &s);
        assert_eq!(read_start(&out), Ok(s));
    }
    // Any name an app may open, letters past ASCII kept as they are.
    for name in ["", "a/b", "été", "#sessions"] {
        let mut out = Vec::new();
        let s = Start { name: String::from(name), ..start() };
        put_start(&mut out, &s);
        assert_eq!(read_start(&out), Ok(s));
    }
    let mut kept = Vec::new();
    put_start(&mut kept, &Start { table: Table::Kept([1; 16]), ..start() });
    assert_eq!(read_start(&kept).map(|s| s.table), Ok(Table::Kept([1; 16])));
}

#[test]
fn a_bent_start_is_refused_by_name() {
    let mut out = Vec::new();
    put_start(&mut out, &start());
    let body = ix64(u64::from(file::HEADER));
    let mut flipped = out.clone();
    flipped[body + 3] ^= 1;
    assert_eq!(read_start(&flipped), Err(Bad::Crc));
    let mut long = out.clone();
    long.push(0);
    assert_eq!(read_start(&long), Err(Bad::Field(Refused::Trailing)));
    assert!(read_start(&out[..out.len() - 1]).is_err());
    // A mark of 3, its checksum made good: refused by its code. The name
    // "orders" is 7 bytes, its length and its letters.
    let mut mark = out.clone();
    mark[body + 7 + 16] = 3;
    let end = mark.len() - 4;
    let crc = crc32(&mark[body..end]);
    mark[end..].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(read_start(&mark), Err(Bad::Field(Refused::BadCode)));
    // A count of ranges the bytes cannot hold.
    let mut none = Vec::new();
    put_start(&mut none, &Start { saved: None, ranges: vec![], ..start() });
    let at = none.len() - 4 - 8 - 4;
    none[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(read_start(&none), Err(Bad::Field(Refused::BadCount)));
    // A name that is not UTF-8, its checksum made good.
    let mut bent = out.clone();
    bent[body + 1] = 0xff;
    let end = bent.len() - 4;
    let crc = crc32(&bent[body..end]);
    bent[end..].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(read_start(&bent), Err(Bad::Field(Refused::NotUtf8)));
}
