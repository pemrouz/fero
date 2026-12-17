//! Replay of a tape (spec/RECORDER.md 2.7, as built at R5): a fresh Node
//! fed one server's tapes, its effects compared with the ones recorded.
//!
//! It is one function on bytes, so the runner calls it through WASM on the
//! tapes and the journal it read (`full_replay`), and a test calls it
//! natively on the world's own. For each life of the server, in order:
//! 1. a fresh Node, made as the world makes it in that life
//!    ([`crate::full::life_seed_of`], [`crate::full::members`]), and a fresh
//!    tape with the recorded tape's header and the run's `every`;
//! 2. each input event becomes the `NodeIn` it was, a fact's batches read
//!    from the journal by their pointer, and Node steps on it, with the rule
//!    the run switched off switched off again;
//! 3. after each step the bytes the replay's tape gained must be the
//!    recorded tape's next bytes: the input's event (its record), then, each
//!    `every` inputs, the digest (its effects). The first difference stops
//!    the replay and is named.
//!
//! A panic is not caught here: the crate has no `std`. Before each step the
//! replay writes where it is into four words its caller owns ([`At`]), as
//! the tape is the caller's, so after a native unwind or a WASM trap the
//! caller names the input that faulted.
//!
//! Since R9 (spec/RECORDER.md 2.8, as built at R9) a replay of one life
//! can also give its line view ([`replay_lines`]): for each line call, what
//! Node gave the main thread, so the runner can run a method call's handler
//! again on what the replayed kernel hands up.
//!
//! Since R7 (spec/RECORDER.md 2.10, as built at R7) it can give its sent
//! view instead ([`replay_sent`]): for each input, the frames Node handed
//! out and the batches it proposed, the effects a trace never stores, so
//! the viewer can follow a write through its seal, its `ANSWER` and its
//! `DELTA`s.
//!
//! Since H4c (spec/SHELL.md 5.1, as built at H4c), under `Inside` (the
//! configuration's `inside`), each life's Node drives its own Raft, its
//! first chain number its journal segment's; a life reads the journal as
//! that life's view (the segments of its life and those before, each ended
//! by the next one's first chain number, a crash's loss), and the disk's
//! answers on the tape (a durable mark, a boot piece, a read-back) become
//! Node's inputs again with their rows from that view. The sent view then
//! also holds what the copies did, the Raft facts a tape holds under
//! `Outside`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use alloc::collections::{BTreeMap, BTreeSet};
use kernel::flow::Dials;
use kernel::{Consensus, Entry, Fact, LineCall, LogRead, Node, NodeIn, NodeOpts, NodeOut, RowBody, Tape};
use wire::file::MAGIC;
use wire::tape::{self, fact, kind, Event, Pointer};
use wire::Reader;

use crate::full::{inside_dials, life_seed_of, member_id, members, ELECTION_MS, FRESH_MS, PROJECT, SESSION_MS};
use crate::full_journal::node_row;
use crate::num::{ix64, len64};

/// What a replay makes each life's Node with: the run's settings, as a
/// trace's `run.txt` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// The cluster's size: the configuration's servers.
    pub servers: u32,
    /// The run's seed.
    pub seed: u64,
    /// The server whose tapes these are.
    pub server: u32,
    /// The tapes' digest spacing.
    pub every: u32,
    /// `flow`'s dials: the configuration's (`FullConfig::dials`), with the
    /// ring cap a run set, if any.
    pub dials: Dials,
    /// The rule the run switched off in the Rust half, if any.
    pub plant: Option<&'static str>,
    /// Whether the run's Nodes drive their own Raft, `Consensus::Inside`
    /// (spec/SHELL.md 5.1, as built at H4c): the configuration's. Each
    /// life's Node is then made with the world's dials, its first chain
    /// number its journal segment's.
    pub inside: bool,
}

/// Where a replay is, written before each step: the life, the input
/// (counted from 1, as a digest counts them), the event (counted from 0
/// after the header) and its kind. The caller owns it, so a panic leaves
/// it readable.
pub type At = [u64; 4];

/// One life's view of the journal's rows, by chain number: `rows[c - 1]`,
/// each a whole row's bytes, its head and its body.
type Rows<'j> = Vec<&'j [u8]>;

/// The journal's segments, one a life, in order: each its life, its first
/// chain number and its rows' bytes.
type Segs<'j> = Vec<(u64, u64, Rows<'j>)>;

/// Replays one server's tapes, life `first` first (1 for a whole trace),
/// against its stand-in journal. Gives the inputs replayed when every life
/// replays the same.
///
/// # Errors
/// The first difference, in words, naming the life: `differs at input <n>
/// (event <e>, kind <k>): its record`, `: its effects`, or `: no digest
/// after it on the tape, and the replay went on`; or what does not read.
///
/// # Panics
/// Where Node panics: a fault. `at` then says where.
pub fn replay_server(o: &Opts, first: u32, tapes: &[&[u8]], journal: &[u8], at: &mut At) -> Result<u64, String> {
    assert!(o.every > 0 && first > 0, "replay: every is 1 or more, and lives count from 1");
    let segs = read_segments(journal)?;
    let mut inputs = 0;
    for (life, t) in (first..).zip(tapes) {
        let rows = rows_of(&segs, life).map_err(|e| format!("life {life}: {e}"))?;
        inputs += replay_life(o, life, t, (&rows.0, rows.1), at, None).map_err(|e| format!("life {life}: {e}"))?;
    }
    Ok(inputs)
}

/// Replays one life's tape, life `life`, as [`replay_server`] does, and
/// puts its line view into `view`: for each line call, in the tape's order,
/// a `u8` the event's kind, a `u32` the input's number in the life (from 1,
/// as a digest counts them), a `u64` what the call gave (`NodeOut::line`),
/// and for a take or a read that many bytes of its buffer, what Node put
/// there. Gives the inputs replayed when the life replays the same.
///
/// # Errors
/// As [`replay_server`]'s, for this life.
///
/// # Panics
/// Where Node panics: a fault. `at` then says where.
pub fn replay_lines(
    o: &Opts,
    life: u32,
    tape: &[u8],
    journal: &[u8],
    at: &mut At,
    view: &mut Vec<u8>,
) -> Result<u64, String> {
    assert!(o.every > 0 && life > 0, "replay: every is 1 or more, and lives count from 1");
    let rows = rows_of(&read_segments(journal)?, life).map_err(|e| format!("life {life}: {e}"))?;
    view.clear();
    replay_life(o, life, tape, (&rows.0, rows.1), at, Some(View::Lines(view))).map_err(|e| format!("life {life}: {e}"))
}

/// A sent view's record of a frame: `u8` 1, the input's `u32` number, the
/// link `u32`, then the frame's `u32` length and its bytes.
pub const SENT_FRAME: u8 = 1;

/// A sent view's record of a batch proposed: `u8` 2, the input's `u32`
/// number, the resource id's 16 bytes, the group `u16`, then the batch's
/// `u32` length and its bytes.
pub const SENT_BATCH: u8 = 2;

/// A sent view's record, under `Inside`, of a leader's own entry: `u8` 3,
/// the input's `u32` number, the resource id's 16 bytes, the group `u16`,
/// the index `u64`. `Outside`'s fact `Appended`.
pub const SENT_APPENDED: u8 = 3;

/// A sent view's record, under `Inside`, of a copy's commit index risen:
/// laid out as [`SENT_APPENDED`], the index the new commit index.
/// `Outside`'s fact `Committed`.
pub const SENT_COMMITTED: u8 = 4;

/// A sent view's record, under `Inside`, of an entry with a batch a copy
/// applied: laid out as [`SENT_APPENDED`], then the batch's `u32` length
/// and its bytes, as the life's view of the journal holds them. `Outside`'s
/// fact `Apply`.
pub const SENT_APPLY: u8 = 5;

/// Replays one life's tape, life `life`, as [`replay_server`] does, and
/// puts its sent view into `view`: for each input, in the tape's order,
/// each frame Node handed out ([`SENT_FRAME`]), then each batch it
/// proposed to a group's Raft ([`SENT_BATCH`]). Under `Inside`, where
/// Node proposes to its own copies within the step, a batch proposed is
/// one a copy wrote as its leader's own entry, in a term this life's copy
/// led, each followed by its [`SENT_APPENDED`]; then, for each copy in
/// the order of its group, its commit index if it rose
/// ([`SENT_COMMITTED`]) and each entry with a batch it applied
/// ([`SENT_APPLY`]): the Raft facts a tape holds under `Outside`, read
/// from Node's view of its copies after the step (spec/SHELL.md 5.1, as
/// built at H4c). Numbers are little-endian. Gives the inputs replayed
/// when the life replays the same.
///
/// # Errors
/// As [`replay_server`]'s, for this life.
///
/// # Panics
/// Where Node panics: a fault. `at` then says where.
pub fn replay_sent(
    o: &Opts,
    life: u32,
    tape: &[u8],
    journal: &[u8],
    at: &mut At,
    view: &mut Vec<u8>,
) -> Result<u64, String> {
    assert!(o.every > 0 && life > 0, "replay: every is 1 or more, and lives count from 1");
    let rows = rows_of(&read_segments(journal)?, life).map_err(|e| format!("life {life}: {e}"))?;
    view.clear();
    replay_life(o, life, tape, (&rows.0, rows.1), at, Some(View::Sent(view))).map_err(|e| format!("life {life}: {e}"))
}

/// What a replay of one life puts in a view as it goes.
enum View<'v> {
    /// R9's line view ([`replay_lines`]).
    Lines(&'v mut Vec<u8>),
    /// R7's sent view ([`replay_sent`]).
    Sent(&'v mut Vec<u8>),
}

/// The journal's segments, one a life, each read strictly as rows. The
/// batches are not read: a fault seed holds a bad batch on purpose.
fn read_segments(journal: &[u8]) -> Result<Segs<'_>, String> {
    let mut r = Reader::new(journal);
    let mut segs = Vec::new();
    while !r.is_done() {
        let at = len64(journal) - r.left();
        let seg =
            r.journal_segment().map_err(|b| format!("the journal's segment at byte {at} does not read: {b:?}"))?;
        let mut rows = Vec::new();
        while r.rest().first().is_some_and(|&b| b != MAGIC[0]) {
            let at = len64(journal) - r.left();
            let rest = r.rest();
            r.journal_row().map_err(|b| format!("the journal's row at byte {at} does not read: {b:?}"))?;
            rows.push(&rest[..rest.len() - ix64(r.left())]);
        }
        segs.push((seg.header.epoch, seg.first, rows));
    }
    Ok(segs)
}

/// Life `life`'s view of the journal: the segments of its life and the
/// lives before, in order, each ending the one before it at its first
/// chain number (a crash's loss under `Inside`; spec/SHELL.md 5.1, as
/// built at H4c). Under `Outside` each segment begins one past the last.
/// Gives the view and the life's first chain number, its segment's.
fn rows_of<'j>(segs: &Segs<'j>, life: u32) -> Result<(Rows<'j>, u64), String> {
    let mut rows: Rows<'j> = Vec::new();
    let mut own = None;
    for (epoch, first, seg) in segs.iter().filter(|s| s.0 <= u64::from(life)) {
        if *first == 0 || *first > len64(&rows) + 1 {
            return Err(format!("the journal's segment of life {epoch} begins at chain {first}, past its next"));
        }
        rows.truncate(ix64(first - 1));
        rows.extend_from_slice(seg);
        if *epoch == u64::from(life) {
            own = Some(*first);
        }
    }
    let first = own.ok_or_else(|| String::from("the journal holds no segment of this life"))?;
    Ok((rows, first))
}

/// A row's batch: an entry's, empty for an entry with none; none for a row
/// of another kind.
fn batch_of(raw: &[u8]) -> Option<&[u8]> {
    Some(Reader::new(raw).journal_row().ok()?.entry()?.batch.unwrap_or_default())
}

/// The whole row at chain `c` of a life's view.
fn row_at<'j>(rows: &Rows<'j>, c: u64, n: u64) -> Result<&'j [u8], String> {
    c.checked_sub(1)
        .and_then(|k| rows.get(ix64(k)).copied())
        .ok_or_else(|| format!("input {n} names chain {c}, which the journal does not hold"))
}

/// The batches of the rows a pointer names, in order.
fn named<'j>(p: Pointer, rows: &Rows<'j>, n: u64) -> Result<Vec<&'j [u8]>, String> {
    (p.first..p.first.saturating_add(p.count))
        .map(|c| batch_of(row_at(rows, c, n)?).ok_or_else(|| format!("input {n} names chain {c}, not an entry")))
        .collect()
}

/// The term a batch's head holds (SHAPES 5.3 field 3, after the length and
/// field 2's resource and group), read without its checksum: the kernel
/// reads the bytes itself. 0 for bytes too short to hold it.
fn head_term(batch: &[u8]) -> u64 {
    batch.get(22..30).and_then(|b| b.try_into().ok()).map_or(0, u64::from_le_bytes)
}

/// A gain's or a drop's tail, one entry an index from `first`: those
/// `no_batch` names with their term and no bytes, the others the rows in
/// order, each with its batch's term.
fn tail<'j>(first: u64, batches: &[&'j [u8]], no_batch: &[u8], n: u64) -> Result<Vec<Entry<'j>>, String> {
    let own: Vec<(u64, u64)> = tape::no_batch(no_batch).collect();
    let mut out = Vec::new();
    let (mut b, mut k) = (batches.iter(), own.iter().peekable());
    for index in (first..).take(batches.len() + own.len()) {
        match k.peek() {
            Some(&&(i, term)) if i == index => {
                k.next();
                out.push(Entry { index, term, data: &[] });
            }
            _ => {
                let data =
                    b.next().ok_or_else(|| format!("input {n}: a tail whose entries with no batch do not fit"))?;
                out.push(Entry { index, term: head_term(data), data });
            }
        }
    }
    if k.next().is_some() || b.next().is_some() {
        return Err(format!("input {n}: a tail whose entries with no batch do not fit"));
    }
    Ok(out)
}

/// A server number plus one, 0 for none, as a fact's target holds it.
fn server_of(target: u64, n: u64) -> Result<Option<u32>, String> {
    target
        .checked_sub(1)
        .map(|t| u32::try_from(t).map_err(|_| format!("input {n}: a target past the servers")))
        .transpose()
}

/// One life's replay, on its view of the journal and its first chain
/// number, its line view put into `view` when given. Gives its inputs.
fn replay_life(
    o: &Opts,
    life: u32,
    t: &[u8],
    (rows, first): (&Rows<'_>, u64),
    at: &mut At,
    mut view: Option<View<'_>>,
) -> Result<u64, String> {
    let read = tape::read(t).map_err(|e| format!("the tape does not read at byte {}: {:?}", e.at, e.why))?;
    if read.torn != 0 {
        return Err(format!("the tape ends in a torn event of {} bytes", read.torn));
    }
    let (_, seed) = life_seed_of(o.seed, o.server, life);
    let cluster = members(o.servers);
    let dials = o.dials;
    // Under `Inside`, the life's first chain number is its segment's.
    let consensus = if o.inside { Consensus::Inside(inside_dials(first)) } else { Consensus::Outside };
    let opts = NodeOpts {
        project: PROJECT,
        member: member_id(o.server),
        seed,
        members: &cluster,
        dials,
        fresh_ms: FRESH_MS,
        session_ms: SESSION_MS,
        election_ms: ELECTION_MS,
        consensus,
    };
    let mut node = Node::new(&opts);
    let mut mine = Tape::new(&read.header, o.every);
    let mut out = NodeOut::default();
    // A take's or a read's buffer: it only grows, as the world's does.
    let mut room: Vec<u8> = Vec::new();
    let mut tail_buf: Vec<Entry<'_>>;
    let mut cut: Vec<(u16, u64)> = Vec::new();
    // Under `Inside`: a boot piece's rows, a read-back's entries and
    // their chain numbers, and what the sent view has seen of the copies.
    let mut boot: Vec<kernel::Row>;
    let mut back: Vec<Entry<'_>>;
    let mut chains: Vec<u64> = Vec::new();
    // A frame in its pointer form, put back whole from the life's view.
    let mut whole: Vec<u8> = Vec::new();
    let mut copies = Copies::default();
    if o.inside && matches!(view, Some(View::Sent(_))) {
        copies.index(rows);
    }
    match o.plant {
        Some(id) => rule::switch_off(id),
        None => rule::switch_all_on(),
    }
    let (mut n, mut e) = (0u64, 0u64);
    loop {
        let pos = mine.buf.len();
        let Some(rest) = t.get(pos..).filter(|r| !r.is_empty()) else { return Ok(n) };
        let mut r = Reader::new(rest);
        let ev = r.tape_event().map_err(|b| format!("event {e} does not read: {b:?}"))?;
        let span = rest.len() - ix64(r.left());
        let k = rest[0];
        if let Event::Digest { .. } = ev {
            return Err(format!("differs at input {n} (event {e}, kind {}): its effects", kind::DIGEST));
        }
        n += 1;
        let input = match ev {
            Event::Frame { link, frame } => NodeIn::Frame { link, bytes: frame },
            // Kind 1's pointer form (R12, since H4c): each batch put back
            // from the row the list names, as the life's view holds it.
            Event::Pointed { link, rows: list, frame, .. } => {
                whole.clear();
                let batch = |c: u64| row_at(rows, c, n).ok().and_then(batch_of);
                tape::put_back(frame, list, batch, &mut whole)
                    .map_err(|b| format!("input {n}: a frame's pointer form does not put back whole: {b:?}"))?;
                NodeIn::Frame { link, bytes: &whole }
            }
            Event::Tick { steady_ns, wall_ms } => NodeIn::Tick { steady_ns, wall_ms },
            Event::LinkUp { link, hello } => NodeIn::LinkUp { link, hello },
            Event::LinkDown { link } => NodeIn::LinkDown { link },
            Event::Sent { link, count } => NodeIn::Sent { link, count },
            Event::HandIn(b) => NodeIn::Line(LineCall::HandIn(b)),
            Event::Take { room: size } => NodeIn::Line(LineCall::Take(grown(&mut room, size))),
            Event::Listen { resource, on, fields } => NodeIn::Line(LineCall::Listen { resource, on, fields }),
            Event::Read { resource, room: size, form, operands } => {
                NodeIn::Line(LineCall::Read { resource, form, operands, buf: grown(&mut room, size) })
            }
            Event::Open { name, options } => NodeIn::Line(LineCall::Open { name, options }),
            Event::Close { resource } => NodeIn::Line(LineCall::Close { resource }),
            Event::Drain { room: size } => NodeIn::Line(LineCall::Drain { room: size }),
            Event::Sub { link, message } => NodeIn::Line(LineCall::Sub { link, message }),
            Event::Fresh { resource } => NodeIn::Line(LineCall::Fresh { resource }),
            Event::Raft { group, fact: code, index, term, target, entries, no_batch } => {
                let batches = named(entries, rows, n)?;
                let first = entries.first;
                let f = match code {
                    fact::APPENDED => Fact::Appended { index, term },
                    fact::COMMITTED => Fact::Committed { index },
                    fact::APPLY => {
                        let data = batches.first().copied().unwrap_or_default();
                        Fact::Apply { entry: Entry { index, term, data }, first }
                    }
                    fact::GAINED => {
                        tail_buf = tail(index, &batches, no_batch, n)?;
                        Fact::Gained { term, tail: &tail_buf, first }
                    }
                    fact::DROPPED => {
                        tail_buf = tail(index, &batches, no_batch, n)?;
                        Fact::Dropped { target: server_of(target, n)?, tail: &tail_buf, first }
                    }
                    fact::LOST => Fact::Lost,
                    fact::CUT => Fact::Cut { from: index },
                    fact::LEADER => Fact::Leader { term, leader: server_of(target, n)? },
                    fact::READ => Fact::Read { index, point: target },
                    _ => return Err(format!("input {n}: a Raft fact of code {code}")),
                };
                NodeIn::Raft { resource: group.resource, group: group.group, fact: f }
            }
            Event::LogFrom { link, sub, first, cut: c } => {
                cut.clear();
                cut.extend(tape::cut(c));
                NodeIn::Log { link, sub, read: LogRead::From { first, cut: &cut } }
            }
            Event::Past { link, sub, index, entry } => {
                let batch = named(entry, rows, n)?.first().copied().unwrap_or_default();
                NodeIn::Log { link, sub, read: LogRead::Past { index, batch, chain: entry.first } }
            }
            // Under `Inside`, the disk's answers (spec/SHELL.md 5.1, as
            // built at H4c), their rows read from the life's view.
            Event::Fsync { durable } if o.inside => NodeIn::Durable { chain: durable },
            Event::Boot { first, last, end } if o.inside => {
                boot = (first..=last)
                    .map(|c| node_row(row_at(rows, c, n)?).ok_or_else(|| format!("input {n}: chain {c} does not read")))
                    .collect::<Result<_, _>>()?;
                NodeIn::Boot { first, last, end, rows: &boot }
            }
            Event::Back { group, first, rows: list, .. } if o.inside => {
                chains.clear();
                chains.extend(tape::chains(list));
                back = chains.iter().map(|&c| entry_at(rows, c, n)).collect::<Result<_, _>>()?;
                NodeIn::Back { group, first, entries: &back, chains: &chains }
            }
            _ => return Err(format!("input {n} (event {e}) is of kind {k}, which slice 1a never writes")),
        };
        *at = [u64::from(life), n, e, u64::from(k)];
        node.step(input, &mut mine, &mut out);
        match view.as_mut() {
            Some(View::Lines(v)) => line_record(v, k, n, out.line, &room),
            Some(View::Sent(v)) => {
                sent_records(v, n, &out);
                if o.inside {
                    copies.records(v, n, &out, &node, rows);
                }
            }
            None => {}
        }
        let gained = &mine.buf[pos..];
        let said = format!("differs at input {n} (event {e}, kind {k})");
        if gained.get(..span) != rest.get(..span) {
            return Err(format!("{said}: its record"));
        }
        let effects = &gained[span..];
        if !effects.is_empty() {
            match rest.get(span..span + effects.len()) {
                Some(want) if want == effects => e += 1,
                _ if rest.len() == span => {
                    return Err(format!("{said}: no digest after it on the tape, and the replay went on"));
                }
                _ => return Err(format!("{said}: its effects")),
            }
        }
        e += 1;
    }
}

/// One record of a line view (see [`replay_lines`]), for an input of kind
/// `k`, number `n`, that gave `line`: nothing for an input not a line call.
fn line_record(view: &mut Vec<u8>, k: u8, n: u64, line: u64, room: &[u8]) {
    if !matches!(
        k,
        kind::HAND_IN | kind::TAKE | kind::LISTEN | kind::READ | kind::OPEN | kind::DRAIN | kind::SUB | kind::FRESH
    ) {
        return;
    }
    view.push(k);
    view.extend_from_slice(&u32::try_from(n).expect("a life's inputs fit 32 bits").to_le_bytes());
    view.extend_from_slice(&line.to_le_bytes());
    if matches!(k, kind::TAKE | kind::READ) {
        view.extend_from_slice(room.get(..ix64(line)).expect("a take or a read gave no more than its room"));
    }
}

/// The records of a sent view (see [`replay_sent`]) for input `n`: each
/// frame Node handed out, then each batch it proposed.
fn sent_records(view: &mut Vec<u8>, n: u64, out: &NodeOut) {
    let n = u32::try_from(n).expect("a life's inputs fit 32 bits").to_le_bytes();
    let bytes = |view: &mut Vec<u8>, b: &[u8]| {
        view.extend_from_slice(&u32::try_from(b.len()).expect("a frame or a batch fits 32 bits").to_le_bytes());
        view.extend_from_slice(b);
    };
    for (link, frame) in &out.frames {
        view.push(SENT_FRAME);
        view.extend_from_slice(&n);
        view.extend_from_slice(&link.to_le_bytes());
        bytes(view, frame);
    }
    for (resource, group, batch) in &out.proposals {
        view.push(SENT_BATCH);
        view.extend_from_slice(&n);
        view.extend_from_slice(resource);
        view.extend_from_slice(&group.to_le_bytes());
        bytes(view, batch);
    }
}

/// Under `Inside`, an entry row of a life's view as a read-back's entry.
fn entry_at<'j>(rows: &Rows<'j>, c: u64, n: u64) -> Result<Entry<'j>, String> {
    let row = Reader::new(row_at(rows, c, n)?).journal_row().map_err(|b| format!("input {n}: chain {c}: {b:?}"))?;
    let e = row.entry().ok_or_else(|| format!("input {n} names chain {c}, not an entry"))?;
    Ok(Entry { index: e.index, term: e.term, data: e.batch.unwrap_or_default() })
}

/// A copy's key: its resource id and group.
type Key = ([u8; 16], u16);

/// Under `Inside`, what a sent view has seen of a life's copies.
#[derive(Debug, Default)]
struct Copies {
    /// Each group and term a copy of the life led.
    led: BTreeSet<(Key, u64)>,
    /// Each copy's commit and applied index at the last step.
    last: BTreeMap<Key, (u64, u64)>,
    /// The last entry row of each group and index in the life's view: an
    /// entry applied is committed, so it is the one applied.
    at: BTreeMap<(Key, u64), u64>,
}

impl Copies {
    /// Indexes the life's view's entry rows.
    fn index(&mut self, rows: &Rows<'_>) {
        for (chain, raw) in (1u64..).zip(rows) {
            let Ok(row) = Reader::new(raw).journal_row() else { continue };
            if let Some(e) = row.entry() {
                self.at.insert(((row.group.resource, row.group.group), e.index), chain);
            }
        }
    }

    /// The records of input `n` past its frames: its own entries, then each
    /// copy's commit and applies.
    fn records(&mut self, view: &mut Vec<u8>, n: u64, out: &NodeOut, node: &Node, rows: &Rows<'_>) {
        let n = u32::try_from(n).expect("a life's inputs fit 32 bits").to_le_bytes();
        let head = |view: &mut Vec<u8>, kind: u8, key: &Key, index: u64| {
            view.push(kind);
            view.extend_from_slice(&n);
            view.extend_from_slice(&key.0);
            view.extend_from_slice(&key.1.to_le_bytes());
            view.extend_from_slice(&index.to_le_bytes());
        };
        let bytes = |view: &mut Vec<u8>, b: &[u8]| {
            view.extend_from_slice(&u32::try_from(b.len()).expect("a batch fits 32 bits").to_le_bytes());
            view.extend_from_slice(b);
        };
        let views: Vec<(Key, kernel::CopyView)> = node.copies().collect();
        for (key, v) in &views {
            if v.leads {
                self.led.insert((*key, v.term));
            }
        }
        for row in &out.rows {
            let RowBody::Entry { index, term, batch } = &row.body else { continue };
            let key = (row.group.resource, row.group.group);
            if batch.is_empty() || !self.led.contains(&(key, *term)) {
                continue;
            }
            view.push(SENT_BATCH);
            view.extend_from_slice(&n);
            view.extend_from_slice(&key.0);
            view.extend_from_slice(&key.1.to_le_bytes());
            bytes(view, batch);
            head(view, SENT_APPENDED, &key, *index);
        }
        for (key, v) in &views {
            let (commit, applied) = self.last.insert(*key, (v.commit, v.applied)).unwrap_or((0, 0));
            if v.commit > commit {
                head(view, SENT_COMMITTED, key, v.commit);
            }
            // A copy made again applies from its start.
            let from = if v.applied < applied { 1 } else { applied + 1 };
            for index in from..=v.applied {
                let batch = self.at.get(&(*key, index)).and_then(|&c| rows.get(ix64(c - 1))).and_then(|r| batch_of(r));
                if let Some(b) = batch.filter(|b| !b.is_empty()) {
                    head(view, SENT_APPLY, key, index);
                    bytes(view, b);
                }
            }
        }
    }
}

/// The first `n` bytes of a buffer that only grows: its old bytes stay, as
/// in the world's, for Node writes each byte it fills.
fn grown(buf: &mut Vec<u8>, n: u64) -> &mut [u8] {
    if len64(buf) < n {
        buf.resize(ix64(n), 0);
    }
    &mut buf[..ix64(n)]
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{
        replay_lines, replay_sent, replay_server, At, Opts, SENT_APPENDED, SENT_APPLY, SENT_BATCH, SENT_COMMITTED,
        SENT_FRAME,
    };
    use crate::exec::Exec;
    use crate::full::{FullConfig, FullWorld};
    use crate::full_client::{run_full_seed, Driver};
    use crate::num::ix64;

    /// `base` and `solo` under `Outside`, for the tests of its form, which
    /// go with it (spec/SHELL.md 5.1, H4c's last step).
    const OUTSIDE: FullConfig = FullConfig { inside: false, ..FullConfig::BASE };
    const OUTSIDE_SOLO: FullConfig = FullConfig { inside: false, ..FullConfig::SOLO };
    use crate::rng::mix;
    use alloc::borrow::ToOwned;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;
    use core::panic::AssertUnwindSafe;
    use kernel::flow::Dials;
    use std::panic::catch_unwind;
    use wire::file::{Header, HEADER};
    use wire::journal::{kind, put_entry, put_segment, Entry, Segment};
    use wire::tape::{put_event, put_header, Event, Group};

    /// One server's trace: its tapes, life 1 first, and its journal.
    type Server = (Vec<Vec<u8>>, Vec<u8>);

    fn world(cfg: FullConfig, readers: bool) -> (Exec<FullWorld>, Driver) {
        let mut e = Exec::new(FullWorld::new(cfg));
        let mut d = Driver::new(cfg);
        if readers {
            e.world_mut().set_ring_cap(1);
            d.set_readers(true);
        }
        (e, d)
    }

    fn trace(w: &FullWorld) -> Vec<Server> {
        (0..w.config().servers)
            .map(|s| ((1..=w.life(s)).map(|l| w.tape(s, l).to_vec()).collect(), w.journal(s).bytes().to_vec()))
            .collect()
    }

    fn opts(cfg: FullConfig, seed: u64, server: u32, readers: bool) -> Opts {
        Opts {
            servers: cfg.servers,
            seed,
            server,
            every: 1,
            dials: if readers { Dials { ring_cap: 1, ..cfg.dials() } } else { cfg.dials() },
            plant: None,
            inside: cfg.inside,
        }
    }

    fn replay(o: &Opts, first: u32, tapes: &[Vec<u8>], journal: &[u8]) -> (Result<Result<u64, String>, String>, At) {
        let mut at: At = [0; 4];
        let t: Vec<&[u8]> = tapes.iter().map(Vec::as_slice).collect();
        let r = catch_unwind(AssertUnwindSafe(|| replay_server(o, first, &t, journal, &mut at)));
        (r.map_err(|p| text(p.as_ref())), at)
    }

    fn text(p: &(dyn core::any::Any + Send)) -> String {
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default()
    }

    /// Each event's start, length and kind, after the header.
    fn spans(t: &[u8]) -> Vec<(usize, usize, u8)> {
        let mut out = Vec::new();
        let mut at = HEADER as usize;
        while at < t.len() {
            let mut r = wire::Reader::new(&t[at..]);
            let _ = r.tape_event().expect("an event");
            let len = t.len() - at - ix64(r.left());
            out.push((at, len, t[at]));
            at += len;
        }
        out
    }

    #[test]
    fn every_tape_of_twenty_seeds_replays_the_same() {
        for (cfg, readers, seeds) in
            [(FullConfig::BASE, false, 20), (FullConfig::SOLO, false, 20), (FullConfig::BASE, true, 10)]
        {
            let (mut e, mut d) = world(cfg, readers);
            for seed in 1..=seeds {
                run_full_seed(&mut e, &mut d, seed);
                let mut inputs = 0;
                for (s, (tapes, journal)) in (0..).zip(trace(e.world())) {
                    let (r, _) = replay(&opts(cfg, seed, s, readers), 1, &tapes, &journal);
                    let n = r.expect("no fault").unwrap_or_else(|w| panic!("{} seed {seed} server {s}: {w}", cfg.name));
                    inputs += n;
                }
                assert_eq!(inputs, e.world().counters.node_steps, "{} seed {seed}: every step replayed", cfg.name);
            }
        }
    }

    /// Under `Inside` (spec/SHELL.md 5.1, as built at H4c): every tape of
    /// `base`, `solo` and `crash` replays the same, its durable marks, boot
    /// pieces and read-backs read from the life's view of the journal, a
    /// crash's lost rows and all.
    #[test]
    fn inside_every_tape_replays_the_same() {
        let (mut boots, mut lost) = (0, 0);
        for cfg in [FullConfig::BASE, FullConfig::SOLO, FullConfig::CRASH] {
            let cfg = FullConfig { inside: true, ..cfg };
            let (mut e, mut d) = world(cfg, false);
            for seed in 1..=10 {
                run_full_seed(&mut e, &mut d, seed);
                let mut inputs = 0;
                for (s, (tapes, journal)) in (0..).zip(trace(e.world())) {
                    let (r, _) = replay(&opts(cfg, seed, s, false), 1, &tapes, &journal);
                    let n = r.expect("no fault").unwrap_or_else(|w| panic!("{} seed {seed} server {s}: {w}", cfg.name));
                    inputs += n;
                    boots += tapes.iter().flat_map(|t| spans(t)).filter(|x| x.2 == 6).count();
                }
                assert_eq!(inputs, e.world().counters.node_steps, "{} seed {seed}: every step replayed", cfg.name);
                lost += e.world().counters.rows_lost;
            }
        }
        assert!(boots > 0 && lost > 0, "{boots} boot pieces, {lost} rows lost");
    }

    /// The sent view under `Inside`: each batch a copy applied was one a
    /// leader wrote as its own entry, its `SENT_APPENDED` after it, and
    /// copies' commits rise; the life replays the same with it as without.
    #[test]
    fn inside_the_sent_view_holds_the_copies_facts() {
        let cfg = FullConfig { inside: true, ..FullConfig::BASE };
        let (mut e, mut d) = world(cfg, false);
        let (mut appended, mut commits, mut applies) = (0, 0, 0);
        for seed in 1..=3 {
            run_full_seed(&mut e, &mut d, seed);
            let (mut proposed, mut applied): (Vec<Vec<u8>>, Vec<Vec<u8>>) = (Vec::new(), Vec::new());
            for (s, (tapes, journal)) in (0..).zip(trace(e.world())) {
                for (life, t) in (1..).zip(&tapes) {
                    let mut at: At = [0; 4];
                    let mut view = Vec::new();
                    let o = opts(cfg, seed, s, false);
                    let n = replay_sent(&o, life, t, &journal, &mut at, &mut view)
                        .unwrap_or_else(|w| panic!("seed {seed} server {s} life {life}: {w}"));
                    let (whole, _) = replay(&o, life, core::slice::from_ref(t), &journal);
                    assert_eq!(whole, Ok(Ok(n)), "seed {seed} server {s} life {life}: the same inputs");
                    let word = |i: usize| ix64(u64::from(u32::from_le_bytes(view[i..i + 4].try_into().expect("4"))));
                    let mut i = 0;
                    let mut batch = false;
                    while i < view.len() {
                        match view[i] {
                            SENT_FRAME => i += 13 + word(i + 9),
                            SENT_BATCH => {
                                proposed.push(view[i + 27..i + 27 + word(i + 23)].to_vec());
                                batch = true;
                                i += 27 + word(i + 23);
                                continue;
                            }
                            SENT_APPENDED => {
                                assert!(batch, "an own entry's record follows its batch");
                                appended += 1;
                                i += 31;
                            }
                            SENT_COMMITTED => {
                                commits += 1;
                                i += 31;
                            }
                            SENT_APPLY => {
                                applied.push(view[i + 35..i + 35 + word(i + 31)].to_vec());
                                applies += 1;
                                i += 35 + word(i + 31);
                            }
                            k => panic!("a record of kind {k}"),
                        }
                        batch = false;
                    }
                }
            }
            for b in &applied {
                assert!(proposed.contains(b), "seed {seed}: a batch applied that no leader wrote as its own");
            }
        }
        assert!(appended > 100 && commits > 100 && applies > 100, "{appended} {commits} {applies}");
    }

    /// R9's line view (spec/RECORDER.md 2.8, as built at R9): one record a
    /// line call, in the tape's order, each with its input's number; each
    /// take's bytes read whole as items of the kinds Node gives; and the
    /// life replays the same with it as without.
    #[test]
    fn the_line_view_names_each_line_call() {
        let cfg = FullConfig::BASE;
        let (mut e, mut d) = world(cfg, false);
        let (mut calls, mut items) = (0, 0);
        // Twelve seeds, not five as under `Outside`: under `Inside` a seed
        // makes about a third of the line calls (spec/SHELL.md 5.1, as
        // built at H4c), and the bar below stays.
        for seed in 1..=12 {
            run_full_seed(&mut e, &mut d, seed);
            for (s, (tapes, journal)) in (0..).zip(trace(e.world())) {
                for (life, t) in (1..).zip(&tapes) {
                    let mut at: At = [0; 4];
                    let mut view = Vec::new();
                    let o = opts(cfg, seed, s, false);
                    let n = replay_lines(&o, life, t, &journal, &mut at, &mut view)
                        .unwrap_or_else(|w| panic!("seed {seed} server {s} life {life}: {w}"));
                    let (whole, _) = replay(&o, life, core::slice::from_ref(t), &journal);
                    assert_eq!(whole, Ok(Ok(n)), "seed {seed} server {s} life {life}: the same inputs");
                    // The tape's line calls, each with its input's number.
                    let mut want = Vec::new();
                    let mut input = 0u32;
                    for (_, _, k) in spans(t) {
                        if k == 17 {
                            continue;
                        }
                        input += 1;
                        if [8, 11, 12, 13, 14, 15, 19].contains(&k) {
                            want.push((k, input));
                        }
                    }
                    let mut got = Vec::new();
                    let mut at = 0;
                    while at < view.len() {
                        let k = view[at];
                        let n = u32::from_le_bytes(view[at + 1..at + 5].try_into().expect("four bytes"));
                        let line = u64::from_le_bytes(view[at + 5..at + 13].try_into().expect("eight bytes"));
                        at += 13;
                        if k == 11 || k == 13 {
                            let body = &view[at..at + ix64(line)];
                            at += ix64(line);
                            let mut i = 0;
                            while i < body.len() {
                                assert!([1, 2, 3, 7, 9, 10, 11, 13].contains(&body[i]), "an item of kind {}", body[i]);
                                let len = u32::from_le_bytes(body[i + 1..i + 5].try_into().expect("four bytes"));
                                i += 5 + ix64(u64::from(len));
                                items += 1;
                            }
                            assert_eq!(i, body.len(), "a take's items end at its end");
                        }
                        got.push((k, n));
                    }
                    calls += got.len();
                    assert_eq!(got, want, "seed {seed} server {s} life {life}: one record a line call");
                }
            }
        }
        assert!(calls > 1000 && items > 1000, "{calls} line calls, {items} items");
    }

    /// R7's sent view (spec/RECORDER.md 2.10, as built at R7): each record
    /// a whole frame or a batch proposed, its input's number rising within
    /// the inputs replayed; the life replays the same with it as without;
    /// and every batch a server's journal keeps is one some server's Node
    /// proposed, byte for byte.
    #[test]
    fn the_sent_view_holds_each_frame_and_each_batch_proposed() {
        let cfg = OUTSIDE;
        let (mut e, mut d) = world(cfg, false);
        let (mut frames, mut kept) = (0, 0);
        for seed in 1..=3 {
            run_full_seed(&mut e, &mut d, seed);
            let mut proposed: Vec<Vec<u8>> = Vec::new();
            let servers = trace(e.world());
            for (s, (tapes, journal)) in (0..).zip(&servers) {
                for (life, t) in (1..).zip(tapes) {
                    let mut at: At = [0; 4];
                    let mut view = Vec::new();
                    let o = opts(cfg, seed, s, false);
                    let n = replay_sent(&o, life, t, journal, &mut at, &mut view)
                        .unwrap_or_else(|w| panic!("seed {seed} server {s} life {life}: {w}"));
                    let (whole, _) = replay(&o, life, core::slice::from_ref(t), journal);
                    assert_eq!(whole, Ok(Ok(n)), "seed {seed} server {s} life {life}: the same inputs");
                    let (mut i, mut last) = (0, 0);
                    let word = |i: usize| u32::from_le_bytes(view[i..i + 4].try_into().expect("four bytes"));
                    while i < view.len() {
                        let input = word(i + 1);
                        assert!(
                            input >= last && u64::from(input) <= n,
                            "seed {seed} server {s} life {life}: input {input}"
                        );
                        last = input;
                        match view[i] {
                            SENT_FRAME => {
                                let len = ix64(u64::from(word(i + 9)));
                                let f = &view[i + 13..i + 13 + len];
                                let body = ix64(u64::from(u32::from_le_bytes(f[4..8].try_into().expect("four bytes"))));
                                assert_eq!((f[0], f.len()), (0xf5, 12 + body), "a whole frame");
                                frames += 1;
                                i += 13 + len;
                            }
                            SENT_BATCH => {
                                let len = ix64(u64::from(word(i + 23)));
                                proposed.push(view[i + 27..i + 27 + len].to_vec());
                                i += 27 + len;
                            }
                            k => panic!("a record of kind {k}"),
                        }
                    }
                }
            }
            for (s, (_, journal)) in (0..).zip(&servers) {
                let mut r = wire::Reader::new(journal);
                while !r.is_done() {
                    r.journal_segment().expect("a segment");
                    while r.rest().first().is_some_and(|&b| b != wire::file::MAGIC[0]) {
                        let row = r.journal_row().expect("a row");
                        if let Some(batch) = row.entry().and_then(|e| e.batch) {
                            assert_eq!(row.kind, kind::ENTRY);
                            assert!(
                                proposed.iter().any(|p| p == batch),
                                "seed {seed} server {s}: chain {} was proposed",
                                row.chain
                            );
                            kept += 1;
                        }
                    }
                }
            }
        }
        assert!(frames > 1000 && kept > 100, "{frames} frames, {kept} batches kept");
    }

    /// The fault seed natively (spec/RECORDER.md 2.5 and 2.7, as built at
    /// R5): a batch gone bad on server 1's disk faults its apply, the tape's
    /// last event is that input, and the replay faults there with the same
    /// text; every other server's tapes replay the same.
    #[test]
    fn the_fault_seed_replays_to_its_fault() {
        let cfg = OUTSIDE;
        let (mut e, mut d) = world(cfg, false);
        e.world_mut().set_rot(Some(1));
        let run = catch_unwind(AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, 1)));
        let said = text(run.expect_err("the seed faults").as_ref());
        assert!(said.starts_with("batch-checksum.1: entry "), "{said}");
        // The trap table names each tape as a runner reads it after a trap:
        // the step under way's room holds its record alone; every other
        // server's row names its whole tape, its last digest with it, with
        // an empty room (spec/RECORDER.md 2.5, as fixed at R5: before, each
        // row kept its last step's room, and a runner dropped that digest).
        let w = e.world();
        let mut under_way = 0;
        for s in 0..cfg.servers {
            let t = w.tape(s, w.life(s));
            let row = &w.trap_table()[ix64(u64::from(s) * 4)..ix64(u64::from(s) * 4 + 3)];
            let len = t.len() as u64;
            if row[1] == row[2] {
                assert_eq!(row[1], len, "server {s}: the whole tape, with an empty room");
            } else {
                under_way += 1;
                let sp = spans(t);
                let &(at, l, k) = sp.last().expect("an event");
                assert_eq!((row[1], len, k), (at as u64, (at + l) as u64, 18), "server {s}: the record under way");
                assert!(len <= row[2]);
            }
        }
        assert_eq!(under_way, 1, "one step under way");
        let mut faulted = 0;
        for (s, (tapes, journal)) in (0..).zip(trace(e.world())) {
            let (r, at) = replay(&opts(cfg, 1, s, false), 1, &tapes, &journal);
            match r {
                Ok(r) => assert!(r.is_ok(), "server {s}: {r:?}"),
                Err(fault) => {
                    faulted += 1;
                    assert_eq!(fault, said, "server {s} faults with the run's text");
                    let last = tapes.last().expect("a tape");
                    let sp = spans(last);
                    let &(_, _, k) = sp.last().expect("an event");
                    let inputs = sp.iter().filter(|x| x.2 != 17).count() as u64;
                    assert_eq!(k, 18, "the tape's last event is a Raft fact");
                    assert_eq!(at, [tapes.len() as u64, inputs, sp.len() as u64 - 1, 18], "at its last input");
                }
            }
        }
        assert_eq!(faulted, 1, "one server faults");
    }

    /// The fault seed's `Inside` form (spec/SHELL.md 5.1, as built at H4c):
    /// on `base` under `Inside`, the first batch a restore on server 1
    /// applies goes bad as the disk reads it; the first seed from 1 where a
    /// restore there applies one faults its apply at that boot piece, the
    /// tape's last event, and the replay faults there with the same text;
    /// every other server's tapes replay the same.
    #[test]
    fn inside_the_fault_seed_replays_to_its_fault() {
        let cfg = FullConfig { inside: true, ..FullConfig::BASE };
        let (mut e, mut d) = world(cfg, false);
        e.world_mut().set_rot(Some(1));
        let (seed, said) = (1..=20)
            .find_map(|seed| {
                let run = catch_unwind(AssertUnwindSafe(|| run_full_seed(&mut e, &mut d, seed)));
                let said = text(run.err()?.as_ref());
                Some((seed, said))
            })
            .expect("a seed of the first 20 faults");
        assert!(said.starts_with("batch-checksum.1: "), "seed {seed}: {said}");
        let mut faulted = 0;
        for (s, (tapes, journal)) in (0..).zip(trace(e.world())) {
            let (r, at) = replay(&opts(cfg, seed, s, false), 1, &tapes, &journal);
            match r {
                Ok(r) => assert!(r.is_ok(), "server {s}: {r:?}"),
                Err(fault) => {
                    faulted += 1;
                    assert_eq!((s, fault.as_str()), (1, said.as_str()), "server 1 faults with the run's text");
                    let sp = spans(tapes.last().expect("a tape"));
                    let &(_, _, k) = sp.last().expect("an event");
                    let inputs = sp.iter().filter(|x| x.2 != 17).count() as u64;
                    assert_eq!(k, 6, "the tape's last event is a boot piece");
                    assert_eq!(at, [tapes.len() as u64, inputs, sp.len() as u64 - 1, 6], "at its last input");
                }
            }
        }
        assert_eq!(faulted, 1, "one server faults");
    }

    /// The input events of a tape, by their spans, with two neighbours
    /// swapped and the digests left where they are.
    fn swapped(t: &[u8], k: usize) -> Vec<u8> {
        let sp = spans(t);
        let inputs: Vec<(usize, usize, u8)> = sp.iter().copied().filter(|x| x.2 != 17).collect();
        let (a, b) = (inputs[k], inputs[k + 1]);
        let mut out = t[..HEADER as usize].to_vec();
        for &(at, len, kind) in &sp {
            let from = if kind == 17 {
                at
            } else if at == a.0 {
                b.0
            } else if at == b.0 {
                a.0
            } else {
                at
            };
            let len = if kind == 17 {
                len
            } else if at == a.0 {
                b.1
            } else if at == b.0 {
                a.1
            } else {
                len
            };
            out.extend_from_slice(&t[from..from + len]);
        }
        out
    }

    /// RP9's native twin (spec/RECORDER.md 2.7, as built at R5): on 100
    /// tapes of `base`, two neighbouring inputs swapped; at least one replay
    /// differs.
    #[test]
    fn rp9_a_swap_of_two_neighbouring_inputs_differs() {
        let cfg = FullConfig::BASE;
        let (mut e, mut d) = world(cfg, false);
        let (mut tapes, mut differ) = (0u64, 0u64);
        let mut seed = 0;
        while tapes < 100 {
            seed += 1;
            run_full_seed(&mut e, &mut d, seed);
            for (s, (lives, journal)) in (0..).zip(trace(e.world())) {
                for (l, t) in (1u32..).zip(&lives) {
                    let n = u64::try_from(spans(t).iter().filter(|x| x.2 != 17).count()).expect("fits");
                    if tapes == 100 || n < 2 {
                        continue;
                    }
                    tapes += 1;
                    let k = ix64(mix(tapes) % (n - 1));
                    let (r, _) = replay(&opts(cfg, seed, s, false), l, &[swapped(t, k)], &journal);
                    if !matches!(r, Ok(Ok(_))) {
                        differ += 1;
                    }
                }
            }
        }
        assert!(differ >= 1, "no swap of 100 differs");
    }

    /// One life's hand-made tape: the header, then the events.
    fn tape_of(events: &[Event<'_>]) -> Vec<u8> {
        let mut t = Vec::new();
        put_header(&mut t, &Header { epoch: 1, member: crate::full::member_id(0) });
        for e in events {
            put_event(&mut t, e);
        }
        t
    }

    #[test]
    fn each_difference_is_named() {
        let cfg = OUTSIDE_SOLO;
        let (mut e, mut d) = world(cfg, false);
        run_full_seed(&mut e, &mut d, 1);
        let (tapes, journal) = trace(e.world()).remove(0);
        let o = opts(cfg, 1, 0, false);
        let t = &tapes[0];
        let sp = spans(t);
        // A digest's byte changed: its effects.
        let (at, len, _) = sp[1];
        let mut bad = t.clone();
        bad[at + len - 1] ^= 1;
        let (r, _) = replay(&o, 1, &[bad], &journal);
        let want = alloc::format!("life 1: differs at input 1 (event 0, kind {}): its effects", sp[0].2);
        assert_eq!(r, Ok(Err(want)));
        // The tape cut after an input's event: the replay went on.
        let (at, len, k) = sp[4];
        let (r, _) = replay(&o, 1, &[t[..at + len].to_vec()], &journal);
        assert_eq!(
            r,
            Ok(Err(alloc::format!(
                "life 1: differs at input 3 (event 4, kind {k}): no digest after it on the tape, and the replay went on"
            )))
        );
        // A pointer past the journal.
        let mut empty = Vec::new();
        put_segment(
            &mut empty,
            &Segment { header: Header { epoch: 1, member: crate::full::member_id(0) }, first: 1, reserve: false },
        );
        let (r, _) = replay(&o, 1, &tapes, &empty);
        let r = r.expect("no fault").expect_err("a pointer past the journal");
        assert!(r.starts_with("life 1: input "), "{r}");
        assert!(r.ends_with("which the journal does not hold"), "{r}");
        // An event that does not come back as it was: its record. A log
        // read's batch whose row is empty goes on again as no batch.
        let mut j = Vec::new();
        put_segment(
            &mut j,
            &Segment { header: Header { epoch: 1, member: crate::full::member_id(0) }, first: 1, reserve: false },
        );
        put_entry(&mut j, 1, &Group { resource: [1; 16], group: 0 }, &Entry { index: 5, term: 1, batch: None });
        let past = tape_of(&[Event::Past { link: 0, sub: 1, index: 5, entry: (1, 1).into() }]);
        let (r, _) = replay(&o, 1, &[past], &j);
        assert_eq!(r, Ok(Err("life 1: differs at input 1 (event 0, kind 21): its record".to_string())));
        // A tape that does not read: its header's checksum.
        let mut odd = tape_of(&[]);
        odd[HEADER as usize - 1] ^= 1;
        let (r, _) = replay(&o, 1, &[odd], &journal);
        assert_eq!(r, Ok(Err("life 1: the tape does not read at byte 0: HeaderCrc".to_string())));
    }
}
