//! The rows of a picture built across steps (client DESIGN 2.10, "A
//! picture across steps"): a picture larger than its link's queue cap, or
//! two that pass it only together, are served whole as the network takes
//! bytes; the place and the ring's position are the start's, so a batch
//! applied while a picture waits comes once, after its last part, kept for
//! it when the ring drops it; a cut row waits between its parts; and a
//! writer's budget stops a cut row between them.

use flow::{Dials, Effect, Input, Links, Took};
use wire::Version;

use super::rows::{ends_in, seqs_of, u1};
use super::*;

/// A picture's rows: each key, sequence and value's bytes.
pub type Rows = Vec<(Vec<u8>, u64, Vec<u8>)>;

/// Rows `r0`, `r1`, ... at sequence 1, each its number.
pub fn rows_of(n: i64) -> Rows {
    (0..n).map(|i| (key(&format!("r{i}")), 1, int(i))).collect()
}

/// Node's walk of pictures across steps, each round: each picture's rows
/// from where its walk stands, until one waits, the walk then paused, the
/// picture ended after its last row; then `mid`, then a seal, the network
/// taking every frame. Until every picture has gone and the link holds
/// nothing. It gives every message of `link`, in order, and the rounds.
pub fn walk_across(
    l: &mut Links,
    link: LinkId,
    pics: &[(u64, &Rows)],
    mid: &mut dyn FnMut(&mut Links, u64),
) -> Result<(Vec<Msg>, u64), String> {
    let mut next = vec![0usize; pics.len()];
    let mut msgs = Vec::new();
    for round in 1..=10_000u64 {
        for (k, &(sub, rows)) in pics.iter().enumerate() {
            let Some(mut p) = l.picture(link, sub) else { continue };
            loop {
                let Some((key, seq, value)) = rows.get(next[k]) else {
                    p.end();
                    break;
                };
                match p.row(key, Version::new(0, *seq).unwrap(), value) {
                    Took::Row => next[k] += 1,
                    Took::Wait => {
                        p.pause();
                        break;
                    }
                    Took::Gone => break,
                }
            }
        }
        mid(l, round);
        let fx = seal(l);
        let mut framed = false;
        for e in &fx.list {
            if let Effect::Frame { link: to, pieces } = e {
                if *to == link {
                    let mut b = Vec::new();
                    fx.messages(*pieces, &mut b);
                    msgs.extend(decode(&b)?);
                }
                step(l, Input::Sent { link: *to, bytes: fx.frame_len(*pieces) });
                framed = true;
            }
        }
        let walking = pics.iter().any(|&(sub, _)| l.walking(link, sub));
        if !framed && !walking && l.waiting(link) == 0 {
            return Ok((msgs, round));
        }
    }
    Err("the pictures never went".into())
}

/// A walk with nothing between its rounds.
fn none(_: &mut Links, _: u64) {}

/// `subscribe.31`: a picture larger than its link's queue cap is served
/// whole across rounds, taking rows only while its link has room: no `END`,
/// the link never past its cap, the picture counted as one that waited,
/// and a batch applied after it comes as a `DELTA` after it. Off, the
/// picture's parts take the link past its cap.
pub fn picture_past_the_cap_is_served_whole() -> Result<(), String> {
    let cap = 400;
    let mut l = links_with(Dials { queue_cap: cap, part_cap: 64, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, None);
    let rows = rows_of(100);
    let (msgs, rounds) = walk_across(&mut l, L1, &[(1, &rows)], &mut none)?;
    same("ends", ends_in(&msgs), vec![])?;
    hold(rounds > 2, &format!("the picture went in {rounds} rounds"))?;
    let (got, place) = joined(&msgs, 1)?;
    same("rows", got, rows)?;
    same("place", place, Some(vec![(a, 1)]))?;
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))?;
    same("waited", l.counts().waited, 1)?;
    apply(&mut l, &u1(2, T));
    let want = Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![2])], at: vec![1] };
    same("after", sealed(&mut l, L1)?, vec![want])
}

/// A whole resource's two pictures on one link, each under the queue cap
/// but not together: the second waits for room while the first goes, and
/// both are served whole.
pub fn two_pictures_past_the_cap_together_are_both_served() -> Result<(), String> {
    let cap = 1200;
    let mut l = links_with(Dials { queue_cap: cap, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 1)]);
    load_in(&mut l, G2, &[(b, 1)]);
    sub(&mut l, L1, 1, None);
    sub_in(&mut l, L1, G2, 2, None);
    let (one, two) = (rows_of(30), rows_of(31));
    let (msgs, _) = walk_across(&mut l, L1, &[(1, &one), (2, &two)], &mut none)?;
    same("ends", ends_in(&msgs), vec![])?;
    same("first", joined(&msgs, 1)?, (one, Some(vec![(a, 1)])))?;
    same("second", joined(&msgs, 2)?, (two, Some(vec![(b, 1)])))?;
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))?;
    same("waited", l.counts().waited, 1)
}

/// A picture that waits for room holds at most half its link's cap, so
/// copies of rows changed meanwhile, up to the other half, cut no link.
pub fn a_picture_that_waits_leaves_half_the_cap() -> Result<(), String> {
    let cap = 800;
    let mut l = links_with(Dials { queue_cap: cap, part_cap: 64, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 1)]);
    sub(&mut l, L1, 1, None);
    let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
    let waits = rows_of(200).iter().any(|(k, seq, v)| p.row(k, Version::new(0, *seq).unwrap(), v) == Took::Wait);
    hold(waits, "the picture waits for room")?;
    p.pause();
    hold(l.waiting(L1) > cap / 4, "parts are queued")?;
    hold(l.copies(L1, 1, cap / 2), "copies of half the cap are held")?;
    hold(l.walking(L1, 1), "the picture still waits")
}

/// `subscribe.3`, `subscribe.6`: batches applied while a picture waits for
/// room are not in it: its place is the start's, and each comes once, as a
/// run of a `DELTA` after its last part, in order.
pub fn writes_while_a_picture_waits_come_after_it_once() -> Result<(), String> {
    let mut l = links_with(Dials { queue_cap: 400, part_cap: 64, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, None);
    let rows = rows_of(100);
    let mut mid = |l: &mut Links, round: u64| {
        if (2..=4).contains(&round) {
            apply(l, &u1(round, T));
        }
    };
    let (msgs, _) = walk_across(&mut l, L1, &[(1, &rows)], &mut mid)?;
    let (got, place) = joined(&msgs, 1)?;
    same("rows", got, rows)?;
    same("place", place, Some(vec![(a, 1)]))?;
    let last = msgs.iter().position(|m| matches!(m, Msg::Snap { last: true, .. })).ok_or("no last part")?;
    same("runs before the last part", seqs_of(&msgs[..last], 1), Vec::<u64>::new())?;
    same("runs after it", seqs_of(&msgs[last..], 1), vec![2, 3, 4])
}

/// The ring drops the batches applied while a picture waits: each is kept
/// for the picture, counted in its link's queue, and goes after its last
/// part, once and in order, before those the ring still holds.
pub fn batches_dropped_while_a_picture_waits_are_kept_for_it() -> Result<(), String> {
    let cap = 400;
    let mut l = links_with(Dials { queue_cap: cap, part_cap: 64, ring_cap: 1, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, None);
    let rows = rows_of(100);
    let mut mid = |l: &mut Links, round: u64| {
        if (2..=4).contains(&round) {
            apply(l, &u1(round, T));
        }
    };
    let (msgs, _) = walk_across(&mut l, L1, &[(1, &rows)], &mut mid)?;
    same("ends", ends_in(&msgs), vec![])?;
    same("rows", joined(&msgs, 1)?, (rows, Some(vec![(a, 1)])))?;
    let last = msgs.iter().position(|m| matches!(m, Msg::Snap { last: true, .. })).ok_or("no last part")?;
    same("runs after the last part", seqs_of(&msgs[last..], 1), vec![2, 3, 4])?;
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))
}

/// `subscribe.37` with room: a row larger than a part waits between its
/// parts while its link has no room, and joins whole.
pub fn cut_row_waits_between_its_parts() -> Result<(), String> {
    let cap = 150;
    let mut l = links_with(Dials { queue_cap: cap, part_cap: 16, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, None);
    let rows = vec![(key("u0"), 1, int(0)), (key("u1"), 1, bytes_value(300, 7)), (key("u2"), 1, int(2))];
    let (msgs, rounds) = walk_across(&mut l, L1, &[(1, &rows)], &mut none)?;
    hold(rounds > 3, &format!("the row went in {rounds} rounds"))?;
    same("ends", ends_in(&msgs), vec![])?;
    same("rows", joined(&msgs, 1)?, (rows, Some(vec![(a, 1)])))?;
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))
}

/// A writer's budget stops a cut row between its parts, once the budget
/// is spent: the piece that reaches it is written whole, and a writer
/// given later goes on from the next piece.
pub fn writer_budget_stops_a_cut_row_between_its_parts() -> Result<(), String> {
    let mut l = links_with(Dials { part_cap: 16, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, None);
    let (k, v) = (key("u1"), bytes_value(300, 7));
    let version = Version::new(0, 1).unwrap();
    let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
    p.limit(40);
    same("first writer", p.row(&k, version, &v), Took::Wait)?;
    let spent = p.spent();
    hold((40..=40 + 16).contains(&spent), &format!("spent {spent}"))?;
    p.pause();
    let mut rounds = 1;
    loop {
        let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
        p.limit(40);
        rounds += 1;
        match p.row(&k, version, &v) {
            Took::Row => {
                p.end();
                break;
            }
            Took::Wait => p.pause(),
            Took::Gone => return Err("gone".into()),
        }
    }
    hold(rounds >= 7, &format!("{rounds} writers"))?;
    let (msgs, _) = walk_across(&mut l, L1, &[], &mut none)?;
    same("rows", joined(&msgs, 1)?, (vec![(k, 1, v)], Some(vec![(a, 1)])))
}

/// A row says whether the picture took it: `Wait` while its link has no
/// room, the part being written kept; an `END` meanwhile drops the
/// picture and what waited, and no writer is given for it again.
pub fn picture_row_says_when_to_wait() -> Result<(), String> {
    let mut l = links_with(Dials { queue_cap: 100, part_cap: 16, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 0)]);
    sub(&mut l, L1, 1, None);
    let rows = rows_of(40);
    let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
    let mut taken = 0;
    for (k, seq, v) in &rows {
        if p.row(k, Version::new(0, *seq).unwrap(), v) != Took::Row {
            break;
        }
        taken += 1;
    }
    p.pause();
    hold(taken < 40, "the walk waited")?;
    hold(l.walking(L1, 1), "the picture waits for its walk")?;
    hold(l.waiting(L1) > 0, "its parts wait")?;
    step(&mut l, Input::End { link: L1, sub: 1 });
    hold(l.picture(L1, 1).is_none() && !l.walking(L1, 1), "no writer after the end")?;
    same("after the end", l.waiting(L1), 0)?;
    same("frames", frames(&seal(&mut l)).len(), 0)
}

/// `subscribe.31`: the runs kept for a waiting picture count in its
/// link's queue, but they go only after its last part, so they are no
/// bytes on their way. A picture whose link holds only them still moves:
/// two rows walked, then `n` batches the ring drops at once, then the
/// rest of the walk. While what it owes and its last part fit the cap, it
/// is served whole with each batch once after it; past the cap it ends
/// `backpressure`. Before, a picture owed 259 or 296 bytes under a cap of
/// 300 waited for room that nothing would make, and never went.
pub fn a_picture_owed_kept_runs_still_moves() -> Result<(), String> {
    let cap = 300;
    let mut served = Vec::new();
    for (n, rest) in (0..=10u64).flat_map(|n| [(n, 0), (n, 10)]) {
        let mut l = links_with(Dials { queue_cap: cap, part_cap: 64, ring_cap: 1, ..Dials::default() });
        let a = slot("u1");
        load(&mut l, &[(a, 1)]);
        sub(&mut l, L1, 1, None);
        let rows = rows_of(2 + rest);
        let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
        for (k, seq, v) in &rows[..2] {
            same("took", p.row(k, Version::new(0, *seq).unwrap(), v), Took::Row)?;
        }
        p.pause();
        for i in 0..n {
            apply(&mut l, &u1(2 + i, T));
        }
        let owed = l.waiting(L1);
        let tail: Rows = rows[2..].to_vec();
        let (msgs, _) =
            walk_across(&mut l, L1, &[(1, &tail)], &mut none).map_err(|e| format!("{n} batches, {owed} owed: {e}"))?;
        let ends = ends_in(&msgs);
        if ends.is_empty() {
            same("rows", joined(&msgs, 1)?, (rows, Some(vec![(a, 1)])))?;
            let last = msgs.iter().position(|m| matches!(m, Msg::Snap { last: true, .. })).ok_or("no last part")?;
            same("runs after the last part", seqs_of(&msgs[last..], 1), (2..2 + n).collect())?;
            served.push((n, rest));
        } else {
            same(&format!("{n} batches, {owed} owed"), ends, vec![(1, wire::flow::BACKPRESSURE)])?;
        }
        hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))?;
    }
    // Owed up to 8 batches, the picture and its runs fit the cap, with
    // the rest of the walk or with none.
    same("served", served, (0..=8u64).flat_map(|n| [(n, 0), (n, 10)]).collect())
}

/// `subscribe.31`: a walk can end in a later step than its last row (Node
/// walks places with no row there, or stops at its bound), and its link
/// may be full by then: the last part waits in flow, and a later seal
/// sends it once the link has room. Here the picture's parts are queued,
/// then the ring drops batches kept for the picture until one more would
/// pass the cap, then the walk ends: the last part waits, the seal frames
/// the parts, `Sent` makes room, and the next seal sends the last part,
/// its kept runs after it.
pub fn a_last_part_that_waits_goes_at_a_later_seal() -> Result<(), String> {
    let cap = 800;
    let mut l = links_with(Dials { queue_cap: cap, part_cap: 64, ring_cap: 1, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, None);
    let rows = rows_of(20);
    let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
    for (k, seq, v) in &rows {
        same("took", p.row(k, Version::new(0, *seq).unwrap(), v), Took::Row)?;
    }
    p.pause();
    hold(l.waiting(L1) > 0, "parts are queued")?;
    // The ring holds the first batch; each later one drops the one before,
    // kept for the picture, while one more run fits the cap.
    apply(&mut l, &u1(2, T));
    let (mut seq, mut run) = (3, 0);
    while run == 0 || l.waiting(L1) + run <= cap {
        hold(seq < 1000, "the kept runs never grew")?;
        let before = l.waiting(L1);
        apply(&mut l, &u1(seq, T));
        seq += 1;
        run = l.waiting(L1).saturating_sub(before);
    }
    let p = l.picture(L1, 1).ok_or("no picture waits")?;
    p.end();
    hold(!l.walking(L1, 1), "the walk is done")?;
    let fx = seal(&mut l);
    let first = decode(&frame_of(&fx, L1)?)?;
    hold(!first.iter().any(|m| matches!(m, Msg::Snap { last: true, .. })), "the last part waits")?;
    step(&mut l, Input::Sent { link: L1, bytes: fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?) });
    let (rest, _) = walk_across(&mut l, L1, &[], &mut none)?;
    let msgs: Vec<Msg> = first.into_iter().chain(rest).collect();
    same("ends", ends_in(&msgs), vec![])?;
    same("rows", joined(&msgs, 1)?, (rows, Some(vec![(a, 1)])))?;
    let last = msgs.iter().position(|m| matches!(m, Msg::Snap { last: true, .. })).ok_or("no last part")?;
    same("runs after the last part", seqs_of(&msgs[last..], 1), (2..seq).collect())?;
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))
}

/// `subscribe.28`: a one-time read ends after its picture and is owed no
/// batch, so the batches its group's ring drops while its picture waits
/// are not kept for it: its link holds nothing for them, and once its
/// `END end` has gone, nothing at all.
pub fn a_one_time_read_keeps_no_runs() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 1)]);
    read_one(&mut l, L1, 1, "u1", &[]);
    let row = (key("u1"), 1, int(1));
    let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
    same("took", p.row(&row.0, Version::new(0, 1).unwrap(), &row.2), Took::Row)?;
    p.pause();
    for seq in 2..8 {
        apply(&mut l, &u1(seq, T));
    }
    same("held while it waits", l.waiting(L1), 0)?;
    let p = l.picture(L1, 1).ok_or("no picture waits")?;
    p.end();
    let (msgs, _) = walk_across(&mut l, L1, &[], &mut none)?;
    same("ends", ends_in(&msgs), vec![(1, wire::code::END)])?;
    same("runs", seqs_of(&msgs, 1), Vec::<u64>::new())?;
    same("rows", joined(&msgs, 1)?.0, vec![row])?;
    same("held after", l.waiting(L1), 0)
}

/// `subscribe.27`: an `END` drops a picture that waits, and with it the
/// runs kept for it: its link holds nothing after, and a new picture on
/// it is served whole under the cap.
pub fn an_end_lets_a_waiting_picture_s_kept_runs_go() -> Result<(), String> {
    let cap = 400;
    let mut l = links_with(Dials { queue_cap: cap, part_cap: 64, ring_cap: 1, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 1)]);
    sub(&mut l, L1, 1, None);
    let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
    for (k, seq, v) in &rows_of(2) {
        same("took", p.row(k, Version::new(0, *seq).unwrap(), v), Took::Row)?;
    }
    p.pause();
    for seq in 2..8 {
        apply(&mut l, &u1(seq, T));
    }
    hold(l.waiting(L1) > 0, "runs are kept for the picture")?;
    step(&mut l, Input::End { link: L1, sub: 1 });
    same("held after the end", l.waiting(L1), 0)?;
    sub(&mut l, L1, 2, None);
    let rows = rows_of(100);
    let (msgs, _) = walk_across(&mut l, L1, &[(2, &rows)], &mut none)?;
    same("ends", ends_in(&msgs), vec![])?;
    same("rows", joined(&msgs, 2)?.0, rows)?;
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))
}
