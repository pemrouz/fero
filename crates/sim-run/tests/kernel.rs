//! The runner's kernel modes, each in a process of its own: what it prints
//! and how it ends. A process of its own because `kernel-events --off`
//! switches a rule off, and the switch is one for every thread of a test
//! run (the kernel's design, 4.4).

use std::process::Command;

/// Runs the runner with `args`: its exit code and its standard output.
fn run(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_sim-run")).args(args).output().expect("the runner runs");
    (out.status.code(), String::from_utf8(out.stdout).expect("the runner prints text"))
}

#[test]
fn the_event_tables_are_green_and_a_rule_no_marker_holds_does_not_bite() {
    let (code, out) = run(&["kernel-events"]);
    assert_eq!(code, Some(0));
    assert!(out.ends_with("ok kernel-events: 37 of 37 tables green\n"), "{out}");
    // No marker holds this id, so switched off it changes nothing: no table
    // goes red, and the run says the rule does not bite.
    let (code, out) = run(&["kernel-events", "--off", "no-such-rule.1"]);
    assert_eq!(code, Some(1));
    assert!(out.contains("table new-copy (E12): green, and green with no-such-rule.1 off\n"), "{out}");
    assert!(out.ends_with("FAIL kernel-events --off no-such-rule.1: no table goes red, of 37\n"), "{out}");
}

#[test]
fn the_first_red_line_names_the_step() {
    // Which tables an id turns red is pinned below. Here is the step at
    // which five of them go red first.
    let firsts: [(&str, &[(&str, &str)]); 2] = [
        // The marker at a call's end, its id's second site: off, a call
        // that ended behind a write not committed is answered in the step
        // its handler ends.
        ("writer-judging.10", &[("step-end (E3)", "an end behind a write not committed: ")]),
        // Off, a write behind a live call is taken where the page refuses it.
        (
            "stream-numbers.16",
            &[
                ("retry (E2)", "writer 1's next write to `p`, behind its live call: `retry` at once, "),
                ("retry-part (E2)", "its write to `p`, behind its live call: `retry` at once, "),
                ("retry-drop (E5)", "writer 1's write behind its call: `retry` at once, "),
                ("retry-loss (E9)", "its write behind the call: `retry` at once, "),
            ],
        ),
    ];
    for (id, tables) in firsts {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        for (table, step) in tables {
            assert!(out.contains(&format!("table {table}: green, and red with {id} off: {step}")), "{table}: {out}");
        }
    }
}

#[test]
fn every_kernel_rule_bites_in_its_pinned_tables_and_no_other() {
    // Every id with a marker in the kernel's source (the kernel's design,
    // 5.4 gate 10), switched off in turn, and the exact tables that go red:
    // each named table red, and as many red in all as are named, so no
    // other. An id the kernel's source holds and this list does not, or
    // the other way, is red too. A new copy stays green, since it applies
    // nothing. Node's ids, in its own files, reach no group table: each is
    // pinned as turning none red, and bites in a switched copy of
    // `tests/node.rs`, `tests/tape.rs`, `tests/sessions.rs`,
    // `tests/members.rs`, `tests/announce.rs`, `tests/credit.rs` or
    // `tests/log.rs` instead (the kernel's README, "Node, the tape and
    // the links"; no world runs a directory yet), and `methods-only`'s two in
    // one of `tests/nodes/methods.rs`. The source has a
    // folder, `src/consensus/`, walked too; its ids are Node's, and bite in
    // a switched copy of `tests/raft_door.rs`.
    let node_only: [&str; 36] = [
        "admission-credits.3",
        "client-sessions.14",
        "cluster-version.1",
        "dir-lease.7/give",
        "dir-lease.8/read",
        "input-recorder.1",
        "input-recorder.2",
        "input-recorder.3",
        "input-recorder.6",
        "link-pings.1",
        "link-pings.2",
        "link-pings.3",
        "link-pings.4",
        "link-pings.5",
        "links.1",
        "links.2",
        "links.3",
        "links.5",
        "links.7",
        "main-wake.1",
        "presence-rows.2",
        "presence-rows.3",
        "raft-config.15",
        "route-forward.1",
        "route-forward.2",
        "route-forward.3",
        "slot-table.3",
        "soft-directory.1",
        "soft-directory.3",
        "soft-directory.5",
        "subscribe.34",
        "subscribe.4",
        "subscribe.6",
        "write-surface.14",
        "write-surface.15",
        "writer-time.6",
    ];
    // Stage L's ids: no world of the simulator feeds a lapse, so each is
    // pinned as turning no table red, and bites in a switched copy of
    // `tests/lapse.rs` instead (the kernel's DESIGN 6, stage L).
    let unfed: [&str; 2] = ["client-sessions.5", "client-sessions.9"];
    // The full API's ids (spec/SURFACE.md 7.2 item 14): no world of the
    // simulator draws an op, a field's guard, a batch, a merge or a room
    // write, so each is pinned as turning no table red. A2's four bite in a
    // switched copy of the kernel's `tests/values.rs` instead,
    // and `field-records.1` and the two `room-write` ids in one of
    // `tests/expand.rs`; A3's ttl step's four (`writer-time.4`, `.5`,
    // `judged-writes.5` and `field-records.2`), as no world draws a ttl
    // or a touch, in one of `tests/ttl.rs`; the two `fence-tokens` ids,
    // as no world draws a lock, in one of `tests/fences.rs`; the three
    // `presence-rows` ids, as no world draws a tie, in one of
    // `tests/tied.rs`; `stream-rows.1`, as no world opens a stream, in one
    // of `tests/rowless.rs`; `raft-readindex.4`, as no world of the group
    // tables asks for a fresh read, in one of `tests/nodes/fresh.rs`;
    // `shape-rule.1`, as no world writes below a missing parent, in one of
    // `tests/parents.rs`; the two `app-judging` ids, as no resource of a
    // world has a check, in one of `tests/nodes/check.rs`;
    // `resource-shape.1`, as every open of a world says one shape, in one of
    // `tests/nodes/shape.rs`; the first two `resource-drop` ids, as no world
    // of the group tables drops a table, in one of `tests/nodes/drop.rs`.
    let undrawn: [&str; 24] = [
        "app-judging.1",
        "app-judging.2",
        "field-guards.1",
        "judged-writes.2",
        "judged-writes.3",
        "writer-judging.8",
        "field-records.1",
        "room-write.1",
        "room-write.2",
        "writer-time.4",
        "writer-time.5",
        "judged-writes.5",
        "field-records.2",
        "fence-tokens.1",
        "fence-tokens.2",
        "presence-rows.4",
        "presence-rows.5",
        "presence-rows.6",
        "raft-readindex.4",
        "resource-drop.1",
        "resource-drop.2",
        "resource-shape.1",
        "shape-rule.1",
        "stream-rows.1",
    ];
    // The seal at 1 MiB, the batch's half of `links.4` (spec/SHELL.md
    // 2.6): no world of the simulator fills a batch near 1 MiB, so it is
    // pinned as turning no table red, and bites in a switched copy of
    // `tests/raft_door.rs` instead (rows D27 to D29).
    let unfilled: [&str; 1] = ["links.4"];
    // `journal.7`'s marker at Node's storage append (spec/SHELL.md 5.1):
    // no table of the simulator's drives Node's own Raft, so it is pinned
    // as turning no table red, and bites in a switched copy of
    // `tests/raft_door.rs` instead (row D26).
    let unstored: [&str; 1] = ["journal.7"];
    // Slice 2's kernel files, built beside step HT and not yet called by
    // Node (spec/HEAL.md 6): no world of the simulator reaches them, so
    // each id is pinned as turning no table red, and bites in a switched
    // copy of its own plants test instead (`tests/members.rs`,
    // `tests/snap.rs`, `tests/home.rs`, `tests/heal.rs`,
    // `tests/quiet.rs`, `tests/found.rs`, `tests/full.rs`).
    let healing: [&str; 100] = [
        "clean-stop.1",
        "clean-stop.2",
        "clean-stop.3",
        "clean-stop.4",
        "clean-stop.5",
        "clean-stop.6",
        "clean-stop.7",
        "cluster-version.2",
        "cluster-version.3",
        "cluster-version.5",
        "disk-incarnation.1",
        "disk-incarnation.2",
        "error-shape.4",
        "fold-version.1",
        "fold-version.4",
        "fold-version.5",
        "fold-version.6",
        "genesis-conditional-create.2",
        "genesis-conditional-create.3",
        "genesis-conditional-create.4",
        "genesis-conditional-create.5",
        "genesis-conditional-create.6",
        "genesis-conditional-create.7",
        "genesis-conditional-create.8",
        "growth.1",
        "growth.2",
        "growth.3",
        "growth.4",
        "growth.5",
        "handback.1",
        "handback.2",
        "handback.3",
        "handback.4",
        "handback.5",
        "handback.6",
        "healing-self.1",
        "healing-self.10",
        "healing-self.11",
        "healing-self.12",
        "healing-self.14",
        "healing-self.15",
        "healing-self.16",
        "healing-self.17",
        "healing-self.19",
        "healing-self.2",
        "healing-self.20",
        "healing-self.3",
        "healing-self.4",
        "healing-self.6",
        "healing-self.7",
        "healing-self.8",
        "home-records.1",
        "journal.15",
        "judging-state.1",
        "learners.3",
        "meta-catalog.1",
        "meta-catalog.2",
        "meta-catalog.3",
        "meta-catalog.4",
        "meta-catalog.5",
        "meta-directory.1",
        "meta-directory.2",
        "meta-directory.3",
        "meta-directory.4",
        "meta-directory.7",
        "meta-members.1",
        "meta-members.2",
        "par-repair.1",
        "par-repair.2",
        "par-repair.3",
        "par-repair.4",
        "par-repair.5",
        "par-repair.6",
        "planner-hints.1",
        "planner-hints.2",
        "planner-hints.3",
        "planner-hints.4",
        "planner-hints.5",
        "planner-hints.6",
        "quiet-groups.1",
        "quiet-groups.2",
        "quiet-groups.3",
        "quiet-groups.4",
        "quiet-groups.5",
        "quiet-groups.6",
        "quiet-groups.7",
        "raft-prevote-checkquorum.7",
        "raft-snapshot.1",
        "raft-snapshot.4",
        "raft-snapshot.5",
        "raft-snapshot.9",
        "recover.1",
        "recover.2",
        "recover.3",
        "soft-directory.10",
        "tier.10",
        "tier.8",
        "watchdog.1",
        "watchdog.2",
        "watchdog.3",
    ];
    let pinned: [(&str, &[&str]); 41] = [
        (
            "batch-checksum.1",
            &[
                "call (E2)",
                "step (E3)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "step-drop (E5)",
                "retry-drop (E5)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "step-loss (E9)",
                "retry-loss (E9)",
                "mark-write (KM1)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "marks-of (KM6)",
                "mark-new-leader (KM7)",
            ],
        ),
        (
            "client-sessions.7",
            &["asks (E2)", "judge (E4)", "commit (E6)", "gain (E8)", "loss (E9)", "mark-refused (KM3)"],
        ),
        (
            "fold-all.1",
            &[
                "step (E3)",
                "drop (E5)",
                "apply-bytes (E7)",
                "apply-rows (E7)",
                "follower (E11)",
                "take (E13)",
                "listen (E13)",
                "reads (E13)",
                "mark-bare (KM4)",
            ],
        ),
        (
            "fold-all.2",
            &[
                "asks (E2)",
                "step (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "step-loss (E9)",
                "mark-bare (KM4)",
            ],
        ),
        (
            "judged-writes.1",
            &[
                "asks (E2)",
                "step (E3)",
                "judge (E4)",
                "drop (E5)",
                "commit (E6)",
                "gain (E8)",
                "loss (E9)",
                "mark-refused (KM3)",
            ],
        ),
        (
            "judged-writes.4",
            &[
                "asks (E2)",
                "step (E3)",
                "judge (E4)",
                "seal (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "mark-write (KM1)",
            ],
        ),
        ("judged-writes.6", &["step (E3)", "judge (E4)", "loss (E9)", "mark-refused (KM3)"]),
        ("method-steps.2", &["step (E3)"]),
        ("method-steps.4", &["step-clash (E3)"]),
        ("method-steps.5", &["step-end (E3)"]),
        (
            "record-key.1",
            &[
                "asks (E2)",
                "call (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "step (E3)",
                "step-clash (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "step-drop (E5)",
                "retry-drop (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "step-loss (E9)",
                "retry-loss (E9)",
                "mark-write (KM1)",
                "mark-repeat (KM2)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "mark-left-out (KM5)",
            ],
        ),
        (
            "row-store.1",
            &[
                "step (E3)",
                "judge (E4)",
                "apply-bytes (E7)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "follower (E11)",
                "take (E13)",
                "listen (E13)",
                "reads (E13)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
            ],
        ),
        ("row-store.2", &["drop (E5)", "apply-rows (E7)", "gain (E8)", "mark-bare (KM4)", "mark-new-leader (KM7)"]),
        ("row-store.3", &["reads (E13)"]),
        ("row-store.4", &["listen (E13)", "reads (E13)"]),
        ("row-store.9", &["apply-rows (E7)", "gain (E8)", "loss (E9)", "cut (E10)"]),
        (
            "row-version.1",
            &[
                "step (E3)",
                "drop (E5)",
                "apply-bytes (E7)",
                "apply-rows (E7)",
                "gain (E8)",
                "follower (E11)",
                "take (E13)",
                "listen (E13)",
                "reads (E13)",
                "mark-bare (KM4)",
            ],
        ),
        ("shape-rule.2", &["judge (E4)"]),
        ("shape-rule.3", &["judge (E4)"]),
        (
            "slot-sequence.1",
            &[
                "asks (E2)",
                "call (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "step (E3)",
                "step-end (E3)",
                "step-clash (E3)",
                "step-late (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "step-drop (E5)",
                "retry-drop (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "step-loss (E9)",
                "retry-loss (E9)",
                "mark-repeat (KM2)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
            ],
        ),
        ("srchi-marks.12", &["mark-bare (KM4)", "marks-of (KM6)", "mark-new-leader (KM7)"]),
        ("srchi-marks.14", &["marks-of (KM6)"]),
        ("srchi-marks.6", &["mark-refused (KM3)"]),
        ("stream-numbers.12", &["retry (E2)", "step (E3)", "step-clash (E3)", "step-drop (E5)", "step-loss (E9)"]),
        ("stream-numbers.13", &["step-late (E3)", "call-loss (E9)", "retry-loss (E9)"]),
        ("stream-numbers.16", &["retry (E2)", "retry-part (E2)", "retry-drop (E5)", "retry-loss (E9)"]),
        (
            "stream-numbers.4",
            &[
                "asks (E2)",
                "call (E2)",
                "call-copy (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "retry-drop (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "retry-loss (E9)",
                "mark-write (KM1)",
                "mark-repeat (KM2)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "mark-left-out (KM5)",
                "mark-new-leader (KM7)",
            ],
        ),
        (
            "stream-numbers.5",
            &[
                "call (E2)",
                "call-copy (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "step (E3)",
                "step-end (E3)",
                "step-clash (E3)",
                "step-late (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "step-drop (E5)",
                "retry-drop (E5)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "step-loss (E9)",
                "retry-loss (E9)",
                "mark-write (KM1)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "marks-of (KM6)",
                "mark-new-leader (KM7)",
            ],
        ),
        (
            "stream-numbers.6",
            &["asks (E2)", "call-gap (E2)", "judge (E4)", "gain (E8)", "mark-bare (KM4)", "marks-of (KM6)"],
        ),
        (
            "stream-numbers.7",
            &[
                "asks (E2)",
                "call-copy (E2)",
                "judge (E4)",
                "call-drop (E5)",
                "commit (E6)",
                "gain (E8)",
                "call-loss (E9)",
                "mark-write (KM1)",
                "mark-repeat (KM2)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "mark-new-leader (KM7)",
            ],
        ),
        (
            "stream-numbers.8",
            &[
                "asks (E2)",
                "call-copy (E2)",
                "judge (E4)",
                "call-drop (E5)",
                "commit (E6)",
                "gain (E8)",
                "call-loss (E9)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "mark-new-leader (KM7)",
            ],
        ),
        (
            "stream-numbers.9",
            &["asks (E2)", "judge (E4)", "seal (E5)", "commit (E6)", "gain (E8)", "mark-refused (KM3)"],
        ),
        ("writer-judging.1", &["judge (E4)", "gain (E8)"]),
        (
            "writer-judging.10",
            &[
                "asks (E2)",
                "call (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "step (E3)",
                "step-end (E3)",
                "step-clash (E3)",
                "judge (E4)",
                "drop (E5)",
                "call-drop (E5)",
                "step-drop (E5)",
                "retry-drop (E5)",
                "commit (E6)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "step-loss (E9)",
                "retry-loss (E9)",
                "mark-write (KM1)",
                "mark-repeat (KM2)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "mark-left-out (KM5)",
                "marks-of (KM6)",
                "mark-new-leader (KM7)",
            ],
        ),
        ("writer-judging.11", &["drop (E5)", "call-drop (E5)", "step-drop (E5)", "retry-drop (E5)"]),
        ("writer-judging.2", &["judge (E4)", "commit (E6)", "loss (E9)", "mark-refused (KM3)"]),
        ("writer-judging.3", &["retry-part (E2)", "call-drop (E5)", "loss (E9)", "call-loss (E9)", "retry-loss (E9)"]),
        (
            "writer-judging.5",
            &[
                "drop (E5)",
                "call-drop (E5)",
                "step-drop (E5)",
                "retry-drop (E5)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "step-loss (E9)",
                "mark-new-leader (KM7)",
            ],
        ),
        ("writer-judging.6", &["retry (E2)", "step (E3)"]),
        ("writer-judging.9", &["step (E3)"]),
        ("writer-time.3", &["seal (E5)"]),
    ];
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src");
    let ids: Vec<String> = rule::plants::marked(&src).into_iter().collect();
    let mut named: Vec<String> = pinned.iter().map(|(id, _)| (*id).to_string()).collect();
    let quiet = || node_only.iter().chain(&unfed).chain(&undrawn).chain(&unfilled).chain(&unstored).chain(&healing);
    named.extend(quiet().map(|id| (*id).to_string()));
    named.sort();
    assert_eq!(ids, named, "the kernel's ids with a marker, and the ids pinned here");
    for id in quiet() {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(1), "{out}");
        assert!(out.ends_with(&format!("FAIL kernel-events --off {id}: no table goes red, of 37\n")), "{id}: {out}");
    }
    for (id, tables) in pinned {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        for table in tables {
            assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        }
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        let reds = tables.len();
        assert!(
            out.ends_with(&format!("ok kernel-events --off {id}: it bites: {reds} of 37 tables red\n")),
            "{id}: {out}"
        );
    }
}
