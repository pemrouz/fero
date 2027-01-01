//! A frame (SHAPES 7.1) and its message walk (7.2): a frame written reads
//! back its messages; one sealed around spliced parts has the checksum of
//! the frame written whole; the checksum leaves out the batches each
//! `APPEND` carries, found by a loose walk (spec/SHELL.md 3.2), which this
//! test models on its own; each header, checksum and walk refusal is by
//! name; and seeded changes to frames, their length and checksum made right
//! again, are read strictly. The walk reads no body, so the bodies here are
//! any bytes.

mod draw;

use draw::Rng;
use wire::crc::crc32;
use wire::frame::{
    self, begin, begin_message, end_message, flags_named, seal, Splice, ANSWER, APPEND, APPENDED, ASK, CAP, DELTA, END,
    HELLO, PING, SNAP, SUB, TIMEOUT_NOW, VOTE, VOTED,
};
use wire::num::len64;
use wire::raft::Data;
use wire::{Reader, Refused};

/// A message: `verb`, `flags`, then `body`, its length filled.
fn msg(verb: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    let at = begin_message(&mut m, verb, flags);
    m.extend_from_slice(body);
    end_message(&mut m, at, 0).unwrap();
    m
}

/// A frame of `messages`, written whole.
fn whole(messages: &[Vec<u8>]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    for m in messages {
        f.extend_from_slice(m);
    }
    seal(&mut f, frame::VERSION, &[]).unwrap();
    f
}

/// The checksum field 5 must hold: the CRC of fields 1 to 4 and the body,
/// the batches each `APPEND` carries left out.
fn crc_of(f: &[u8]) -> u32 {
    let mut covered = f[..8].to_vec();
    covered.extend_from_slice(&model_covered(&f[12..]));
    crc32(&covered)
}

/// The bytes of a frame's body the checksum covers, by this test's own
/// reading of the page: message by message, by each one's length; an
/// `APPEND`'s batches left out, each found past its fields (the group's 18
/// bytes, the incarnation, 48 bytes), its count, and each entry's term and
/// type and a config change's bytes (a member change's 9, a joint one's
/// count and 9 for each), by its own length. Where a message
/// or an `APPEND` cannot be walked so, the rest of it is covered.
fn model_covered(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < body.len() {
        let rest = &body[at..];
        if rest.len() < 6 {
            out.extend_from_slice(rest);
            break;
        }
        let len = u32::from_le_bytes(rest[2..6].try_into().unwrap()) as usize;
        if rest.len() - 6 < len {
            out.extend_from_slice(rest);
            break;
        }
        out.extend_from_slice(&rest[..6]);
        let m = &rest[6..6 + len];
        if rest[0] == APPEND {
            model_append(m, &mut out);
        } else {
            out.extend_from_slice(m);
        }
        at += 6 + len;
    }
    out
}

/// An `APPEND`'s body as the checksum covers it.
fn model_append(m: &[u8], out: &mut Vec<u8>) {
    let varint_at = |at: usize| Reader::new(m.get(at..).unwrap_or_default()).varint();
    let width = |v: u64| wire::num::varint_len(v) as usize;
    let mut from = 0;
    let fields = varint_at(18).map(|inc| 18 + width(inc) + 48);
    if let Ok((mut at, count)) = fields.and_then(|at| varint_at(at).map(|count| (at + width(count), count))) {
        for _ in 0..count {
            if m.len() < at + 9 {
                break;
            }
            let ty = m[at + 8];
            at += 9;
            // A member change's 9 bytes; a joint one's count, then 9 bytes
            // for each change.
            let change = match ty {
                2 => 9,
                3 => match m.get(at) {
                    Some(&n) => 1 + 9 * usize::from(n),
                    None => break,
                },
                _ => 0,
            };
            if m.len() < at + change {
                break;
            }
            at += change;
            if ty != 1 {
                continue;
            }
            let Some(len) = m.get(at..at + 4) else { break };
            let len = u32::from_le_bytes(len.try_into().unwrap()) as usize;
            if len < 4 || m.len() - at < len {
                break;
            }
            out.extend_from_slice(&m[from..at]);
            at += len;
            from = at;
        }
    }
    out.extend_from_slice(&m[from..]);
}

/// A changed frame with its length and checksum made right again.
fn resealed(mut f: Vec<u8>) -> Vec<u8> {
    let body = u32::try_from(f.len() - 12).unwrap();
    f[4..8].copy_from_slice(&body.to_le_bytes());
    let crc = crc_of(&f);
    f[8..12].copy_from_slice(&crc.to_le_bytes());
    f
}

fn some() -> Vec<Vec<u8>> {
    vec![
        msg(PING, 0b11, &1_700_000_000_000u64.to_le_bytes()),
        msg(ASK, 1, &[3, 1, 2, 3]),
        msg(SNAP, 0b10, &[]),
        msg(END, 0, &[1, 143]),
    ]
}

#[test]
fn a_frame_written_reads_back_its_header_and_messages() {
    let messages = some();
    let f = whole(&messages);
    assert_eq!(&f[..4], &[0xf5, 1, 0, 0]);
    assert_eq!(u32::from_le_bytes(f[4..8].try_into().unwrap()), u32::try_from(f.len() - 12).unwrap());
    assert_eq!(u32::from_le_bytes(f[8..12].try_into().unwrap()), crc_of(&f));
    let read = frame::read(&f, CAP).unwrap();
    assert_eq!(read.head, frame::head(&f, CAP).unwrap());
    assert_eq!((read.head.version, read.body), (1, &f[12..]));
    let back: Vec<_> = read.messages().map(|m| msg(m.verb, m.flags, m.body)).collect();
    assert_eq!(back, messages);
    // A body is a slice of the frame, not a copy.
    for m in read.messages() {
        assert!(f.as_ptr_range().contains(&m.body.as_ptr()) || m.body.is_empty());
    }
    // A header from a later version reads: the link, not the frame, says
    // which versions it speaks (`HELLO`, 7.3).
    let mut later = f.clone();
    later[1] = 2;
    let later = resealed(later);
    assert_eq!(frame::read(&later, CAP).map(|r| r.head.version), Ok(2));
}

#[test]
fn a_frame_gives_its_first_message_and_the_rest_as_a_frame() {
    let messages = some();
    for from in 0..messages.len() {
        let f = whole(&messages[from..]);
        let (read, mut rest) = (frame::read(&f, CAP).unwrap(), Vec::new());
        let first = read.split_first(&mut rest).unwrap();
        assert_eq!(msg(first.verb, first.flags, first.body), messages[from]);
        let last = from + 1 == messages.len();
        assert_eq!(rest, if last { Vec::new() } else { whole(&messages[from + 1..]) });
    }
    // The rest keeps the version of the frame it came in.
    let (mut later, mut rest) = (whole(&messages), Vec::new());
    later[1] = 2;
    let later = resealed(later);
    frame::read(&later, CAP).unwrap().split_first(&mut rest).unwrap();
    assert_eq!(frame::read(&rest, CAP).unwrap().head.version, 2);
}

#[test]
fn the_walk_names_each_verb_s_flags() {
    for verb in 0..=255u8 {
        let named = match verb {
            HELLO => Ok(0),
            // A hand-back's (SHAPES 7.4); a whole resource's places (7.6).
            TIMEOUT_NOW | DELTA | END => Ok(1),
            // Draining, retiring, a disk short and drained (SHAPES 7.3).
            PING => Ok(0b1111),
            VOTE | VOTED => Ok(0b11),
            // A first state's, a fresh read's, a place's and a past's (SHAPES 7.6).
            SUB => Ok(0b1111),
            SNAP => Ok(0b1_1111),
            ASK => Ok(1),
            ANSWER => Ok(0b111_1111),
            // `SNAPSHOT`'s first, last, refused and kept (spec/DISK.md 2.15).
            0x14 => Ok(0b1111),
            // Bits 0, 3 and 4; and 0, 1, 3, 4 and 5 (SHAPES 7.4).
            APPEND => Ok(0x19),
            APPENDED => Ok(0x3b),
            // `QUIET` (spec/HEAL.md 2.9), `TRANSFER` (spec/DISK.md 2.14), and
            // the directory's four (SHAPES 7.3).
            0x16 | 0x19 | 0x05..=0x08 => Ok(0),
            // `CREDIT` (SHAPES 7.6).
            0x34 => Ok(0),
            0x02 | 0x04 | 0x17 | 0x18 => Err(Refused::VerbNotYet),
            _ => Err(Refused::BadVerb),
        };
        assert_eq!(flags_named(verb), named, "verb {verb:#04x}");
        for flags in 0..=255u8 {
            let m = msg(verb, flags, &[9]);
            let want = match named {
                Ok(bits) if flags & !bits == 0 => Ok(()),
                Ok(_) => Err(Refused::BadFlags),
                Err(why) => Err(why),
            };
            let mut r = Reader::new(&m);
            assert_eq!(r.message().map(|_| ()), want, "verb {verb:#04x} flags {flags:#04x}");
            // A refusal leaves the reader where it was.
            if want.is_err() {
                assert_eq!(r.rest(), &m[..]);
            }
        }
    }
}

#[test]
fn a_frame_sealed_around_spliced_parts_has_the_whole_frame_s_checksum() {
    // A part several frames share, such as a DELTA's records.
    let shared: Vec<u8> = (0..200u32).map(|i| u8::try_from(i * 7 % 251).unwrap()).collect();
    let (ping, end) = (msg(PING, 0, &[1; 8]), msg(END, 0, &[1, 143]));
    // Written whole: a PING, the DELTA, then an END.
    let mut delta_head = vec![5, 1, 3, 0, 0, 2, 1, 40];
    let mut whole_f = Vec::new();
    begin(&mut whole_f);
    whole_f.extend_from_slice(&ping);
    let at = begin_message(&mut whole_f, DELTA, 0);
    whole_f.extend_from_slice(&delta_head);
    whole_f.extend_from_slice(&shared);
    end_message(&mut whole_f, at, 0).unwrap();
    whole_f.extend_from_slice(&end);
    seal(&mut whole_f, 1, &[]).unwrap();
    // Written with a gap where the part goes, sealed with the splice.
    let mut gapped = Vec::new();
    begin(&mut gapped);
    gapped.extend_from_slice(&ping);
    let at = begin_message(&mut gapped, DELTA, 0);
    gapped.extend_from_slice(&delta_head);
    let gap = len64(&gapped);
    end_message(&mut gapped, at, len64(&shared)).unwrap();
    gapped.extend_from_slice(&end);
    let part = Splice { at: gap, len: u32::try_from(shared.len()).unwrap(), crc: crc32(&shared) };
    seal(&mut gapped, 1, &[part]).unwrap();
    let g = usize::try_from(gap).unwrap();
    let mut sent = gapped.clone();
    sent.splice(g..g, shared.iter().copied());
    assert_eq!(sent, whole_f);
    assert!(frame::read(&sent, CAP).is_ok());
    // The part cut in three, two at one place and one at the very end.
    delta_head.clear();
    let (a, rest) = shared.split_at(5);
    let (b, c) = rest.split_at(100);
    let mut three = Vec::new();
    begin(&mut three);
    three.extend_from_slice(&ping);
    let at = begin_message(&mut three, SNAP, 0);
    let mid = len64(&three);
    end_message(&mut three, at, len64(&shared)).unwrap();
    let parts = [
        Splice { at: mid, len: 5, crc: crc32(a) },
        Splice { at: mid, len: 100, crc: crc32(b) },
        Splice { at: mid, len: u32::try_from(c.len()).unwrap(), crc: crc32(c) },
    ];
    seal(&mut three, 1, &parts).unwrap();
    let mut joined = three.clone();
    joined.extend_from_slice(&shared);
    assert_eq!(u32::from_le_bytes(joined[8..12].try_into().unwrap()), crc_of(&joined));
    assert!(frame::read(&joined, CAP).is_ok());
    // An empty part changes nothing.
    let mut f = Vec::new();
    begin(&mut f);
    f.extend_from_slice(&ping);
    let mut plain = f.clone();
    seal(&mut f, 1, &[Splice { at: 15, len: 0, crc: 0 }]).unwrap();
    seal(&mut plain, 1, &[]).unwrap();
    assert_eq!(f, plain);
}

#[test]
fn a_seal_refuses_parts_out_of_order_or_out_of_the_buffer() {
    let mut f = Vec::new();
    begin(&mut f);
    f.extend_from_slice(&msg(PING, 0, &[1; 8]));
    let end = len64(&f);
    let before = f.clone();
    for parts in [
        &[Splice { at: 20, len: 1, crc: 0 }, Splice { at: 14, len: 1, crc: 0 }][..],
        &[Splice { at: 11, len: 1, crc: 0 }],
        &[Splice { at: end + 1, len: 1, crc: 0 }],
        &[Splice { at: end, len: u32::MAX, crc: 0 }],
    ] {
        assert_eq!(seal(&mut f, 1, parts), Err(Refused::BadLength), "{parts:?}");
        // A refused seal writes nothing.
        assert_eq!(f, before);
    }
    assert_eq!(seal(&mut [0; 11], 1, &[]), Err(Refused::BadLength));
    // A message's length past a u32, or no message head at the place.
    let mut m = msg(PING, 0, &[]);
    assert_eq!(end_message(&mut m, 0, u64::from(u32::MAX) + 1), Err(Refused::BadLength));
    assert_eq!(end_message(&mut m, 1, 0), Err(Refused::BadLength));
    assert_eq!(end_message(&mut m, 7, 0), Err(Refused::BadLength));
}

#[test]
fn each_frame_refusal_is_named() {
    let good = whole(&some());
    assert!(frame::read(&good, CAP).is_ok());
    let body = u32::try_from(good.len() - 12).unwrap();
    let mut cases: Vec<(Vec<u8>, u32, Refused)> = Vec::new();
    let mut bad = good.clone();
    bad[0] = 0xf4;
    cases.push((bad, CAP, Refused::BadMagic));
    let mut bad = good.clone();
    bad[3] = 1;
    cases.push((resealed(bad), CAP, Refused::NotZero));
    // The cap is the body's bytes at most.
    assert!(frame::read(&good, body).is_ok());
    cases.push((good.clone(), body - 1, Refused::TooBig));
    cases.push((resealed(good[..12].to_vec()), CAP, Refused::BadLength));
    cases.push((good[..11].to_vec(), CAP, Refused::PastEnd));
    cases.push((good[..good.len() - 1].to_vec(), CAP, Refused::PastEnd));
    let mut long = good.clone();
    long.push(0);
    cases.push((long, CAP, Refused::Trailing));
    // A byte changed on the way: the checksum names it, whatever it hit.
    for at in [1, 8, 12, 13, 14, good.len() - 1] {
        let mut bad = good.clone();
        bad[at] ^= 0x10;
        cases.push((bad, CAP, Refused::BadCrc));
    }
    // The walk, under a checksum made right.
    let mut bad = good.clone();
    bad[12] = 0x17;
    cases.push((resealed(bad), CAP, Refused::VerbNotYet));
    let mut bad = good.clone();
    bad[12] = 0x40;
    cases.push((resealed(bad), CAP, Refused::BadVerb));
    let mut bad = good.clone();
    bad[13] = 0x80;
    cases.push((resealed(bad), CAP, Refused::BadFlags));
    // A message that runs past the body, and one cut short at its head.
    let mut bad = good.clone();
    let len = u32::from_le_bytes(bad[14..18].try_into().unwrap()) + 100;
    bad[14..18].copy_from_slice(&len.to_le_bytes());
    cases.push((resealed(bad), CAP, Refused::PastEnd));
    let mut bad = good.clone();
    bad.extend_from_slice(&[PING, 0, 0]);
    cases.push((resealed(bad), CAP, Refused::PastEnd));
    for (bytes, cap, why) in cases {
        assert_eq!(frame::read(&bytes, cap).map(|_| ()), Err(why), "{bytes:02x?}");
    }
    // The header alone, for a stream's reader.
    assert_eq!(frame::head(&good[..12], CAP).map(|h| h.len), Ok(body));
    assert_eq!(frame::head(&good[..11], CAP).map(|h| h.len), Err(Refused::PastEnd));
}

/// Seeded frames of random messages, each changed in a few bytes, their
/// length and checksum made right: each reads in its one legal form or is
/// refused by name, and a frame read gives back its messages' bytes.
#[test]
fn seeded_changed_frames_are_read_strictly() {
    let verbs = [HELLO, PING, ASK, ANSWER, SUB, SNAP, DELTA, END, VOTE, VOTED, APPEND, APPENDED, TIMEOUT_NOW];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut read, mut refused) = (0u32, 0u32);
    for _ in 0..20_000 {
        let n = 1 + rng.index(4);
        let messages: Vec<_> = (0..n)
            .map(|_| {
                let verb = verbs[rng.index(verbs.len())];
                let flags = flags_named(verb).unwrap() & rng.byte();
                let body: Vec<u8> = (0..rng.index(12)).map(|_| rng.byte()).collect();
                msg(verb, flags, &body)
            })
            .collect();
        let mut f = whole(&messages);
        for _ in 0..rng.index(3) {
            let at = 12 + rng.index(f.len() - 12);
            match rng.index(3) {
                0 => f[at] = rng.byte(),
                1 => f.insert(at, rng.byte()),
                _ => {
                    f.remove(at);
                }
            }
        }
        if f.len() == 12 {
            continue;
        }
        let f = resealed(f);
        match frame::read(&f, CAP) {
            Ok(r) => {
                let mut again = Vec::new();
                begin(&mut again);
                for m in r.messages() {
                    again.extend_from_slice(&msg(m.verb, m.flags, m.body));
                }
                seal(&mut again, 1, &[]).unwrap();
                assert_eq!(again, f);
                read += 1;
            }
            Err(_) => refused += 1,
        }
    }
    assert!(read > 3_000 && refused > 3_000, "{read} read, {refused} refused");
}

/// An `APPEND` of `entries`, each a term and what it holds, as the page
/// lays it out: the common five, three fields, the count, then each entry.
fn append(entries: &[(u64, Data<'_>)]) -> Vec<u8> {
    let mut m = Vec::new();
    let fields = wire::raft::AppendHead {
        head: wire::raft::Head {
            group: wire::tape::Group { resource: [3; 16], group: 0 },
            incarnation: 0,
            from: 1,
            to: 2,
            term: 7,
        },
        prev_term: 6,
        prev_index: 40,
        commit: 39,
        kind: wire::raft::Kind::Entries,
        context: None,
    };
    let at = wire::raft::begin_append(&mut m, &fields, u64::try_from(entries.len()).unwrap());
    for (term, data) in entries {
        wire::raft::put_entry(&mut m, *term, *data);
    }
    wire::raft::end_append(&mut m, at, &fields).unwrap();
    m
}

/// A member change: an entry whose 9 bytes the checksum covers.
const CHANGE: Data<'static> = Data::Member(wire::rows::Conf::Simple(wire::rows::MemberChange {
    change: wire::rows::Change::Learner,
    peer: 0x0a0b_0c0d,
}));

/// Growth's joint change and Raft's leave of it: entries of type 3, a
/// count then 9 bytes for each change, which the loose walk steps past.
const JOINT: Data<'static> = Data::Member(wire::rows::Conf::Enter([5, 6]));
const LEAVE: Data<'static> = Data::Member(wire::rows::Conf::Leave);

/// A batch-like run of `len` bytes, its first four its length: the frame
/// reads no batch, so its records need not be good.
fn batch_like(len: u32, fill: u8) -> Vec<u8> {
    let mut b = len.to_le_bytes().to_vec();
    b.resize(len as usize, fill);
    b
}

#[test]
fn the_checksum_leaves_out_each_append_s_batches() {
    let (one, two, three) = (batch_like(60, 0xaa), batch_like(55, 0xbb), batch_like(40, 0xcc));
    // A joint change and Raft's leave each right before a batch, so a
    // wrong step past either puts that batch in the wrong place.
    let entries = [(6, Data::Batch(&one)), (7, Data::Empty), (7, CHANGE), (7, JOINT), (7, Data::Batch(&two))];
    let app = append(&[&entries[..], &[(8, LEAVE), (8, Data::Batch(&three))]].concat());
    let f = whole(&[msg(PING, 0, &[1; 8]), app.clone(), msg(END, 0, &[1, 143])]);
    // The checksum is the CRC of the frame with the batches cut out, put
    // together by hand here from where they sit.
    let start = f.windows(one.len()).position(|w| w == one.as_slice()).unwrap();
    let start2 = f.windows(two.len()).position(|w| w == two.as_slice()).unwrap();
    let start3 = f.windows(three.len()).position(|w| w == three.as_slice()).unwrap();
    let mut covered = f[..8].to_vec();
    covered.extend_from_slice(&f[12..start]);
    covered.extend_from_slice(&f[start + one.len()..start2]);
    covered.extend_from_slice(&f[start2 + two.len()..start3]);
    covered.extend_from_slice(&f[start3 + three.len()..]);
    assert_eq!(u32::from_le_bytes(f[8..12].try_into().unwrap()), crc32(&covered));
    assert_eq!(crc_of(&f), crc32(&covered));
    assert_eq!(frame::body_crc(crc32(&f[..8]), &f[12..]), crc32(&covered));
    assert!(frame::read(&f, CAP).is_ok());
    // A byte of a batch past its length is not the frame's: the frame reads,
    // and the batch's own checksum is the receiver's to read.
    for at in [start + 4, start + 59, start2 + 54] {
        let mut b = f.clone();
        b[at] ^= 0x10;
        assert!(frame::read(&b, CAP).is_ok(), "batch byte {at}");
    }
    // Any other byte changed is named by the checksum: a batch's length, an
    // entry's term or type, a member change, the count, the APPEND's fields,
    // its incarnation and its head.
    let app_at = 12 + 6 + 8 + 6;
    for at in [
        start,
        start + 1,
        start2 + 3,
        start2 - 1,
        start2 - 9,
        start2 - 10,
        app_at,
        app_at + 18,
        app_at + 41,
        app_at + 67,
        app_at + 6 + 67,
        app_at + 6 + 68,
        start - 1,
        start - 9,
    ] {
        let mut b = f.clone();
        b[at] ^= 0x10;
        assert_eq!(frame::read(&b, CAP).map(|_| ()), Err(Refused::BadCrc), "byte {at}");
    }
}

#[test]
fn an_append_that_cannot_be_walked_is_covered_from_where_the_walk_stopped() {
    let one = batch_like(60, 0xaa);
    // Bytes that end inside the fields, inside an entry, inside a batch's
    // length and inside a batch; a batch's length below 4.
    let app = append(&[(6, Data::Batch(&one)), (7, Data::Empty)]);
    let body = &app[6..];
    let mut cuts = vec![18, 19, 30, 67, 68, 71, 77, 78, 80, 91];
    cuts.push(body.len() - 1);
    let mut tiny = body.to_vec();
    tiny[77..81].copy_from_slice(&3u32.to_le_bytes());
    for cut in cuts {
        let m = msg(APPEND, 0, &body[..cut]);
        let f = resealed(whole(core::slice::from_ref(&m)));
        assert!(frame::read(&f, CAP).is_ok(), "cut at {cut}");
        assert_eq!(frame::body_crc(crc32(&f[..8]), &f[12..]), crc_of(&f), "cut at {cut}");
    }
    let f = resealed(whole(&[msg(APPEND, 0, &tiny)]));
    assert!(frame::read(&f, CAP).is_ok());
    // Its strict read refuses it by name.
    assert_eq!(wire::raft::read(APPEND, 0, &tiny, wire::raft::MOST).map(|_| ()), Err(Refused::BadLength));
}

#[test]
fn a_frame_with_parts_is_sealed_over_every_byte() {
    // flow's frames, to clients, carry no Raft message: with parts, the
    // seal covers every byte, an APPEND's batches too.
    let one = batch_like(60, 0xaa);
    let mut f = Vec::new();
    begin(&mut f);
    f.extend_from_slice(&append(&[(6, Data::Batch(&one))]));
    let at = len64(&f);
    seal(&mut f, 1, &[Splice { at, len: 0, crc: 0 }]).unwrap();
    let mut whole_body = f[..8].to_vec();
    whole_body.extend_from_slice(&f[12..]);
    assert_eq!(u32::from_le_bytes(f[8..12].try_into().unwrap()), crc32(&whole_body));
    assert_eq!(frame::read(&f, CAP).map(|_| ()), Err(Refused::BadCrc));
}

/// Seeded frames of real `APPEND`s among other messages, changed in a few
/// bytes, their length and checksum made right by this test's own model:
/// each reads, and its seal gives the same bytes, or it is refused by name.
#[test]
fn seeded_changed_frames_with_batches_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut read, mut refused) = (0u32, 0u32);
    for _ in 0..20_000 {
        let n = 1 + rng.index(3);
        let messages: Vec<_> = (0..n)
            .map(|_| {
                if rng.index(2) == 0 {
                    return msg(PING, 0, &[rng.byte(); 8]);
                }
                let batches: Vec<Vec<u8>> =
                    (0..rng.index(3)).map(|_| batch_like(55 + u32::from(rng.byte() % 9), rng.byte())).collect();
                let entries: Vec<(u64, Data<'_>)> = batches
                    .iter()
                    .map(|b| {
                        (
                            7,
                            match rng.index(5) {
                                0 => Data::Empty,
                                1 => CHANGE,
                                _ => Data::Batch(b.as_slice()),
                            },
                        )
                    })
                    .collect();
                append(&entries)
            })
            .collect();
        let mut f = whole(&messages);
        assert_eq!(crc_of(&f), u32::from_le_bytes(f[8..12].try_into().unwrap()));
        for _ in 0..rng.index(3) {
            let at = 12 + rng.index(f.len() - 12);
            match rng.index(3) {
                0 => f[at] = rng.byte(),
                1 => f.insert(at, rng.byte()),
                _ => {
                    f.remove(at);
                }
            }
        }
        if f.len() == 12 {
            continue;
        }
        let f = resealed(f);
        match frame::read(&f, CAP) {
            Ok(r) => {
                let mut again = Vec::new();
                begin(&mut again);
                for m in r.messages() {
                    again.extend_from_slice(&msg(m.verb, m.flags, m.body));
                }
                seal(&mut again, 1, &[]).unwrap();
                assert_eq!(again, f);
                read += 1;
            }
            Err(_) => refused += 1,
        }
    }
    assert!(read > 3_000 && refused > 1_000, "{read} read, {refused} refused");
}
