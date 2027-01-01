//! The F-flow event table (client DESIGN 5.3): each row one input or a few,
//! in one state, and what flow must give. A row returns `Err` naming what
//! it found when flow gives something else, so a planted mistake can be
//! told by the rows it turns red (tests/plants.rs).
//!
//! Frames are checked byte for byte against `wire`'s golden files where a
//! golden file draws the message: `msg-delta-at` (two runs, the second's
//! time and index steps from the first), `msg-delta-one` (a partition's, a
//! step of 0), `msg-snap-whole`
//! and `msg-end` (a one-time read), `msg-end-retry`, `msg-end-backpressure`.

#![allow(dead_code)]

pub mod churn;
pub mod cut;
pub mod found;
pub mod held;
pub mod log;
pub mod model;
pub mod partition;
pub mod past;
pub mod pause;
pub mod place;
pub mod rows;
pub mod word;

use core::cell::RefCell;

use alloc::collections::BTreeMap;

use flow::{Dials, Effect, Effects, GroupNo, GroupOpts, Input, LinkId, Links, Span, Took};
pub use rule::plants::{hold, same, Table};
use wire::batch::Head;
use wire::change::{put_steps, Step};
use wire::cursor::Place;
use wire::flow::{put_sub, put_whole, LOG, ONE_READ, PARTITION, STATE, SUB_WORD, WHOLE};
use wire::frame::{DELTA, END, SNAP};
use wire::num::{put_int, put_u64, put_varint};
use wire::record::{put_mark_record, put_outcome_record, Numbers, Outcome};
use wire::value::Keys;
use wire::Version;

/// The resource every row serves.
pub const RES: [u8; 16] = [7; 16];
/// The group every row serves, and a second group of the same resource.
pub const G: GroupNo = GroupNo { res: 0, group: 1 };
pub const G2: GroupNo = GroupNo { res: 0, group: 2 };
/// Remote links, and the local link.
pub const L1: LinkId = LinkId { no: 1, local: false };
pub const L2: LinkId = LinkId { no: 2, local: false };
pub const L3: LinkId = LinkId { no: 3, local: false };
pub const L4: LinkId = LinkId { no: 4, local: false };
pub const LOCAL: LinkId = LinkId { no: 0, local: true };
/// A writer time, and the one twelve milliseconds on.
pub const T: u64 = 1_700_000_000_000;

/// A golden file's bytes: each line's hex, before its comment.
pub fn golden(name: &str) -> Vec<u8> {
    let path = format!("{}/../wire/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('=')) {
        let hex = line.split('#').next().unwrap_or("");
        out.extend(hex.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()));
    }
    out
}

/// A golden message's body, after its six bytes of head.
pub fn body(msg: &[u8]) -> &[u8] {
    &msg[6..]
}

/// The slot of a partition named by a text.
pub fn slot(key: &str) -> u16 {
    wire::slot::slot_of(key.as_bytes(), wire::slot::SLOT_MASK)
}

/// Links with groups `G` and `G2`, each of 4,096 slots, and no entry
/// applied yet ([`apply`]'s next index is 1).
pub fn links_with(dials: Dials) -> Links {
    INDEX.with_borrow_mut(BTreeMap::clear);
    new_links(dials)
}

fn new_links(dials: Dials) -> Links {
    let mut l = Links::new(dials);
    for g in [G, G2] {
        l.group(g, GroupOpts { resource: RES, slots: 4096 }).unwrap();
    }
    l
}

pub fn links() -> Links {
    links_with(Dials::default())
}

/// `Loaded` for `G`: each slot and its applied sequence.
pub fn load(l: &mut Links, slots: &[(u16, u64)]) -> Effects {
    load_in(l, G, slots)
}

/// `Loaded` for `group`.
pub fn load_in(l: &mut Links, group: GroupNo, slots: &[(u16, u64)]) -> Effects {
    let (s, q): (Vec<u16>, Vec<u64>) = slots.iter().copied().unzip();
    let mut fx = Effects::new();
    l.step(Input::Loaded { group, applied: 0, slots: &s, seqs: &q }, &mut fx);
    fx
}

/// A record of a whole-row set of partition `key` to the number `v`, at
/// slot sequence `seq`.
pub fn rec(seq: u64, key: &str, v: i64) -> Vec<u8> {
    let mut rest = vec![0u8];
    put_varint(&mut rest, seq);
    put_u64(&mut rest, 9);
    put_varint(&mut rest, seq);
    put_varint(&mut rest, seq);
    put_steps(&mut rest, &[Step::Text(key)]);
    put_steps(&mut rest, &[]);
    rest.push(5);
    put_int(&mut rest, v);
    let mut out = Vec::new();
    put_varint(&mut out, wire::num::len64(&rest));
    out.extend_from_slice(&rest);
    out
}

/// A record of a whole-row set of the partition the number `n` names, at
/// slot sequence `seq`.
pub fn rec_number(seq: u64, n: u64, v: i64) -> Vec<u8> {
    let mut rest = vec![0u8];
    put_varint(&mut rest, seq);
    put_u64(&mut rest, 9);
    put_varint(&mut rest, seq);
    put_varint(&mut rest, seq);
    put_steps(&mut rest, &[Step::Number(n)]);
    put_steps(&mut rest, &[]);
    rest.push(5);
    put_int(&mut rest, v);
    let mut out = Vec::new();
    put_varint(&mut out, wire::num::len64(&rest));
    out.extend_from_slice(&rest);
    out
}

/// An outcome with no change, a remove of nothing, on the row of partition
/// `key`, at slot sequence `seq`.
pub fn outcome(seq: u64, key: &str) -> Vec<u8> {
    let mut list = Vec::new();
    put_steps(&mut list, &[Step::Text(key)]);
    let row = wire::num::Reader::new(&list).steps().unwrap();
    let mut out = Vec::new();
    put_outcome_record(&mut out, seq, &Numbers { stream: 9, number: seq, floor: seq }, &row, Outcome::Nothing);
    out
}

/// A bare mark at slot sequence `seq` of output slot `slot`.
pub fn mark(seq: u64, slot: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let stream = (1 << 63) | (5 << 12) | 7;
    put_mark_record(&mut out, seq, &Numbers { stream, number: 300 * 256 + 255, floor: 300 * 256 + 255 }, slot);
    out
}

/// A batch of these records, written at `time`.
pub fn batch(recs: &[Vec<u8>], time: u64) -> Vec<u8> {
    let mut out = Vec::new();
    wire::batch::begin(&mut out);
    for r in recs {
        out.extend_from_slice(r);
    }
    let head = Head { resource: RES, group: 1, term: 1, base: 1, time };
    wire::batch::seal(&mut out, &head, u32::try_from(recs.len()).unwrap()).unwrap();
    out
}

/// A batch from records' bytes as they are, with their count.
pub fn batch_of(records: &[u8], count: u32, time: u64) -> Vec<u8> {
    let mut out = Vec::new();
    wire::batch::begin(&mut out);
    out.extend_from_slice(records);
    let head = Head { resource: RES, group: 1, term: 1, base: 1, time };
    wire::batch::seal(&mut out, &head, count).unwrap();
    out
}

/// A batch of one system record, as the home group's first entry holds
/// (wire SHAPES 8).
pub fn system_batch() -> Vec<u8> {
    let mut body = Vec::new();
    wire::system::put_version(&mut body, 1);
    let mut rec = Vec::new();
    wire::system::put_record(&mut rec, &body, &[]);
    batch_of(&rec, 1, T)
}

thread_local! {
    /// The index of the last entry applied, a group, to the links a row
    /// made last: each group's rising by one from entry to entry, as Node
    /// feeds every committed index.
    static INDEX: RefCell<BTreeMap<GroupNo, u64>> = const { RefCell::new(BTreeMap::new()) };
}

/// The place at the end of the entry at `index`.
pub fn entry(index: u64) -> Place {
    Place { at: Version::new(0, index).unwrap(), count: 0 }
}

/// `Applied` for `G`, at the next index.
pub fn apply(l: &mut Links, batch: &[u8]) -> Effects {
    apply_in(l, G, batch)
}

/// `Applied` for `group`, at the next index.
pub fn apply_in(l: &mut Links, group: GroupNo, batch: &[u8]) -> Effects {
    let applied = INDEX.with_borrow_mut(|ix| {
        let last = ix.entry(group).or_default();
        *last += 1;
        *last
    });
    let mut fx = Effects::new();
    l.step(Input::Applied { group, batch, applied, checked: None }, &mut fx);
    fx
}

/// What the ring's cap counts for `batch` alone, its parts aside: its
/// bytes, its slots touched and its entry.
pub fn held(batch: &[u8]) -> u64 {
    let mut l = new_links(Dials::default());
    apply_at(&mut l, batch, 1);
    l.ring(G).1
}

/// `Applied` for `G` at index `applied`, for a row that sets every index
/// by hand.
pub fn apply_at(l: &mut Links, batch: &[u8], applied: u64) -> Effects {
    let mut fx = Effects::new();
    l.step(Input::Applied { group: G, batch, applied, checked: None }, &mut fx);
    fx
}

/// A `SUB` on `link`: its bytes written, read back strictly, then stepped.
/// A whole resource's names its place `at`, the last entry it has had; a
/// partition's and the local link's, a sequence a slot, `cursor`.
pub struct SubArgs<'a> {
    pub group: GroupNo,
    pub sub: u64,
    pub resource: [u8; 16],
    pub selector: u8,
    pub mode: u8,
    pub cursor: &'a [(u16, u64)],
    pub at: Option<u64>,
    pub epoch: u32,
    pub key: Option<&'a str>,
    /// Whether it asks for the word.
    pub word: bool,
}

impl Default for SubArgs<'_> {
    fn default() -> Self {
        let (group, resource, cursor) = (G, RES, &[][..]);
        let (at, key, word) = (None, None, false);
        SubArgs { group, sub: 1, resource, selector: WHOLE, mode: STATE, cursor, at, epoch: 0, key, word }
    }
}

pub fn sub_with(l: &mut Links, link: LinkId, a: SubArgs<'_>) -> Effects {
    let cursor: Vec<(u16, Version)> = a.cursor.iter().map(|&(s, q)| (s, Version::new(a.epoch, q).unwrap())).collect();
    let key = a.key.map(|k| [Step::Text(k)]);
    let mut msg = Vec::new();
    let no = a.group.group;
    if let Some(index) = a.at {
        let at = Place { at: Version::new(a.epoch, index).unwrap(), ..entry(0) };
        put_whole(&mut msg, a.sub, &a.resource, no, at).unwrap();
    } else {
        let key = key.as_ref().map(|k| &k[..]);
        put_sub(&mut msg, a.sub, &a.resource, a.selector, a.mode, no, &cursor, key).unwrap();
    }
    if a.word {
        msg[1] |= SUB_WORD;
    }
    let s = wire::flow::sub(msg[1], body(&msg)).unwrap();
    let mut fx = Effects::new();
    l.step(Input::Sub { link, group: a.group, sub: s }, &mut fx);
    fx
}

/// A state `SUB` of the whole resource, from the entry `at` on, or from
/// nothing.
pub fn sub(l: &mut Links, link: LinkId, sub: u64, at: Option<u64>) -> Effects {
    sub_with(l, link, SubArgs { sub, at, ..SubArgs::default() })
}

/// A state `SUB` of the whole resource in `group`.
pub fn sub_in(l: &mut Links, link: LinkId, group: GroupNo, sub: u64, at: Option<u64>) -> Effects {
    sub_with(l, link, SubArgs { group, sub, at, ..SubArgs::default() })
}

/// A key other than `key` whose partition has the same slot.
pub fn twin(key: &str) -> String {
    (0..).map(|i| format!("k{i}")).find(|k| k != key && slot(k) == slot(key)).unwrap_or_default()
}

/// A log `SUB` on the local link.
pub fn log_sub(l: &mut Links, sub: u64, cursor: &[(u16, u64)]) -> Effects {
    sub_with(l, LOCAL, SubArgs { sub, mode: LOG, cursor, ..SubArgs::default() })
}

/// A `SUB` of one partition's link, `key`.
pub fn part_sub(l: &mut Links, link: LinkId, sub: u64, key: &str, cursor: &[(u16, u64)]) -> Effects {
    sub_with(l, link, SubArgs { sub, selector: PARTITION, cursor, key: Some(key), ..SubArgs::default() })
}

/// A one-time read of partition `key`.
pub fn read_one(l: &mut Links, link: LinkId, sub: u64, key: &str, cursor: &[(u16, u64)]) -> Effects {
    sub_with(l, link, SubArgs { sub, selector: ONE_READ, cursor, key: Some(key), ..SubArgs::default() })
}

pub fn step(l: &mut Links, i: Input<'_>) -> Effects {
    let mut fx = Effects::new();
    l.step(i, &mut fx);
    fx
}

pub fn seal(l: &mut Links) -> Effects {
    let mut fx = Effects::new();
    l.seal(&mut fx);
    fx
}

/// Each frame of a seal: its link, and flow's messages with the shared
/// parts in place.
pub fn frames(fx: &Effects) -> Vec<(LinkId, Vec<u8>)> {
    fx.list
        .iter()
        .filter_map(|e| match e {
            Effect::Frame { link, pieces } => {
                let mut out = Vec::new();
                fx.messages(*pieces, &mut out);
                Some((*link, out))
            }
            _ => None,
        })
        .collect()
}

/// The one frame of a seal for `link`, or `Err`.
pub fn frame_of(fx: &Effects, link: LinkId) -> Result<Vec<u8>, String> {
    let all: Vec<Vec<u8>> = frames(fx).into_iter().filter(|(l, _)| *l == link).map(|(_, b)| b).collect();
    match all.len() {
        1 => Ok(all.into_iter().next().unwrap_or_default()),
        n => Err(format!("{n} frames for link {}", link.no)),
    }
}

/// The span of the frame for `link`.
pub fn pieces_of(fx: &Effects, link: LinkId) -> Option<Span> {
    fx.list.iter().find_map(|e| match e {
        Effect::Frame { link: l, pieces } if *l == link => Some(*pieces),
        _ => None,
    })
}

/// A message a client reads, decoded. `at` is a whole resource's: its
/// runs' entries' indexes, its picture's entry, its `END`'s earliest one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    Delta {
        sub: u64,
        touched: Vec<(u16, u64)>,
        runs: Vec<(u64, Vec<u64>)>,
        at: Vec<u64>,
    },
    /// A picture's part: `piece`, the piece it begins with, `rows` its whole
    /// rows, `cut` whether it ends inside a row, and `head` its cut row
    /// last, as its key, sequence, whole length and first piece; a part
    /// that cuts with no head holds a piece alone, and the row goes on.
    Snap {
        sub: u64,
        first: bool,
        last: bool,
        place: Option<Vec<(u16, u64)>>,
        at: Option<u64>,
        rows: Vec<(Vec<u8>, u64, Vec<u8>)>,
        piece: Option<Vec<u8>>,
        cut: bool,
        head: Option<(Vec<u8>, u64, u64, Vec<u8>)>,
    },
    End {
        sub: u64,
        code: u8,
        earliest: Option<Vec<(u16, u64)>>,
        at: Option<u64>,
    },
}

/// Reads flow's messages as a client does, strictly: each message whole,
/// each `DELTA`'s runs as each record's sequence.
pub fn decode(bytes: &[u8]) -> Result<Vec<Msg>, String> {
    let mut frame = Vec::new();
    wire::frame::begin(&mut frame);
    frame.extend_from_slice(bytes);
    wire::frame::seal(&mut frame, 1, &[]).map_err(|e| format!("seal: {e:?}"))?;
    let f = wire::frame::read(&frame, wire::frame::CAP).map_err(|e| format!("frame: {e:?}"))?;
    let mut keys = Keys::new();
    let mut out = Vec::new();
    for m in f.messages() {
        match m.verb {
            DELTA => {
                let d = wire::flow::delta(m.flags, m.body, &mut keys).map_err(|e| format!("delta: {e:?}"))?;
                let touched = d.touched.map(|(s, v)| (s, v.seq())).collect();
                let at = d.runs.map(|r| r.index).filter(|_| d.whole).collect();
                let runs = d.runs.map(|r| (r.time_step, r.records().map(|x| x.seq).collect())).collect();
                out.push(Msg::Delta { sub: d.sub, touched, runs, at });
            }
            SNAP => {
                let s = wire::flow::snap(m.flags, m.body, &mut keys).map_err(|e| format!("snap: {e:?}"))?;
                let place = s.place.map(|p| p.map(|(s, v)| (s, v.seq())).collect());
                let mut rows = Vec::new();
                let mut head = None;
                for r in s.rows {
                    match r.whole {
                        Some(whole) => head = Some((r.key.bytes().to_vec(), r.version.seq(), whole, r.value.to_vec())),
                        None => rows.push((r.key.bytes().to_vec(), r.version.seq(), r.value.to_vec())),
                    }
                }
                let piece = s.piece.map(<[u8]>::to_vec);
                let (sub, first, last, cut, at) = (s.sub, s.first, s.last, s.cut, s.at.map(Version::seq));
                out.push(Msg::Snap { sub, first, last, place, at, rows, piece, cut, head });
            }
            END => {
                let e = wire::flow::end(m.flags, m.body).map_err(|e| format!("end: {e:?}"))?;
                let earliest = e.earliest.map(|p| p.map(|(s, v)| (s, v.seq())).collect());
                out.push(Msg::End { sub: e.sub, code: e.code, earliest, at: e.at.map(Version::seq) });
            }
            v => return Err(format!("verb {v:#x}")),
        }
    }
    Ok(out)
}

/// A picture's rows as a client puts them in: the parts of `sub` among
/// `msgs`, in order, each cut row joined from its pieces, strictly. A
/// piece goes on the row the part before cut, and a part that cuts is
/// followed by one that begins with a piece; a middle piece (a part of a
/// piece alone that cuts again) leaves the row short of its whole length,
/// and the last piece brings it there exactly; the joined bytes hold one
/// value. It also gives the place.
#[allow(clippy::type_complexity)]
pub fn joined(msgs: &[Msg], sub: u64) -> Result<(Vec<(Vec<u8>, u64, Vec<u8>)>, Option<Vec<(u16, u64)>>), String> {
    let mut rows = Vec::new();
    // The row being joined: its key, sequence, whole length and bytes.
    let mut open: Option<(Vec<u8>, u64, u64, Vec<u8>)> = None;
    let mut started = false;
    let mut place = None;
    for m in msgs {
        let Msg::Snap { sub: s, first, last, place: p, rows: whole, piece, cut, head, .. } = m else { continue };
        if *s != sub {
            continue;
        }
        hold(*first != started, "the first part comes first, once")?;
        hold(place.is_none(), "no part after the last")?;
        started = true;
        match (open.take(), piece) {
            (Some((key, seq, n, mut bytes)), Some(piece)) => {
                hold(!piece.is_empty(), "a piece holds a byte")?;
                bytes.extend_from_slice(piece);
                if *cut && head.is_none() {
                    hold(wire::num::len64(&bytes) < n, "a middle piece stays short of the whole")?;
                    hold(whole.is_empty(), "a middle piece is alone in its part")?;
                    open = Some((key, seq, n, bytes));
                    continue;
                }
                same("the joined row's length", wire::num::len64(&bytes), n)?;
                let mut keys = Keys::new();
                let mut r = wire::num::Reader::new(&bytes);
                r.value(&mut keys).map_err(|e| format!("joined value: {e:?}"))?;
                hold(r.is_done(), "the joined bytes hold one value")?;
                rows.push((key, seq, bytes));
            }
            (None, None) => {}
            (Some(_), None) => return Err("a cut row's next part has no piece".into()),
            (None, Some(_)) => return Err("a piece with no row cut before".into()),
        }
        rows.extend(whole.iter().cloned());
        hold(*cut == head.is_some(), "a part that cuts after rows ends in a cut row")?;
        open.clone_from(head);
        if *last {
            hold(open.is_none(), "the last part ends no row inside")?;
            place = Some(p.clone().unwrap_or_default());
        }
    }
    Ok((rows, place))
}

/// The messages of the one frame a seal gives `link`.
pub fn sealed(l: &mut Links, link: LinkId) -> Result<Vec<Msg>, String> {
    let fx = seal(l);
    decode(&frame_of(&fx, link)?)
}

/// The effects of a step, but frames, by kind.
pub fn kinds(fx: &Effects) -> Vec<&'static str> {
    fx.list
        .iter()
        .map(|e| match e {
            Effect::Frame { .. } => "frame",
            Effect::Batch { .. } => "batch",
            Effect::Ended { .. } => "ended",
            Effect::NeedPicture { .. } => "picture",
            Effect::NeedLog { .. } => "need-log",
            Effect::Past { .. } => "past",
            Effect::Close { .. } => "close",
            Effect::Fault { .. } => "fault",
        })
        .collect()
}

/// The key list's bytes of partition `key`.
pub fn key(key: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text(key)]);
    out
}

/// What the ring's cap counts for a part of partition `key` that holds
/// `records`: their bytes, the partition's step (its key's list but the
/// count before it) and the part.
pub fn part_cost(key: &str, records: &[&[u8]]) -> u64 {
    let step = wire::num::len64(&self::key(key)) - 1;
    records.iter().map(|r| wire::num::len64(r)).sum::<u64>() + step + flow::PART_COST
}

/// A value's bytes: the number `v`.
pub fn int(v: i64) -> Vec<u8> {
    let mut out = vec![5];
    put_int(&mut out, v);
    out
}

/// Walks rows into the picture of `sub` on `link`, then ends it: its link
/// has room for every row.
pub fn picture(l: &mut Links, link: LinkId, sub: u64, rows: &[(&str, u64, i64)]) -> Result<(), String> {
    let mut p = l.picture(link, sub).ok_or("no picture waits")?;
    for &(k, seq, v) in rows {
        if p.row(&key(k), Version::new(0, seq).unwrap(), &int(v)) == Took::Wait {
            return Err(format!("row {k} waited for room"));
        }
    }
    p.end();
    Ok(())
}

/// A value of `n` bytes, each `fill`: the bytes value, tag 10.
pub fn bytes_value(n: u64, fill: u8) -> Vec<u8> {
    let mut v = vec![0x0a];
    put_varint(&mut v, n);
    v.resize(v.len() + usize::try_from(n).unwrap(), fill);
    v
}
