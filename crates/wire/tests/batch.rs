//! A batch (SHAPES 5.3): opened, filled with records in place and sealed
//! under one checksum, then read strictly from one entry's bytes. Each
//! refusal is by name, with the checksum made right where the test is of
//! another field, and seeded random batches, and bytes mutated from them,
//! are read strictly: refused by name, or read in their one legal form.

use wire::batch::{self, Head, EMPTY, HEAD};
use wire::change::{put_change, put_steps, Step, Type};
use wire::crc::crc32;
use wire::num::{len32, put_u32};
use wire::record::{put_change_record, put_outcome_record, Body, Numbers, Outcome};
use wire::{Reader, Refused};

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
    let c = Reader::new(&change).change(Type::Update, false).unwrap();
    put_change_record(out, seq, &N, &c);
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
    let b = batch::read(&bytes).unwrap();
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
    let b = batch::read(&out).unwrap();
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
        assert_eq!(batch::read(&bytes), Err(why), "{bytes:02x?}");
    }
}

/// A fixed xorshift, so every run reads the same bytes.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn index(&mut self, len: usize) -> usize {
        usize::try_from(self.below(u64::try_from(len).unwrap())).unwrap()
    }
}

/// The bytes a read batch gives back, sealed again from its parts: its
/// head, then each record's bytes as read.
fn again(entry: &[u8]) -> Result<Vec<u8>, Refused> {
    let b = batch::read(entry)?;
    let mut out = Vec::new();
    batch::begin(&mut out);
    let mut count = 0;
    for rec in b.records() {
        out.extend_from_slice(rec.bytes);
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
            put_record(&mut bytes, rng.below(1 << 20) + u64::from(i), ["u1", "eu", "caf\u{e9}"][rng.index(3)]);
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
        assert!(matches!(batch::read(&bad), Err(Refused::BadLength | Refused::BadCrc | Refused::PastEnd)));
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
