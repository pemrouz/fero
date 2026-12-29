//! A batch (SHAPES 5.3): opened, filled with records in place and sealed
//! under one checksum, then read strictly from one entry's bytes, and
//! walked by its records' structure. Each refusal is by name, with the
//! checksum made right where the test is of another field, and seeded
//! random batches (of changes, a deriver's marked writes and its bare
//! marks), and bytes mutated from them, are read strictly: refused
//! by name, or read in their one legal form. A batch read before is opened
//! with the mark its read gave, its length and head checked, not its
//! checksum or its records; bytes that do not carry the mark's length and
//! checksum are refused. A batch checked as it comes has its length and
//! checksum checked alone.

mod draw;

use draw::Rng;
use wire::batch::{self, Head, EMPTY, HEAD};
use wire::change::{put_change, put_steps, Step, Type};
use wire::crc::crc32;
use wire::num::{len32, put_u32};
use wire::record::{put_change_record, put_mark_record, put_outcome_record, Body, Numbers, Outcome, MARK_STREAM};
use wire::{Keys, Reader, Refused};

const H: Head = Head {
    resource: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
    group: 0x0102,
    term: 7,
    base: 1 << 40,
    time: 1_700_000_000_000,
};
const N: Numbers = Numbers { stream: 9, number: 3, floor: 2 };

/// Appends a record of a change to row `row` that sets field `a` to null.
fn put_record(out: &mut Vec<u8>, seq: u64, row: &str) {
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text(row)], &[Step::Text("a")], None, Some(&[0x01]));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    put_change_record(out, seq, &N, &c);
}

/// Appends one of three records, by `pick`: the change of `put_record`, the
/// same change as a deriver's marked write (bit 6 and a bit-63 stream), or
/// a deriver's bare mark naming `slot` (SHAPES 5.2, "Marks in slice 1").
fn put_any(out: &mut Vec<u8>, pick: u64, seq: u64, row: &str, slot: u16) {
    const MARKED: Numbers =
        Numbers { stream: MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7, number: 300 * 256 + 1, floor: 1 };
    match pick {
        0 => put_record(out, seq, row),
        1 => {
            let mut change = Vec::new();
            put_change(&mut change, &[Step::Text(row)], &[Step::Text("a")], None, Some(&[0x01]));
            let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
            put_change_record(out, seq, &MARKED, &c);
        }
        _ => put_mark_record(out, seq, &Numbers { number: 300 * 256 + 255, ..MARKED }, slot),
    }
}

/// A sealed batch of `n` records.
fn sealed(n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    batch::begin(&mut out);
    for i in 0..n {
        put_record(&mut out, u64::from(i), "u1");
    }
    batch::seal(&mut out, &H, n).unwrap();
    out
}

/// The bytes made right again after a change inside them: the length set
/// to the bytes' count, and the checksum worked out again over the rest.
fn fixed(mut entry: Vec<u8>) -> Vec<u8> {
    entry.truncate(entry.len().saturating_sub(4));
    let len = len32(&entry).unwrap() + 4;
    for (b, l) in entry.iter_mut().zip(len.to_le_bytes()) {
        *b = l;
    }
    let crc = crc32(&entry);
    put_u32(&mut entry, crc);
    entry
}

#[test]
fn an_empty_batch_is_55_bytes_and_reads_back() {
    assert_eq!((HEAD, EMPTY), (51, 55));
    let bytes = sealed(0);
    assert_eq!(bytes.len(), 55);
    assert_eq!(&bytes[..4], &[55, 0, 0, 0]);
    let b = batch::read(&bytes, &mut Keys::new()).unwrap();
    assert_eq!((b.head(), b.count(), b.records_bytes(), b.bytes()), (H, 0, &[][..], &bytes[..]));
    assert_eq!(b.records().count(), 0);
}

#[test]
fn a_batch_round_trips_with_its_records_in_order() {
    let mut out = vec![0xee; 9];
    // Opening clears what the buffer held.
    batch::begin(&mut out);
    assert_eq!(out, [0; 51]);
    put_record(&mut out, 1, "u1");
    let mut rows = Vec::new();
    put_steps(&mut rows, &[Step::Text("u2")]);
    put_outcome_record(&mut out, 2, &N, &Reader::new(&rows).steps().unwrap(), Outcome::Nothing);
    put_record(&mut out, 3, "u3");
    batch::seal(&mut out, &H, 3).unwrap();
    assert_eq!(u32::from_le_bytes(out[..4].try_into().unwrap()), len32(&out).unwrap());
    assert_eq!(&out[out.len() - 4..], crc32(&out[..out.len() - 4]).to_le_bytes());
    let b = batch::read(&out, &mut Keys::new()).unwrap();
    assert_eq!((b.head(), b.count()), (H, 3));
    assert_eq!(b.records_bytes(), &out[51..out.len() - 4]);
    let seqs: Vec<u64> = b.records().map(|r| r.seq).collect();
    assert_eq!(seqs, [1, 2, 3]);
    assert!(matches!(b.records().nth(1).unwrap().body, Body::Outcome { outcome: Outcome::Nothing, .. }));
}

#[test]
fn seal_refuses_a_buffer_with_no_batch_begun_and_leaves_it() {
    let mut out = vec![7; 50];
    assert_eq!(batch::seal(&mut out, &H, 0), Err(Refused::BadLength));
    assert_eq!(out, [7; 50]);
}

/// The seal's first half fills the head as the seal does, the length
/// counting the checksum still to come, and refuses what the seal refuses:
/// the checksum appended after it gives the sealed bytes.
#[test]
fn fill_head_then_the_checksum_is_the_seal() {
    for n in [0, 1, 3] {
        let mut out = Vec::new();
        batch::begin(&mut out);
        for i in 0..n {
            put_record(&mut out, u64::from(i), "u1");
        }
        batch::fill_head(&mut out, &H, n).unwrap();
        let crc = crc32(&out);
        put_u32(&mut out, crc);
        assert_eq!(out, sealed(n), "{n} records");
    }
    let mut out = vec![7; 50];
    assert_eq!(batch::fill_head(&mut out, &H, 0), Err(Refused::BadLength));
    assert_eq!(out, [7; 50]);
}

#[test]
fn each_refusal_is_named() {
    let one = sealed(1);
    let mut cases: Vec<(Vec<u8>, Refused)> = vec![
        (Vec::new(), Refused::PastEnd),
        (vec![55, 0, 0], Refused::PastEnd),
        (one[..54].to_vec(), Refused::BadLength),
        ([&one[..], &[0]].concat(), Refused::BadLength),
    ];
    // A length that is not the entry's, under a right checksum.
    let mut longer = one.clone();
    longer[0] += 1;
    let crc = crc32(&longer[..longer.len() - 4]);
    let at = longer.len() - 4;
    longer[at..].copy_from_slice(&crc.to_le_bytes());
    cases.push((longer, Refused::BadLength));
    // A length under an empty batch's, that is the entry's.
    let short = fixed(one[..54].to_vec());
    cases.push((short, Refused::BadLength));
    // Every byte's lowest bit flipped in turn, the length's aside: the
    // checksum no longer matches.
    for i in 4..one.len() {
        let mut bad = one.clone();
        bad[i] ^= 1;
        cases.push((bad, Refused::BadCrc));
    }
    // An entry kind other than 0.
    for kind in [1u8, 2, 0x80, 0xff] {
        let mut bad = sealed(0);
        bad[46] = kind;
        cases.push((fixed(bad), Refused::BadEntryKind));
    }
    // A count past the records, and records past the count.
    let mut bad = one.clone();
    bad[47] = 2;
    cases.push((fixed(bad), Refused::PastEnd));
    let mut bad = sealed(2);
    bad[47] = 1;
    cases.push((fixed(bad), Refused::Trailing));
    let mut bad = one.clone();
    bad[47..51].copy_from_slice(&u32::MAX.to_le_bytes());
    cases.push((fixed(bad), Refused::PastEnd));
    // A record that does not read, under a right checksum.
    let mut bad = one.clone();
    bad[52] = 0x03;
    cases.push((fixed(bad), Refused::MustUnderstand));
    for (bytes, why) in cases {
        assert_eq!(batch::read(&bytes, &mut Keys::new()), Err(why), "{bytes:02x?}");
        // The check as it comes refuses what the length and the checksum
        // refuse, as the read does, and takes the rest: it reads neither the
        // head nor the records.
        let checked = match why {
            Refused::PastEnd if bytes.len() < 4 => Err(why),
            Refused::BadLength | Refused::BadCrc => Err(why),
            _ => Ok(()),
        };
        assert_eq!(batch::check(&bytes), checked, "{bytes:02x?}");
    }
    for n in [0, 1, 3] {
        assert_eq!(batch::check(&sealed(n)), Ok(()));
    }
}

#[test]
fn open_takes_the_read_s_mark_and_checks_the_length_and_the_head() {
    for n in [0, 1, 3] {
        let bytes = sealed(n);
        let read = batch::read(&bytes, &mut Keys::new()).unwrap();
        let opened = batch::open(&bytes, read.checked()).unwrap();
        assert_eq!(read, opened);
        assert!(read.records().eq(opened.records()));
        assert_eq!(opened.records().count(), usize::try_from(n).unwrap());
        // An opened batch gives the same mark, so it opens again.
        assert_eq!(batch::open(&bytes, opened.checked()), Ok(read));
    }
    // A mark opens only bytes that carry its length and its checksum. A
    // checksum that does not match: the read refuses it, and the open
    // refuses it with the good bytes' mark.
    let one = sealed(1);
    let mark = batch::read(&one, &mut Keys::new()).unwrap().checked();
    let mut bad = one.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(batch::read(&bad, &mut Keys::new()), Err(Refused::BadCrc));
    assert_eq!(batch::open(&bad, mark), Err(Refused::BadCrc));
    // Another batch of the same length, which a read never took: refused.
    let mut other = Vec::new();
    batch::begin(&mut other);
    put_record(&mut other, 0, "u2");
    batch::seal(&mut other, &H, 1).unwrap();
    assert_eq!(other.len(), one.len());
    assert_eq!(batch::open(&other, mark), Err(Refused::BadCrc));
    // Batches of another length: refused.
    assert_eq!(batch::open(&sealed(0), mark), Err(Refused::BadLength));
    assert_eq!(batch::open(&sealed(3), mark), Err(Refused::BadLength));
    // The length is checked against the entry's first.
    assert_eq!(batch::open(&one[..54], mark), Err(Refused::BadLength));
    assert_eq!(batch::open(&[&one[..], &[0]].concat(), mark), Err(Refused::BadLength));
    assert_eq!(batch::open(&[55, 0, 0], mark), Err(Refused::PastEnd));
    // Bytes changed after their read, the checksum they carry kept, still
    // match the mark: the open trusts the read, but still checks the head.
    let empty = sealed(0);
    let mark = batch::read(&empty, &mut Keys::new()).unwrap().checked();
    let mut kind = empty.clone();
    kind[46] = 1;
    assert_eq!(batch::open(&kind, mark), Err(Refused::BadEntryKind));
}

/// The mark a read gives `entry`.
fn mark(entry: &[u8]) -> batch::Checked {
    batch::read(entry, &mut Keys::new()).unwrap().checked()
}

#[test]
fn the_walk_reads_by_structure_and_stops_at_the_count() {
    // The walk trusts that a read checked the records. Bytes changed after
    // their read, the checksum they carry kept, open with the read's mark,
    // so these cases show the walk on bytes a strict read would refuse: it
    // steps over each value by its structure, and never panics.
    //
    // A record whose value names a key twice: the read refuses it, and the
    // walk steps over its value.
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("u1")], &[], None, Some(&[0x08, 0x02, 0x01, 0x61, 0x01, 0x01, 0x62, 0x01]));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    let mut good = Vec::new();
    batch::begin(&mut good);
    put_change_record(&mut good, 1, &N, &c);
    batch::seal(&mut good, &H, 1).unwrap();
    let mut bytes = good.clone();
    let b = bytes.iter().rposition(|&b| b == 0x62).unwrap();
    bytes[b] = 0x61;
    assert_eq!(batch::read(&fixed(bytes.clone()), &mut Keys::new()), Err(Refused::DuplicateKey));
    let walked: Vec<_> = batch::open(&bytes, mark(&good)).unwrap().records().collect();
    assert_eq!(walked.len(), 1);
    let Body::Change { change, .. } = walked[0].body else { panic!("not a change") };
    assert_eq!(change.value(), Some(&[0x08, 0x02, 0x01, 0x61, 0x01, 0x01, 0x61, 0x01][..]));
    // Records past the count: the read refuses them, and the walk stops at
    // the count.
    let good = sealed(2);
    let mut two = good.clone();
    two[47] = 1;
    assert_eq!(batch::read(&fixed(two.clone()), &mut Keys::new()), Err(Refused::Trailing));
    assert_eq!(batch::open(&two, mark(&good)).unwrap().records().count(), 1);
    // A count past the records: the walk gives those there are, and ends.
    let good = sealed(1);
    let mut short = good.clone();
    short[47] = 3;
    assert_eq!(batch::open(&short, mark(&good)).unwrap().records().count(), 1);
}

/// The bytes a read batch gives back, sealed again from its parts: its
/// head, then each record written again by the writers from what the read
/// gave (its numbers, its change, outcome or slot), so a read that let
/// through a form the writers do not make shows as other bytes. A record
/// the writers cannot make (more flags, a tail, a kind skipped) goes back
/// as its bytes.
fn again(entry: &[u8]) -> Result<Vec<u8>, Refused> {
    let b = batch::read(entry, &mut Keys::new())?;
    let mut out = Vec::new();
    batch::begin(&mut out);
    let mut count = 0;
    for rec in b.records() {
        match rec.body {
            _ if !rec.more.is_empty() || !rec.tail.is_empty() => out.extend_from_slice(rec.bytes),
            Body::Change { numbers, change } => put_change_record(&mut out, rec.seq, &numbers, &change),
            Body::Outcome { numbers, row, outcome } => {
                put_outcome_record(&mut out, rec.seq, &numbers, &row, outcome);
            }
            Body::Mark { numbers, slot } => put_mark_record(&mut out, rec.seq, &numbers, slot),
            Body::Skipped { .. } => out.extend_from_slice(rec.bytes),
        }
        count += 1;
    }
    assert_eq!(count, b.count());
    batch::seal(&mut out, &b.head(), count).unwrap();
    Ok(out)
}

#[test]
fn random_batches_round_trip_and_mutated_bytes_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut accepted, mut refused) = (0u32, 0u32);
    for _ in 0..20_000 {
        let n = u32::try_from(rng.below(4)).unwrap();
        let mut bytes = Vec::new();
        batch::begin(&mut bytes);
        for i in 0..n {
            let (pick, seq) = (rng.below(3), rng.below(1 << 20) + u64::from(i));
            let slot = u16::try_from(rng.below(4096)).unwrap();
            put_any(&mut bytes, pick, seq, ["u1", "eu", "caf\u{e9}"][rng.index(3)], slot);
        }
        let head = Head { term: rng.next(), base: rng.next(), ..H };
        batch::seal(&mut bytes, &head, n).unwrap();
        assert_eq!(again(&bytes), Ok(bytes.clone()));
        // A byte changed, cut or added. As it stands, the length or the
        // checksum refuses it. With both made right again, it is refused
        // by name, or read in its one legal form.
        let mut bad = bytes.clone();
        let i = rng.index(bad.len());
        match rng.below(3) {
            0 => bad[i] ^= u8::try_from(1 + rng.below(255)).unwrap(),
            1 => bad.truncate(i),
            _ => bad.insert(i, [0x00, 0x01, 0x03, 0x04, 0x80, 0xff][rng.index(6)]),
        }
        assert!(matches!(
            batch::read(&bad, &mut Keys::new()),
            Err(Refused::BadLength | Refused::BadCrc | Refused::PastEnd)
        ));
        let bad = fixed(bad);
        match again(&bad) {
            Ok(back) => {
                assert_eq!(back, bad);
                accepted += 1;
            }
            Err(_) => refused += 1,
        }
    }
    // Both ways were taken often enough for the check to mean something.
    assert!(accepted > 2_000 && refused > 2_000, "{accepted} accepted, {refused} refused");
}

#[test]
fn random_bytes_are_read_strictly_as_a_batch() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut accepted = 0u32;
    for _ in 0..100_000 {
        // A head of random bytes, its entry kind and its count often ones
        // that read, then bytes drawn from the edges the records turn on,
        // sometimes after a whole record; then, most times, the length and
        // the checksum made right.
        let pieces = [0x00, 0x01, 0x03, 0x14, 0x80, 0xff];
        let mut bytes: Vec<u8> = (0..51).map(|_| pieces[rng.index(6)]).collect();
        if rng.below(4) != 0 {
            bytes[46] = 0;
            bytes[47..51].copy_from_slice(&u32::try_from(rng.below(3)).unwrap().to_le_bytes());
        }
        if rng.below(2) == 0 {
            put_record(&mut bytes, rng.below(300), "u1");
        }
        let tail = rng.index(12);
        bytes.extend((0..tail).map(|_| pieces[rng.index(6)]));
        bytes.extend_from_slice(&[0; 4]);
        if rng.below(4) != 0 {
            bytes = fixed(bytes);
        }
        if let Ok(back) = again(&bytes) {
            assert_eq!(back, bytes);
            accepted += 1;
        }
    }
    assert!(accepted > 100, "{accepted} accepted");
}

/// A batch with a version record (SHAPES 8, code 3) between two changes,
/// sealed: the first entry's kind of batch (spec/HEAL.md 2.3).
fn with_system(version: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    batch::begin(&mut out);
    put_record(&mut out, 1, "a");
    wire::system::put_record(&mut out, version, &[]);
    put_record(&mut out, 2, "b");
    batch::seal(&mut out, &H, 3).unwrap();
    out
}

#[test]
fn a_log_s_batch_takes_a_system_record_which_its_walk_skips() {
    let mut version = Vec::new();
    wire::system::put_version(&mut version, 1);
    let entry = with_system(&version);
    let b = batch::read(&entry, &mut Keys::new()).expect("a batch with a system record reads");
    let records: Vec<_> = b.records().collect();
    assert_eq!(records.len(), 3);
    assert!(matches!(records[0].body, Body::Change { .. }) && matches!(records[2].body, Body::Change { .. }));
    // Rows, `flow` and clients see a record they skip; the apply reads it
    // again whole from its bytes.
    assert_eq!(records[1].body, Body::Skipped { kind: 4 });
    let s = Reader::new(records[1].bytes).system_record().expect("its bytes read as a system record");
    assert_eq!(s.body, wire::system::Body::Version(1));
}

#[test]
fn a_system_record_that_does_not_read_refuses_the_batch() {
    // Body code 0 names nothing; a slot sequence that is not 0 is refused.
    let entry = with_system(&[0]);
    assert_eq!(batch::read(&entry, &mut Keys::new()).map(|_| ()), Err(Refused::BadCode));
    let mut bad = Vec::new();
    batch::begin(&mut bad);
    bad.extend_from_slice(&[4, 0x10, 1, 3, 1]);
    batch::seal(&mut bad, &H, 1).unwrap();
    assert_eq!(batch::read(&bad, &mut Keys::new()).map(|_| ()), Err(Refused::NotZero));
}

#[test]
fn a_client_s_record_reader_still_refuses_a_system_record() {
    let mut rec = Vec::new();
    let mut version = Vec::new();
    wire::system::put_version(&mut version, 1);
    wire::system::put_record(&mut rec, &version, &[]);
    assert_eq!(Reader::new(&rec).record(&mut Keys::new()).map(|_| ()), Err(Refused::MustUnderstand));
    assert!(Reader::new(&rec).logged_record(&mut Keys::new()).is_ok());
}
