//! P4 (spec/SURFACE.md 5.19 pick 5): a link paused by tape form 13 is
//! framed nothing; form 14 goes on from the ring; a batch the ring drops
//! while a paused link's state subscription is owed it makes that
//! subscription skip, freeing what it was owed, and take a fresh picture
//! at form 14, but on that link alone, and only for a batch that is a run
//! for it; a picture under way is kept and counts as before, so a reader
//! too slow for it is still cut at the cap.

use flow::{Dials, Effect, Input};
use wire::flow::BACKPRESSURE;

use super::rows::{seqs_of, u1};
use super::{
    apply, batch, decode, frame_of, held, hold, joined, kinds, links, links_with, load, part_sub, picture, pieces_of,
    rec, same, seal, sealed, slot, step, sub, Msg, Table, L1, L2, T,
};

pub const ROWS: Table = &[
    ("a_paused_link_frames_nothing", a_paused_link_frames_nothing),
    ("a_drop_while_paused_skips_and_frees_the_owed_runs", a_drop_while_paused_skips_and_frees_the_owed_runs),
    ("a_drop_skips_on_the_paused_link_alone", a_drop_skips_on_the_paused_link_alone),
    ("a_drop_of_another_partition_skips_nothing", a_drop_of_another_partition_skips_nothing),
    ("a_picture_under_way_is_cut_at_the_cap", a_picture_under_way_is_cut_at_the_cap),
];

/// Form 13 holds a link's runs in the ring and counts nothing for them;
/// another link goes on; form 14 asks nothing and the runs go on from
/// the ring, in order. Red with the link still framed.
fn a_paused_link_frames_nothing() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub(&mut l, L2, 1, &[(a, 0)]);
    step(&mut l, Input::Paused { link: L1 });
    hold(l.paused(L1), "form 13 pauses the link")?;
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T));
    let fx = seal(&mut l);
    hold(pieces_of(&fx, L1).is_none(), "a paused link is framed nothing")?;
    same("the other link", seqs_of(&decode(&frame_of(&fx, L2)?)?, 1), vec![1, 2])?;
    same("nothing counted for the paused link", l.waiting(L1), 0)?;
    let fx = step(&mut l, Input::Go { link: L1 });
    same("form 14 with nothing skipped", kinds(&fx), Vec::<&str>::new())?;
    hold(!l.paused(L1), "form 14 lets the link go")?;
    apply(&mut l, &u1(3, T));
    same("form 14 goes on from the ring", seqs_of(&sealed(&mut l, L1)?, 1), vec![1, 2, 3])
}

/// A drop before the pause moves into the queue, as on any link. Paused,
/// the next drop makes the subscription skip: that run goes too, and the
/// link holds nothing; no frame goes. Form 14 asks a picture whose place
/// is the slot's newest, so no run goes up to it, and the rows walked then
/// are each at its newest; the next batch goes as a run. Red with the
/// batch moved into the queue, and with the picture taken where the
/// subscription skipped.
fn a_drop_while_paused_skips_and_frees_the_owed_runs() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: held(&u1(1, T)), ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T));
    hold(l.waiting(L1) > 0, "a drop before the pause moves into the queue")?;
    step(&mut l, Input::Paused { link: L1 });
    let fx = apply(&mut l, &u1(3, T));
    same("the skip asks nothing yet", kinds(&fx), Vec::<&str>::new())?;
    same("the skip frees the runs owed", l.waiting(L1), 0)?;
    apply(&mut l, &u1(4, T));
    hold(pieces_of(&seal(&mut l), L1).is_none(), "a paused link is framed nothing")?;
    same("nothing held", l.waiting(L1), 0)?;
    let fx = step(&mut l, Input::Go { link: L1 });
    same("form 14 asks a fresh picture", kinds(&fx), vec!["picture"])?;
    hold(matches!(fx.list[0], Effect::NeedPicture { link: L1, sub: 1, .. }), "on the same sub")?;
    picture(&mut l, L1, 1, &[("u1", 4, 4)])?;
    let msgs = sealed(&mut l, L1)?;
    let (rows, place) = joined(&msgs, 1)?;
    same("the picture's place, the newest", place, Some(vec![(a, 4)]))?;
    same("its rows", rows.len(), 1)?;
    same("no run up to the place", seqs_of(&msgs, 1), Vec::<u64>::new())?;
    apply(&mut l, &u1(5, T));
    same("the next batch, a run", seqs_of(&sealed(&mut l, L1)?, 1), vec![5])
}

/// A drop owed by a sub on each of two links, one of them paused: the
/// paused link's sub skips and takes a picture at form 14; the other keeps
/// the run in its queue and gets every run, in order. Red with a skip on a
/// link not paused.
fn a_drop_skips_on_the_paused_link_alone() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: held(&u1(1, T)), ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub(&mut l, L2, 1, &[(a, 0)]);
    step(&mut l, Input::Paused { link: L1 });
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T));
    same("the paused link's sub skips and frees its runs", l.waiting(L1), 0)?;
    hold(l.waiting(L2) > 0, "the other link's sub keeps the run in its queue")?;
    apply(&mut l, &u1(3, T));
    same("the other link gets every run", seqs_of(&sealed(&mut l, L2)?, 1), vec![1, 2, 3])?;
    same("the paused link's sub takes a picture", kinds(&step(&mut l, Input::Go { link: L1 })), vec!["picture"])
}

/// A paused link's partition sub owed a dropped batch of another
/// partition alone, no run for it, passes it and stays live: form 14 asks
/// no picture, and its partition's next batch goes as a run. Red with a
/// skip for a batch that is no run.
fn a_drop_of_another_partition_skips_nothing() -> Result<(), String> {
    let other = |seq: u64| batch(&[rec(seq, "u2", 1)], T);
    let mut l = links_with(Dials { ring_cap: held(&other(1)), ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    hold(a != b, "two partitions in two slots")?;
    load(&mut l, &[(a, 0), (b, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    step(&mut l, Input::Paused { link: L1 });
    apply(&mut l, &other(1));
    apply(&mut l, &other(2));
    same("form 14 asks no picture", kinds(&step(&mut l, Input::Go { link: L1 })), Vec::<&str>::new())?;
    apply(&mut l, &u1(1, T));
    same("its partition's next batch, a run", seqs_of(&sealed(&mut l, L1)?, 1), vec![1])
}

/// A paused link whose picture is under way: each batch the ring drops
/// is kept for after its last part and counted in the link's queue, as on
/// a link not paused; past the cap it is cut, its `END backpressure`
/// framed though it is paused, then its close.
fn a_picture_under_way_is_cut_at_the_cap() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: held(&u1(1, T)), queue_cap: 100, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    same("a picture", kinds(&sub(&mut l, L1, 1, &[])), vec!["picture"])?;
    step(&mut l, Input::Paused { link: L1 });
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T));
    hold(l.waiting(L1) > 0, "the run owed past the picture counts")?;
    for seq in 3..=8 {
        apply(&mut l, &u1(seq, T));
    }
    let fx = seal(&mut l);
    let msgs = decode(&frame_of(&fx, L1)?)?;
    same("cut", msgs, vec![Msg::End { sub: 1, code: BACKPRESSURE, earliest: None }])?;
    let close = fx.list.iter().position(|e| *e == Effect::Close { link: L1 });
    let frame = fx.list.iter().position(|e| matches!(e, Effect::Frame { link: L1, .. }));
    hold(close.is_some() && frame < close, "the link closes after its frame")
}
