//! Bytes whose checksums hold but whose fields are drawn at random: a
//! journal row (SHAPES 6.3 and 6.7), a group segment (6.9) and a snapshot
//! (9), each read against a plain model of its page. The changes
//! `golden_heal.rs` makes to its files stop at a checksum, so these go past
//! it. And the bar on a snapshot's lists of members.

mod draw;

use draw::Rng;
use wire::batch;
use wire::change::{put_steps, Step};
use wire::crc::crc32;
use wire::file::{put_header, Header};
use wire::groupseg;
use wire::journal::Entry;
use wire::num::{put_u32, put_u64, put_varint};
use wire::raft::Head;
use wire::raft_heal::{self, FirstChunk};
use wire::record::Ending;
use wire::rows::{put_any_row, Body, Change, Conf, MemberChange};
use wire::slot::SLOT_MASK;
use wire::snapshot::{self, Answer, Extra, Fence, Row, Rows, Stream, Tables};
use wire::system::{self, GroupKind, GroupRecord};
use wire::tape::Group;
use wire::{Reader, Refused, Version};

const HEADER: Header = Header { epoch: 3, member: [9; 16] };
const GROUP: Group = Group { resource: [1; 16], group: 2 };

fn a_batch() -> Vec<u8> {
    let mut out = Vec::new();
    batch::begin(&mut out);
    batch::seal(&mut out, &batch::Head { resource: [1; 16], group: 2, term: 1, base: 1, time: 0 }, 0).unwrap();
    out
}

/// What 6.9 says the rows leave: the place of each entry of the log, by
/// index rising, or none when the rows break a rule.
fn log_of(first: u64, rows: &[(u64, u64, Body<'_>)]) -> Option<Vec<u32>> {
    // Each entry's index, term and place.
    let mut log: Vec<(u64, u64, u64)> = Vec::new();
    let mut last = None;
    for (n, (place, chain, body)) in rows.iter().enumerate() {
        if last.is_some_and(|l| *chain <= l) {
            return None;
        }
        last = Some(*chain);
        if n == 0 && !matches!(body, Body::HardState { .. }) {
            return None;
        }
        let end = log.last().map_or(first, |e| e.0 + 1);
        match *body {
            Body::HardState { .. } => {}
            Body::Entry(Entry { index, term, .. }) | Body::Member { index, term, .. } => {
                if index != end {
                    return None;
                }
                log.push((index, term, *place));
            }
            Body::Cut { index, .. } => {
                if index + 1 < first || index + 1 > end {
                    return None;
                }
                log.retain(|e| e.0 <= index);
            }
            Body::Repair { index, term, .. } => {
                if let Some(e) = log.iter_mut().find(|e| (e.0, e.1) == (index, term)) {
                    e.2 = *place;
                }
            }
            Body::Install { index, kept, .. } => {
                if n != 1 || (kept && index >= first) || (!kept && index + 1 != first) {
                    return None;
                }
            }
        }
    }
    last?;
    Some(log.iter().map(|e| u32::try_from(e.2).unwrap()).collect())
}

#[test]
fn a_group_segment_reads_exactly_when_its_index_is_the_log_its_rows_leave() {
    let batch = a_batch();
    let mut rng = Rng(0x5e91_0001);
    let (mut good, mut bad) = (0, 0);
    for round in 0..20_000 {
        let first = 1 + rng.below(4);
        let mut bytes = Vec::new();
        put_header(&mut bytes, groupseg::FILE_KIND, groupseg::FILE_VERSION, &HEADER);
        let mut group = [1; 18];
        group[16..].copy_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&group);
        let (mut rows, mut spans) = (Vec::new(), Vec::new());
        let (mut end, mut chain) = (first, 0);
        for n in 0..rng.below(9) {
            // Mostly the next index, now and then one near it.
            let near =
                |rng: &mut Rng, at: u64| if rng.below(12) == 0 { (at + rng.below(4)).saturating_sub(2) } else { at };
            chain += if rng.below(60) == 0 { 0 } else { 1 + rng.below(3) };
            let term = 1 + rng.below(2);
            let pick = if n == 0 && rng.below(30) != 0 { 5 } else { rng.below(9) };
            let body = match pick {
                0..=2 => {
                    let index = near(&mut rng, end);
                    end = index + 1;
                    Body::Entry(Entry { index, term, batch: (pick > 0).then_some(&batch[..]) })
                }
                3 => {
                    let index = near(&mut rng, end);
                    end = index + 1;
                    // A simple change, growth's joint one or Raft's leave,
                    // by the index alone, so the draws stay as they were.
                    let change = match index % 3 {
                        0 => Conf::Simple(MemberChange { change: Change::Voter, peer: 7 }),
                        1 => Conf::Enter([7, 8]),
                        _ => Conf::Leave,
                    };
                    Body::Member { index, term, change }
                }
                4 | 5 => Body::HardState { term, vote: 0, commit: 0 },
                6 => {
                    let index = (first + rng.below(end - first.min(end) + 1)).saturating_sub(1);
                    let index = near(&mut rng, index);
                    end = index + 1;
                    Body::Cut { offset: 0, index }
                }
                7 => Body::Repair { index: first + rng.below(5), term, batch: &batch },
                _ => {
                    let kept = rng.below(2) == 0;
                    Body::Install { index: near(&mut rng, first - 1), term, kept }
                }
            };
            let place = u64::try_from(bytes.len()).unwrap();
            put_any_row(&mut bytes, chain, &GROUP, &body);
            spans.push((usize::try_from(place).unwrap(), bytes.len()));
            rows.push((place, chain, body));
        }
        let want = log_of(first, &rows);
        let raw: Vec<Vec<u8>> = spans.iter().map(|&(a, b)| bytes[a..b].to_vec()).collect();
        let mut written = Vec::new();
        let put = groupseg::put_segment(&mut written, &HEADER, &GROUP, first, raw.iter().map(Vec::as_slice));
        assert_eq!(put.is_ok(), want.is_some(), "round {round}: {first} {rows:?} {put:?}");
        // The file by hand, with the model's index, or for rows that leave
        // no log, each row's place.
        let rows_end = u64::try_from(bytes.len()).unwrap();
        let places = want.clone().unwrap_or_else(|| spans.iter().map(|s| u32::try_from(s.0).unwrap()).collect());
        let at = bytes.len();
        for p in &places {
            put_u32(&mut bytes, *p);
        }
        put_u32(&mut bytes, u32::try_from(places.len()).unwrap());
        put_u64(&mut bytes, first);
        put_u64(&mut bytes, rows_end);
        let crc = crc32(&[&group[..], &bytes[at..]].concat());
        put_u32(&mut bytes, crc);
        let got = groupseg::read(&bytes);
        assert_eq!(got.is_ok(), want.is_some(), "round {round}: {first} {rows:?} {got:?}");
        if let (Ok(s), Some(want)) = (got, want) {
            assert_eq!(s.places().collect::<Vec<_>>(), want, "round {round}");
            assert_eq!(written, bytes, "round {round}");
            assert_eq!(s.rows().count(), rows.len());
            good += 1;
        } else {
            bad += 1;
        }
    }
    assert!(good > 1_000 && bad > 1_000, "{good} {bad}");
}

#[test]
fn a_snapshot_reads_exactly_when_its_parts_are_in_order() {
    let mut rng = Rng(0x5e91_0002);
    let (mut good, mut bad) = (0, 0);
    for round in 0..600 {
        // Rows in their order, then perhaps two swapped or one twice.
        let mut rows: Vec<(u16, Vec<u8>, Version, Vec<u8>)> = (0..rng.below(8))
            .map(|_| {
                let mut key = Vec::new();
                let text = "k".repeat(rng.index(20));
                let step = if rng.below(2) == 0 {
                    Step::Text(&text)
                } else {
                    Step::Number(rng.next() >> (11 + rng.below(53)))
                };
                let more = [step, Step::Number(rng.below(300))];
                put_steps(&mut key, &more[..1 + rng.index(2)]);
                let slot = Reader::new(&key).steps().unwrap().slot(SLOT_MASK).unwrap();
                let mut v = Vec::new();
                match rng.below(6) {
                    0 => {}
                    1 => v.extend_from_slice(&[9, 1, 8, 1, 1, b'a', 2]),
                    n => {
                        // Sizes round the 64 KiB cut and the varint's steps.
                        let len = [1, 127, 128, 16_383, 16_384, 65_520, 65_536][rng.index(7)] + rng.below(n * 4);
                        v.push(10);
                        put_varint(&mut v, len);
                        v.resize(v.len() + usize::try_from(len).unwrap(), 5);
                    }
                }
                let seq = [1, 127, 128, 1 << 35, (1 << 47) - 1][rng.index(5)];
                (slot, key, Version::new([0, 1, 65_535][rng.index(3)], seq).unwrap(), v)
            })
            .collect();
        rows.sort();
        rows.dedup_by(|a, b| a.1 == b.1);
        let mut legal = true;
        if rows.len() > 1 && rng.below(4) == 0 {
            let i = rng.index(rows.len() - 1);
            if rng.below(2) == 0 {
                rows.swap(i, i + 1);
            } else {
                rows[i] = rows[i + 1].clone();
            }
            legal = false;
        }
        let mut rising = |n: u64| -> Vec<u64> {
            let mut l: Vec<u64> = (0..rng.below(n)).map(|_| rng.below(40)).collect();
            if rng.below(20) != 0 {
                l.sort_unstable();
                l.dedup();
            }
            l
        };
        let lists: Vec<Vec<u64>> = (0..5).map(|_| rising(5)).collect();
        legal &= lists.iter().all(|l| l.windows(2).all(|w| w[0] < w[1]));
        legal &= !lists[0].iter().any(|v| lists[1].contains(v));
        let leases: Vec<(u64, u64)> = lists[4].iter().map(|&i| (i, rng.next())).collect();
        let cursor: Vec<(u16, Version)> =
            (0..rng.below(20)).map(|i| (u16::try_from(i * 200).unwrap(), Version::ZERO)).collect();
        legal &= !cursor.is_empty();
        let mut streams = Vec::new();
        for i in 0..rng.below(4) {
            let mut answers = Vec::new();
            for n in 0..rng.below(4) {
                let position = match rng.below(3) {
                    0 => None,
                    1 => Some((snapshot::HAS_VERSION, Version::new(1, 200).unwrap())),
                    _ => Some((snapshot::HAS_CURRENT, Version::new(0, 2).unwrap())),
                };
                answers.push(Answer {
                    number: n * 100,
                    index: rng.next(),
                    code: 0,
                    skipped: rng.below(2) == 0,
                    position,
                });
            }
            if answers.len() > 1 && rng.below(20) == 0 {
                answers[0].number = answers[1].number;
                legal = false;
            }
            streams.push((i, rng.next(), rng.below(300), answers));
        }
        let index = rng.next();
        let h = snapshot::Head {
            header: HEADER,
            own: snapshot::Own { mark: rng.next(), term: rng.next(), vote: rng.next() },
            group: GROUP,
            index,
            term: 1,
            offset: rng.next(),
            voters: &lists[0],
            learners: &lists[1],
            config_at: rng.next(),
            cursor: &cursor,
        };
        let names: Vec<String> = (0..rng.below(4)).map(|i| format!("lock {i}")).collect();
        let token = |i: usize| Version::new(0, 1 + i as u64).unwrap();
        let fences: Vec<Fence<'_>> =
            names.iter().enumerate().map(|(i, name)| Fence { slot: 7, name, token: token(i) }).collect();
        let t = Tables {
            fences: &fences,
            writer_time: rng.next(),
            sessions: &lists[2],
            lapsed: &lists[3],
            leases: &leases,
            system: &[(3, &[4, 0x10, 0, 6, 2])],
        };
        // About one row in three has an end, and one in three a tie.
        let held: Vec<Extra> = rows
            .iter()
            .map(|_| Extra {
                ending: match rng.below(3) {
                    0 => Ending { end: 1 + rng.below(1 << 40), length: 1 + rng.below(1000) },
                    _ => Ending::NONE,
                },
                tie: (rng.below(3) == 0).then(|| rng.next()),
            })
            .collect();
        let given = rows.iter().map(|(_, key, version, bytes)| Row { key, version: *version, bytes });
        let mut out = Vec::new();
        let listed =
            streams.iter().map(|&(stream, high, floor, ref answers)| Stream { slot: 5, stream, high, floor, answers });
        snapshot::put_snapshot(&mut out, &h, given.clone().zip(held.iter().copied()), listed, &t);
        let got = snapshot::read(&out);
        assert_eq!(got.is_ok(), legal, "round {round}: {:?}", got.map(|_| ()));
        let Ok(x) = got else {
            bad += 1;
            continue;
        };
        good += 1;
        assert!(Rows::new(x.rows).eq(given), "round {round}");
        let (head, tables) = (x.head, x.tables);
        let mut again = Vec::new();
        tables.streams(|s| again.push((s.stream, s.high, s.floor, s.answers.to_vec())));
        assert_eq!(again, streams);
        let ids = (tables.sessions(), tables.lapsed(), tables.leases());
        assert_eq!(ids, (lists[2].clone(), lists[3].clone(), leases.clone()));
        let (mut locks, mut extras, mut system) = (Vec::new(), vec![Extra::default(); held.len()], Vec::new());
        tables.fences(|f| locks.push(f));
        tables.extras(|place, x| extras[usize::try_from(place).unwrap()] = x);
        tables.system(|index, record| system.push((index, record)));
        assert_eq!((locks.as_slice(), extras, system.as_slice()), (t.fences, held, t.system));
        assert!(head.cursor.eq(cursor.iter().copied()) && head.voters.iter().eq(lists[0].iter().copied()));
        assert_eq!((head.index, tables.writer_time), (index, t.writer_time));
    }
    assert!(good > 200 && bad > 100, "{good} {bad}");
}

/// A row's body and its checksum's reach by SHAPES 6.3, 6.4, 6.5 and 6.7:
/// how many of the body's bytes the row's checksum covers, or none for a
/// body its kind does not take.
fn reach(kind: u8, body: &[u8]) -> Option<usize> {
    let len = body.len();
    match (kind, body.get(16)) {
        (1, Some(0)) if len == 17 => Some(17),
        (1, Some(1)) if len > 17 => Some(17),
        (1, Some(2)) if len == 26 && matches!(body[17], 0 | 1 | 3) => Some(26),
        (1, Some(3)) if len == 18 && body[17] == 0 => Some(18),
        (1, Some(3)) if len == 36 && body[17] == 2 && body[18] == 0 && body[27] == 0 => Some(36),
        (2, _) if len == 24 => Some(24),
        (3, _) if len == 16 => Some(16),
        (4, _) if len > 16 => Some(16),
        (5, Some(0 | 1)) if len == 17 => Some(17),
        _ => None,
    }
}

#[test]
fn a_row_whose_checksum_holds_reads_exactly_when_its_kind_takes_its_body() {
    let mut rng = Rng(0x5e91_0003);
    let (mut good, mut bad) = (0, 0);
    for round in 0..60_000 {
        let kind = u8::try_from(rng.below(7)).unwrap();
        let len = [0, 1, 15, 16, 17, 18, 23, 24, 25, 26, 27, 35, 36, 80][rng.index(14)];
        let mut body: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        // The type or "log kept", then a member change's kind or a joint
        // change's count, then a joint change's two kinds, mostly small.
        for at in [16, 17, 18, 27] {
            if let (Some(b), true) = (body.get_mut(at), rng.below(8) != 0) {
                *b = u8::try_from(rng.below(4)).unwrap();
            }
        }
        let want = reach(kind, &body);
        // For a body no kind takes, each reach a reader might try.
        let covered = want.unwrap_or_else(|| [len.min(16), len.min(17), len][rng.index(3)]);
        let mut bytes = vec![kind, 0, 0, 0];
        put_u32(&mut bytes, u32::try_from(len).unwrap());
        put_u64(&mut bytes, rng.next());
        bytes.extend_from_slice(&[1; 16]);
        bytes.extend_from_slice(&[2, 0, 0, 0]);
        let crc = crc32(&[&bytes[..], &body[..covered]].concat());
        put_u32(&mut bytes, crc);
        bytes.extend_from_slice(&body);
        let mut r = Reader::new(&bytes);
        let got = r.any_journal_row();
        assert_eq!(got.is_ok(), want.is_some(), "round {round}: kind {kind} {body:?} {got:?}");
        // Slice 1's reader takes the same rows, but slice 2's.
        let slice_1 = want.is_some() && kind < 4 && !(kind == 1 && matches!(body[16], 2 | 3));
        assert_eq!(Reader::new(&bytes).journal_row().is_ok(), slice_1, "round {round}: kind {kind} {body:?}");
        let Ok(row) = got else {
            assert_eq!(r.rest(), bytes, "round {round}: a refused read moved the reader");
            bad += 1;
            continue;
        };
        assert!(r.is_done() && row.body == body && row.group == GROUP, "round {round}");
        let mut again = Vec::new();
        put_any_row(&mut again, row.chain, &row.group, &row.any_body().unwrap());
        assert_eq!(again, bytes, "round {round}: read but not in its one form");
        good += 1;
    }
    assert!(good > 5_000 && bad > 5_000, "{good} {bad}");
}

/// A snapshot's head, a `SNAPSHOT`'s first chunk and a group record each
/// hold two rising lists, and no peer may be in both. Looking for each
/// voter in all the learners costs their product, about 20 seconds for
/// lists that fill one 4 MiB frame, on the thread that reads it. One walk
/// of the two lists costs what reading them does.
#[test]
fn two_lists_of_members_cost_what_one_as_long_does() {
    use core::time::Duration;
    use std::time::Instant;
    let snapshot_file = |voters: &[u64], learners: &[u64]| {
        let cursor = &[(0, Version::ZERO)];
        let h = snapshot::Head {
            header: HEADER,
            own: snapshot::Own::default(),
            group: GROUP,
            index: 1,
            term: 1,
            offset: 0,
            voters,
            learners,
            config_at: 0,
            cursor,
        };
        let mut out = Vec::new();
        snapshot::put_snapshot(&mut out, &h, [], [], &Tables::default());
        out
    };
    let chunk = |voters: &[u64], learners: &[u64]| {
        let head = Head { group: GROUP, incarnation: 0, from: 1, to: 2, term: 1 };
        let c = FirstChunk { index: 1, term: 1, voters, learners, size: 1, last: false, bytes: &[0] };
        let mut out = Vec::new();
        raft_heal::put_first_chunk(&mut out, &head, &c).unwrap();
        out
    };
    let record = |voters: &[u64], learners: &[u64]| {
        let g = GroupRecord {
            group: 1,
            incarnation: 0,
            voters,
            learners,
            leader: voters[0],
            placement: &[1],
            preferred: 0,
            kind: GroupKind::Update,
            at: 9,
        };
        let mut out = Vec::new();
        system::put_system_ask(&mut out, 7, &[1; 16], 5000, &g).unwrap();
        out
    };
    type Write<'a> = &'a dyn Fn(&[u64], &[u64]) -> Vec<u8>;
    type Read = fn(&[u8]) -> Result<(), Refused>;
    let shapes: [(&str, Write<'_>, Read); 3] = [
        ("a snapshot's file", &snapshot_file, |b| {
            snapshot::read(b).map(|_| ()).map_err(|e| match e {
                snapshot::Bad::Field(why) => why,
                e => panic!("{e:?}"),
            })
        }),
        ("a SNAPSHOT's first chunk", &chunk, |b| raft_heal::read(b[0], b[1], &b[6..], 1 << 62).map(|_| ())),
        ("a group record", &record, |b| system::system_ask(b[1], &b[6..]).map(|_| ())),
    ];
    let n = 10_000;
    let all: Vec<u64> = (1..=2 * n).collect();
    let (voters, learners): (Vec<u64>, Vec<u64>) = all.iter().partition(|&p| p % 2 == 1);
    for (name, write, read) in shapes {
        let (one, two) = (write(&all, &[]), write(&voters, &learners));
        let (mut of_one, mut of_two) = (Duration::MAX, Duration::MAX);
        for _ in 0..5 {
            let at = Instant::now();
            assert_eq!(read(&one), Ok(()), "{name}");
            of_one = of_one.min(at.elapsed());
            let at = Instant::now();
            assert_eq!(read(&two), Ok(()), "{name}");
            of_two = of_two.min(at.elapsed());
        }
        assert!(of_two < of_one * 20, "{name}: two lists {of_two:?}, one as long {of_one:?}");
        // A peer in both lists is refused, wherever it sits in either.
        for (voters, learners) in
            [(&[1, 5, 9][..], &[2, 9][..]), (&[1, 5], &[1, 7, 8]), (&[3, 4, 9], &[1, 2, 4, 10]), (&[6], &[6])]
        {
            assert_eq!(read(&write(voters, learners)), Err(Refused::BadList), "{name}: {voters:?} {learners:?}");
        }
    }
}
