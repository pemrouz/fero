//! `tape-read`, the recorder's check of a seed's trace (spec/RECORDER.md
//! 5.1): one server's tapes, a life each, and its stand-in journal, read
//! whole and strictly from their bytes alone.
//!
//! It is one function on bytes, so the runner calls it through WASM on the
//! bytes it read through `full_tape` and `full_journal`, and a test calls it
//! natively on the world's own. What it holds, by the page's numbers, as
//! read, with Raft inside Node (spec/SHELL.md 5.1):
//! 1. each tape reads whole and strictly by `wire::tape::read`, with no torn
//!    end;
//! 2. each header names its life and the server's member id;
//! 3. no event is of kind 2, 7 or 16;
//! 4. a digest (kind 17) comes right after each input whose count is a
//!    multiple of `every`, and nowhere else, holding the inputs so far;
//! 5. the journal reads whole and strictly as one segment a life, each
//!    first chain number at most one past the last row of the lives before
//!    (a lower one ends them there: a crash's loss), rows of kinds 1 to 3
//!    in chain order, each entry's batch, when it holds one, reading
//!    strictly and naming the row's group;
//! 6. in each life's view of the journal (the segments of its life and
//!    those before, each ended by the next one's first chain number): each
//!    new durable mark names a row the view holds, and none falls (the last
//!    again answers a look, spec/DISK.md 2.5); a restore's boot pieces run
//!    from chain 1 without a gap to the piece marked last, each naming rows
//!    the view holds; each read-back names entry rows of its group, their
//!    indexes rising by one from its first; each log read names an entry
//!    row of its reader's group; each frame in its pointer form (R12) puts
//!    back whole, each row it names holding the entry it stands for.
//!
//! A life has a tape for each of its kernel threads, each read alone by 1 to
//! 4 and 6. Under `group` a thread's own row numbers, on its durable marks
//! and its frames' pointer forms, count its groups' rows of the life from 1,
//! and are read through that map; and kinds 23 to 25 are Node's, which under
//! `one` it never writes.
//!
//! That a pointer names rows written before its event is the `journal`
//! monitor's, at the door: a trace holds no time for a row.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use kernel::RETELL_LINK;
use wire::file::MAGIC;
use wire::frame::{END, MESSAGE_HEAD, SUB};
use wire::tape::{self, Ends, Event, Fnv, Group, Hand};
use wire::{Keys, Reader};

use crate::full::{member_id, shared_id, Setting};
use crate::full_threads::groups_of;
use crate::num::{ix, ix64, len64};

/// What a green read counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// FNV-1a 64 over the tapes, in life order and a life's in its threads'
    /// order, then the journal.
    pub digest: u64,
    /// The journal's rows.
    pub rows: u64,
    /// The pointers checked against them.
    pub pointers: u64,
}

/// Reads one server's trace: its tapes, life 1 first and thread 0 first in
/// it, and its journal. `every` is the tapes' digest spacing (`Tape::new`),
/// `setting` how the run's servers laid their groups on kernel threads, and
/// `shared` whether they shared a root (spec/DISK.md 5.1): a restore there
/// reads other servers' logs too, its rows numbered from 1, so its pieces
/// and read-backs are held to their form, not to this server's journal.
///
/// # Errors
/// The first thing wrong, in words, naming the life it was found in, and
/// the thread when it is not thread 0.
pub fn read_server(
    server: u32,
    (every, setting, shared): (u32, Setting, bool),
    tapes: &[Vec<&[u8]>],
    journal: &[u8],
) -> Result<Read, String> {
    assert!(every > 0, "tape-read: every is 1 or more");
    let member = if shared { shared_id(server) } else { member_id(server) };
    let lives = len64(tapes);
    let segs = read_segments(member, lives, journal)?;
    let mut fnv = Fnv::new();
    let (mut pointers, mut rows) = (0, 0);
    let mut view: Vec<Held<'_>> = Vec::new();
    for ((life, threads), (first, seg)) in (1u64..).zip(tapes).zip(segs) {
        view.truncate(ix64(first - 1));
        view.extend_from_slice(&seg);
        rows += len64(&seg);
        if threads.is_empty() || (setting == Setting::One && threads.len() != 1) {
            return Err(format!("life {life}: {} threads' tapes under `{}`", threads.len(), setting.name()));
        }
        for (thread, &t) in (0u32..).zip(threads) {
            let own = (setting != Setting::One).then(|| {
                let groups = groups_of(t);
                let mine = (first..).zip(&seg).filter(|(_, h)| groups.contains(&h.group));
                mine.map(|(chain, _)| chain).collect()
            });
            let view = View { rows: &view, own, shared };
            pointers += read_tape(life, member, every, t, &view).map_err(|e| match thread {
                0 => format!("life {life}: {e}"),
                _ => format!("life {life} thread {thread}: {e}"),
            })?;
            fnv.fold(t);
        }
    }
    fnv.fold(journal);
    Ok(Read { digest: fnv.value(), rows, pointers })
}

/// One row as the check keeps it: its group, its kind and,
/// for an entry, its index, its term and its batch, empty for none.
#[derive(Clone, Copy, Debug)]
struct Held<'j> {
    group: Group,
    kind: u8,
    index: u64,
    term: u64,
    batch: &'j [u8],
}

/// A thread's view of the journal in a life: the life's rows, by chain
/// number, and under `group` the chain number of each of its own rows, from
/// 1; none when its own numbers are the chain's.
#[derive(Clone, Debug)]
struct View<'v, 'j> {
    rows: &'v [Held<'j>],
    own: Option<Vec<u64>>,
    /// Whether the restores read other servers' logs too.
    shared: bool,
}

impl<'j> View<'_, 'j> {
    /// The row of chain number `chain`.
    fn held(&self, chain: u64) -> Option<&Held<'j>> {
        chain.checked_sub(1).and_then(|k| self.rows.get(ix64(k)))
    }

    /// The thread's own row `n`.
    fn mine(&self, n: u64) -> Option<&Held<'j>> {
        let chain = match &self.own {
            None => n,
            Some(own) => *own.get(ix64(n.checked_sub(1)?))?,
        };
        self.held(chain)
    }
}

/// The journal's segments, one a life, read strictly: each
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
            let row = r.log_row().map_err(|b| format!("life {life}: the journal's row at byte {at}: {b:?}"))?;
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
            let (index, term) = match row.any_body() {
                Some(wire::rows::Body::Member { index, term, .. }) => (index, term),
                _ => entry.map_or((0, 0), |e| (e.index, e.term)),
            };
            rows.push(Held {
                group: row.group,
                kind: row.kind,
                index,
                term,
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

/// One life's tape, read strictly against its view of the
/// journal. Gives the pointers checked: boot pieces, read-backs, log reads
/// and frames in their pointer form.
fn read_tape(life: u64, member: [u8; 16], every: u32, bytes: &[u8], view: &View<'_, '_>) -> Result<u64, String> {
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
    let (mut durable, mut boot) = (0u64, BTreeMap::new());
    let entry = |chain: u64, group: Option<Group>| match view.held(chain) {
        _ if view.shared => Ok(None),
        None => Err(format!("chain {chain}, which the life's view of the journal does not hold")),
        Some(h) if h.kind != wire::journal::kind::ENTRY || group.is_some_and(|g| g != h.group) => {
            Err(format!("chain {chain}, a row of kind {} or of another group", h.kind))
        }
        Some(h) => Ok(Some(h.index)),
    };
    for (n, e) in (0u64..).zip(read.iter()) {
        if let Event::Digest { inputs: count, .. } = e {
            if !owed || count != inputs {
                return Err(format!("event {n}, a digest of {count} inputs, after {inputs} inputs"));
            }
            owed = false;
            continue;
        }
        // A seal held is no input of its own (SHAPES 10.4, kind 27).
        if let Event::Held = e {
            continue;
        }
        if owed {
            return Err(format!("event {n}: input {} came before the digest owed after input {inputs}", inputs + 1));
        }
        inputs += 1;
        owed = inputs.is_multiple_of(every);
        // A read of health is Node's (spec/SHELL.md 2.8).
        let never = matches!(e, Event::Pointer(_) | Event::BadBatch { .. } | Event::Gave { .. });
        let threads =
            matches!(e, Event::Hand(_) | Event::Called { .. } | Event::Part { .. } | Event::PartPointed { .. });
        // Who holds a table waited for or lost, and who shares the folder, is told under each setting
        // (SHAPES 10.4, kind 23, forms 15 and 29).
        let threads = threads && !matches!(e, Event::Hand(Hand::Holder { .. } | Hand::Beside { .. }));
        if never || (threads && view.own.is_none()) {
            return Err(format!("event {n} is of a kind Node never writes"));
        }
        match e {
            Event::Fsync { durable: d } => {
                if d < durable || (d > durable && view.mine(d).is_none()) {
                    return Err(format!("event {n}: a durable mark {d}, below {durable} or past the view's rows"));
                }
                durable = d;
            }
            Event::Boot { group, first, last, end } => {
                pointers += 1;
                let fits = if view.shared { last + 1 >= first } else { last >= first && view.held(last).is_some() };
                let boot = boot.entry(group).or_insert(1);
                if first != *boot || !fits {
                    return Err(format!(
                        "event {n}: a boot piece of chains {first} to {last}, where the restore's next is {boot}, or past the view's rows"
                    ));
                }
                *boot = if end == Ends::Last { 1 } else { last + 1 };
            }
            Event::Back { group, first, count, rows } => {
                pointers += 1;
                let mut k = 0;
                for (i, chain) in (first..).zip(tape::chains(rows)) {
                    let index = entry(chain, Some(group)).map_err(|w| format!("event {n}, a read-back: {w}"))?;
                    if let Some(index) = index.filter(|&index| index != i) {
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
                // Node's own read of one entry, to say a kept answer again, is of any group's.
                let reader = readers.get(&(link, sub)).copied();
                if reader.is_none() && link != RETELL_LINK {
                    return Err(format!(
                        "event {n}: a log read for reader {sub} on link {link}, which no SUB here made"
                    ));
                }
                for chain in p.first..p.first.saturating_add(p.count) {
                    entry(chain, reader).map_err(|w| format!("event {n}, a log read: {w}"))?;
                }
            }
            Event::Pointed { rows, frame, .. } => {
                pointers += 1;
                pointed(rows, frame, true, view).map_err(|w| format!("event {n}, a frame in its pointer form: {w}"))?;
            }
            Event::PartPointed { rows, part, .. } => {
                pointers += 1;
                pointed(rows, part, false, view)
                    .map_err(|w| format!("event {n}, a frame in part in its pointer form: {w}"))?;
            }
            Event::Sub { link, message } => {
                let body = message.get(ix(MESSAGE_HEAD)..).unwrap_or_default();
                sub_or_end(n, link, message.first().copied(), body, &mut readers)?;
            }
            Event::Frame { link, frame } if wire::frame::read(frame, wire::frame::CAP).is_ok() => {
                remote(link, frame, &mut readers);
            }
            Event::Part { link, part, .. } => remote(link, part, &mut readers),
            Event::LinkDown { link } => readers.retain(|&(l, _), _| l != link),
            _ => {}
        }
    }
    if owed {
        return Err(format!("the tape ends with the digest owed after input {inputs}"));
    }
    Ok(pointers)
}

/// A frame in its pointer form (R12): put back whole from the rows its list
/// names, it reads strictly, and each row holds an entry of the group, index
/// and term of the type 1 entry it stands for, in the frame's order (the
/// `journal` monitor's check, read again). A frame `entire` reads under its
/// checksum; one taken in part lacks messages its checksum covers, and is
/// held to its messages alone.
fn pointed(rows: &[u8], frame: &[u8], entire: bool, view: &View<'_, '_>) -> Result<(), String> {
    let batch =
        |c: u64| view.mine(c).filter(|h| h.kind == wire::journal::kind::ENTRY && !h.batch.is_empty()).map(|h| h.batch);
    let mut whole = Vec::new();
    tape::put_back(frame, rows, batch, &mut whole).map_err(|b| format!("it does not put back whole: {b:?}"))?;
    if entire {
        wire::frame::read(&whole, wire::frame::CAP).map_err(|e| format!("put back, it does not read: {e:?}"))?;
    }
    let mut chains = tape::chains(rows);
    for m in wire::frame::messages(&whole).filter(|m| m.verb == wire::frame::APPEND) {
        let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) else {
            return Err(String::from("an APPEND that does not read"));
        };
        for e in a.entries().filter(|e| e.data.batch().is_some()) {
            let c = chains.next().ok_or("fewer rows than batches")?;
            let h = view.mine(c).ok_or_else(|| format!("chain {c}, which the view does not hold"))?;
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
/// `END` ends it. Its message is `verb`, its flags and length, then `body`.
fn sub_or_end(
    n: u64,
    link: u32,
    verb: Option<u8>,
    body: &[u8],
    readers: &mut BTreeMap<(u32, u64), Group>,
) -> Result<(), String> {
    match verb {
        Some(SUB) => {
            let s = wire::flow::sub(0, body).map_err(|e| format!("event {n}: a SUB that does not read: {e:?}"))?;
            readers.insert((link, s.sub), Group { resource: s.resource, group: s.group });
        }
        Some(END) => {
            let end = wire::flow::end(0, body).map_err(|e| format!("event {n}: an END that does not read: {e:?}"))?;
            readers.remove(&(link, end.sub));
        }
        _ => return Err(format!("event {n}: a local subscription of neither SUB nor END")),
    }
    Ok(())
}

/// A reader over a link: each `SUB` or `END` of a frame the thread took
/// (LOG.md pick 5), whole or in part, that reads; one that does not is
/// Node's to refuse. Its link's going down ends them all.
fn remote(link: u32, frame: &[u8], readers: &mut BTreeMap<(u32, u64), Group>) {
    for m in wire::frame::messages(frame) {
        match m.verb {
            SUB => drop(
                wire::flow::sub(m.flags, m.body)
                    .map(|s| readers.insert((link, s.sub), Group { resource: s.resource, group: s.group })),
            ),
            END => drop(wire::flow::end(m.flags, m.body).map(|e| readers.remove(&(link, e.sub)))),
            _ => {}
        }
    }
}

/// `tape-read` natively: every tape and stand-in journal of a run of seeds
/// under the Rust driver reads whole and strictly, with `every` 1 and above;
/// the executive's trace does not move with `every`, while the seed line,
/// which folds the tapes, does; and the check is red on each kind of damage
/// it is there for.
#[cfg(test)]
mod tests {
    use super::{read_server, Read};
    use crate::exec::{Exec, Outcome};
    use crate::full::{FullConfig, FullWorld, Setting};
    use crate::full_client::{finish_trace, heal, seed_hash, Driver};
    use alloc::collections::BTreeMap;
    use alloc::format;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;
    use wire::file::Header;
    use wire::file::HEADER;
    use wire::journal::{put_row, put_segment, Row, Segment};
    use wire::tape::{self, Ends, Event, Group};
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
            .map(|s| {
                let tapes = w.trace(s).iter().flatten().map(|t| t.to_vec()).collect();
                (tapes, w.journal(s).bytes().to_vec())
            })
            .collect();
        (o, trace)
    }

    fn check(trace: &Trace, every: u32) -> Result<Vec<Read>, String> {
        trace
            .iter()
            .zip(0u32..)
            .map(|((tapes, journal), s)| {
                let t: Vec<Vec<&[u8]>> = tapes.iter().map(|tape| vec![&tape[..]]).collect();
                read_server(s, (every, Setting::One, false), &t, journal).map_err(|e| format!("server {s} {e}"))
            })
            .collect()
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

    /// The first event of `kind` on a tape past `skip` more: its offset and
    /// its length.
    fn find(t: &[u8], want: u8, mut skip: usize) -> Option<(usize, usize)> {
        let mut r = Reader::new(&t[usize::try_from(HEADER).unwrap()..]);
        let mut at = usize::try_from(HEADER).unwrap();
        while !r.is_done() {
            let before = r.left();
            let k = r.rest()[0];
            r.tape_event().ok()?;
            let len = usize::try_from(before - r.left()).unwrap();
            if k == want && skip == 0 {
                return Some((at, len));
            }
            skip -= usize::from(k == want);
            at += len;
        }
        None
    }

    /// The check is red on damage to a tape and to the journal, on `base`
    /// seed 1.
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
        let (at, len) = find(tp, tape::kind::FRAME, 0).expect("a frame");
        let Event::Frame { link, frame } = Reader::new(&tp[at..at + len]).tape_event().unwrap() else { unreachable!() };
        let mut two = Vec::new();
        tape::put_event(&mut two, &Event::Frame { link, frame: &frame[..12] });
        tape::put_event(&mut two, &Event::Frame { link, frame: &frame[12..] });
        tp.splice(at..at + len, two);
        assert!(first(&t).contains("NotOneFrame"), "{}", first(&t));
        // A frame in its pointer form with three bytes put on after it: it
        // does not put back whole. (`input-recorder.3`'s third site off
        // leaves a frame whole, which reads; its door-table row bites it.)
        let mut t = trace.clone();
        let (s, at, len) = (0..t.len())
            .find_map(|s| pointed(&t[s].0[0]).map(|(at, len)| (s, at, len)))
            .expect("a frame in its pointer form on a first tape");
        let tp = &mut t[s].0[0];
        let mut body = tp[at..at + len].to_vec();
        body.extend_from_slice(&[1, 2, 3]);
        let mut grown = vec![body[0]];
        let inner = &body[1..];
        let mut r = Reader::new(inner);
        let old = r.varint().unwrap();
        wire::num::put_varint(&mut grown, old + 3);
        grown.extend_from_slice(r.rest());
        tp.splice(at..at + len, grown);
        assert!(first(&t).contains("NotOneFrame"), "{}", first(&t));
        // A digest taken away.
        let mut t = trace.clone();
        let tp = &mut t[0].0[0];
        let (at, len) = find(tp, tape::kind::DIGEST, 0).expect("a digest");
        tp.drain(at..at + len);
        assert!(first(&t).contains("before the digest owed"), "{}", first(&t));
        // A journal entry row of another group than its batch's.
        let mut t = trace.clone();
        let j = &mut t[0].1;
        let mut r = Reader::new(j);
        r.journal_segment().unwrap();
        let (at, row) = loop {
            // A life that saved nothing has a segment of its head alone.
            while r.rest()[0] == wire::file::MAGIC[0] {
                r.journal_segment().unwrap();
            }
            let at = j.len() - usize::try_from(r.left()).unwrap();
            let row = r.log_row().unwrap();
            if row.entry().and_then(|e| e.batch).is_some() {
                break (at, row);
            }
        };
        let len = j.len() - usize::try_from(r.left()).unwrap() - at;
        let mut other = Vec::new();
        let g = Group { resource: row.group.resource, group: row.group.group ^ 1 };
        put_row(&mut other, &Row { group: g, ..row });
        j.splice(at..at + len, other);
        let e = first(&t);
        assert!(e.contains("names another group than its row"), "{e}");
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

    /// Every tape and journal of `base`, `solo` and `crash` reads by the
    /// points of spec/SHELL.md 5.1, boot pieces and crashes' losses among
    /// them.
    #[test]
    fn every_tape_and_journal_reads_whole_and_strictly() {
        let (mut lives, mut rows, mut pointers) = (0, 0, 0);
        for cfg in [FullConfig::BASE, FullConfig::SOLO, FullConfig::CRASH] {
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

    /// The check is red on a boot piece out of its run and a durable mark
    /// that falls.
    #[test]
    fn tape_read_is_red_on_a_boot_piece_out_of_its_run_and_a_mark_that_falls() {
        let cfg = FullConfig::CRASH;
        let (trace, s, l) = (1..=16)
            .find_map(|seed| {
                let (_, trace) = run(cfg, seed, Some(1), false);
                let both = |t: &Vec<u8>| find(t, tape::kind::BOOT, 0).and(find(t, tape::kind::FSYNC, 1)).is_some();
                let at = (0..trace.len()).find_map(|s| trace[s].0.iter().position(both).map(|l| (s, l)));
                at.map(|(s, l)| (trace, s, l))
            })
            .expect("a tape with a boot piece and two durable marks in the first 16 seeds of `crash`");
        let (boot, mark) = (tape::kind::BOOT, tape::kind::FSYNC);
        let (at, _) = find(&trace[s].0[l], boot, 0).expect("the event");
        let Ok(Event::Boot { group, .. }) = Reader::new(&trace[s].0[l][at..]).tape_event() else {
            panic!("a boot piece")
        };
        for (kind, skip, to, says) in [
            // A boot piece that does not start the restore at chain 1.
            (boot, 0, Event::Boot { group, first: 2, last: 2, end: Ends::Last }, "where the restore's next is 1"),
            // A durable mark past the rows.
            (mark, 0, Event::Fsync { durable: u64::MAX }, "a durable mark"),
            // The second mark below the first.
            (mark, 1, Event::Fsync { durable: 0 }, "a durable mark 0, below"),
        ] {
            let mut t = trace.clone();
            let (at, len) = find(&t[s].0[l], kind, skip).expect("the event");
            let mut one = Vec::new();
            tape::put_event(&mut one, &to);
            t[s].0[l].splice(at..at + len, one);
            assert!(check(&t, 1).expect_err("the damage is red").contains(says), "{says}");
        }
    }

    /// The first frame in its pointer form on a tape: its offset and its length.
    fn pointed(t: &[u8]) -> Option<(usize, usize)> {
        let mut at = usize::try_from(HEADER).unwrap();
        while at < t.len() {
            let mut r = Reader::new(&t[at..]);
            let before = r.left();
            let ev = r.tape_event().ok()?;
            let len = usize::try_from(before - r.left()).unwrap();
            if matches!(ev, Event::Pointed { .. }) {
                return Some((at, len));
            }
            at += len;
        }
        None
    }

    /// Each row of a server's journal, by its chain number: its group, its
    /// kind and the life of its segment. A later life's row takes the place
    /// of the row of its chain that a crash lost.
    fn rows_of(journal: &[u8]) -> BTreeMap<u64, (Group, u8, u64)> {
        let mut r = Reader::new(journal);
        let mut out = BTreeMap::new();
        for life in 1.. {
            if r.is_done() {
                break;
            }
            let seg = r.journal_segment().unwrap();
            out.retain(|&c, _| c < seg.first);
            while r.rest().first().is_some_and(|&b| b != wire::file::MAGIC[0]) {
                let row = r.log_row().unwrap();
                out.insert(row.chain, (row.group, row.kind, life));
            }
        }
        out
    }

    /// Rewrites the first log read of a server's first tape that names a
    /// row, its pointer given anew by `change` from the journal's rows and
    /// the row it named. None when the tape holds no such read.
    fn repoint(
        trace: &Trace,
        s: usize,
        change: impl Fn(&BTreeMap<u64, (Group, u8, u64)>, u64) -> tape::Pointer,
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
            if let Event::Past { link, sub, index, entry } = ev {
                if entry.count > 0 {
                    let entry = change(&rows, entry.first);
                    let mut one = Vec::new();
                    tape::put_event(&mut one, &Event::Past { link, sub, index, entry });
                    tp.splice(at..at + len, one);
                    return Some(t);
                }
            }
            at += len;
        }
        None
    }

    /// A trace with readers below the ring, with a server whose first tape
    /// holds a log read that names a row and whose journal holds a row of
    /// a later life past the first life's last, and that server.
    fn two_lives() -> (Trace, usize) {
        for seed in 1..=64 {
            let (_, trace) = run(FullConfig::BASE, seed, Some(1), true);
            for s in 0..trace.len() {
                let rows = rows_of(&trace[s].1);
                let last = rows.iter().filter(|r| r.1 .2 == 1).map(|r| *r.0).max().unwrap_or(0);
                let late = rows.iter().any(|r| r.1 .2 > 1 && *r.0 > last);
                if late && repoint(&trace, s, |_, c| tape::Pointer { first: c, count: 1 }).is_some() {
                    return (trace, s);
                }
            }
        }
        panic!("no seed of the first 64 gives a server a later life that wrote past its first");
    }

    /// A log read that names a row it may not is red by name: a row of a
    /// later life than the tape's, which the life's view of the journal does
    /// not hold; a row of another group; and a row the journal does not
    /// hold.
    #[test]
    fn a_pointer_that_names_a_row_it_may_not_is_red_by_name() {
        let (trace, s) = two_lives();
        let first = |t: &Trace| check(t, 1).expect_err("the pointer is red");
        // A row first written in a later life than the tape's.
        let t = repoint(&trace, s, |rows, _| {
            let c = rows.iter().filter(|r| r.1 .2 > 1).map(|r| *r.0).max().unwrap();
            tape::Pointer { first: c, count: 1 }
        })
        .unwrap();
        let e = first(&t);
        assert!(
            e.contains(&format!("server {s} life 1: "))
                && e.contains("which the life's view of the journal does not hold"),
            "{e}"
        );
        // A row of another group than the reader's.
        let t = repoint(&trace, s, |rows, was| {
            let g = rows[&was].0;
            let c = rows.iter().find(|r| r.1 .0 != g && r.1 .2 == 1).map(|r| *r.0).unwrap();
            tape::Pointer { first: c, count: 1 }
        })
        .unwrap();
        let e = first(&t);
        assert!(e.contains("or of another group"), "{e}");
        // A row the journal does not hold.
        let t =
            repoint(&trace, s, |rows, _| tape::Pointer { first: rows.keys().last().unwrap() + 1, count: 1 }).unwrap();
        let e = first(&t);
        assert!(e.contains("which the life's view of the journal does not hold"), "{e}");
    }
}
