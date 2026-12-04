//! The door (DESIGN 2.4), as step B1 builds it.
//!
//! - each of the twelve inputs reaches its own function, which is not built
//!   yet: the step panics, naming the input and the step that builds it;
//! - a step clears the effects it is given before it does anything, and a
//!   clear keeps each buffer's room;
//! - a group's slots are a power of two from 1 to 65,536;
//! - a new group's views show nothing, and with the `tally` feature its
//!   counts are all zero;
//! - with the `switch` feature, a test's group has every rule on, whatever
//!   `RULE_OFF` says in the shell.
//!
//! As each later step builds an input, its row here leaves and that step's
//! own tests take over.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::{Answer, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};

fn opts(slots: u32) -> GroupOpts {
    GroupOpts { resource: [7; 16], group: 0, slots }
}

/// A new group, made the way every test here makes one: with every rule
/// switched on first, when the switch is built in. A run of the whole
/// workspace builds it in, with the runner's `switch-env`, and then the
/// first marker reached would read `RULE_OFF` from the shell. Tests run on
/// threads that share the one switch, so none here switches a rule off.
fn group(o: &GroupOpts) -> Group {
    #[cfg(feature = "switch")]
    rule::switch_all_on();
    Group::new(o)
}

/// The message a closure panicked with, or none if it returned.
fn panic_text(f: impl FnOnce()) -> Option<String> {
    let err = catch_unwind(AssertUnwindSafe(f)).err()?;
    if let Some(s) = err.downcast_ref::<String>() {
        return Some(s.clone());
    }
    Some(err.downcast_ref::<&str>().map_or_else(String::new, |s| (*s).to_string()))
}

const TAIL: [Entry<'static>; 1] = [Entry { index: 1, term: 1, data: &[] }];

/// Each input, the name its panic gives and the step that builds it
/// (DESIGN 2.2 and 6).
fn inputs() -> Vec<(Input<'static>, &'static str, &'static str)> {
    vec![
        (Input::Asks(&[]), "Asks", "B5"),
        (Input::HandIn(&[1, 2]), "HandIn", "D2"),
        (Input::Seal { clock: 9 }, "Seal", "B6"),
        (Input::Appended { index: 1, term: 1 }, "Appended", "B6"),
        (Input::Dropped { target: Some(2), tail: &TAIL }, "Dropped", "B7"),
        (Input::Committed { index: 1 }, "Committed", "B6"),
        (Input::Apply(TAIL[0]), "Apply", "B4"),
        (Input::Gained { term: 2, tail: &TAIL }, "Gained", "B7"),
        (Input::Lost, "Lost", "B7"),
        (Input::Cut { from: 1 }, "Cut", "B7"),
        (Input::Take, "Take", "B8"),
        (Input::Listen(true), "Listen", "B8"),
    ]
}

#[test]
fn each_input_not_built_names_itself_and_its_step() {
    let all = inputs();
    assert_eq!(all.len(), 12, "the door has twelve inputs");
    for (input, name, step) in all {
        let mut g = group(&opts(16));
        let mut c = Chunks::new();
        let mut fx = Effects::new();
        let text = panic_text(|| g.step(&mut c, input, &mut fx));
        let want = format!("kernel: Input::{name} is not built yet; step {step} builds it (DESIGN 6)");
        assert_eq!(text.as_deref(), Some(want.as_str()), "{input:?}");
    }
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
    fx
}

fn is_empty(fx: &Effects) -> bool {
    let empty = fx.answers.is_empty() && fx.batch.is_empty() && fx.notices.is_empty() && fx.arena.is_empty();
    empty && fx.calls.is_empty() && !fx.listened && fx.made == 0
}

#[test]
fn clear_empties_and_keeps_room() {
    let mut fx = filled();
    let room = (fx.answers.capacity(), fx.batch.capacity(), fx.arena.capacity(), fx.calls.capacity());
    fx.clear();
    assert!(is_empty(&fx));
    assert_eq!(room, (fx.answers.capacity(), fx.batch.capacity(), fx.arena.capacity(), fx.calls.capacity()));
}

#[test]
fn a_step_clears_the_effects_first() {
    let mut g = group(&opts(1));
    let mut c = Chunks::new();
    let mut fx = filled();
    assert!(panic_text(|| g.step(&mut c, Input::Take, &mut fx)).is_some());
    assert!(is_empty(&fx), "the step cleared what the last one gave");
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

#[test]
fn a_new_group_shows_nothing() {
    let o = GroupOpts { resource: [3; 16], group: 5, slots: 64 };
    let g = group(&o);
    let c = Chunks::new();
    assert_eq!(g.opts(), o);
    assert_eq!((g.applied(), g.taken()), (0, 0));
    let mut seen = 0u32;
    g.rows(&c, &mut |_, _, _| seen += 1);
    g.table(&mut |_| seen += 1);
    g.log_end(&c, &mut |_| seen += 1);
    g.read_pass(&c, &mut |_, _, _, _| seen += 1);
    assert_eq!(seen, 0);
    assert_eq!(g.read(&c, b"any key"), None);
    assert_eq!(g.key_at(&c, 0), None);
    #[cfg(feature = "tally")]
    assert_eq!(g.tally(), kernel::Tally::default());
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

#[cfg(feature = "switch")]
#[test]
fn every_rule_is_on_in_a_door_test() {
    // A run of the whole workspace builds the kernel with `switch`, and
    // `rule` with the runner's `switch-env`, since Cargo unifies features.
    // Then the first marker a test reaches reads `RULE_OFF` from the shell,
    // and a stray variable could turn a door test red or hide a bite. The
    // review of step B1 saw that happen with a marker planted. A group made
    // as the tests here make one has every rule on, whatever the shell says.
    let _ = group(&opts(1));
    for id in ["row-store.1", "writer-judging.1", "judged-writes.4", "stream-numbers.5"] {
        assert!(rule::on(rule::hash(id)), "{id} is off in a door test");
    }
}
