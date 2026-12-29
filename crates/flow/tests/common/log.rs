//! The F-flow rows of the log read below the ring (client DESIGN 2.10,
//! F2's picks): a log reader below the ring's floor is fed the log's
//! entries below the ring by Node, `LogFrom` then `Past`, and joins the
//! ring once it has them all. Each names the rule or the pick it holds.

use flow::{Ask, Cause, Dials, Effect, Effects, Input, Links, RingAt, Took};
use wire::change::{put_steps, Step};
use wire::flow::{put_log_read, Start, Until, BAD_CURSOR, EXPIRED, RETRY};
use wire::num::len64;
use wire::num::{put_u64, put_varint};
use wire::Version;

use alloc::collections::BTreeMap;

use super::rows::{batches, ended, seqs_of, u1, Seeds};
use super::*;

/// A ring that keeps one batch: slot `u1` at sequences 1 to 3, applied
/// at log indexes 1 to 3, so the ring holds index 3 alone and `u1`'s
/// floor is 2. `u2` is the group's too, never written.
fn three() -> (Links, u16, u16) {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    for seq in 1..=3 {
        apply_at(&mut l, &u1(seq, T + seq), seq);
    }
    (l, a, b)
}

/// Node's `LogFrom` for reader `sub`: the log's first kept index and the
/// cut's places.
fn log_from(l: &mut Links, sub: u64, first: u64, cut: &[(u16, u64)]) -> Effects {
    let slots: Vec<u16> = cut.iter().map(|c| c.0).collect();
    let seqs: Vec<u64> = cut.iter().map(|c| c.1).collect();
    step(l, Input::LogFrom { link: LOCAL, sub, first, slots: &slots, seqs: &seqs })
}

/// Node's `Past` for reader `sub`: the entry at log index `applied`.
fn past(l: &mut Links, sub: u64, batch: &[u8], applied: u64) -> Effects {
    step(l, Input::Past { link: LOCAL, sub, batch, applied })
}

/// The `NeedLog`s of a step: each reader and the index it is fed up to.
fn need_log(fx: &Effects) -> Vec<(u64, u64)> {
    fx.list
        .iter()
        .filter_map(|e| match e {
            Effect::NeedLog { sub, to, group, .. } if *group == G => Some((*sub, *to)),
            Effect::NeedLog { .. } => Some((u64::MAX, u64::MAX)),
            _ => None,
        })
        .collect()
}

/// The effects of a step, but frames, by kind, with each batch's entry
/// number and each end's code.
fn said(fx: &Effects) -> Vec<String> {
    fx.list
        .iter()
        .map(|e| match e {
            Effect::Batch { at, .. } => format!("batch {}", at.n),
            Effect::Ended { code, .. } => format!("ended {code}"),
            Effect::Past { sub, .. } => format!("past {sub}"),
            Effect::NeedLog { sub, to, .. } => format!("need-log {sub} to {to}"),
            _ => kinds(&Effects { list: vec![e.clone()], ..Effects::default() }).join(""),
        })
        .collect()
}

fn says(got: &Effects, want: &[&str]) -> Result<(), String> {
    same("effects", said(got), want.iter().map(|s| (*s).to_string()).collect())
}

/// V5-49 item 4: a log reader below the ring is not ended
/// `expired`; it needs the log up to the ring's first entry's index, and
/// is a member meanwhile. A reader at the floor joins the ring as before.
pub fn log_below_floor_needs_the_log() -> Result<(), String> {
    let (mut l, a, b) = three();
    let fx = log_sub(&mut l, 1, &[(a, 1), (b, 0)]);
    says(&fx, &["need-log 1 to 3"])?;
    same("member", l.members(G), 1)?;
    hold(l.has(LOCAL, 1), "the reader stays")?;
    let fx = log_sub(&mut l, 2, &[(a, 2), (b, 0)]);
    same("at the floor", batches(&fx), vec![RingAt { group: G, n: 2 }])
}

/// The ring dropped records past the cursor, none of them a change: the
/// reader missed nothing, and joins the ring. A change among them sends it to
/// the log, and so does a gap, whose records flow never saw.
pub fn log_past_each_dropped_change_joins_the_ring() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    apply_at(&mut l, &batch(&[rec(1, "u1", 1), outcome(2, "u1")], T), 1);
    apply_at(&mut l, &batch(&[mark(1, b)], T), 2);
    apply_at(&mut l, &batch(&[mark(3, a)], T), 3);
    apply_at(&mut l, &batch(&[mark(4, a)], T), 4);
    same("floors", l.floors(G), vec![(a, 3), (b, 1)])?;
    says(&log_sub(&mut l, 1, &[(a, 1)]), &["batch 3"])?;
    says(&log_sub(&mut l, 2, &[(b, 1)]), &["need-log 2 to 4"])?;
    same("ended", ended(&log_from(&mut l, 2, 5, &[])), vec![(2, EXPIRED, Some(vec![(a, 1), (b, 0)]))])?;
    apply_at(&mut l, &batch(&[mark(6, a)], T), 5);
    says(&log_sub(&mut l, 3, &[(a, 1)]), &["need-log 3 to 5"])
}

/// F2's picks (3), (5), `subscribe.6`: each fed batch from the first with
/// a record past the cursor goes up whole, in index order; once every
/// index below `to` is fed, the reader joins the ring at `to` and gets
/// each batch from there, then each later one.
pub fn log_feed_then_joins_the_ring() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    says(&log_from(&mut l, 1, 1, &[]), &[])?;
    says(&past(&mut l, 1, &u1(1, T + 1), 1), &["past 1"])?;
    says(&past(&mut l, 1, &u1(2, T + 2), 2), &["past 1", "batch 2"])?;
    says(&apply_at(&mut l, &u1(4, T + 4), 4), &["batch 3"])?;
    same("member", l.members(G), 1)
}

/// F2's pick (3): a fed batch with no record past the cursor does not go
/// up, and the first that has one does, whole.
pub fn log_feed_skips_up_to_the_cursor() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 1)]);
    log_from(&mut l, 1, 1, &[]);
    says(&past(&mut l, 1, &u1(1, T + 1), 1), &[])?;
    says(&past(&mut l, 1, &u1(2, T + 2), 2), &["past 1", "batch 2"])
}

/// F2's pick (5): a reader that had nothing go up from the feed joins the
/// ring at the first entry with a record past its cursor, not at `to`.
/// Node's cut positions are what flow trusts: here the cut names `u1` at
/// 1, so the reader is not below it, and the feed starts at `to`.
pub fn log_feed_with_nothing_past_joins_past_the_cursor() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    let mut l = links_with(Dials { ring_cap: 2 * held(&u1(1, T)), ..Dials::default() });
    load(&mut l, &[(a, 0), (b, 0)]);
    apply_at(&mut l, &u1(1, T), 1);
    apply_at(&mut l, &u1(2, T), 2);
    apply_at(&mut l, &batch(&[rec(1, "u2", 1)], T), 3);
    apply_at(&mut l, &u1(3, T), 4);
    // The ring holds indexes 3 (`u2` at 1) and 4 (`u1` at 3); `u1`'s floor
    // is 2.
    same("ring", l.ring(G).0, 2)?;
    says(&log_sub(&mut l, 1, &[(a, 1), (b, 1)]), &["need-log 1 to 3"])?;
    says(&log_from(&mut l, 1, 3, &[(a, 1)]), &["batch 3"])
}

/// Once a fed batch has gone up, every batch goes up
/// whole, so a reader joins the ring at `to` even where the ring's first
/// entry holds no record past its cursor; one with a cursor ahead in one
/// slot and behind in another shows it.
pub fn log_started_reader_joins_at_to() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    apply_at(&mut l, &u1(1, T), 1);
    apply_at(&mut l, &batch(&[rec(1, "u2", 1)], T), 2);
    apply_at(&mut l, &u1(2, T), 3);
    says(&log_sub(&mut l, 1, &[(a, 2), (b, 0)]), &["need-log 1 to 3"])?;
    log_from(&mut l, 1, 1, &[]);
    says(&past(&mut l, 1, &u1(1, T), 1), &[])?;
    says(&past(&mut l, 1, &batch(&[rec(1, "u2", 1)], T), 2), &["past 1", "batch 2"])
}

/// F2's pick (2): a cursor slot below its position at the cut ends the
/// reader `expired`, the cut's positions its earliest place; a slot the
/// cursor leaves out counts as 0.
pub fn log_cut_past_the_cursor_expires() -> Result<(), String> {
    let (mut l, a, b) = three();
    log_sub(&mut l, 1, &[(a, 1)]);
    let fx = log_from(&mut l, 1, 3, &[(a, 2)]);
    same("ended", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 2)]))])?;
    hold(!l.has(LOCAL, 1), "the reader is gone")?;
    same("members", l.members(G), 0)?;
    log_sub(&mut l, 2, &[(a, 1)]);
    let fx = log_from(&mut l, 2, 2, &[(a, 1), (b, 1)]);
    same("left out", ended(&fx), vec![(2, EXPIRED, Some(vec![(a, 1), (b, 1)]))])
}

/// A log that starts past `to` and names no place it cut holds no entry below
/// the ring: `expired`, with the ring's floors.
pub fn log_first_past_to_expires() -> Result<(), String> {
    let (mut l, a, b) = three();
    log_sub(&mut l, 1, &[(a, 1)]);
    let fx = log_from(&mut l, 1, 4, &[]);
    same("ended", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 2), (b, 0)]))])
}

/// A log cut above `to`, whose changes under the cut the reader has had: the
/// ring holds every entry from `to` on, so it goes on from there. Sequences 2
/// and 3 stand for outcomes here, which raise the ring's floor and are no
/// place of the cut.
pub fn log_cut_past_to_joins_the_ring() -> Result<(), String> {
    let (mut l, a, b) = three();
    log_sub(&mut l, 1, &[(a, 1), (b, 0)]);
    says(&log_from(&mut l, 1, 4, &[(a, 1)]), &["batch 2"])?;
    hold(l.has(LOCAL, 1), "the reader goes on")
}

/// F2's pick (5): a log whose first kept index is `to` has nothing to
/// feed: the reader joins the ring at `LogFrom`.
pub fn log_first_at_to_joins_at_once() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 1)]);
    says(&log_from(&mut l, 1, 3, &[(a, 1)]), &["batch 2"])?;
    says(&past(&mut l, 1, &u1(2, T + 2), 2), &[])
}

/// F2's pick (6): a batch the ring drops during the feed raises `to` to
/// the ring's new first entry, with `NeedLog` again; the feed then runs to
/// there and the reader joins at it.
pub fn log_drop_during_the_feed_moves_to() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    past(&mut l, 1, &u1(1, T + 1), 1);
    says(&apply_at(&mut l, &u1(4, T + 4), 4), &["need-log 1 to 4"])?;
    says(&log_from(&mut l, 1, 1, &[]), &[])?;
    says(&past(&mut l, 1, &u1(2, T + 2), 2), &["past 1"])?;
    says(&past(&mut l, 1, &u1(3, T + 3), 3), &["past 1", "batch 3"])?;
    says(&apply_at(&mut l, &u1(5, T + 5), 5), &["batch 4"])
}

/// F2's pick (6): the ring may drop before `LogFrom` comes; `to` moves all
/// the same.
pub fn log_drop_before_log_from_moves_to() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    says(&apply_at(&mut l, &u1(4, T + 4), 4), &["need-log 1 to 4"])?;
    says(&apply_at(&mut l, &[], 5), &[])?;
    log_from(&mut l, 1, 1, &[]);
    for seq in 1..=2 {
        past(&mut l, 1, &u1(seq, T + seq), seq);
    }
    says(&past(&mut l, 1, &u1(3, T + 3), 3), &["past 1", "batch 3"])
}

/// F2's pick (4), `subscribe.7`: an index past the next, or a `Past`
/// before `LogFrom`, ends the reader `retry` (`msg-end-retry`'s code).
pub fn log_feed_out_of_order_retries() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    let fx = past(&mut l, 1, &u1(2, T + 2), 2);
    same("past the next", ended(&fx), vec![(1, RETRY, None)])?;
    hold(!l.has(LOCAL, 1), "the reader is gone")?;
    same("members", l.members(G), 0)?;
    log_sub(&mut l, 2, &[(a, 0)]);
    let fx = past(&mut l, 2, &u1(1, T + 1), 1);
    same("before LogFrom", ended(&fx), vec![(2, RETRY, None)])
}

/// F2's pick (4): an index at or below one fed is a replay, passed over;
/// one below `LogFrom`'s first is too.
pub fn log_feed_replay_is_passed_over() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 2, &[]);
    says(&past(&mut l, 1, &u1(1, T + 1), 1), &[])?;
    says(&past(&mut l, 1, &u1(2, T + 2), 2), &["past 1", "batch 2"])?;
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    says(&past(&mut l, 1, &u1(1, T + 1), 1), &["past 1"])?;
    says(&past(&mut l, 1, &u1(1, T + 1), 1), &[])?;
    says(&past(&mut l, 1, &u1(2, T + 2), 2), &["past 1", "batch 2"])
}

/// F2's pick (4): a fed batch that does not read ends its reader `retry`
/// with a fault; the group is served on.
pub fn log_feed_bad_batch_retries_and_faults() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    log_sub(&mut l, 2, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    let mut bad = u1(1, T + 1);
    let last = bad.len() - 1;
    bad[last] ^= 1;
    let fx = past(&mut l, 1, &bad, 1);
    same("ended", ended(&fx), vec![(1, RETRY, None)])?;
    hold(matches!(fx.list.last(), Some(Effect::Fault { group, .. }) if *group == G), "a fault")?;
    same("the other reader stays", l.members(G), 1)?;
    let fx = log_sub(&mut l, 3, &[(a, 2)]);
    same("served on", batches(&fx), vec![RingAt { group: G, n: 2 }])
}

/// F2's pick (3): an empty entry, Raft's own, is an index fed and goes
/// nowhere, even once batches go up.
pub fn log_feed_empty_entry_goes_nowhere() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    apply_at(&mut l, &u1(1, T), 1);
    apply_at(&mut l, &[], 2);
    apply_at(&mut l, &u1(2, T), 3);
    apply_at(&mut l, &[], 4);
    apply_at(&mut l, &u1(3, T), 5);
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    says(&past(&mut l, 1, &u1(1, T), 1), &["past 1"])?;
    says(&past(&mut l, 1, &[], 2), &[])?;
    says(&past(&mut l, 1, &u1(2, T), 3), &["past 1"])?;
    says(&past(&mut l, 1, &[], 4), &["batch 2"])
}

/// A batch of system records alone, as the home group's first entry, is
/// Node's (spec/HEAL.md 2.3, "Wired in Node and `io`"): flow keeps it out
/// of its ring, as an empty entry, so no local reader gets it and no
/// state subscriber a `DELTA`.
pub fn system_only_batch_reaches_no_reader() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    log_sub(&mut l, 1, &[]);
    let fx = apply(&mut l, &system_batch());
    same("local", batches(&fx).len(), 0)?;
    same("ring", l.ring(G).0, 0)?;
    apply(&mut l, &u1(1, T));
    let msgs = sealed(&mut l, L1)?;
    same("next", seqs_of(&msgs, 1), vec![1])
}

/// A batch of system records alone goes to no log reader fed below the
/// ring either, though its feed has started (spec/HEAL.md 2.3, "Wired in
/// Node and `io`"); the ring holds none of it.
pub fn log_feed_system_only_batch_goes_nowhere() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    apply_at(&mut l, &u1(1, T), 1);
    apply_at(&mut l, &system_batch(), 2);
    apply_at(&mut l, &u1(2, T), 3);
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    says(&past(&mut l, 1, &u1(1, T), 1), &["past 1"])?;
    says(&past(&mut l, 1, &system_batch(), 2), &["batch 1"])
}

/// Node feeds `Applied` for every committed index, in order,
/// so one past the next is a fault of Node's, which flow cannot serve
/// across: the ring would have a hole no reader can be told of. Every
/// reader of the group ends `retry`, whichever way it reads: one live at
/// the ring's end, one fed the log below the ring, and a remote one
/// waiting for its picture. None is handed the entry past the hole, and
/// the group serves no more, so a reader at every floor that comes later,
/// which would have joined the ring at the entry before the hole, is told
/// `retry` too.
pub fn applied_past_the_next_index_is_a_fault() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    apply_at(&mut l, &u1(1, T), 1);
    apply_at(&mut l, &u1(2, T), 2);
    says(&log_sub(&mut l, 1, &[(a, 2), (b, 0)]), &[])?;
    let mut fed = links_with(Dials { ring_cap: 1, ..Dials::default() });
    load(&mut fed, &[(a, 0), (b, 0)]);
    apply_at(&mut fed, &u1(1, T), 1);
    apply_at(&mut fed, &u1(2, T), 2);
    says(&log_sub(&mut fed, 1, &[(a, 0), (b, 0)]), &["need-log 1 to 2"])?;
    log_from(&mut fed, 1, 1, &[]);
    sub(&mut l, L1, 3, &[]);
    same("members before", (l.members(G), fed.members(G)), (2, 1))?;
    let skipped = |fx: &Effects| matches!(fx.list.last(), Some(Effect::Fault { group, why: Cause::Skipped { last: 2, applied: 4 } }) if *group == G);
    let fx = apply_at(&mut l, &u1(3, T), 4);
    same("the live reader", ended(&fx), vec![(1, RETRY, None)])?;
    hold(batches(&fx).is_empty(), "no batch past the hole")?;
    hold(skipped(&fx), "a fault, the index skipped")?;
    same("the picture's", sealed(&mut l, L1)?, vec![Msg::End { sub: 3, code: RETRY, earliest: None }])?;
    let fx = apply_at(&mut fed, &u1(3, T), 4);
    same("the fed reader", ended(&fx), vec![(1, RETRY, None)])?;
    hold(skipped(&fx), "a fault, the index skipped")?;
    says(&past(&mut fed, 1, &u1(1, T), 1), &[])?;
    same("members after", (l.members(G), fed.members(G)), (0, 0))?;
    same("served no more", ended(&log_sub(&mut l, 4, &[(a, 1), (b, 0)])), vec![(4, RETRY, None)])?;
    says(&apply_at(&mut l, &u1(4, T), 5), &[])
}

/// A `LogFrom` flow cannot read, its slots and sequences of
/// two lengths or a sequence no version can name, ends the reader `retry`
/// with a fault, and the group is served on.
pub fn log_from_that_does_not_read_retries() -> Result<(), String> {
    let (mut l, a, b) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    let fx = step(&mut l, Input::LogFrom { link: LOCAL, sub: 1, first: 1, slots: &[a, b], seqs: &[1] });
    same("two lengths", ended(&fx), vec![(1, RETRY, None)])?;
    hold(matches!(fx.list.last(), Some(Effect::Fault { group, .. }) if *group == G), "a fault")?;
    log_sub(&mut l, 2, &[(a, 0)]);
    let fx = log_from(&mut l, 2, 1, &[(a, wire::version::SEQ_MAX + 1)]);
    same("past a version", ended(&fx), vec![(2, RETRY, None)])?;
    hold(matches!(fx.list.last(), Some(Effect::Fault { group, .. }) if *group == G), "a fault")?;
    same("members", l.members(G), 0)?;
    let fx = log_sub(&mut l, 3, &[(a, 2)]);
    same("served on", batches(&fx), vec![RingAt { group: G, n: 2 }])
}

/// The ring holds no entry, the fold having taken records the ring never
/// held: `to` is one past the last index applied, and 0 when none was.
pub fn log_to_when_the_ring_is_empty() -> Result<(), String> {
    let a = slot("u1");
    let mut l = links();
    apply_at(&mut l, &[], 1);
    apply_at(&mut l, &[], 2);
    load(&mut l, &[(a, 5)]);
    says(&log_sub(&mut l, 1, &[(a, 0)]), &["need-log 1 to 3"])?;
    let fx = log_from(&mut l, 1, 3, &[(a, 5)]);
    same("below the cut", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 5)]))])?;
    let mut l = links();
    load(&mut l, &[(a, 5)]);
    says(&log_sub(&mut l, 1, &[(a, 0)]), &["need-log 1 to 0"])?;
    let fx = log_from(&mut l, 1, 1, &[]);
    same("first past to", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 5)]))])
}

/// F2's pick (7): `LogFrom` again at a later `NeedLog`. At or below the
/// next index it changes nothing; past it, a reader with a batch gone up
/// ends `expired` with the cut's positions, and one with none is checked
/// as at the first, going on from `first`.
pub fn log_from_again_after_a_cut() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    past(&mut l, 1, &u1(1, T + 1), 1);
    apply_at(&mut l, &u1(4, T + 4), 4);
    says(&log_from(&mut l, 1, 2, &[(a, 1)]), &[])?;
    let fx = log_from(&mut l, 1, 3, &[(a, 2)]);
    same("a hole", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 2)]))])?;
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 1)]);
    log_from(&mut l, 1, 1, &[]);
    says(&past(&mut l, 1, &u1(1, T + 1), 1), &[])?;
    apply_at(&mut l, &u1(4, T + 4), 4);
    says(&log_from(&mut l, 1, 3, &[(a, 1)]), &[])?;
    says(&past(&mut l, 1, &u1(2, T + 2), 2), &[])?;
    says(&past(&mut l, 1, &u1(3, T + 3), 3), &["past 1", "batch 3"])?;
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 1)]);
    log_from(&mut l, 1, 1, &[]);
    past(&mut l, 1, &u1(1, T + 1), 1);
    let fx = log_from(&mut l, 1, 3, &[(a, 2)]);
    same("cut past its cursor", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 2)]))])?;
    // A reader with a batch gone up ends at a hole even where the cut's
    // positions, here none, do not show it: the ring's floors are then its
    // earliest place.
    let (mut l, a, b) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    log_from(&mut l, 1, 1, &[]);
    past(&mut l, 1, &u1(1, T + 1), 1);
    let fx = log_from(&mut l, 1, 3, &[]);
    same("a hole, no cut", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 2), (b, 0)]))])
}

/// A `LogFrom` or `Past` for a reader that ended, went, or joined the
/// ring is passed over.
pub fn log_feed_for_a_reader_not_reading_is_passed_over() -> Result<(), String> {
    let (mut l, a, _) = three();
    log_sub(&mut l, 1, &[(a, 0)]);
    step(&mut l, Input::End { link: LOCAL, sub: 1 });
    says(&log_from(&mut l, 1, 1, &[]), &[])?;
    says(&past(&mut l, 1, &u1(1, T + 1), 1), &[])?;
    log_sub(&mut l, 2, &[(a, 0)]);
    step(&mut l, Input::Down { link: LOCAL });
    says(&past(&mut l, 2, &u1(1, T + 1), 1), &[])?;
    log_sub(&mut l, 3, &[(a, 2)]);
    says(&past(&mut l, 3, &u1(3, T + 3), 3), &[])?;
    says(&log_from(&mut l, 3, 1, &[(a, 9)]), &[])?;
    hold(l.has(LOCAL, 3), "the live reader stays")
}

/// Node reads the cap of `Past` bytes a step from the dials it gave.
pub fn past_cap_is_a_dial() -> Result<(), String> {
    same("default", links().dials().past_cap, flow::PAST_CAP)?;
    same("given", links_with(Dials { past_cap: 7, ..Dials::default() }).dials().past_cap, 7)
}

/// One reader of a seeded log run: its cursor, the place applied when it
/// came, the log indexes of the batches it got, how it ended, and Node's
/// feed for it: the index the feed ends before, and the next it gives.
struct Reader {
    cursor: Vec<(u16, u64)>,
    applied: u64,
    got: Vec<u64>,
    ended: Option<u8>,
    to: Option<u64>,
    next: u64,
}

/// One entry of a seeded log run's log: its bytes, and its records'
/// slots and sequences.
type Logged = (Vec<u8>, Vec<(u16, u64)>);

/// A seeded log run's model of Node: the log's every entry by index, the
/// first kept, and the ring's entries' indexes by number.
struct Log {
    entries: Vec<Logged>,
    first: u64,
    ring: Vec<u64>,
    readers: BTreeMap<u64, Reader>,
}

impl Log {
    /// The entry at log index `i`, from 1.
    fn at(&self, i: u64) -> Option<&Logged> {
        self.entries.get(wire::num::ix64(i.checked_sub(1)?))
    }

    /// Each slot's position at the cut below the first kept index: none
    /// when the log was never cut.
    fn cut(&self) -> Vec<(u16, u64)> {
        let mut at: BTreeMap<u16, u64> = BTreeMap::new();
        for i in 1..self.first {
            for &(s, q) in self.at(i).map_or(&[][..], |e| &e.1) {
                at.insert(s, q);
            }
        }
        at.into_iter().collect()
    }

    /// The batches a reader is owed, by log index: from the first with a
    /// record past its cursor, each batch on; a reader from now, each one
    /// applied after it came.
    fn want(&self, r: &Reader) -> Vec<u64> {
        let c: BTreeMap<u16, u64> = r.cursor.iter().copied().collect();
        let batches = (1..).zip(&self.entries).filter(|(_, e)| !e.0.is_empty());
        let mut out = Vec::new();
        for (i, e) in batches {
            let past = e.1.iter().any(|&(s, q)| q > c.get(&s).copied().unwrap_or(0));
            if if r.cursor.is_empty() { i > r.applied } else { !out.is_empty() || past } {
                out.push(i);
            }
        }
        out
    }

    /// Reads a step's effects as Node: a batch or a fed batch goes to its
    /// reader, an end ends it, and a `NeedLog` moves its feed's end and is
    /// answered at once with `LogFrom`.
    fn take(&mut self, l: &mut Links, fx: &Effects, fed: Option<u64>) -> Result<(), String> {
        let mut asks = Vec::new();
        for e in &fx.list {
            match *e {
                Effect::Batch { sub, at, .. } => {
                    let i = *self.ring.get(wire::num::ix64(at.n)).ok_or("a batch the ring never had")?;
                    hold(l.batch(at).is_some(), "a batch no longer held")?;
                    self.readers.get_mut(&sub).ok_or("a batch for no reader")?.got.push(i);
                }
                Effect::Past { sub, .. } => {
                    let i = fed.ok_or("a past batch with none fed")?;
                    self.readers.get_mut(&sub).ok_or("a past batch for no reader")?.got.push(i);
                }
                Effect::Ended { sub, code, .. } => {
                    let first = self.first;
                    let r = self.readers.get_mut(&sub).ok_or("an end for no reader")?;
                    hold(code == EXPIRED, &format!("reader {sub} ended {code}"))?;
                    r.ended = Some(code);
                    r.to = None;
                    // Expired only when the log no longer holds a batch it
                    // is owed, or the index after the last it got.
                    let r = self.readers.get(&sub).ok_or("gone")?;
                    let owed = self.want(r);
                    let need = r.got.last().map_or_else(|| owed.first().copied(), |&last| Some(last + 1));
                    hold(
                        need.is_some_and(|n| n < first),
                        &format!("reader {sub} expired, needing {need:?}, log from {first}"),
                    )?;
                }
                Effect::NeedLog { sub, to, .. } => asks.push((sub, to)),
                Effect::Fault { .. } => return Err("a fault".into()),
                _ => {}
            }
        }
        for (sub, to) in asks {
            let first = self.first;
            let r = self.readers.get_mut(&sub).ok_or("a NeedLog for no reader")?;
            if r.to.is_none() {
                r.next = first;
            }
            r.to = Some(to);
            r.next = r.next.max(first);
            self.log_from(l, sub)?;
        }
        Ok(())
    }

    /// Node's `LogFrom` for reader `sub`.
    fn log_from(&mut self, l: &mut Links, sub: u64) -> Result<(), String> {
        let cut = self.cut();
        let slots: Vec<u16> = cut.iter().map(|c| c.0).collect();
        let seqs: Vec<u64> = cut.iter().map(|c| c.1).collect();
        let fx = step(l, Input::LogFrom { link: LOCAL, sub, first: self.first, slots: &slots, seqs: &seqs });
        self.after(l, sub, &fx, None)
    }

    /// Takes a step's effects; a reader that joined the ring or ended has
    /// no feed left.
    fn after(&mut self, l: &mut Links, sub: u64, fx: &Effects, fed: Option<u64>) -> Result<(), String> {
        self.take(l, fx, fed)?;
        if let Some(r) = self.readers.get_mut(&sub) {
            if r.to.is_some_and(|to| r.next >= to) {
                r.to = None;
            }
        }
        Ok(())
    }

    /// Node feeds each reader up to `k` entries of the log below the ring;
    /// one the log was cut past gets `LogFrom` again.
    fn feed(&mut self, l: &mut Links, k: u64) -> Result<(), String> {
        let subs: Vec<u64> = self.readers.iter().filter(|(_, r)| r.to.is_some()).map(|(&s, _)| s).collect();
        for sub in subs {
            for _ in 0..k {
                let Some(r) = self.readers.get(&sub) else { break };
                let (Some(to), next) = (r.to, r.next) else { break };
                if next >= to {
                    break;
                }
                if next < self.first {
                    if let Some(r) = self.readers.get_mut(&sub) {
                        r.next = self.first;
                    }
                    self.log_from(l, sub)?;
                    continue;
                }
                let bytes = self.at(next).map(|e| e.0.clone()).ok_or("an index past the log")?;
                if let Some(r) = self.readers.get_mut(&sub) {
                    r.next = next + 1;
                }
                let fx = step(l, Input::Past { link: LOCAL, sub, batch: &bytes, applied: next });
                self.after(l, sub, &fx, Some(next))?;
            }
        }
        Ok(())
    }
}

/// Seeded runs of log readers on a small ring: batches and Raft's empty
/// entries applied, the log cut below the last applied index, readers from
/// now, from the fold, from the floors, from an older place or from a place
/// of their own in each slot, some ended,
/// Node feeding each a few entries a round. In the end each reader still
/// there got every batch it is owed, once and in index order; one that
/// ended `expired` got a first part of them, and ended only when the log
/// no longer held the next batch it was owed.
pub fn seeded_log_reads_keep_every_record() -> Result<(), String> {
    for seed in 1..=150u64 {
        let mut r = Seeds(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let cap = 60 + r.below(600);
        seeded_log(&mut r, cap).map_err(|e| format!("seed {seed}, ring cap {cap}: {e}"))?;
    }
    Ok(())
}

fn seeded_log(r: &mut Seeds, cap: u64) -> Result<(), String> {
    let keys: Vec<String> = (0..6).map(|i| format!("s{i}")).collect();
    let mut seqs: BTreeMap<u16, u64> = keys.iter().map(|k| (slot(k), 0)).collect();
    let mut l = links_with(Dials { ring_cap: cap, ..Dials::default() });
    load(&mut l, &seqs.iter().map(|(&s, &q)| (s, q)).collect::<Vec<_>>());
    let mut log = Log { entries: Vec::new(), first: 1, ring: Vec::new(), readers: BTreeMap::new() };
    let mut next_sub = 1;
    for _ in 0..250 {
        match r.below(10) {
            0..=4 => {
                let mut recs = Vec::new();
                let mut kept = Vec::new();
                if r.below(6) != 0 {
                    for _ in 0..=r.below(3) {
                        let k = &keys[wire::num::ix64(r.below(6))];
                        let q = seqs.entry(slot(k)).or_default();
                        *q += 1;
                        recs.push(rec(*q, k, 1));
                        kept.push((slot(k), *q));
                    }
                }
                let bytes = if recs.is_empty() { Vec::new() } else { batch(&recs, T) };
                let index = len64(&log.entries) + 1;
                if !bytes.is_empty() {
                    log.ring.push(index);
                }
                log.entries.push((bytes.clone(), kept));
                let fx = apply_at(&mut l, &bytes, index);
                log.take(&mut l, &fx, None)?;
            }
            5 if log.readers.len() < 10 => {
                let applied = len64(&log.entries);
                let mut cursor: Vec<(u16, u64)> = match r.below(5) {
                    0 => Vec::new(),
                    1 => seqs.iter().map(|(&s, &q)| (s, q)).collect(),
                    2 => l.floors(G),
                    // Each slot at its own place, so the cursor is ahead of
                    // the log in some slots and behind in others.
                    3 => seqs.iter().map(|(&s, &q)| (s, r.below(q + 1))).collect(),
                    _ => {
                        let mut at: BTreeMap<u16, u64> = seqs.keys().map(|&s| (s, 0)).collect();
                        for i in 1..=r.below(applied + 1) {
                            for &(s, q) in log.at(i).map_or(&[][..], |e| &e.1) {
                                at.insert(s, q);
                            }
                        }
                        at.into_iter().collect()
                    }
                };
                // Some cursors leave slots out, which count as 0.
                if r.below(3) == 0 && cursor.len() > 1 {
                    cursor.retain(|_| r.below(2) == 0);
                    if cursor.is_empty() {
                        cursor.push((slot(&keys[0]), 0));
                    }
                }
                let sub = next_sub;
                next_sub += 1;
                log.readers.insert(
                    sub,
                    Reader { cursor: cursor.clone(), applied, got: Vec::new(), ended: None, to: None, next: 0 },
                );
                let fx = log_sub(&mut l, sub, &cursor);
                log.after(&mut l, sub, &fx, None)?;
            }
            6 if r.below(3) == 0 => {
                // The world cuts the log below the last index applied, now
                // and then a few entries, now and then to the end.
                let last = len64(&log.entries);
                if last > log.first {
                    let most = if r.below(4) == 0 { last - log.first } else { (last - log.first).min(3) };
                    log.first += 1 + r.below(most);
                }
            }
            7 if !log.readers.is_empty() => {
                let live: Vec<u64> = log.readers.iter().filter(|(_, x)| x.ended.is_none()).map(|(&s, _)| s).collect();
                if let Some(&sub) = live.get(wire::num::ix64(r.below(len64(&live).max(1)))) {
                    step(&mut l, Input::End { link: LOCAL, sub });
                    log.readers.remove(&sub);
                }
            }
            _ => {}
        }
        let k = 1 + r.below(4);
        log.feed(&mut l, k)?;
    }
    for _ in 0..10_000 {
        if log.readers.values().all(|x| x.to.is_none()) {
            break;
        }
        log.feed(&mut l, 8)?;
    }
    for (sub, x) in &log.readers {
        let want = log.want(x);
        if x.ended.is_some() {
            hold(want.starts_with(&x.got), &format!("reader {sub}: an expired reader got other batches"))?;
        } else {
            hold(l.has(LOCAL, *sub), &format!("reader {sub} is gone"))?;
            same(&format!("reader {sub}, cursor {:?}", x.cursor), &x.got, &want)?;
        }
    }
    Ok(())
}

/// L2's rows (spec/LOG.md): a log reader over a link.
pub const ROWS: Table = &[
    ("a_reader_starts_where_each_start_lies", a_reader_starts_where_each_start_lies),
    ("a_reader_ends_at_each_end", a_reader_ends_at_each_end),
    ("a_time_search_reads_an_empty_entry_as_the_next", a_time_search_reads_an_empty_entry_as_the_next),
    ("a_row_reader_past_the_cut_in_its_slot_reads_on", a_row_reader_past_the_cut_in_its_slot_reads_on),
    ("a_walk_that_meets_a_cut_ends_expired", a_walk_that_meets_a_cut_ends_expired),
    ("a_found_start_is_placed_as_at_the_call", a_found_start_is_placed_as_at_the_call),
    ("an_end_at_the_logs_last_entry_ends_the_reader", an_end_at_the_logs_last_entry_ends_the_reader),
    ("a_reader_past_the_log_or_of_another_partition", a_reader_past_the_log_or_of_another_partition),
    ("a_count_back_on_a_field_counts_its_changes", a_count_back_on_a_field_counts_its_changes),
    ("a_walk_back_holds_one_top_part", a_walk_back_holds_one_top_part),
    ("a_first_snap_below_a_row_holds_its_row", a_first_snap_below_a_row_holds_its_row),
    ("a_feed_below_a_row_begins_at_its_whole_value", a_feed_below_a_row_begins_at_its_whole_value),
    ("a_reader_at_depth_2_reads_its_partition", a_reader_at_depth_2_reads_its_partition),
];

/// L2 (spec/LOG.md picks 2, 3 and 6): a log reader over a link, against a
/// model log. The group's batches, each at its index: one record each,
/// partition `u1` then `u2` in turn, times `T + index`; a ring of one
/// batch, so all but the last are below it.
fn model(n: u64, ring_cap: u64) -> (Links, Vec<(u64, Vec<u8>)>) {
    let mut l = links_with(Dials { ring_cap, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 0), (slot("u2"), 0)]);
    let mut log = Vec::new();
    for i in 1..=n {
        let key = if i % 2 == 1 { "u1" } else { "u2" };
        let b = batch(&[rec(i.div_ceil(2), key, i64::try_from(i).unwrap_or(0))], T + i);
        apply_at(&mut l, &b, i);
        log.push((i, b));
    }
    (l, log)
}

/// A log reader's `SUB` on link L1: selector 4, its lens a row key and a
/// field path, its start and end.
pub(super) fn reader(
    l: &mut Links,
    sub: u64,
    lens: (&[&str], &[&str]),
    start: Start,
    end: Until<&[(u16, Version)]>,
    cursor: &[(u16, u64)],
) -> Effects {
    let rows: Vec<Step<'_>> = lens.0.iter().map(|k| Step::Text(k)).collect();
    let path: Vec<Step<'_>> = lens.1.iter().map(|k| Step::Text(k)).collect();
    let cursor: Vec<(u16, Version)> = cursor.iter().map(|&(s, q)| (s, Version::new(0, q).unwrap())).collect();
    let mut msg = Vec::new();
    put_log_read(&mut msg, sub, &RES, G.group, &cursor, (&rows, &path), start, end).unwrap();
    let s = wire::flow::sub(body(&msg)).unwrap();
    step(l, Input::Sub { link: L1, group: G, sub: s })
}

/// What a step asked of the log, for each reader on L1.
fn asks_of(fx: &Effects) -> Vec<(u64, u64, Ask)> {
    fx.list
        .iter()
        .filter_map(|e| match e {
            Effect::NeedLog { link, sub, to, ask, .. } if *link == L1 => Some((*sub, *to, *ask)),
            _ => None,
        })
        .collect()
}

/// Seals until nothing more goes on L1, the network taking each frame:
/// the messages framed. A seal frames each reader alone, beside the
/// link's frame of its other subscriptions.
pub(super) fn drain(l: &mut Links) -> Result<Vec<Msg>, String> {
    let mut msgs = Vec::new();
    for _ in 0..1000 {
        let fx = seal(l);
        let mut bytes = 0;
        for e in &fx.list {
            if let Effect::Frame { link: L1, pieces } = e {
                let mut frame = Vec::new();
                fx.messages(*pieces, &mut frame);
                msgs.extend(decode(&frame)?);
                bytes += fx.frame_len(*pieces);
            }
        }
        if bytes == 0 {
            return Ok(msgs);
        }
        step(l, Input::Sent { link: L1, bytes });
    }
    Err("the link never drained".into())
}

/// Plays Node and `io` for the readers on L1, as `io` serves the asks
/// (pick 5): a top part is the last `top` entries below its index, the
/// log starts at `log`'s first with the cut's places `cut`, and a reader
/// is fed only while it takes more (pick 8), else the link drains. Gives
/// each message framed for L1.
pub(super) fn serve(
    l: &mut Links,
    fx: &Effects,
    log: &[(u64, Vec<u8>)],
    cut: &[(u16, u64)],
    top: usize,
) -> Result<Vec<Msg>, String> {
    serve_with(l, fx, log, cut, top, &[])
}

/// A row as Node's walk gives it to a picture: its key's list, its
/// sequence and its value.
type Row = (Vec<u8>, u64, Vec<u8>);

/// A slot at a sequence.
type Seq = (u16, u64);

/// As [`serve`], and Node walks each picture asked, the group's rows
/// `rows`, once the asks the readers take are served: so a reader's asks
/// that wait for its picture (`takes_log`) are asked before it.
pub(super) fn serve_with(
    l: &mut Links,
    fx: &Effects,
    log: &[(u64, Vec<u8>)],
    cut: &[(u16, u64)],
    top: usize,
    rows: &[Row],
) -> Result<Vec<Msg>, String> {
    let (slots, seqs): (Vec<u16>, Vec<u64>) = cut.iter().copied().unzip();
    let (mut asks, mut pics) = (asks_of(fx), pictures_of(fx));
    let mut msgs = Vec::new();
    for _ in 0..10_000 {
        // A later ask of a reader replaces its earlier one, as in Node.
        let ask = asks.iter().position(|a| l.takes_log(L1, a.0)).map(|k| asks.remove(k));
        if let Some((sub, to, ask)) = ask.filter(|a| !asks.iter().any(|b| b.0 == a.0)) {
            let below = log.iter().filter(|e| e.0 < to);
            let window: Vec<&(u64, Vec<u8>)> = match ask {
                Ask::Top => {
                    let all: Vec<_> = below.collect();
                    all[all.len().saturating_sub(top)..].to_vec()
                }
                Ask::From(i) => below.filter(|e| e.0 >= i).collect(),
            };
            let first = window.first().map_or(to, |e| e.0);
            let mut fx = step(l, Input::LogFrom { link: L1, sub, first, slots: &slots, seqs: &seqs });
            asks.extend(asks_of(&fx));
            pics.extend(pictures_of(&fx));
            for (index, b) in window {
                fx = step(l, Input::Past { link: L1, sub, batch: b, applied: *index });
                asks.extend(asks_of(&fx));
                pics.extend(pictures_of(&fx));
            }
            continue;
        }
        if let Some(sub) = pics.pop() {
            walk(l, sub, rows)?;
            continue;
        }
        let got = drain(l)?;
        if got.is_empty() && (asks.is_empty() || ask.is_none()) {
            return if asks.is_empty() { Ok(msgs) } else { Err(format!("asks wait: {asks:?}")) };
        }
        msgs.extend(got);
    }
    Err("the feed never ended".into())
}

/// The subscriptions on L1 a step asked a picture for.
fn pictures_of(fx: &Effects) -> Vec<u64> {
    fx.list
        .iter()
        .filter_map(|e| match e {
            Effect::NeedPicture { link, sub, .. } if *link == L1 => Some(*sub),
            _ => None,
        })
        .collect()
}

/// Node's walk of the picture `sub` waits for, if it waits: each of
/// `rows`, then its end.
fn walk(l: &mut Links, sub: u64, rows: &[Row]) -> Result<(), String> {
    let Some(mut p) = l.picture(L1, sub) else { return Ok(()) };
    for (key, seq, value) in rows {
        if p.row(key, Version::new(0, *seq).unwrap(), value) != Took::Row {
            return Err(format!("sub {sub}: a row was not taken"));
        }
    }
    p.end();
    Ok(())
}

/// The sequences of `u1`'s records a reader got, and its `SNAP`s' places
/// of `u1`'s slot, in order, and its end's code.
pub(super) fn got(msgs: &[Msg], sub: u64) -> (Vec<u64>, Vec<Option<u64>>, Option<u8>) {
    let a = slot("u1");
    let snaps = msgs
        .iter()
        .filter_map(|m| match m {
            Msg::Snap { sub: s, first: true, last: true, place, rows, .. } if *s == sub && rows.is_empty() => {
                Some(place.as_ref().and_then(|p| p.iter().find(|x| x.0 == a).map(|x| x.1)))
            }
            _ => None,
        })
        .collect();
    let end = msgs.iter().find_map(|m| match m {
        Msg::End { sub: s, code, .. } if *s == sub => Some(*code),
        _ => None,
    });
    (seqs_of(msgs, sub), snaps, end)
}

/// A start, the reader's cursor, and the first sequence it gets.
type Case<'a> = (Start, &'a [(u16, u64)], u64);

/// A slot at a version.
type Slot = (u16, Version);

/// Each start against the model, in the ring and below it: a place, the
/// earliest, a count back, a version and a time, on `u1`'s partition. The
/// reader gets `u1`'s records from its start on, no other's, after a
/// `SNAP` of no row at now's place, and a found start's `SNAP` at the
/// place before it. Red with a commit beside the lens counted, a version's
/// start after its commit, or a time's search a batch off.
fn a_reader_starts_where_each_start_lies() -> Result<(), String> {
    let u1 = (&["u1"][..], &[][..]);
    // u1's records are at odd indexes 1 to 19, sequences 1 to 10.
    let cases: [Case<'_>; 9] = [
        (Start::Place, &[(slot("u1"), 4)], 5),
        (Start::Earliest, &[], 1),
        (Start::Back(1), &[], 10),
        (Start::Back(3), &[], 8),
        (Start::Back(2), &[(slot("u1"), 6)], 5),
        (Start::Version(Version::new(0, 7).unwrap()), &[], 7),
        (Start::Version(Version::new(0, 10).unwrap()), &[], 10),
        (Start::Time(T + 12), &[], 7),
        (Start::Time(T + 18), &[], 10),
    ];
    for ring in [1 << 20, 1] {
        for (k, (start, cursor, first)) in cases.into_iter().enumerate() {
            let (mut l, log) = model(20, ring);
            let fx = reader(&mut l, 1, u1, start, Until::Never, cursor);
            let (seqs, snaps, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
            let want: Vec<u64> = (first..=10).collect();
            check(seqs == want, &format!("case {k}, ring {ring}: got {seqs:?}, want {want:?}"))?;
            check(end.is_none(), &format!("case {k}: ended {end:?}"))?;
            check(snaps.first() == Some(&Some(10)), &format!("case {k}: the first SNAP {snaps:?}"))?;
            let found = matches!(start, Start::Back(_) | Start::Version(_) | Start::Time(_));
            let second = if found { vec![Some(10), Some(first - 1)] } else { vec![Some(10)] };
            check(snaps == second, &format!("case {k}, ring {ring}: the SNAPs {snaps:?}, want {second:?}"))?;
        }
    }
    Ok(())
}

/// A time's search below the ring meets Raft's own entries, which have no
/// time: each reads as the entry after it, so the search finds the first
/// batch stamped after the time wherever the empty entries lie
/// (`log-reader.4`). The model's log with the entry at `gap` empty: red
/// when an empty entry reads as past the time, which starts the reader
/// at it with batches stamped before the time after it.
fn a_time_search_reads_an_empty_entry_as_the_next() -> Result<(), String> {
    let u1 = (&["u1"][..], &[][..]);
    for (gap, time, first) in [(10, 13, 8), (12, 13, 8), (14, 12, 7), (19, 15, 9)] {
        let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
        load(&mut l, &[(slot("u1"), 0), (slot("u2"), 0)]);
        let mut log = Vec::new();
        for i in 1..=20u64 {
            let key = if i % 2 == 1 { "u1" } else { "u2" };
            let b = if i == gap { Vec::new() } else { batch(&[rec(i.div_ceil(2), key, 0)], T + i) };
            apply_at(&mut l, &b, i);
            log.push((i, b));
        }
        let fx = reader(&mut l, 1, u1, Start::Time(T + time), Until::Never, &[]);
        let (seqs, _, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
        let want: Vec<u64> = (first..=10).filter(|&q| gap % 2 == 0 || q != gap.div_ceil(2)).collect();
        check(
            seqs == want && end.is_none(),
            &format!("empty at {gap}, time {time}: got {seqs:?} then {end:?}, want {want:?}"),
        )?;
    }
    Ok(())
}

/// A row's reader from a place below the ring reads its own slot alone,
/// so a cut that lies above its place only in another slot loses it
/// nothing: it reads on from its place. Below the cut in its own slot, it
/// ends `expired`. Red when every slot of the cut is held to its place.
fn a_row_reader_past_the_cut_in_its_slot_reads_on() -> Result<(), String> {
    let u1 = (&["u1"][..], &[][..]);
    // The log from index 7: u1's and u2's sequences 1 to 3 are cut.
    let cut = [(slot("u1"), 3), (slot("u2"), 3)];
    for (from, want) in [(3, Some(4)), (5, Some(6)), (2, None)] {
        let (mut l, log) = model(20, 1);
        let fx = reader(&mut l, 1, u1, Start::Place, Until::Never, &[(slot("u1"), from)]);
        let (seqs, _, end) = got(&serve(&mut l, &fx, &log[6..], &cut, 2)?, 1);
        let ok = match want {
            Some(first) => seqs == (first..=10).collect::<Vec<_>>() && end.is_none(),
            None => seqs.is_empty() && end == Some(EXPIRED),
        };
        check(ok, &format!("from {from}: got {seqs:?} then {end:?}, want from {want:?}"))?;
    }
    Ok(())
}

/// `END` `end` at each end: a place, after a version's commit, and before
/// the first batch stamped past a time; in the ring and below it. Red
/// with an end a batch late.
fn a_reader_ends_at_each_end() -> Result<(), String> {
    let a = slot("u1");
    let at = |q| [(a, Version::new(0, q).unwrap())];
    let (p6, v8) = (at(6), Version::new(0, 8).unwrap());
    let cases: [(Until<&[Slot]>, u64); 3] = [(Until::Place(&p6), 6), (Until::Version(v8), 8), (Until::Time(T + 9), 5)];
    for ring in [1 << 20, 1] {
        for (end, last) in cases {
            let (mut l, log) = model(20, ring);
            let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Earliest, end, &[]);
            let (seqs, _, code) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
            let want: Vec<u64> = (1..=last).collect();
            check(seqs == want && code == Some(wire::code::END), &format!("{end:?}: {seqs:?} then {code:?}"))?;
        }
    }
    Ok(())
}

/// A count back past what the log keeps: from the log's start when it was
/// never cut; `expired` past a cut (`log-reader.3`). A version of another
/// partition in its slot, or past its slot's last change, ends
/// `bad-cursor` (pick 3, `positions.7`).
fn a_reader_past_the_log_or_of_another_partition() -> Result<(), String> {
    let (mut l, log) = model(20, 1);
    let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Back(40), Until::Never, &[]);
    let (seqs, _, end) = got(&serve(&mut l, &fx, &log, &[], 3)?, 1);
    check(seqs == (1..=10).collect::<Vec<_>>() && end.is_none(), &format!("never cut: {seqs:?}, {end:?}"))?;
    let (mut l, log) = model(20, 1);
    let fx = reader(&mut l, 1, (&["u1"], &[]), Start::Back(40), Until::Never, &[]);
    let (seqs, _, end) = got(&serve(&mut l, &fx, &log[6..], &[(slot("u1"), 3)], 3)?, 1);
    check(seqs.is_empty() && end == Some(EXPIRED), &format!("cut: {seqs:?}, {end:?}"))?;
    // `twin`'s records share u1's slot: its sequence 2 is not u1's.
    let (u1, other) = ("u1", twin("u1"));
    let mut l = links();
    load(&mut l, &[(slot(u1), 0)]);
    for (i, key) in [u1, &other, u1].into_iter().enumerate() {
        let i = u64::try_from(i).unwrap_or(0) + 1;
        apply_at(&mut l, &batch(&[rec(i, key, 1)], T + i), i);
    }
    for (q, code) in [(2, BAD_CURSOR), (9, BAD_CURSOR)] {
        let fx = reader(&mut l, q, (&[u1], &[]), Start::Version(Version::new(0, q).unwrap()), Until::Never, &[]);
        let (_, _, end) = got(&serve(&mut l, &fx, &[], &[], 2)?, q);
        check(end == Some(code), &format!("version {q}: {end:?}"))?;
    }
    Ok(())
}

/// A record of partition `key` at field path `path`, writing `value`, at
/// sequence `seq`.
fn rec_at(seq: u64, key: &str, path: &[&str], value: &[u8]) -> Vec<u8> {
    rec_in(seq, &[key], path, value)
}

/// A record of the row `rows` at field path `path`, writing `value`, at
/// sequence `seq`.
fn rec_in(seq: u64, rows: &[&str], path: &[&str], value: &[u8]) -> Vec<u8> {
    let mut rest = vec![0u8];
    put_varint(&mut rest, seq);
    put_u64(&mut rest, 9);
    put_varint(&mut rest, seq);
    put_varint(&mut rest, seq);
    let rows: Vec<Step<'_>> = rows.iter().map(|k| Step::Text(k)).collect();
    put_steps(&mut rest, &rows);
    let path: Vec<Step<'_>> = path.iter().map(|k| Step::Text(k)).collect();
    put_steps(&mut rest, &path);
    rest.extend_from_slice(value);
    let mut out = Vec::new();
    put_varint(&mut out, len64(&rest));
    out.extend_from_slice(&rest);
    out
}

/// A count back on a field (`log-reader.8`): a record at or below it
/// counts, as does an object from above; a record beside it does not; a
/// plain value from above counts when it differs from the value before.
/// Red with a commit beside the lens counted, or a field's equal value
/// counted.
fn a_count_back_on_a_field_counts_its_changes() -> Result<(), String> {
    let obj = [8u8, 0];
    // Newest last: seq 6 at the field, 5 beside it, 4 the same plain value
    // as 3 above it, 2 another plain value, 1 an object from above.
    let recs: [Vec<u8>; 6] = [
        rec_at(1, "u1", &[], &obj),
        rec_at(2, "u1", &[], &int(4)),
        rec_at(3, "u1", &[], &int(5)),
        rec_at(4, "u1", &[], &int(5)),
        rec_at(5, "u1", &["b"], &int(1)),
        rec_at(6, "u1", &["a"], &int(1)),
    ];
    // Back 1: seq 6. Back 2: seq 3, as 4 and 5 count not. Back 3: seq 2.
    for ring in [1 << 20, 1] {
        for (n, first) in [(1, 6), (2, 3), (3, 2), (4, 1)] {
            let mut l = links_with(Dials { ring_cap: ring, ..Dials::default() });
            load(&mut l, &[(slot("u1"), 0)]);
            let mut log = Vec::new();
            for (i, r) in (1u64..).zip(&recs) {
                let b = batch(core::slice::from_ref(r), T + i);
                apply_at(&mut l, &b, i);
                log.push((i, b));
            }
            let fx = reader(&mut l, 1, (&["u1"], &["a"]), Start::Back(n), Until::Never, &[]);
            let (seqs, _, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
            let want: Vec<u64> = (first..=6).collect();
            check(seqs == want && end.is_none(), &format!("back {n}, ring {ring}: {seqs:?} {end:?}, want {want:?}"))?;
        }
    }
    Ok(())
}

/// The field log of picks 2 and 6's last point: one record a batch at
/// indexes 1 to 10, times `T + index`, `u1`'s sequences 1 to 9 and `u2`'s
/// 1 at index 2. Against the lens `[u1].a`: 1 an object from above, 3 a
/// write at the lens, 5 and 7 below it, 4, 6 and 8 beside it, 9 and 10
/// plain values from above. `u1`'s row now is its sequence 9, the 6.
fn field_log(ring_cap: u64) -> (Links, Vec<(u64, Vec<u8>)>) {
    let recs = [
        rec_at(1, "u1", &[], &[8, 0]),
        rec_at(1, "u2", &[], &int(1)),
        rec_at(2, "u1", &["a"], &int(2)),
        rec_at(3, "u1", &["b"], &int(3)),
        rec_at(4, "u1", &["a", "x"], &int(4)),
        rec_at(5, "u1", &["b"], &int(5)),
        rec_at(6, "u1", &["a", "x"], &int(6)),
        rec_at(7, "u1", &["b"], &int(7)),
        rec_at(8, "u1", &[], &int(5)),
        rec_at(9, "u1", &[], &int(6)),
    ];
    logged(ring_cap, &["u1", "u2"], &recs)
}

/// A walk that meets the log's start: below a row, for the lens's whole
/// value from a place before now, it ends `expired` where the log was cut
/// in the reader's slot, since the value is gone, whether the place lies
/// below the cut or only the value does; a count back too far does too.
/// Where the cut holds other slots alone, both start at the log's start.
/// Red when the walk below a row starts at the log's start past a cut
/// (it skips what was cut without a word), or when a cut of another slot
/// ends a row's reader.
fn a_walk_that_meets_a_cut_ends_expired() -> Result<(), String> {
    let lens = (&["u1"][..], &["a"][..]);
    let cut = [(slot("u1"), 3), (slot("u2"), 1)];
    for (start, cursor) in [(Start::Place, 1), (Start::Place, 5)] {
        let (mut l, log) = field_log(1);
        let fx = reader(&mut l, 1, lens, start, Until::Never, &[(slot("u1"), cursor)]);
        let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[4..], &cut, 2, &field_rows())?, 1);
        check(seqs.is_empty() && end == Some(EXPIRED), &format!("from {cursor} past the cut: {seqs:?} then {end:?}"))?;
    }
    // The whole value above the cut: read as without it.
    let (mut l, log) = field_log(1);
    let fx = reader(&mut l, 1, lens, Start::Back(1), Until::Never, &[]);
    let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[4..], &cut, 2, &field_rows())?, 1);
    check(seqs == [9] && end.is_none(), &format!("a count back of 1 past the cut: {seqs:?} then {end:?}"))?;
    // u2's two records alone are cut: u1's reader misses nothing.
    let recs = [rec_at(1, "u2", &[], &int(1)), rec_at(2, "u2", &[], &int(2)), rec_at(1, "u1", &[], &int(3))];
    let recs = [&recs[..], &[rec_at(2, "u1", &["a"], &int(4))]].concat();
    for (lens, start, cursor) in
        [((&["u1"][..], &[][..]), Start::Back(5), &[][..]), (lens, Start::Place, &[(slot("u1"), 0)][..])]
    {
        let (mut l, log) = logged(1, &["u1", "u2"], &recs);
        let fx = reader(&mut l, 1, lens, start, Until::Never, cursor);
        let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log[2..], &[(slot("u2"), 2)], 2, &[])?, 1);
        check(seqs == [1, 2] && end.is_none(), &format!("{start:?}, u2 cut alone: {seqs:?} then {end:?}"))?;
    }
    Ok(())
}

/// A found start's `SNAP` places each slot the walk did not meet where
/// the walk began, at the call: a batch applied while the log is read is
/// past that place, so the reader takes it. u1 has no record at the
/// call; its first comes while the walk reads the log below the ring.
/// Red when the place is the slot's as the start is found: the reader
/// would be placed past u1's first record and drop it.
fn a_found_start_is_placed_as_at_the_call() -> Result<(), String> {
    let recs: Vec<Vec<u8>> = (1..=4).map(|q| rec(q, "u2", 0)).collect();
    for start in [Start::Back(3), Start::Time(T)] {
        let (mut l, mut log) = logged(1, &["u1", "u2"], &recs);
        let fx = reader(&mut l, 1, (&["u1"], &[]), start, Until::Never, &[]);
        let b = batch(&[rec(1, "u1", 0)], T + 5);
        apply_at(&mut l, &b, 5);
        log.push((5, b));
        let (seqs, snaps, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
        let ok = seqs == [1] && snaps == [Some(0), Some(0)] && end.is_none();
        check(ok, &format!("{start:?}: fed {seqs:?}, the SNAPs' places {snaps:?}, {end:?}"))?;
    }
    Ok(())
}

/// A reader whose end lies at the last entry fed below the ring: it gets
/// `END` `end` and is gone once that is framed, as one ending anywhere
/// else. Red when the feed's join to the ring makes it live again after
/// its end: it would stay, out of its group, as the ring went on.
fn an_end_at_the_logs_last_entry_ends_the_reader() -> Result<(), String> {
    // u1's sequence 10 is at index 19, the last below the ring of one.
    let end = [(slot("u1"), Version::new(0, 9).unwrap())];
    for (start, cursor, first) in [(Start::Earliest, &[][..], 1), (Start::Place, &[(slot("u1"), 2)][..], 3)] {
        let (mut l, log) = model(20, 1);
        let fx = reader(&mut l, 1, (&["u1"], &[]), start, Until::Place(&end), cursor);
        let (seqs, _, code) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
        let ok = seqs == (first..=9).collect::<Vec<_>>() && code == Some(wire::code::END) && !l.has(L1, 1);
        check(ok, &format!("{start:?}: {seqs:?} then {code:?}, still there {}", l.has(L1, 1)))?;
    }
    Ok(())
}

/// A group of the partitions `keys`, a ring of `ring_cap`, that applied
/// `recs`, one a batch, at indexes from 1, times `T + index`: the log.
fn logged(ring_cap: u64, keys: &[&str], recs: &[Vec<u8>]) -> (Links, Vec<(u64, Vec<u8>)>) {
    let mut l = links_with(Dials { ring_cap, ..Dials::default() });
    load(&mut l, &keys.iter().map(|k| (slot(k), 0)).collect::<Vec<_>>());
    let mut log = Vec::new();
    for (i, r) in (1u64..).zip(recs) {
        let b = batch(core::slice::from_ref(r), T + i);
        apply_at(&mut l, &b, i);
        log.push((i, b));
    }
    (l, log)
}

/// The field log's rows now, as Node's walk gives them.
fn field_rows() -> Vec<Row> {
    vec![(key("u1"), 9, int(6)), (key("u2"), 1, int(1))]
}

/// A depth 2 row key's list.
fn row_key(steps: &[&str]) -> Vec<u8> {
    let steps: Vec<Step<'_>> = steps.iter().map(|k| Step::Text(k)).collect();
    let mut out = Vec::new();
    put_steps(&mut out, &steps);
    out
}

/// A depth 2 log of partition `u1`: 1 the row `[u1, r1]` an object, 2
/// the row `[u1, r2]` beside it, 3 a write below `[u1, r1].a`.
fn depth_two(ring_cap: u64) -> (Links, Vec<(u64, Vec<u8>)>) {
    let recs = [
        rec_in(1, &["u1", "r1"], &[], &[8, 0]),
        rec_in(2, &["u1", "r2"], &[], &int(2)),
        rec_in(3, &["u1", "r1"], &["a", "x"], &int(3)),
    ];
    logged(ring_cap, &["u1"], &recs)
}

/// A `SNAP` as its rows and its place.
type Told = (Vec<Row>, Vec<(u16, u64)>);

/// Each `SNAP` a reader got, in order; an error for one that is not one
/// part, first and last.
fn snaps(msgs: &[Msg], sub: u64) -> Result<Vec<Told>, String> {
    let mut out = Vec::new();
    for m in msgs {
        if let Msg::Snap { sub: s, first, last, place, rows, .. } = m {
            if *s == sub {
                check(*first && *last, &format!("sub {sub}: a SNAP in parts"))?;
                out.push((rows.clone(), place.clone().unwrap_or_default()));
            }
        }
    }
    Ok(out)
}

/// Whether each `SNAP` a reader got came before its first `DELTA`.
fn snaps_first(msgs: &[Msg], sub: u64) -> bool {
    let mut mine =
        msgs.iter().filter(|m| matches!(m, Msg::Snap { sub: s, .. } | Msg::Delta { sub: s, .. } if *s == sub));
    !mine.by_ref().skip_while(|m| matches!(m, Msg::Snap { .. })).any(|m| matches!(m, Msg::Snap { .. }))
}

/// Pick 2 (`log-reader.7`): below a row a reader's first `SNAP` holds
/// that row as a one-time read's picture gives it, one part, at now; at a
/// row it holds none, as built, and a row not there gives none. At depth
/// 2 it holds its row alone, not its partition's others. Then it goes
/// live. Red with a first `SNAP` below a row of no row.
fn a_first_snap_below_a_row_holds_its_row() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    for ring in [1 << 20, 1] {
        for (lens, want) in [(&["a"][..], &field_rows()[..1]), (&[][..], &[][..])] {
            let (mut l, log) = field_log(ring);
            let fx = reader(&mut l, 1, (&["u1"], lens), Start::Place, Until::Never, &[]);
            let got = snaps(&serve_with(&mut l, &fx, &log, &[], 2, &field_rows())?, 1)?;
            check(got == [(want.to_vec(), vec![(a, 9)])], &format!("lens {lens:?}, ring {ring}: {got:?}"))?;
            apply_at(&mut l, &batch(&[rec_at(10, "u1", &["a"], &int(7))], T + 11), 11);
            let seqs = seqs_of(&drain(&mut l)?, 1);
            check(seqs == [10], &format!("lens {lens:?}, ring {ring}: then {seqs:?}"))?;
        }
        let (mut l, log) = field_log(ring);
        let fx = reader(&mut l, 1, (&["u2"], &["a"]), Start::Place, Until::Never, &[]);
        let got = snaps(&serve_with(&mut l, &fx, &log, &[], 2, &field_rows()[..1])?, 1)?;
        check(got == [(Vec::new(), vec![(b, 1)])], &format!("a row not there, ring {ring}: {got:?}"))?;
        let (mut l, log) = depth_two(ring);
        let rows = [(row_key(&["u1", "r1"]), 3, int(3)), (row_key(&["u1", "r2"]), 2, int(2))];
        let fx = reader(&mut l, 1, (&["u1", "r1"], &["a"]), Start::Place, Until::Never, &[]);
        let got = snaps(&serve_with(&mut l, &fx, &log, &[], 2, &rows)?, 1)?;
        check(got == [(rows[..1].to_vec(), vec![(a, 3)])], &format!("depth 2, ring {ring}: {got:?}"))?;
    }
    Ok(())
}

/// Pick 6's last point: below a row a start before now is fed from the
/// last record at or before it that gives the lens's whole value (a whole
/// row, a remove, or a write at or above the lens), or from the log's
/// start where the walk meets that first. A found start's second `SNAP`
/// names the place before the start, after the first `SNAP` and before
/// any `DELTA`; a place's start, its own place told, has none. In the ring
/// and below it, a top part at a time, and while its picture waits.
/// Red with the feed from the start, a record beside the lens taken for
/// its whole value, the place of an entry the walk met past the start, or
/// a reader owed runs while it looks for its start.
fn a_feed_below_a_row_begins_at_its_whole_value() -> Result<(), String> {
    let a = slot("u1");
    let v = |q| Start::Version(Version::new(0, q).unwrap());
    // A start, its cursor, the first sequence fed (10: none) and the
    // second `SNAP`'s place, if it has one.
    let cases: [(Start, &[Seq], u64, Option<u64>); 18] = [
        (Start::Back(1), &[], 9, Some(8)),
        (Start::Back(2), &[], 8, Some(7)),
        (Start::Back(3), &[], 2, Some(5)),
        (Start::Back(4), &[], 2, Some(3)),
        (Start::Back(5), &[], 2, Some(1)),
        (Start::Back(6), &[], 1, Some(0)),
        (Start::Back(7), &[], 1, Some(0)),
        (Start::Back(2), &[(a, 6)], 2, Some(3)),
        (v(4), &[], 2, Some(3)),
        (v(3), &[], 2, Some(2)),
        (v(9), &[], 9, Some(8)),
        (Start::Time(T + 6), &[], 2, Some(5)),
        (Start::Time(T + 4), &[], 2, Some(3)),
        (Start::Place, &[(a, 5)], 2, None),
        (Start::Place, &[(a, 8)], 8, None),
        (Start::Place, &[(a, 9)], 10, None),
        (Start::Place, &[], 10, None),
        (Start::Earliest, &[], 1, None),
    ];
    for ring in [1 << 20, 1] {
        for (k, (start, cursor, first, second)) in cases.into_iter().enumerate() {
            let (mut l, log) = field_log(ring);
            let fx = reader(&mut l, 1, (&["u1"], &["a"]), start, Until::Never, cursor);
            let msgs = serve_with(&mut l, &fx, &log, &[], 2, &field_rows())?;
            let (seqs, _, end) = got(&msgs, 1);
            let want: Vec<u64> = (first..=9).collect();
            let at = format!("case {k} ({start:?}), ring {ring}");
            check(seqs == want && end.is_none(), &format!("{at}: fed {seqs:?}, {end:?}; want {want:?}"))?;
            let places: Vec<Vec<(u16, u64)>> = snaps(&msgs, 1)?.into_iter().map(|s| s.1).collect();
            let mut told = vec![vec![(a, 9)]];
            told.extend(second.map(|q| vec![(a, q)]));
            check(places == told, &format!("{at}: the SNAPs' places {places:?}, want {told:?}"))?;
            check(snaps_first(&msgs, 1), &format!("{at}: a SNAP after a DELTA"))?;
        }
        // A row beside the lens's, of its partition, gives it no value.
        let (mut l, log) = depth_two(ring);
        let fx = reader(&mut l, 1, (&["u1", "r1"], &["a"]), Start::Back(1), Until::Never, &[]);
        let (seqs, _, _) = got(&serve_with(&mut l, &fx, &log, &[], 2, &[])?, 1);
        check(seqs == [1, 2, 3], &format!("depth 2, ring {ring}: fed {seqs:?}"))?;
    }
    // While its picture waits for Node's walk, the ring drops batches past
    // its start: a start looked for is found all the same, and one at now
    // reads them from the log after its last part.
    for (start, first) in [(Start::Back(3), 2), (Start::Place, 10)] {
        let (mut l, mut log) = field_log(1);
        let mut fx = reader(&mut l, 1, (&["u1"], &["a"]), start, Until::Never, &[]);
        for (i, seq) in [(11, 10), (12, 11)] {
            let b = batch(&[rec_at(seq, "u1", &["a"], &int(7))], T + i);
            fx.list.extend(apply_at(&mut l, &b, i).list);
            log.push((i, b));
        }
        let (seqs, _, end) = got(&serve_with(&mut l, &fx, &log, &[], 2, &field_rows())?, 1);
        let want: Vec<u64> = (first..=11).collect();
        check(seqs == want && end.is_none(), &format!("{start:?}, its picture waiting: {seqs:?}, {end:?}"))?;
    }
    Ok(())
}

/// A reader whose lens is a row at depth 2 reads its partition, as a
/// partition's link does: its runs are the partition's (`log-reader.6`),
/// and a version of the partition is its own (`positions.7`). Red with
/// the partition taken as the row's two steps.
fn a_reader_at_depth_2_reads_its_partition() -> Result<(), String> {
    let v2 = Start::Version(Version::new(0, 2).unwrap());
    for ring in [1 << 20, 1] {
        for (start, want) in [(Start::Earliest, &[1, 2, 3][..]), (v2, &[2, 3][..])] {
            let (mut l, log) = depth_two(ring);
            let fx = reader(&mut l, 1, (&["u1", "r1"], &[]), start, Until::Never, &[]);
            let (seqs, _, end) = got(&serve(&mut l, &fx, &log, &[], 2)?, 1);
            check(seqs == want && end.is_none(), &format!("{start:?}, ring {ring}: {seqs:?}, {end:?}"))?;
        }
    }
    Ok(())
}

/// `Err(why)` unless `ok`.
fn check(ok: bool, why: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(why.into())
    }
}

/// The bound (spec/LOG.md, "The lines"): a count back below the ring walks
/// the log a top part at a time, on a row and below it. Each ask is a top
/// part below the first index of the one before, asked only once that one
/// is walked, so one ask waits at a time and the reader's queue holds
/// nothing till the start is found. Red with a top part asked before the
/// last was walked.
fn a_walk_back_holds_one_top_part() -> Result<(), String> {
    for path in [&[][..], &["a"][..]] {
        let (mut l, log) = model(40, 1);
        let fx = reader(&mut l, 1, (&["u1"], path), Start::Back(15), Until::Never, &[]);
        drain(&mut l)?;
        walk_back(&mut l, fx, &log).map_err(|e| format!("lens path {path:?}: {e}"))?;
    }
    Ok(())
}

/// [`a_walk_back_holds_one_top_part`]'s walk, from the reader's first ask.
fn walk_back(l: &mut Links, mut fx: Effects, log: &[(u64, Vec<u8>)]) -> Result<(), String> {
    let mut below = 40;
    for _ in 0..40 {
        let asks = asks_of(&fx);
        check(asks.len() == 1, &format!("one ask at a time: {asks:?}"))?;
        let (_, to, ask) = asks[0];
        if ask != Ask::Top {
            // The start is found: u1's 15th commit back is sequence 6, at
            // 11, a whole row.
            check((to, ask) == (40, Ask::From(11)), &format!("the feed from the start: {asks:?}"))?;
            return Ok(());
        }
        check(to == below, &format!("a top part below {below}: {to}"))?;
        check(l.waiting(L1) == 0, "nothing queued while the walk goes on")?;
        let part: Vec<&(u64, Vec<u8>)> = log.iter().filter(|e| e.0 < to).rev().take(3).collect();
        let first = part.last().map_or(to, |e| e.0);
        fx = step(l, Input::LogFrom { link: L1, sub: 1, first, slots: &[], seqs: &[] });
        for (index, b) in part.into_iter().rev() {
            check(asks_of(&fx).is_empty(), "no ask before the part is walked")?;
            fx = step(l, Input::Past { link: L1, sub: 1, batch: b, applied: *index });
        }
        below = first;
    }
    Err("the walk never found its start".into())
}
