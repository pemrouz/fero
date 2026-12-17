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
//!
//! **Under `Inside`** (spec/SHELL.md 5.1, as built at H4c), told from the
//! bytes alone: a trace whose tapes hold a durable mark (kind 4), a boot
//! piece (kind 6) or a read-back (kind 21, form 4), or whose journal holds
//! a row that is not an entry with a batch, is read by `Inside`'s points;
//! a trace that holds both a Raft fact (kind 18) and one of those is red.
//! Points 1, 2 and 4 hold as they are, and:
//! 3. no event is of kind 2, 5, 7, 16 or 18;
//! 5. the journal reads whole and strictly as one segment a life, each
//!    first chain number at most one past the last row of the lives before
//!    (a lower one ends them there: a crash's loss), rows of kinds 1 to 3
//!    in chain order, each entry's batch, when it holds one, reading
//!    strictly and naming the row's group;
//! 6. in each life's view of the journal (the segments of its life and
//!    those before, each ended by the next one's first chain number): each
//!    durable mark names a row the view holds, the marks rising; a
//!    restore's boot pieces run from chain 1 without a gap to the piece
//!    marked last, each naming rows the view holds; each read-back names
//!    entry rows of its group, their indexes rising by one from its first;
//!    each log read names an entry row of its reader's group.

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
    if inside(tapes, journal)? {
        return read_inside(member, every, tapes, journal);
    }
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
            || matches!(e, Event::BadBatch { .. } | Event::Health { .. } | Event::Pointed { .. });
        if never {
            return Err(format!("event {n} is of a kind or form `Outside` never writes"));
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
            Event::Sub { link, message } => sub_or_end(n, link, message, &mut readers)?,
            _ => {}
        }
    }
    if owed {
        return Err(format!("the tape ends with the digest owed after input {inputs}"));
    }
    Ok(pointers)
}

/// Whether a trace is `Inside`'s, from its bytes alone (see the module's
/// note). A tape that does not read is left to the points that read it.
fn inside(tapes: &[&[u8]], journal: &[u8]) -> Result<bool, String> {
    let (mut raft, mut disk) = (false, false);
    for t in tapes {
        let Ok(read) = tape::read(t) else { continue };
        for e in read.iter() {
            match e {
                Event::Raft { .. } => raft = true,
                Event::Fsync { .. } | Event::Boot { .. } | Event::Back { .. } => disk = true,
                _ => {}
            }
        }
    }
    if raft && disk {
        return Err(String::from("the tapes hold both a Raft fact (kind 18) and the disk's answers of `Inside`"));
    }
    if raft || disk {
        return Ok(disk);
    }
    let mut r = Reader::new(journal);
    while !r.is_done() {
        if r.journal_segment().is_err() {
            return Ok(false);
        }
        while r.rest().first().is_some_and(|&b| b != MAGIC[0]) {
            let Ok(row) = r.journal_row() else { return Ok(false) };
            if row.entry().and_then(|e| e.batch).is_none() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Under `Inside`, one row as the check keeps it: its group, its kind and,
/// for an entry, its index, its term and its batch, empty for none.
#[derive(Clone, Copy, Debug)]
struct Held<'j> {
    group: Group,
    kind: u8,
    index: u64,
    term: u64,
    batch: &'j [u8],
}

/// [`read_server`] under `Inside`.
fn read_inside(member: [u8; 16], every: u32, tapes: &[&[u8]], journal: &[u8]) -> Result<Read, String> {
    let lives = len64(tapes);
    let segs = read_segments(member, lives, journal)?;
    let mut fnv = Fnv::new();
    let (mut pointers, mut rows) = (0, 0);
    let mut view: Vec<Held<'_>> = Vec::new();
    for ((life, t), (first, seg)) in (1u64..).zip(tapes).zip(segs) {
        view.truncate(ix64(first - 1));
        view.extend_from_slice(&seg);
        rows += len64(&seg);
        pointers += read_tape_inside(life, member, every, t, &view).map_err(|e| format!("life {life}: {e}"))?;
        fnv.fold(t);
    }
    fnv.fold(journal);
    Ok(Read { digest: fnv.value(), rows, pointers })
}

/// Under `Inside`, the journal's segments, one a life, read strictly: each
/// its first chain number and its rows.
fn read_segments(member: [u8; 16], lives: u64, journal: &[u8]) -> Result<Vec<(u64, Vec<Held<'_>>)>, String> {
    let mut r = Reader::new(journal);
    let mut segs: Vec<(u64, Vec<Held<'_>>)> = Vec::new();
    let mut keys = Keys::new();
    // One past the last row of the lives so far, as the next life reads them.
    let mut next = 1;
    for life in 1..=lives {
        let at = len64(journal) - r.left();
        let seg = r.journal_segment().map_err(|b| format!("life {life}: the journal's segment at byte {at}: {b:?}"))?;
        if seg.header.epoch != life || seg.header.member != member {
            return Err(format!(
                "life {life}: the journal's segment at byte {at} names life {} of another member or life",
                seg.header.epoch
            ));
        }
        if seg.first > next || seg.reserve {
            return Err(format!(
                "life {life}: the journal's segment at byte {at} starts at chain {}, past {next}, or from the reserve",
                seg.first
            ));
        }
        let mut rows = Vec::new();
        while r.rest().first().is_some_and(|&b| b != MAGIC[0]) {
            let at = len64(journal) - r.left();
            let row = r.journal_row().map_err(|b| format!("life {life}: the journal's row at byte {at}: {b:?}"))?;
            let chain = seg.first + len64(&rows);
            if row.chain != chain || !(1..=3).contains(&row.kind) {
                return Err(format!(
                    "life {life}: the journal's row at byte {at} is chain {} of kind {}, not chain {chain} of kind 1 to 3",
                    row.chain, row.kind
                ));
            }
            let entry = row.entry();
            if let Some(batch) = entry.and_then(|e| e.batch) {
                let b = wire::batch::read(batch, &mut keys)
                    .map_err(|e| format!("life {life}: chain {chain}'s batch does not read: {e:?}"))?;
                if b.head().resource != row.group.resource || b.head().group != row.group.group {
                    return Err(format!("life {life}: chain {chain}'s batch names another group than its row"));
                }
            }
            rows.push(Held {
                group: row.group,
                kind: row.kind,
                index: entry.map_or(0, |e| e.index),
                term: entry.map_or(0, |e| e.term),
                batch: entry.and_then(|e| e.batch).unwrap_or_default(),
            });
        }
        next = seg.first + len64(&rows);
        segs.push((seg.first, rows));
    }
    if !r.is_done() {
        return Err(format!("life {lives}: the journal holds more segments than the {lives} lives"));
    }
    Ok(segs)
}

/// Under `Inside`, one life's tape, read strictly against its view of the
/// journal. Gives the pointers checked: boot pieces, read-backs, log reads
/// and frames in their pointer form.
fn read_tape_inside(life: u64, member: [u8; 16], every: u32, bytes: &[u8], view: &[Held<'_>]) -> Result<u64, String> {
    let read = tape::read(bytes).map_err(|e| format!("the tape does not read at byte {}: {:?}", e.at, e.why))?;
    if read.torn != 0 {
        return Err(format!("the tape ends in a torn event of {} bytes", read.torn));
    }
    if read.header.epoch != life || read.header.member != member {
        return Err(format!("the tape's header names life {} of another member or life", read.header.epoch));
    }
    let every = u64::from(every);
    let (mut inputs, mut owed, mut pointers) = (0u64, false, 0u64);
    let mut readers: BTreeMap<(u32, u64), Group> = BTreeMap::new();
    // The last durable mark, and the chain a restore's next piece starts at.
    let (mut durable, mut boot) = (0u64, 1u64);
    let held = |chain: u64| chain.checked_sub(1).and_then(|k| view.get(ix64(k)));
    let entry = |chain: u64, group: Group| match held(chain) {
        None => Err(format!("chain {chain}, which the life's view of the journal does not hold")),
        Some(h) if h.kind != wire::journal::kind::ENTRY || h.group != group => {
            Err(format!("chain {chain}, a row of kind {} or of another group", h.kind))
        }
        Some(h) => Ok(h.index),
    };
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
        let never = matches!(e, Event::Pointer(_) | Event::Store { .. } | Event::Raft { .. })
            || matches!(e, Event::BadBatch { .. } | Event::Health { .. });
        if never {
            return Err(format!("event {n} is of a kind `Inside` never writes"));
        }
        match e {
            Event::Fsync { durable: d } => {
                if d <= durable || held(d).is_none() {
                    return Err(format!("event {n}: a durable mark {d}, not above {durable} or past the view's rows"));
                }
                durable = d;
            }
            Event::Boot { first, last, end } => {
                pointers += 1;
                if first != boot || last < first || held(last).is_none() {
                    return Err(format!(
                        "event {n}: a boot piece of chains {first} to {last}, where the restore's next is {boot}, or past the view's rows"
                    ));
                }
                boot = if end { 1 } else { last + 1 };
            }
            Event::Back { group, first, count, rows } => {
                pointers += 1;
                let mut k = 0;
                for (i, chain) in (first..).zip(tape::chains(rows)) {
                    let index = entry(chain, group).map_err(|w| format!("event {n}, a read-back: {w}"))?;
                    if index != i {
                        return Err(format!("event {n}, a read-back: chain {chain} holds index {index}, not {i}"));
                    }
                    k += 1;
                }
                if k != count {
                    return Err(format!("event {n}, a read-back of {count} entries names {k}"));
                }
            }
            Event::Past { link, sub, entry: p, .. } => {
                pointers += 1;
                let Some(group) = readers.get(&(link, sub)) else {
                    return Err(format!(
                        "event {n}: a log read for reader {sub} on link {link}, which no SUB here made"
                    ));
                };
                for chain in p.first..p.first.saturating_add(p.count) {
                    entry(chain, *group).map_err(|w| format!("event {n}, a log read: {w}"))?;
                }
            }
            Event::Pointed { rows, frame, .. } => {
                pointers += 1;
                pointed(rows, frame, view).map_err(|w| format!("event {n}, a frame in its pointer form: {w}"))?;
            }
            Event::Sub { link, message } => sub_or_end(n, link, message, &mut readers)?,
            _ => {}
        }
    }
    if owed {
        return Err(format!("the tape ends with the digest owed after input {inputs}"));
    }
    Ok(pointers)
}

/// A frame in its pointer form (R12, since H4c): put back whole from the
/// rows its list names, it reads strictly, and each row holds an entry of
/// the group, index and term of the type 1 entry it stands for, in the
/// frame's order (the `journal` monitor's check, read again).
fn pointed(rows: &[u8], frame: &[u8], view: &[Held<'_>]) -> Result<(), String> {
    let held = |chain: u64| chain.checked_sub(1).and_then(|k| view.get(ix64(k)));
    let batch =
        |c: u64| held(c).filter(|h| h.kind == wire::journal::kind::ENTRY && !h.batch.is_empty()).map(|h| h.batch);
    let mut whole = Vec::new();
    tape::put_back(frame, rows, batch, &mut whole).map_err(|b| format!("it does not put back whole: {b:?}"))?;
    let f = wire::frame::read(&whole, wire::frame::CAP).map_err(|e| format!("put back, it does not read: {e:?}"))?;
    let mut chains = tape::chains(rows);
    for m in f.messages().filter(|m| m.verb == wire::frame::APPEND) {
        let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) else {
            return Err(String::from("an APPEND that does not read"));
        };
        for e in a.entries().filter(|e| e.batch.is_some()) {
            let c = chains.next().ok_or("fewer rows than batches")?;
            let h = held(c).ok_or_else(|| format!("chain {c}, which the view does not hold"))?;
            if h.group != a.fields.head.group || h.index != e.index || h.term != e.term {
                return Err(format!(
                    "chain {c} holds index {} of term {}, not the entry {} of term {}",
                    h.index, h.term, e.index, e.term
                ));
            }
        }
    }
    Ok(())
}

/// A local subscription on a tape: a `SUB` makes a reader of its group, an
/// `END` ends it.
fn sub_or_end(n: u64, link: u32, message: &[u8], readers: &mut BTreeMap<(u32, u64), Group>) -> Result<(), String> {
    let body = message.get(ix64(u64::from(tape::MESSAGE_HEAD))..).unwrap_or_default();
    match message.first() {
        Some(&VERB_SUB) => {
            let s = wire::flow::sub(body).map_err(|e| format!("event {n}: a SUB that does not read: {e:?}"))?;
            readers.insert((link, s.sub), Group { resource: s.resource, group: s.group });
        }
        Some(&VERB_END) => {
            let end = wire::flow::end(body).map_err(|e| format!("event {n}: an END that does not read: {e:?}"))?;
            readers.remove(&(link, end.sub));
        }
        _ => return Err(format!("event {n}: a local subscription of neither SUB nor END")),
    }
    Ok(())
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

    /// `base` and `solo` under `Outside`, for the tests of its form, which
    /// go with it (spec/SHELL.md 5.1, H4c's last step).
    const OUTSIDE: FullConfig = FullConfig { inside: false, ..FullConfig::BASE };
    const OUTSIDE_SOLO: FullConfig = FullConfig { inside: false, ..FullConfig::SOLO };

    #[test]
    fn every_tape_and_journal_of_a_run_reads_whole_and_strictly() {
        let (mut lives, mut rows, mut pointers) = (0, 0, 0);
        for (cfg, readers) in [(OUTSIDE, false), (OUTSIDE_SOLO, false), (OUTSIDE, true)] {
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
        let (_, trace) = run(OUTSIDE, 1, Some(1), false);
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

    /// Under `Inside` (spec/SHELL.md 5.1, as built at H4c): every tape and
    /// journal of `base`, `solo` and `crash` reads by `Inside`'s points,
    /// boot pieces and crashes' losses among them.
    #[test]
    fn inside_every_tape_and_journal_reads_whole_and_strictly() {
        let (mut lives, mut rows, mut pointers) = (0, 0, 0);
        for cfg in [FullConfig::BASE, FullConfig::SOLO, FullConfig::CRASH] {
            let cfg = FullConfig { inside: true, ..cfg };
            for seed in 1..=8 {
                let (_, trace) = run(cfg, seed, Some(1), false);
                let reads = check(&trace, 1).unwrap_or_else(|e| panic!("{} seed {seed}: {e}", cfg.name));
                lives += trace.iter().map(|t| t.0.len()).sum::<usize>();
                rows += reads.iter().map(|r| r.rows).sum::<u64>();
                pointers += reads.iter().map(|r| r.pointers).sum::<u64>();
            }
        }
        assert!(lives > 24 * 3 && rows > 1000 && pointers > 10, "{lives} lives, {rows} rows, {pointers} pointers");
    }

    /// Under `Inside`, the check is red on a boot piece out of its run, a
    /// durable mark that falls, and a trace of both paths.
    #[test]
    fn inside_tape_read_is_red_on_each_kind_of_damage() {
        let cfg = FullConfig { inside: true, ..FullConfig::CRASH };
        let (trace, s, l) = (1..=16)
            .find_map(|seed| {
                let (_, trace) = run(cfg, seed, Some(1), false);
                let at = (0..trace.len())
                    .find_map(|s| trace[s].0.iter().position(|t| find(t, tape::kind::BOOT).is_some()).map(|l| (s, l)));
                at.map(|(s, l)| (trace, s, l))
            })
            .expect("a boot piece in the first 16 seeds of `crash` under Inside");
        let first = |t: &Trace| check(t, 1).expect_err("the damage is red");
        let swap = |t: &mut Trace, kind: u8, to: &Event<'_>| {
            let tp = &mut t[s].0[l];
            let (at, len) = find(tp, kind).expect("the event");
            let mut one = Vec::new();
            tape::put_event(&mut one, to);
            tp.splice(at..at + len, one);
        };
        // A boot piece that does not start the restore at chain 1.
        let mut t = trace.clone();
        swap(&mut t, tape::kind::BOOT, &Event::Boot { first: 2, last: 2, end: true });
        assert!(first(&t).contains("where the restore's next is 1"), "{}", first(&t));
        // A durable mark past the rows.
        let mut t = trace.clone();
        swap(&mut t, tape::kind::FSYNC, &Event::Fsync { durable: u64::MAX });
        assert!(first(&t).contains("a durable mark"), "{}", first(&t));
        // A Raft fact among the disk's answers.
        let mut t = trace.clone();
        let g = Group { resource: [0; 16], group: 0 };
        let none = tape::Pointer { first: 0, count: 0 };
        let fact = Event::Raft {
            group: g,
            fact: tape::fact::LOST,
            index: 0,
            term: 0,
            target: 0,
            entries: none,
            no_batch: &[],
        };
        swap(&mut t, tape::kind::FSYNC, &fact);
        assert!(first(&t).contains("both a Raft fact"), "{}", first(&t));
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
            let (_, trace) = run(OUTSIDE, seed, Some(1), false);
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
