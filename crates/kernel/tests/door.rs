//! The door (DESIGN 2.4).
//!
//! - each input reaches its own function, held by a test file of its own:
//!   the apply (`tests/apply.rs`), the asks (`tests/judge.rs`), the seal,
//!   the append and the commit (`tests/tail.rs`), the gain, the loss, the
//!   drop and the cut (`tests/lead.rs`), the take and listen
//!   (`tests/window.rs`), the call (`tests/calls.rs`) and the hand-in
//!   (`tests/hand.rs`);
//! - a step clears the effects it is given before it does anything, and a
//!   clear keeps each buffer's room;
//! - a group's slots are a power of two from 1 to 65,536;
//! - a new group's views show nothing, and with the `tally` feature its
//!   counts are all zero.

use kernel::{Answer, CallEnd, Chunks, Effects, EndItem, GroupOpts, HandAnswer, Input, Reply, Span, TableItem};

mod common;
use common::{group, panic_text};

fn opts(slots: u32) -> GroupOpts {
    GroupOpts { resource: [7; 16], group: 0, slots, held: (0, slots), key: kernel::index::Key::FIXED }
}

fn filled() -> Effects {
    let reply = Reply { link: 1, tag: 2, ask: 3, session: 4 };
    let mut fx = Effects::new();
    fx.answers.push(Answer { reply, copy: 1, code: 0, version: None, current: None, skipped: false, server: None });
    fx.batch.extend_from_slice(&[1, 2, 3]);
    fx.arena.extend_from_slice(&[4, 5]);
    fx.calls.push(kernel::CallUp { reply, term: 1 });
    fx.listened = true;
    fx.made = 3;
    fx.hands.push(HandAnswer { answer: 0, number: 1 });
    fx.ends.push(CallEnd { answer: 0, value: Span { at: 0, len: 2 }, places: Span::default() });
    fx.results.extend_from_slice(&[6, 7]);
    fx
}

fn is_empty(fx: &Effects) -> bool {
    let empty = fx.answers.is_empty() && fx.batch.is_empty() && fx.notices.is_empty() && fx.arena.is_empty();
    let empty = empty && fx.calls.is_empty() && !fx.listened && fx.made == 0;
    empty && fx.hands.is_empty() && fx.ends.is_empty() && fx.results.is_empty()
}

#[test]
fn clear_empties_and_keeps_room() {
    let mut fx = filled();
    let room = |fx: &Effects| {
        let first = (fx.answers.capacity(), fx.batch.capacity(), fx.arena.capacity(), fx.calls.capacity());
        (first, fx.hands.capacity(), fx.ends.capacity(), fx.results.capacity())
    };
    let before = room(&fx);
    fx.clear();
    assert!(is_empty(&fx));
    assert_eq!(before, room(&fx));
}

#[test]
fn a_step_clears_the_effects_first() {
    let mut g = group(&opts(1));
    let mut c = Chunks::new();
    let mut fx = filled();
    // A hand-in of one byte does not read, which stops the step by name
    // (`tests/hand.rs`), after the clear.
    assert!(panic_text(|| g.step(&mut c, Input::HandIn(&[1]), &mut fx)).is_some());
    assert!(is_empty(&fx), "the step cleared what the last one gave");
    // A take that gives nothing clears them too.
    let mut fx = filled();
    g.step(&mut c, Input::Take, &mut fx);
    assert!(is_empty(&fx), "the take cleared what the last step gave");
}

#[test]
fn slots_are_a_power_of_two_up_to_65536() {
    for slots in [1, 2, 4096, 65_536] {
        assert_eq!(group(&opts(slots)).opts().slots, slots);
    }
    for slots in [0, 3, 65_535, 65_537, 131_072, u32::MAX] {
        let text = panic_text(|| {
            let _ = group(&opts(slots));
        });
        let want = format!("kernel: a group's slots are a power of two from 1 to 65,536, not {slots}");
        assert_eq!(text.as_deref(), Some(want.as_str()));
    }
}

/// A new group holds no row, no stream and no open record. Its tables and
/// its log end show only each slot's sequence and writer time, all 0, as
/// the plain model's new copy does, so the simulator compares the two from
/// the start. It has counted
/// nothing; then its table and its log end each read every slot's
/// sequence once, and are counted (PK7); and a read by key hashes its key
/// once and finds nothing, counted too (CP3, CP4).
#[test]
fn a_new_group_shows_nothing_but_its_slots_and_time_at_0() {
    let o = GroupOpts { resource: [3; 16], group: 5, slots: 64, held: (0, 64), key: kernel::index::Key::FIXED };
    let g = group(&o);
    let c = Chunks::new();
    #[cfg(feature = "tally")]
    assert_eq!(g.tally(), kernel::Tally::default());
    assert_eq!(g.opts(), o);
    assert_eq!((g.applied(), g.taken()), (0, 0));
    let mut seen = 0u32;
    g.rows(&c, &mut |_, _, _| seen += 1);
    g.read_pass(&c, &mut |_, _, _, _| seen += 1);
    assert_eq!(seen, 0);
    let mut table = Vec::new();
    g.table(&mut |t| table.push(t));
    let mut want: Vec<_> = (0..64).map(|slot| TableItem::Seq { slot, seq: 0 }).collect();
    want.push(TableItem::Time(0));
    assert_eq!(table, want);
    let mut end = Vec::new();
    g.log_end(&c, &mut |e| end.push(format!("{e:?}")));
    let mut want: Vec<_> = (0..64).map(|slot| format!("{:?}", EndItem::Seq { slot, seq: 0 })).collect();
    want.push(format!("{:?}", EndItem::Time(0)));
    assert_eq!(end, want);
    assert_eq!(g.open(), (&[][..], 0));
    let mut waiting = 0;
    g.waiting(&mut |_| waiting += 1);
    assert_eq!(waiting, 0);
    #[cfg(feature = "tally")]
    assert_eq!(g.tally(), kernel::Tally { slots_reached: 2 * 64, ..kernel::Tally::default() });
    let mut out = Vec::new();
    assert_eq!(g.read(&c, b"any key", &mut out), None);
    assert_eq!(g.key_at(&c, 0, &mut out), None);
    #[cfg(feature = "tally")]
    {
        let t = g.tally();
        assert_eq!((t.hashes, t.index_finds, t.slots_reached), (1, 1, 2 * 64));
    }
}

#[cfg(feature = "tally")]
#[test]
fn judgements_clear_with_the_rest() {
    let mut fx = filled();
    fx.judged.push(kernel::Judged { verdict: kernel::Verdict::Gap, stamped: None, mark: 1 });
    let room = fx.judged.capacity();
    fx.clear();
    assert!(fx.judged.is_empty());
    assert_eq!(fx.judged.capacity(), room);
}
