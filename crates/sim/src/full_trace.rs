//! `tape-read`, the recorder's check of a seed's trace (spec/RECORDER.md
//! 5.1, as built at R4): one server's tapes, a life each, and its stand-in
//! journal, read whole and strictly from their bytes alone.
//!
//! It is one function on bytes, so the runner calls it through WASM on the
//! bytes it read through `full_tape` and `full_journal`, and a test calls it
//! natively on the world's own. What it holds, by the page's numbers:
//! 1. each tape reads whole and strictly by `wire::tape::read`, with no torn
//!    end;
//! 2. each header names its life and the server's member id;
//! 3. no event is of a kind 1a never writes (2, 4 to 7, 16);
//! 4. a digest (kind 17) comes right after each input whose count is a
//!    multiple of `every`, and nowhere else, holding the inputs so far;
//! 5. the journal reads whole and strictly by `wire::journal` as one
//!    segment a life, each first chain number one past the last row, rows
//!    of kind 1 alone, each body a batch that reads strictly and names the
//!    row's group;
//! 6. each pointer names rows the journal holds, of its own group (a Raft
//!    fact's, or for a log read the group of the `SUB` on the tape that made
//!    the reader), first written in the tape's life or before.
//!
//! That a pointer names rows written before its event is the `journal`
//! monitor's, at the door: a trace holds no time for a row.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use wire::file::MAGIC;
use wire::tape::{self, Event, Fnv, Group, Pointer, VERB_END, VERB_SUB};
use wire::{Keys, Reader};

use crate::full::member_id;
use crate::num::{ix64, len64};

/// What a green read counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// FNV-1a 64 over the tapes, in life order, then the journal.
    pub digest: u64,
    /// The journal's rows.
    pub rows: u64,
    /// The pointers checked against them.
    pub pointers: u64,
}

/// One row as the check keeps it: its group and the life that wrote it.
#[derive(Clone, Copy, Debug)]
struct Kept {
    group: Group,
    life: u64,
}

/// Reads one server's trace: its tapes, life 1 first, and its journal.
/// `every` is the tapes' digest spacing (`Tape::new`).
///
/// # Errors
/// The first thing wrong, in words, naming the life it was found in.
pub fn read_server(server: u32, every: u32, tapes: &[&[u8]], journal: &[u8]) -> Result<Read, String> {
    assert!(every > 0, "tape-read: every is 1 or more");
    let member = member_id(server);
    let rows = read_journal(member, len64(tapes), journal)?;
    let mut fnv = Fnv::new();
    let mut pointers = 0;
    for (life, t) in (1u64..).zip(tapes) {
        pointers += read_tape(life, member, every, t, &rows).map_err(|e| format!("life {life}: {e}"))?;
        fnv.fold(t);
    }
    fnv.fold(journal);
    Ok(Read { digest: fnv.value(), rows: len64(&rows), pointers })
}

/// The journal, one segment a life, read strictly: each row kept by its
/// chain number, `rows[c - 1]`.
fn read_journal(member: [u8; 16], lives: u64, journal: &[u8]) -> Result<Vec<Kept>, String> {
    let mut r = Reader::new(journal);
    let mut rows: Vec<Kept> = Vec::new();
    let mut keys = Keys::new();
    for life in 1..=lives {
        let at = len64(journal) - r.left();
        let seg = r.journal_segment().map_err(|b| format!("life {life}: the journal's segment at byte {at}: {b:?}"))?;
        let next = len64(&rows) + 1;
        if seg.header.epoch != life || seg.header.member != member {
            return Err(format!(
                "life {life}: the journal's segment at byte {at} names life {} of another member or life",
                seg.header.epoch
            ));
        }
        if seg.first != next || seg.reserve {
            return Err(format!(
                "life {life}: the journal's segment at byte {at} starts at chain {}, not {next}, or from the reserve",
                seg.first
            ));
        }
        while r.rest().first().is_some_and(|&b| b != MAGIC[0]) {
            let at = len64(journal) - r.left();
            let row = r.journal_row().map_err(|b| format!("life {life}: the journal's row at byte {at}: {b:?}"))?;
            let chain = len64(&rows) + 1;
            let batch = row.entry().and_then(|e| e.batch).filter(|_| row.chain == chain);
            let Some(batch) = batch else {
                return Err(format!(
                    "life {life}: the journal's row at byte {at} is chain {} of kind {}, not chain {chain}'s entry with a batch",
                    row.chain, row.kind
                ));
            };
            let b = wire::batch::read(batch, &mut keys)
                .map_err(|e| format!("life {life}: chain {chain}'s batch does not read: {e:?}"))?;
            if b.head().resource != row.group.resource || b.head().group != row.group.group {
                return Err(format!("life {life}: chain {chain}'s batch names another group than its row"));
            }
            rows.push(Kept { group: row.group, life });
        }
    }
    if !r.is_done() {
        return Err(format!("life {lives}: the journal holds more segments than the {lives} lives"));
    }
    Ok(rows)
}

/// One life's tape, read strictly, its digests and pointers checked. Gives
/// the pointers checked.
fn read_tape(life: u64, member: [u8; 16], every: u32, bytes: &[u8], rows: &[Kept]) -> Result<u64, String> {
    let read = tape::read(bytes).map_err(|e| format!("the tape does not read at byte {}: {:?}", e.at, e.why))?;
    if read.torn != 0 {
        return Err(format!("the tape ends in a torn event of {} bytes", read.torn));
    }
    if read.header.epoch != life || read.header.member != member {
        return Err(format!("the tape's header names life {} of another member or life", read.header.epoch));
    }
    let every = u64::from(every);
    let (mut inputs, mut owed, mut pointers) = (0u64, false, 0u64);
    // A local reader's group, by its link and sub number, from the SUBs on the tape.
    let mut readers: BTreeMap<(u32, u64), Group> = BTreeMap::new();
    for (n, e) in (0u64..).zip(read.iter()) {
        if let Event::Digest { inputs: count, .. } = e {
            if !owed || count != inputs {
                return Err(format!("event {n}, a digest of {count} inputs, after {inputs} inputs"));
            }
            owed = false;
            continue;
        }
        if owed {
            return Err(format!("event {n}: input {} came before the digest owed after input {inputs}", inputs + 1));
        }
        inputs += 1;
        owed = inputs.is_multiple_of(every);
        let never = matches!(e, Event::Pointer(_) | Event::Fsync { .. } | Event::Store { .. } | Event::Boot { .. })
            || matches!(e, Event::BadBatch { .. } | Event::Health { .. });
        if never {
            return Err(format!("event {n} is of a kind slice 1a never writes"));
        }
        match e {
            Event::Raft { group, entries, .. } => {
                pointers += 1;
                names(&entries, group, life, rows).map_err(|w| format!("event {n}, a Raft fact: {w}"))?;
            }
            Event::Past { link, sub, entry, .. } => {
                pointers += 1;
                let Some(group) = readers.get(&(link, sub)) else {
                    return Err(format!(
                        "event {n}: a log read for reader {sub} on link {link}, which no SUB here made"
                    ));
                };
                names(&entry, *group, life, rows).map_err(|w| format!("event {n}, a log read: {w}"))?;
            }
            Event::Sub { link, message } => match message.split_first() {
                Some((&VERB_SUB, _)) => {
                    let body = message.get(ix64(u64::from(tape::MESSAGE_HEAD))..).unwrap_or_default();
                    let s = wire::flow::sub(body).map_err(|e| format!("event {n}: a SUB that does not read: {e:?}"))?;
                    readers.insert((link, s.sub), Group { resource: s.resource, group: s.group });
                }
                Some((&VERB_END, _)) => {
                    let body = message.get(ix64(u64::from(tape::MESSAGE_HEAD))..).unwrap_or_default();
                    let end =
                        wire::flow::end(body).map_err(|e| format!("event {n}: an END that does not read: {e:?}"))?;
                    readers.remove(&(link, end.sub));
                }
                _ => return Err(format!("event {n}: a local subscription of neither SUB nor END")),
            },
            _ => {}
        }
    }
    if owed {
        return Err(format!("the tape ends with the digest owed after input {inputs}"));
    }
    Ok(pointers)
}

/// A pointer's rows: each held, of `group`, and first written in `life` or
/// before. A count of 0 names none.
fn names(p: &Pointer, group: Group, life: u64, rows: &[Kept]) -> Result<(), String> {
    for chain in p.first..p.first.saturating_add(p.count) {
        let Some(row) = chain.checked_sub(1).and_then(|k| rows.get(ix64(k))) else {
            return Err(format!("chain {chain}, which the journal does not hold"));
        };
        if row.group != group {
            return Err(format!("chain {chain}, a row of group {} of another resource or number", row.group.group));
        }
        if row.life > life {
            return Err(format!("chain {chain}, first written in life {}", row.life));
        }
    }
    Ok(())
}

/// `tape-read` natively: every tape and stand-in journal of a run of seeds
/// under the Rust driver reads whole and strictly, with `every` 1 and above;
/// the executive's trace does not move with `every`, while the seed line,
/// which folds the tapes since R5, does; and the check is red on each kind
/// of damage it is there for.
#[cfg(test)]
mod tests {
    use super::{read_server, Read};
    use crate::exec::{Exec, Outcome};
    use crate::full::{FullConfig, FullWorld};
    use crate::full_client::{finish_trace, heal, seed_hash, Driver};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;
    use wire::file::Header;
    use wire::file::HEADER;
    use wire::journal::{put_row, put_segment, Row, Segment};
    use wire::tape::{self, Event, Group};
    use wire::Reader;

    /// One seed's trace: for each server, its tapes and its journal.
    type Trace = Vec<(Vec<Vec<u8>>, Vec<u8>)>;

    /// A seed's executive outcome, its line's hash and its trace.
    fn run(cfg: FullConfig, seed: u64, every: Option<u32>, readers: bool) -> ((Outcome, u64), Trace) {
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        e.world_mut().set_every(every);
        if readers {
            e.world_mut().set_ring_cap(1);
            d.set_readers(true);
        }
        // `run_full_seed`, keeping the executive's own hash beside the line's.
        e.begin(seed, cfg.chaos);
        d.reset(seed);
        d.run_to_end(&mut e);
        heal(&mut e, &mut d);
        let exec = finish_trace(&mut e, &d);
        let o = (exec, seed_hash(exec.hash, e.world()));
        let w = e.world();
        let trace = (0..cfg.servers)
            .map(|s| ((1..=w.life(s)).map(|l| w.tape(s, l).to_vec()).collect(), w.journal(s).bytes().to_vec()))
            .collect();
        (o, trace)
    }

    fn check(trace: &Trace, every: u32) -> Result<Vec<Read>, String> {
        trace
            .iter()
            .zip(0u32..)
            .map(|((tapes, journal), s)| {
                let t: Vec<&[u8]> = tapes.iter().map(Vec::as_slice).collect();
                read_server(s, every, &t, journal).map_err(|e| format!("server {s} {e}"))
            })
            .collect()
    }

    #[test]
    fn every_tape_and_journal_of_a_run_reads_whole_and_strictly() {
        let (mut lives, mut rows, mut pointers) = (0, 0, 0);
        for (cfg, readers) in [(FullConfig::BASE, false), (FullConfig::SOLO, false), (FullConfig::BASE, true)] {
            for seed in 1..=8 {
                let (_, trace) = run(cfg, seed, Some(1), readers);
                let reads = check(&trace, 1).unwrap_or_else(|e| panic!("{} seed {seed}: {e}", cfg.name));
                lives += trace.iter().map(|t| t.0.len()).sum::<usize>();
                rows += reads.iter().map(|r| r.rows).sum::<u64>();
                pointers += reads.iter().map(|r| r.pointers).sum::<u64>();
            }
        }
        // So the test cannot pass on empty traces: crashes made lives past the
        // first, and Raft's facts named rows.
        assert!(lives > 24 * 2, "{lives} lives");
        assert!(rows > 1000 && pointers > 1000, "{rows} rows, {pointers} pointers");
    }

    #[test]
    fn every_above_1_moves_no_step_but_the_line_and_its_tapes_read_too() {
        for seed in 1..=4 {
            let ((one, one_line), _) = run(FullConfig::BASE, seed, Some(1), false);
            let ((many, many_line), trace) = run(FullConfig::BASE, seed, Some(16), false);
            assert_eq!((one.events, one.hash), (many.events, many.hash), "seed {seed}");
            assert_ne!(one_line, many_line, "seed {seed}: the line folds the tapes, whose digests move");
            check(&trace, 16).unwrap_or_else(|e| panic!("seed {seed}, every 16: {e}"));
            assert!(check(&trace, 1).is_err(), "seed {seed}: read with every 1, a tape of every 16 is red");
            let ((off, _), _) = run(FullConfig::BASE, seed, None, false);
            assert_ne!(one.hash, off.hash, "seed {seed}: a tape that records nothing moves the hash");
        }
    }

    /// The first event of `kind` on a tape: its offset and its length.
    fn find(t: &[u8], want: u8) -> Option<(usize, usize)> {
        let mut r = Reader::new(&t[usize::try_from(HEADER).unwrap()..]);
        let mut at = usize::try_from(HEADER).unwrap();
        while !r.is_done() {
            let before = r.left();
            let k = r.rest()[0];
            r.tape_event().ok()?;
            let len = usize::try_from(before - r.left()).unwrap();
            if k == want {
                return Some((at, len));
            }
            at += len;
        }
        None
    }

    #[test]
    fn tape_read_is_red_on_each_kind_of_damage() {
        let (_, trace) = run(FullConfig::BASE, 1, Some(1), false);
        let first = |t: &Trace| check(t, 1).expect_err("the damage is red");
        // A byte of a tape's header changed.
        let mut t = trace.clone();
        t[0].0[0][10] ^= 1;
        assert!(first(&t).contains("does not read at byte 0"), "{}", first(&t));
        // A frame put on as two events, as with input-recorder.2 off (RP2).
        let mut t = trace.clone();
        let tp = &mut t[0].0[0];
        let (at, len) = find(tp, tape::kind::FRAME).expect("a frame");
        let Event::Frame { link, frame } = Reader::new(&tp[at..at + len]).tape_event().unwrap() else { unreachable!() };
        let mut two = Vec::new();
        tape::put_event(&mut two, &Event::Frame { link, frame: &frame[..12] });
        tape::put_event(&mut two, &Event::Frame { link, frame: &frame[12..] });
        tp.splice(at..at + len, two);
        assert!(first(&t).contains("NotOneFrame"), "{}", first(&t));
        // A Raft fact's batch put whole after its pointer, as with input-recorder.3 off (RP3).
        let mut t = trace.clone();
        let tp = &mut t[0].0[0];
        let (at, len) = find(tp, tape::kind::RAFT).expect("a Raft fact");
        let mut body = tp[at..at + len].to_vec();
        body.extend_from_slice(&[1, 2, 3]);
        let mut grown = vec![body[0]];
        let inner = &body[1..];
        let mut r = Reader::new(inner);
        let old = r.varint().unwrap();
        wire::num::put_varint(&mut grown, old + 3);
        grown.extend_from_slice(r.rest());
        tp.splice(at..at + len, grown);
        assert!(first(&t).contains("Trailing"), "{}", first(&t));
        // A digest taken away.
        let mut t = trace.clone();
        let tp = &mut t[0].0[0];
        let (at, len) = find(tp, tape::kind::DIGEST).expect("a digest");
        tp.drain(at..at + len);
        assert!(first(&t).contains("before the digest owed"), "{}", first(&t));
        // A journal row of another group put where a pointer names it.
        let mut t = trace.clone();
        let j = &mut t[0].1;
        let mut r = Reader::new(j);
        r.journal_segment().unwrap();
        // A life that saved nothing has a segment of its head alone.
        while r.rest()[0] == wire::file::MAGIC[0] {
            r.journal_segment().unwrap();
        }
        let head = j.len() - usize::try_from(r.left()).unwrap();
        let row = r.journal_row().unwrap();
        let mut other = Vec::new();
        let g = Group { resource: row.group.resource, group: row.group.group ^ 1 };
        put_row(&mut other, &Row { group: g, ..row });
        let len = 40 + row.body.len();
        j.splice(head..head + len, other);
        let e = first(&t);
        assert!(e.contains("another group") || e.contains("of group"), "{e}");
        // A tape with a life too many for the journal's segments.
        let mut t = trace.clone();
        let extra = t[0].0[0].clone();
        t[0].0.push(extra);
        assert!(first(&t).contains("life"), "{}", first(&t));
        // A journal with a segment more than the lives: the text still names a life.
        let mut t = trace.clone();
        let lives = u64::try_from(t[0].0.len()).unwrap();
        let header = Header { epoch: lives + 1, member: crate::full::member_id(0) };
        put_segment(&mut t[0].1, &Segment { header, first: 1, reserve: false });
        let e = first(&t);
        assert!(e.contains(&format!("server 0 life {lives}: the journal holds more segments")), "{e}");
    }

    /// Each row of a server's journal, in chain order: its group and the life of its segment.
    fn rows_of(journal: &[u8]) -> Vec<(Group, u64)> {
        let mut r = Reader::new(journal);
        let mut out = Vec::new();
        for life in 1.. {
            if r.is_done() {
                break;
            }
            r.journal_segment().unwrap();
            while r.rest().first().is_some_and(|&b| b != wire::file::MAGIC[0]) {
                out.push((r.journal_row().unwrap().group, life));
            }
        }
        out
    }

    /// Rewrites the first Raft fact of a server's first tape that names rows, as `change` says:
    /// it gives the fact's group and pointer anew from the journal's rows. None when the tape
    /// holds no such fact.
    fn repoint(
        trace: &Trace,
        s: usize,
        change: impl Fn(Group, &[(Group, u64)]) -> (Group, tape::Pointer),
    ) -> Option<Trace> {
        let mut t = trace.clone();
        let rows = rows_of(&t[s].1);
        let tp = &mut t[s].0[0];
        let mut at = usize::try_from(HEADER).unwrap();
        while at < tp.len() {
            let mut r = Reader::new(&tp[at..]);
            let before = r.left();
            let ev = r.tape_event().unwrap();
            let len = usize::try_from(before - r.left()).unwrap();
            if let Event::Raft { group, fact, index, term, target, entries, no_batch } = ev {
                if entries.count > 0 {
                    let (group, entries) = change(group, &rows);
                    let mut one = Vec::new();
                    tape::put_event(&mut one, &Event::Raft { group, fact, index, term, target, entries, no_batch });
                    tp.splice(at..at + len, one);
                    return Some(t);
                }
            }
            at += len;
        }
        None
    }

    /// A trace with a server whose second life wrote rows and whose first tape holds a Raft
    /// fact that names rows, and that server.
    fn two_lives() -> (Trace, usize) {
        for seed in 1..=64 {
            let (_, trace) = run(FullConfig::BASE, seed, Some(1), false);
            for s in 0..trace.len() {
                let late = rows_of(&trace[s].1).iter().any(|r| r.1 > 1);
                if late && repoint(&trace, s, |g, _| (g, tape::Pointer { first: 1, count: 1 })).is_some() {
                    return (trace, s);
                }
            }
        }
        panic!("no seed of the first 64 gives a server a second life that wrote rows");
    }

    #[test]
    fn a_pointer_that_names_a_row_it_may_not_is_red_by_name() {
        let (trace, s) = two_lives();
        let first = |t: &Trace| check(t, 1).expect_err("the pointer is red");
        // A row first written in a later life than the tape's.
        let t = repoint(&trace, s, |_, rows| {
            let k = rows.iter().rposition(|r| r.1 > 1).unwrap();
            (rows[k].0, tape::Pointer { first: u64::try_from(k).unwrap() + 1, count: 1 })
        })
        .unwrap();
        let e = first(&t);
        assert!(e.contains(&format!("server {s} life 1: ")) && e.contains("first written in life"), "{e}");
        // A row of another group than the fact's.
        let t = repoint(&trace, s, |g, rows| {
            let k = rows.iter().position(|r| r.0 != g).unwrap();
            (g, tape::Pointer { first: u64::try_from(k).unwrap() + 1, count: 1 })
        })
        .unwrap();
        let e = first(&t);
        assert!(e.contains("of another resource or number"), "{e}");
        // A row the journal does not hold.
        let t = repoint(&trace, s, |g, rows| {
            (g, tape::Pointer { first: u64::try_from(rows.len()).unwrap() + 1, count: 1 })
        })
        .unwrap();
        let e = first(&t);
        assert!(e.contains("which the journal does not hold"), "{e}");
    }
}
