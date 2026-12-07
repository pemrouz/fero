//! The door (DESIGN 2.4), as step B1 builds it.
//!
//! - each of the twelve inputs reaches its own function; each one not built
//!   yet panics, naming the input and the step that builds it. Since step
//!   B4 the apply is built (`tests/apply.rs`), since B5 the asks
//!   (`tests/judge.rs`), since B6 the seal, the append and the commit
//!   (`tests/tail.rs`), since B7 the gain, the loss, the drop and the cut
//!   (`tests/lead.rs`), and since B8 the take and listen
//!   (`tests/window.rs`), so one is left;
//! - a step clears the effects it is given before it does anything, and a
//!   clear keeps each buffer's room;
//! - a group's slots are a power of two from 1 to 65,536;
//! - a new group's views show nothing, and with the `tally` feature its
//!   counts are all zero;
//! - with the `switch` feature, a test's group has every rule on, whatever
//!   `RULE_OFF` says in the shell or a rule switched off before it.
//!
//! As each later step builds an input, its row here leaves and that step's
//! own tests take over.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::{Answer, Chunks, Effects, EndItem, GroupOpts, Input, Reply, TableItem};

mod common;
use common::group;

fn opts(slots: u32) -> GroupOpts {
    GroupOpts { resource: [7; 16], group: 0, slots, held: (0, slots) }
}

/// The message a closure panicked with, or none if it returned.
fn panic_text(f: impl FnOnce()) -> Option<String> {
    let err = catch_unwind(AssertUnwindSafe(f)).err()?;
    if let Some(s) = err.downcast_ref::<String>() {
        return Some(s.clone());
    }
    Some(err.downcast_ref::<&str>().map_or_else(String::new, |s| (*s).to_string()))
}

/// Each input not built yet, the name its panic gives and the step that
/// builds it (DESIGN 2.2 and 6). `Apply` is built at step B4, `Asks` at
/// step B5, `Seal`, `Appended` and `Committed` at step B6, `Gained`,
/// `Lost`, `Dropped` and `Cut` at step B7, and `Take` and `Listen` at step
/// B8.
fn inputs() -> Vec<(Input<'static>, &'static str, &'static str)> {
    vec![(Input::HandIn(&[1, 2]), "HandIn", "D2")]
}

#[test]
fn each_input_not_built_names_itself_and_its_step() {
    let all = inputs();
    assert_eq!(all.len(), 1, "the door has twelve inputs, and eleven are built");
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
/// the model's new copy does (the leader-path page's E12), so the
/// simulator's monitors compare the two from the start. It has counted
/// nothing; then its table and its log end each read every slot's
/// sequence once, and are counted (PK7); and a read by key hashes its key
/// once and finds nothing, counted too (CP3, CP4).
#[test]
fn a_new_group_shows_nothing_but_its_slots_and_time_at_0() {
    let o = GroupOpts { resource: [3; 16], group: 5, slots: 64, held: (0, 64) };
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

/// Set in the copy of this test binary that
/// `every_rule_is_on_whatever_the_shell_says` runs.
#[cfg(feature = "switch")]
const COPY: &str = "KERNEL_DOOR_TEST_COPY";

#[cfg(feature = "switch")]
#[test]
fn every_rule_is_on_in_a_door_test() {
    // A run of the whole workspace builds the kernel with `switch`, and
    // `rule` with the runner's `switch-env`, since Cargo unifies features.
    // Then the first marker a test reaches reads `RULE_OFF` from the shell,
    // and a stray variable could turn a door test red. The review of step
    // B1 saw that happen with a marker planted. A group made as the tests
    // here make one has every rule on, whatever the shell says.
    //
    // In the copy of the binary the next test runs, this test runs alone,
    // so it may switch a rule off: first `row-store.1` is made off, read
    // from `RULE_OFF` when `switch-env` is built in, else switched off by
    // hand. So the copy fails, with or without `switch-env`, if `group`
    // does not switch every rule on.
    if std::env::var_os(COPY).is_some() {
        if rule::on(rule::hash("row-store.1")) {
            rule::switch_off("row-store.1");
        }
        assert!(!rule::on(rule::hash("row-store.1")), "row-store.1 is on before the group is made");
    }
    let _ = group(&opts(1));
    for id in ["row-store.1", "writer-judging.1", "judged-writes.4", "stream-numbers.5"] {
        assert!(rule::on(rule::hash(id)), "{id} is off in a door test");
    }
}

#[cfg(feature = "switch")]
#[test]
fn every_rule_is_on_whatever_the_shell_says() {
    // The test above bites in a plain run only in a process of its own,
    // with `RULE_OFF` set: this test runs it so, in a copy of this binary,
    // and no shell variable is needed. The check of step B1's fixes found
    // that the test above failed only when the shell set `RULE_OFF`, which
    // no gate does.
    if std::env::var_os(COPY).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "every_rule_is_on_in_a_door_test", "--test-threads", "1"])
        .env(COPY, "1")
        .env("RULE_OFF", "row-store.1")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains(" 1 passed;"), "the copy with RULE_OFF set:\n{text}");
}
