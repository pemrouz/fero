//! The rows of question 27 (client DESIGN 2.10, "Every message under the
//! frame cap"): a picture's row larger than a part is cut across parts and
//! joins whole, no message passes 2 MiB, the dials are lowered to keep it,
//! and a batch too big for one `DELTA` faults its group.

use flow::{Cause, Dials, Effect, Links, HEAD_ROOM, MESSAGE_CAP};
use wire::flow::RETRY;
use wire::num::{len64, put_varint};
use wire::Refused;

use super::rows::Seeds;
use super::*;

/// A value of `n` bytes, each `fill`: the bytes value, tag 10.
fn bytes_value(n: u64, fill: u8) -> Vec<u8> {
    let mut v = vec![0x0a];
    put_varint(&mut v, n);
    v.resize(v.len() + usize::try_from(n).unwrap(), fill);
    v
}

/// A picture of these rows: key, sequence and value's bytes.
fn picture_of(l: &mut Links, sub: u64, rows: &[(Vec<u8>, u64, Vec<u8>)]) -> Result<(), String> {
    let mut p = l.picture(L1, sub).ok_or("no picture waits")?;
    for (k, seq, v) in rows {
        p.row(k, Version::new(0, *seq).unwrap(), v);
    }
    p.end();
    Ok(())
}

/// Every message of every frame until the link holds nothing, as the
/// network taking it all, each frame read under the frame cap; and the
/// longest message's bytes.
fn all_of(l: &mut Links) -> Result<(Vec<Msg>, u64), String> {
    all_parts(l).map(|(msgs, longest, _)| (msgs, longest))
}

/// As [`all_of`], with each message's bytes after its count, for a `SNAP`.
#[allow(clippy::type_complexity)]
fn all_parts(l: &mut Links) -> Result<(Vec<Msg>, u64, Vec<Option<u64>>), String> {
    let mut msgs = Vec::new();
    let mut after = Vec::new();
    let mut longest = 0;
    for _ in 0..10_000 {
        let fx = seal(l);
        let mut any = false;
        for e in &fx.list {
            if let Effect::Frame { link, pieces } = e {
                let mut b = Vec::new();
                fx.messages(*pieces, &mut b);
                let mut r = wire::num::Reader::new(&b);
                while !r.is_done() {
                    let m = r.message().map_err(|e| format!("message: {e:?}"))?;
                    longest = longest.max(len64(m.body) + u64::from(wire::frame::MESSAGE_HEAD));
                    after.push(if m.verb == SNAP { Some(after_count(m.flags, m.body)?) } else { None });
                }
                msgs.extend(decode(&b)?);
                let mut fx2 = Effects::new();
                l.step(Input::Sent { link: *link, bytes: fx.frame_len(*pieces) }, &mut fx2);
                any = true;
            }
        }
        if !any {
            return Ok((msgs, longest, after));
        }
    }
    Err("the link never empties".into())
}

/// A `SNAP`'s bytes after its count: its piece and its rows.
fn after_count(flags: u8, body: &[u8]) -> Result<u64, String> {
    let mut r = wire::num::Reader::new(body);
    let head = |r: &mut wire::num::Reader<'_>| -> Result<(), Refused> {
        r.varint()?;
        r.u16()?;
        if flags & wire::flow::LAST != 0 {
            r.slots(wire::cursor::Empty::Refused)?;
        }
        r.u32()?;
        Ok(())
    };
    head(&mut r).map_err(|e| format!("snap head: {e:?}"))?;
    Ok(len64(r.rest()))
}

/// Whether a part past the part cap holds one thing no cut makes smaller:
/// a piece of one byte, a cut row's head with a first piece of one byte,
/// or a whole row whose bytes are under two, so not cut.
fn alone(m: &Msg) -> bool {
    let Msg::Snap { rows, piece, head, .. } = m else { return false };
    match (&rows[..], piece, head) {
        ([], Some(p), None) => p.len() == 1,
        ([], None, Some(h)) => h.3.len() == 1,
        ([row], None, None) => row.2.len() < 2,
        _ => false,
    }
}

/// `subscribe.37`: a row larger than a part is cut. Its head and first
/// piece fill the room its part has left, a piece alone goes in each part
/// it fills, and its last piece begins the part that takes the next row;
/// joined, the client gets the rows as they were.
pub fn big_row_is_cut_across_parts() -> Result<(), String> {
    let mut l = links_with(Dials { part_cap: 40, ..Dials::default() });
    let (a, b, c) = (slot("u1"), slot("u2"), slot("u3"));
    load(&mut l, &[(a, 1), (b, 1), (c, 1)]);
    sub(&mut l, L1, 1, &[]);
    let rows = vec![(key("u1"), 1, int(1)), (key("u2"), 1, bytes_value(100, 7)), (key("u3"), 1, int(3))];
    picture_of(&mut l, 1, &rows)?;
    let got = sealed(&mut l, L1)?;
    // Each part: first, last, cut, its piece's length, its whole rows, its
    // cut row's first piece's length.
    let shape: Vec<_> = got
        .iter()
        .map(|m| match m {
            Msg::Snap { first, last, cut, piece, rows, head, .. } => {
                (*first, *last, *cut, piece.as_ref().map(Vec::len), rows.len(), head.as_ref().map(|h| (h.2, h.3.len())))
            }
            _ => (false, false, false, None, 99, None),
        })
        .collect();
    same(
        "parts",
        shape,
        vec![
            (true, false, true, None, 1, Some((102, 21))),
            (false, false, true, Some(39), 0, None),
            (false, false, true, Some(39), 0, None),
            (false, true, false, Some(3), 1, None),
        ],
    )?;
    let (joined_rows, place) = joined(&got, 1)?;
    same("rows", joined_rows, rows)?;
    same("place", place, Some(vec![(a, 1), (b, 1), (c, 1)]))
}

/// Seeded pictures of rows of many sizes, values of one byte and keys
/// near the cap among them, under part caps from 0 to 300 bytes: each
/// joins to its rows exactly, and no part holds more than its part cap of
/// bytes after its count, but a part of one thing no cut makes smaller.
pub fn cut_rows_join_whatever_the_cap() -> Result<(), String> {
    for seed in 1..=300u64 {
        let mut r = Seeds(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let part_cap = if seed <= 30 { seed - 1 } else { r.below(301) };
        let mut l = links_with(Dials { part_cap, ..Dials::default() });
        let n = 1 + r.below(8);
        let rows: Vec<(Vec<u8>, u64, Vec<u8>)> = (0..n)
            .map(|i| {
                let v = match r.below(4) {
                    0 => int(i64::try_from(i).unwrap()),
                    1 => vec![0x01],
                    _ => bytes_value(r.below(900), 1),
                };
                let long = if r.below(4) == 0 {
                    "x".repeat(usize::try_from(r.below(part_cap + 16)).unwrap())
                } else {
                    String::new()
                };
                (key(&format!("k{i}{long}")), 1 + r.below(300), v)
            })
            .collect();
        let at = format!("seed {seed}, cap {part_cap}");
        load(&mut l, &[(0, 0)]);
        sub(&mut l, L1, 1, &[]);
        picture_of(&mut l, 1, &rows)?;
        let (msgs, _, after) = all_parts(&mut l)?;
        let (got, _) = joined(&msgs, 1).map_err(|e| format!("{at}: {e}"))?;
        same(&format!("{at}: rows"), got, rows)?;
        for (m, after) in msgs.iter().zip(after) {
            if after.is_some_and(|a| a > part_cap) {
                hold(alone(m), &format!("{at}: a part of {after:?} bytes after its count: {m:?}"))?;
            }
        }
    }
    Ok(())
}

/// A row of 5 MiB, past the 4 MiB frame cap, with the dials as Node gives
/// them: no message passes 2 MiB, every frame reads under the cap, and the
/// row joins whole.
pub fn row_past_a_frame_goes_in_frames() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, &[]);
    let rows = vec![(key("u1"), 1, bytes_value(5 << 20, 3))];
    picture_of(&mut l, 1, &rows)?;
    let (msgs, longest) = all_of(&mut l)?;
    hold(longest <= MESSAGE_CAP, &format!("a message of {longest} bytes"))?;
    hold(msgs.len() >= 5, "the row goes in parts")?;
    same("rows", joined(&msgs, 1)?.0, rows)
}

/// Dials past the message cap are lowered to it: the frame budget to
/// 2 MiB, the part cap to 2 MiB less the head's room. Dials below stay.
pub fn dials_are_lowered_to_the_message_cap() -> Result<(), String> {
    let big = Dials { frame_budget: 8 << 20, part_cap: 8 << 20, ..Dials::default() };
    let l = links_with(big);
    same("lowered", (l.dials().frame_budget, l.dials().part_cap), (MESSAGE_CAP, MESSAGE_CAP - HEAD_ROOM))?;
    same("cap", MESSAGE_CAP, 2 << 20)?;
    let at = Dials { frame_budget: MESSAGE_CAP, part_cap: MESSAGE_CAP - HEAD_ROOM, ..Dials::default() };
    same("at", links_with(at).dials(), at)?;
    same("default", links().dials(), Dials::default())
}

/// A record of a whole-row set of partition `key` to a value of `n` bytes,
/// at slot sequence `seq`.
fn big_rec(seq: u64, key: &str, n: u64) -> Vec<u8> {
    let mut rest = vec![0u8];
    put_varint(&mut rest, seq);
    put_u64(&mut rest, 9);
    put_varint(&mut rest, seq);
    put_varint(&mut rest, seq);
    put_steps(&mut rest, &[Step::Text(key)]);
    put_steps(&mut rest, &[]);
    rest.extend_from_slice(&bytes_value(n, 5));
    let mut out = Vec::new();
    put_varint(&mut out, len64(&rest));
    out.extend_from_slice(&rest);
    out
}

/// Such a record of `want` bytes in all, its value grown or shrunk to fit.
fn rec_of_len(seq: u64, key: &str, want: u64) -> Vec<u8> {
    let mut n = want;
    for _ in 0..100 {
        let r = big_rec(seq, key, n);
        let have = len64(&r);
        match have.cmp(&want) {
            core::cmp::Ordering::Equal => return r,
            core::cmp::Ordering::Greater => n -= (have - want).min(n),
            core::cmp::Ordering::Less => n += want - have,
        }
    }
    panic!("no record of {want} bytes")
}

/// A batch whose records pass 2 MiB less the head's room faults its
/// group, since a run is one batch and is not cut: each subscriber ends
/// `retry`. A batch of records exactly that long is served, in one
/// `DELTA` under the message cap.
pub fn batch_past_a_message_faults_the_group() -> Result<(), String> {
    let bound = MESSAGE_CAP - HEAD_ROOM;
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    let fx = apply(&mut l, &batch(&[rec_of_len(1, "u1", bound)], T));
    same("at the bound", kinds(&fx), vec![])?;
    let (msgs, longest) = all_of(&mut l)?;
    hold(longest <= MESSAGE_CAP, &format!("a DELTA of {longest} bytes"))?;
    hold(matches!(&msgs[..], [Msg::Delta { .. }]), "one DELTA")?;
    let fx = apply(&mut l, &batch(&[rec_of_len(2, "u1", bound + 1)], T));
    same("effects", kinds(&fx), vec!["fault"])?;
    hold(
        fx.list.contains(&Effect::Fault { group: G, why: Cause::Bytes(Refused::TooBig) }),
        "the cause is the bytes, too big",
    )?;
    let (msgs, _) = all_of(&mut l)?;
    hold(matches!(&msgs[..], [Msg::End { sub: 1, code: RETRY, .. }]), "the subscriber ends retry")
}
