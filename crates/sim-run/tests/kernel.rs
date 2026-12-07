//! The runner's kernel modes, each in a process of its own: what it prints
//! and how it ends. A process of its own because `kernel-events --off`
//! switches a rule off, and the switch is one for every thread of a test
//! run (the kernel's design, 4.5).

use std::process::Command;

/// Runs the runner with `args`: its exit code and its standard output.
fn run(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_sim-run"))
        .args(args)
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .expect("the runner runs");
    (out.status.code(), String::from_utf8(out.stdout).expect("the runner prints text"))
}

#[test]
fn a_writes_only_seed_runs_whole_on_the_kernels_path() {
    // Step B8 builds the take, the listen and the reads, the last inputs a
    // writes-only seed gives: its seeds run whole on the kernel's path, a
    // listener's among them.
    let (code, out) = run(&["lead", "base", "1", "2", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.ends_with("ok lead base kag-c0: 2 seeds, writes-only, kernel path\n"), "{out}");
    let (code, out) = run(&["lead", "listen", "1", "1", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.ends_with("ok lead listen kag-c0: 1 seeds, writes-only, kernel path\n"), "{out}");
}

#[test]
fn the_models_path_is_the_default_and_prints_the_same() {
    let model = run(&["lead", "base", "1", "1", "--option", "kag-c0", "--writes-only", "--path", "model"]);
    let plain = run(&["lead", "base", "1", "1", "--option", "kag-c0", "--writes-only"]);
    assert_eq!(model, plain);
    assert_eq!(plain.0, Some(0));
    assert!(plain.1.ends_with("ok lead base kag-c0: 1 seeds, writes-only\n"), "{}", plain.1);
}

#[test]
fn the_table_dials_check_prints_a_line_a_configuration_and_ends_ok() {
    // `lead-dial` (the kernel's design, 5.3): each seed on the model's path
    // with the table dial on, then off. The line of a configuration holds
    // the digest of its seeds with the dial on, as `lead-sweep` sums it.
    let (code, out) =
        run(&["lead-dial", "--option", "ka-c0", "--configs", "calls,links", "--from", "3", "--count", "2"]);
    assert_eq!(code, Some(0), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert!(lines[0].starts_with("dial calls ka-c0: 2 seeds, 0 differ, digest "), "{out}");
    assert!(lines[1].starts_with("dial links ka-c0: 2 seeds, 0 differ, digest "), "{out}");
    assert_eq!(lines[2], "ok lead dial ka-c0: 4 seeds, 0 differ");
    let sweep =
        run(&["lead-sweep", "--option", "ka-c0", "--control", "--configs", "calls", "--from", "3", "--count", "2"]);
    let digest = sweep.1.lines().find_map(|l| l.strip_prefix("digest calls 2 ")).expect("the sweep's digest");
    assert_eq!(lines[0], format!("dial calls ka-c0: 2 seeds, 0 differ, digest {digest}"), "{out}");
}

#[test]
fn a_sweep_on_the_kernels_path_says_so() {
    let (code, out) = run(&[
        "lead-sweep",
        "--option",
        "kag-c0",
        "--count",
        "1",
        "--configs",
        "base",
        "--writes-only",
        "--path",
        "kernel",
    ]);
    assert_eq!(code, Some(0), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines.contains(&"path base kernel"), "{out}");
    assert_eq!(lines.last(), Some(&"ok lead sweep kag-c0: 1 seeds, 0 red, writes-only, kernel path"));
}

#[test]
fn the_scripts_run_on_the_kernels_path_with_no_plant() {
    // The scripts run on the kernel's path, each with no plant: since step
    // B9 the kernel's plants run their scripts in `lead-plants`, one
    // process a part. Since step B8 built the take, the listen and the
    // reads, every script passes there, `read-between` and `listen-window`
    // among them.
    let (code, out) = run(&["lead-scripts", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
    assert_eq!(code, Some(0), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 11, "one line a script, no plant runs, and the last: {out}");
    let reads = "scenario read-between: passes: read Some(Version { epoch: 0, seq: 1 }) as of the take, after a write";
    assert!(lines.contains(&reads), "{out}");
    assert!(lines.contains(&"scenario listen-window: passes: 5 notices taken with a listener"), "{out}");
    assert_eq!(lines.last(), Some(&"ok lead scripts kag-c0: 10 of 10, writes-only, kernel path"));
}

#[test]
fn a_seed_with_calls_runs_whole_on_the_kernels_path_as_the_pick_and_as_the_control() {
    // Step D3: the kernel refuses an ask behind a live call `retry`, as
    // the plain model does under `kag-c0`, so a seed with calls runs
    // whole. Under the control `ka-c0` the kernel's path runs with
    // `stream-numbers.16` off for the whole run, as that option's plain
    // model judges, and a seed runs whole there too.
    for option in ["kag-c0", "ka-c0"] {
        let (code, out) = run(&["lead", "calls", "1", "2", "--option", option, "--path", "kernel"]);
        assert_eq!(code, Some(0), "{option}: {out}");
        assert!(out.ends_with(&format!("ok lead calls {option}: 2 seeds, kernel path\n")), "{option}: {out}");
    }
    // No other option is built for the kernel.
    let (code, out) = run(&["lead", "calls", "1", "1", "--option", "kbg-c0", "--path", "kernel"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("is not built for the kernel; it builds kag-c0, and runs ka-c0 as its control"), "{out}");
}

#[test]
fn the_scripts_with_calls_pass_on_the_kernels_path_but_the_one_the_free_list_owes() {
    // Step D3: 20 of the 21 scripts pass on the kernel's path with calls.
    // `call-behind` and `nest-pipe`, which stopped at an ask behind a
    // live call until the kernel refused it, pass. `remove-add-write`
    // needs the free list, which is the model's alone until slice 3.
    let (code, out) = run(&["lead-scripts", "--option", "kag-c0", "--path", "kernel"]);
    assert_eq!(code, Some(1), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 22, "one line a script, no plant runs, and the last: {out}");
    let fails: Vec<&&str> = lines.iter().filter(|l| l.starts_with("FAIL ")).collect();
    assert_eq!(fails, [&"FAIL scenario remove-add-write: remove-add-write: the leader held the removed place back"]);
    for script in ["call-behind", "nest-pipe"] {
        assert!(lines.iter().any(|l| l.starts_with(&format!("scenario {script}: passes: "))), "{script}: {out}");
    }
    assert_eq!(lines.last(), Some(&"FAILED lead scripts kag-c0: 20 of 21, kernel path"));
}

#[test]
fn the_scripts_run_as_the_control_on_the_kernels_path_with_the_rule_off() {
    // The control `ka-c0` on the kernel's path is `stream-numbers.16` off
    // for the whole run (the kernel's design, 2.5). Only seeded runs held
    // that the path throws the switch: with the control's id never switched
    // off at a call, every fixed test stayed green. So the scripts are
    // pinned under the control, beside `kag-c0`. They pass 20 of 21 there
    // too; `remove-add-write` needs the free list, the model's alone until
    // slice 3.
    let (code, out) = run(&["lead-scripts", "--option", "ka-c0", "--path", "kernel"]);
    assert_eq!(code, Some(1), "{out}");
    let control: Vec<&str> = out.lines().collect();
    assert_eq!(control.len(), 22, "one line a script, no plant runs, and the last: {out}");
    let fails: Vec<&&str> = control.iter().filter(|l| l.starts_with("FAIL ")).collect();
    assert_eq!(fails, [&"FAIL scenario remove-add-write: remove-add-write: the leader held the removed place back"]);
    assert_eq!(control.last(), Some(&"FAILED lead scripts ka-c0: 20 of 21, kernel path"));
    // Under the control a write behind a live call is taken at once: one
    // copy of each write, and no cost.
    let taken =
        "scenario call-behind: passes: write-p copies 1 commits 1 ticks 4; write-q copies 1 commits 1 ticks 4; cost 0";
    assert!(control.contains(&taken), "the control takes the write behind a live call: {out}");
    // Under `kag-c0` three copies of each write are refused `retry` before
    // the fourth is taken: 4 copies, 13 ticks and a cost of 12.
    let (_, out) = run(&["lead-scripts", "--option", "kag-c0", "--path", "kernel"]);
    let pick: Vec<&str> = out.lines().collect();
    let refused =
        taken.replace("copies 1 commits 1 ticks 4", "copies 4 commits 4 ticks 13").replace("cost 0", "cost 12");
    assert!(pick.contains(&refused.as_str()), "kag-c0 refuses the write behind a live call three times: {out}");
    // Every other script reads the same under both, byte for byte.
    let others = |lines: &[&str]| -> Vec<String> {
        let scripts = &lines[..lines.len() - 1];
        scripts.iter().filter(|l| !l.starts_with("scenario call-behind: ")).map(|l| (*l).to_string()).collect()
    };
    assert_eq!(others(&control).len(), 20);
    assert_eq!(others(&control), others(&pick), "only call-behind reads differently under the control");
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
fn each_rule_step_b4_marks_bites_in_the_apply_tables() {
    // Step B4's markers (the kernel's design, 5.4 gate 10): each one
    // switched off turns the apply's three tables red, and leaves a new
    // copy green, since a new copy applies nothing. Since step B7 the
    // drop's table applies too, and the gain's reads a leader's log end
    // through an apply; so `fold-all.1` turns 4 red, and `row-version.1`
    // 5, with the gain's. `row-store.1` turns E4's, the gain's and the
    // loss's red as well, since each applies a batch and reads the rows
    // after: 6. Since step B8 the take's three tables apply and read the
    // notices or the rows after, and each goes red with each of the three
    // off: 7, 8 and 9. Step D1's five tables of calls stay green with each
    // off: a take record writes no row. Of step D2's six tables of
    // hand-ins, one goes red, with `row-store.1` off: it sets one row twice
    // and reads the rows after, so that id turns 10 red. The other two ids
    // are about field writes, and a table of hand-ins applies none. Step
    // D3's four tables stay green with each off: none reads a row.
    // Since `srchi-marks.6` was built, the table of a deriver's refusals
    // reads a leader's rows after its apply too, so `row-store.1` turns it
    // red as well. Since stage M's review the table of a deriver's bare
    // marks applies a step of writes and a bare mark on the leader and a
    // follower and reads the rows after, so each of the three turns it red
    // too: 8, 9 and 12.
    for id in ["fold-all.1", "row-version.1", "row-store.1"] {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        for table in ["apply-bytes (E7)", "apply-rows (E7)", "follower (E11)"] {
            assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        }
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        for table in ["take (E13)", "listen (E13)", "reads (E13)"] {
            assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        }
        let reds = match id {
            "fold-all.1" => 8,
            "row-version.1" => 9,
            _ => {
                assert!(out.contains(&format!("table hand (E3): green, and red with {id} off: ")), "{id}: {out}");
                12
            }
        };
        assert!(
            out.ends_with(&format!("ok kernel-events --off {id}: it bites: {reds} of 37 tables red\n")),
            "{id}: {out}"
        );
    }
}

#[test]
fn each_rule_step_b5_marks_bites_in_the_judges_table() {
    // Step B5's markers (the kernel's design, 5.4 gate 10): each one
    // switched off turns E4's table red, and leaves a new copy green.
    let ids = [
        "writer-judging.1",
        "judged-writes.1",
        "judged-writes.4",
        "judged-writes.6",
        "fold-all.2",
        "slot-sequence.1",
        "stream-numbers.4",
        "stream-numbers.5",
        "stream-numbers.6",
        "stream-numbers.7",
        "stream-numbers.8",
        "stream-numbers.9",
        "client-sessions.7",
        "record-key.1",
    ];
    for id in ids {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        assert!(out.contains(&format!("table judge (E4): green, and red with {id} off: ")), "{id}: {out}");
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        assert!(out.contains(&format!("ok kernel-events --off {id}: it bites: ")), "{id}: {out}");
    }
}

#[test]
fn shape_rule_3_bites_in_the_judges_table_alone() {
    // Step B11c's marker (V5-50; the kernel's design, 4.1 and 5.4 gate 10):
    // switched off, a field write below bytes is taken, which turns E4's
    // table red and no other, since no other table writes bytes.
    let id = "shape-rule.3";
    let (code, out) = run(&["kernel-events", "--off", id]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains(&format!("table judge (E4): green, and red with {id} off: ")), "{out}");
    assert!(out.ends_with(&format!("ok kernel-events --off {id}: it bites: 1 of 37 tables red\n")), "{out}");
}

#[test]
fn each_rule_step_b6_marks_bites_in_its_events_table() {
    // Step B6's markers (the kernel's design, 5.4 gate 10), each switched
    // off, and the table of its event that goes red: the seal's for
    // writer time and the checksum, the commit's for the answers that wait,
    // and the apply from tail rows' for the way the apply picks and the
    // applied mark. A new copy stays green.
    let ids = [
        ("writer-time.3", "seal (E5)"),
        ("batch-checksum.1", "seal (E5)"),
        ("writer-judging.2", "commit (E6)"),
        ("writer-judging.10", "commit (E6)"),
        ("row-store.2", "apply-rows (E7)"),
        ("row-store.9", "apply-rows (E7)"),
        ("stream-numbers.5", "apply-rows (E7)"),
    ];
    for (id, table) in ids {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        assert!(out.contains(&format!("ok kernel-events --off {id}: it bites: ")), "{id}: {out}");
    }
}

#[test]
fn each_rule_step_b7_marks_bites_in_its_events_table() {
    // Step B7's markers (the kernel's design, 5.4 gate 10), each switched
    // off, and the tables that go red: the loss's for its `unknown`
    // answers; the drop's, the gain's and the loss's for the log end each
    // builds again; the drop's for its rebuild. B6's `row-store.9` has a
    // site in the loss since B7, and the gain's, the loss's and the cut's
    // tables each apply an entry the copy did not judge in its term. The
    // loss's and the cut's go red only through the site in the loss, so
    // here is where that site's marker bites (the kernel's design, 4.1). A
    // new copy stays green. Since step D1 a call's tables at a drop and at
    // a loss go red with the first three too: each reads the answers of a
    // write that waited beside the call, or the log end built again. Since
    // step D2 so do a hand-in's tables at a drop and at a loss: each reads
    // the `unknown` of a handed-in write, or the sequences a new call
    // takes on the log end built again. Since step D3 so do its tables
    // that end in a loss or hold a drop: two read the `unknown` of a write
    // that waited at a loss, and the drop's reads the sequence a write
    // takes on the log end built again. Since stage M's M3 the table of a
    // deriver's records through a change of leader reads a loss's log end
    // too.
    let ids: [(&str, &[&str]); 4] = [
        (
            "writer-judging.3",
            &["retry-part (E2)", "call-drop (E5)", "loss (E9)", "call-loss (E9)", "hand-loss (E9)", "retry-loss (E9)"],
        ),
        (
            "writer-judging.5",
            &[
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
                "retry-drop (E5)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "hand-loss (E9)",
                "mark-new-leader (KM7)",
            ],
        ),
        ("writer-judging.11", &["drop (E5)", "call-drop (E5)", "hand-drop (E5)", "retry-drop (E5)"]),
        ("row-store.9", &["apply-rows (E7)", "gain (E8)", "loss (E9)", "cut (E10)"]),
    ];
    for (id, tables) in ids {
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

#[test]
fn each_rule_step_b8_marks_bites_in_its_events_table() {
    // Step B8's markers (the kernel's design, 5.4 gate 10), each switched
    // off, and the one table that goes red: `row-store.3` off, a read
    // shows a row as applied now, not as of the last take, and the reads'
    // table sees it; `row-store.4` off, a window that listens makes no
    // notice, and the listener's table sees it. A new copy stays green.
    for (id, table) in [("row-store.3", "reads (E13)"), ("row-store.4", "listen (E13)")] {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        assert!(out.ends_with(&format!("ok kernel-events --off {id}: it bites: 1 of 37 tables red\n")), "{id}: {out}");
    }
}

#[test]
fn each_rule_step_d1_marks_or_moves_bites_in_a_calls_table() {
    // Step D1 (the kernel's design, 5.2 and 5.4 gate 10). It writes one
    // site, `stream-numbers.5`'s in a call's take: off, no take record,
    // and the table of a call taken goes red, as do the tables that take a
    // call before what they show. It moves the stream check, which a call
    // now goes through as a write does, with its three markers: off, the
    // slot comes from the whole row key and the call is refused `gap`
    // behind a write of another row; a copy of a taken call is taken
    // again; a call past a gap is taken. The loss's, the drop's and the
    // tail's markers run for a call's answers too. A new copy stays green.
    let ids: [(&str, &[&str]); 8] = [
        ("stream-numbers.5", &["call (E2)", "call-copy (E2)", "call-drop (E5)", "call-loss (E9)"]),
        ("record-key.1", &["call (E2)"]),
        ("stream-numbers.7", &["call-copy (E2)"]),
        ("stream-numbers.6", &["call-gap (E2)"]),
        ("writer-judging.3", &["call-loss (E9)"]),
        ("writer-judging.5", &["call-drop (E5)", "call-loss (E9)"]),
        ("writer-judging.11", &["call-drop (E5)"]),
        ("writer-judging.10", &["call (E2)", "call-drop (E5)", "call-loss (E9)"]),
    ];
    for (id, tables) in ids {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        for table in tables {
            assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        }
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        assert!(out.contains(&format!("ok kernel-events --off {id}: it bites: ")), "{id}: {out}");
    }
    // The rule that makes a copy wait: off, a copy of a taken call is told
    // `skipped` before the take record has committed.
    let (_, out) = run(&["kernel-events", "--off", "stream-numbers.8"]);
    assert!(out.contains("table call-copy (E2): green, and red with stream-numbers.8 off: "), "{out}");
}

#[test]
fn each_rule_step_d2_marks_bites_in_a_hand_ins_table() {
    // Step D2 (the kernel's design, 5.2 and 5.4 gate 10). It writes three
    // new ids' sites, in a hand-in's judging, and a second site of
    // `writer-judging.10`, at a call's end. Off, each turns the tables the
    // design names red, and the others listed here with them: the stale
    // version guard of a handed-in write is taken; a handed-in write goes
    // in its call's stream under its call's number, so it is a repeat,
    // in every table that hands a write in for a running call; a hand-in
    // whose call does not run is judged all the same, in every table with
    // a late hand-in on a copy that leads. A new copy stays green. Since
    // step D3 its table of the rule hands a write in too, and goes red
    // with `stream-numbers.12` off.
    let ids: [(&str, &[&str]); 3] = [
        ("writer-judging.9", &["hand (E3)"]),
        ("stream-numbers.12", &["retry (E2)", "hand (E3)", "hand-threw (E3)", "hand-drop (E5)", "hand-loss (E9)"]),
        ("stream-numbers.13", &["hand-late (E3)", "hand-drop (E5)", "hand-loss (E9)"]),
    ];
    for (id, tables) in ids {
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
    // `writer-judging.10` has two sites under one id. The table of the end
    // alone shows the one at a call's end: off, a call whose take record
    // has not committed is answered in the step its handler ends.
    let (code, out) = run(&["kernel-events", "--off", "writer-judging.10"]);
    assert_eq!(code, Some(0), "{out}");
    let end =
        "table hand-end (E3): green, and red with writer-judging.10 off: the call taken second, ended first, waits: ";
    assert!(out.contains(end), "{out}");
}

#[test]
fn the_rule_step_d3_marks_bites_in_its_four_tables_and_in_no_older_one() {
    // Step D3 (the kernel's design, 5.2 and 5.4 gate 10). It writes one
    // site, `stream-numbers.16`'s: off, an ask behind a live call is not
    // refused `retry`, and the steps below judge it. Each of step D3's
    // four tables goes red at its first refusal, where the ask is taken
    // instead, and no older table goes red: 4 of 37. A new copy stays
    // green.
    let id = "stream-numbers.16";
    let (code, out) = run(&["kernel-events", "--off", id]);
    assert_eq!(code, Some(0), "{out}");
    let first = [
        ("retry (E2)", "writer 1's next write to `p`, behind its live call"),
        ("retry-part (E2)", "its write to `p`, behind its live call"),
        ("retry-drop (E5)", "writer 1's write behind its call"),
        ("retry-loss (E9)", "its write behind the call"),
    ];
    for (table, refusal) in first {
        let red = format!("table {table}: green, and red with {id} off: {refusal}: `retry` at once, ");
        assert!(out.contains(&red), "{table}: {out}");
    }
    assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{out}");
    assert!(out.ends_with(&format!("ok kernel-events --off {id}: it bites: 4 of 37 tables red\n")), "{out}");
    // An older id switched off turns a table of step D3's red where the
    // table reads what that id holds; each was read before it was pinned
    // here. The stream check, the slot's sequence, a call's take record
    // and an answer's wait for its commit are read by all four. The two
    // that give a tail to a drop or to a gain read its checksum. The one
    // with a hand-in reads its stream. The two that end in a loss with a
    // write waiting read its `unknown`; and the drop's reads the log end
    // built again.
    let all = ["retry (E2)", "retry-part (E2)", "retry-drop (E5)", "retry-loss (E9)"];
    let older: [(&str, &[&str]); 10] = [
        ("stream-numbers.4", &all),
        ("record-key.1", &all),
        ("slot-sequence.1", &all),
        ("stream-numbers.5", &all),
        ("writer-judging.10", &all),
        ("batch-checksum.1", &["retry-drop (E5)", "retry-loss (E9)"]),
        ("stream-numbers.12", &["retry (E2)"]),
        ("writer-judging.3", &["retry-part (E2)", "retry-loss (E9)"]),
        ("writer-judging.5", &["retry-drop (E5)"]),
        ("writer-judging.11", &["retry-drop (E5)"]),
    ];
    for (id, tables) in older {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        for table in all {
            let red = out.contains(&format!("table {table}: green, and red with {id} off: "));
            assert_eq!(red, tables.contains(&table), "{id}, {table}: {out}");
        }
    }
    // The ids that are about applied rows, notices and reads turn none of
    // the four red: no table of step D3's reads a row.
    for id in ["fold-all.1", "row-version.1", "row-store.1", "row-store.3", "row-store.4"] {
        let (_, out) = run(&["kernel-events", "--off", id]);
        for table in all {
            assert!(out.contains(&format!("table {table}: green, and green with {id} off\n")), "{id}, {table}: {out}");
        }
    }
}

#[test]
fn each_rule_stage_m_marks_bites_in_the_deriver_s_tables() {
    // Stage M's M2 and M3 markers, `srchi-marks.6` since the owner's answer
    // on card 0011 (V5-49 item 5), and the sites they gave older ids (the
    // deriver's design, 5.4 gate 10), each switched off, the deriver's
    // tables that go red, and how many tables go red in all. The leader-path
    // world sends no marked write and no bare mark, so `lead-plants` cannot
    // reach these sites: the tables are their gate. `client-sessions.7`
    // shares `srchi-marks.6`'s expression, and with it off KM3's unmarked
    // first send is logged. Since stage M's review KM6 meets a `gap`, so
    // `stream-numbers.6` turns it red too; and KM1 holds a deriver's marked
    // remove of a row not there, so `judged-writes.4` turns it red, and a
    // copy of that remove after the commit, so `stream-numbers.7` does too.
    // A new copy stays green.
    let ids: [(&str, &[&str], usize); 8] = [
        ("srchi-marks.6", &["mark-refused (KM3)"], 1),
        ("client-sessions.7", &["mark-refused (KM3)"], 7),
        ("srchi-marks.12", &["mark-bare (KM4)", "marks-of (KM6)", "mark-new-leader (KM7)"], 3),
        ("srchi-marks.14", &["marks-of (KM6)"], 1),
        ("stream-numbers.6", &["mark-bare (KM4)", "marks-of (KM6)"], 6),
        ("judged-writes.4", &["mark-write (KM1)"], 9),
        (
            "stream-numbers.7",
            &[
                "mark-write (KM1)",
                "mark-repeat (KM2)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
                "mark-new-leader (KM7)",
            ],
            12,
        ),
        (
            "writer-judging.10",
            &["mark-write (KM1)", "mark-refused (KM3)", "mark-bare (KM4)", "mark-new-leader (KM7)"],
            25,
        ),
    ];
    for (id, tables, reds) in ids {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        for table in tables {
            assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        }
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        assert!(
            out.ends_with(&format!("ok kernel-events --off {id}: it bites: {reds} of 37 tables red\n")),
            "{id}: {out}"
        );
    }
}

#[test]
fn every_kernel_rule_bites_in_its_pinned_tables_and_no_other() {
    // Every id with a marker in the kernel's source (the kernel's design,
    // 5.4 gate 10), switched off in turn, and the exact tables that go red:
    // each named table red, and as many red in all as are named, so no
    // other. The tests above pin the tables of each step's markers as they
    // were built; this one pins every id's whole list, as measured on the
    // kernel as it stands (since the second fix round of stage M's review,
    // which found 14 ids checked only for biting at all). An id the
    // kernel's source holds and this list does not, or the other way, is
    // red too. A new copy stays green. Node's ids, in its own files, reach
    // no group table: each is pinned as turning none red, and bites in a
    // switched copy of `tests/node.rs` or `tests/tape.rs` instead (the
    // kernel's README, "Node, the tape and the links").
    let node_only: [&str; 17] = [
        "client-sessions.14",
        "cluster-version.1",
        "input-recorder.1",
        "input-recorder.2",
        "input-recorder.3",
        "input-recorder.6",
        "links.1",
        "links.2",
        "links.3",
        "links.5",
        "main-wake.1",
        "route-forward.1",
        "route-forward.2",
        "route-forward.3",
        "slot-table.3",
        "subscribe.4",
        "subscribe.6",
    ];
    let pinned: [(&str, &[&str]); 36] = [
        (
            "batch-checksum.1",
            &[
                "call (E2)",
                "hand (E3)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
                "retry-drop (E5)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "hand-loss (E9)",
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
            &["asks (E2)", "hand (E3)", "judge (E4)", "commit (E6)", "gain (E8)", "loss (E9)", "mark-refused (KM3)"],
        ),
        (
            "fold-all.1",
            &[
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
                "hand (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "mark-bare (KM4)",
            ],
        ),
        (
            "judged-writes.1",
            &[
                "asks (E2)",
                "hand (E3)",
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
                "hand (E3)",
                "judge (E4)",
                "seal (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "mark-write (KM1)",
            ],
        ),
        ("judged-writes.6", &["hand (E3)", "judge (E4)", "loss (E9)", "mark-refused (KM3)"]),
        (
            "record-key.1",
            &[
                "asks (E2)",
                "call (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "hand (E3)",
                "hand-end (E3)",
                "hand-threw (E3)",
                "hand-late (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
                "retry-drop (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "hand-loss (E9)",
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
                "hand (E3)",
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
        ("row-store.4", &["listen (E13)"]),
        ("row-store.9", &["apply-rows (E7)", "gain (E8)", "loss (E9)", "cut (E10)"]),
        (
            "row-version.1",
            &[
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
        ("shape-rule.3", &["judge (E4)"]),
        (
            "slot-sequence.1",
            &[
                "asks (E2)",
                "call (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "hand (E3)",
                "hand-threw (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
                "retry-drop (E5)",
                "commit (E6)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "hand-loss (E9)",
                "retry-loss (E9)",
                "mark-repeat (KM2)",
                "mark-refused (KM3)",
                "mark-bare (KM4)",
            ],
        ),
        ("srchi-marks.12", &["mark-bare (KM4)", "marks-of (KM6)", "mark-new-leader (KM7)"]),
        ("srchi-marks.14", &["marks-of (KM6)"]),
        ("srchi-marks.6", &["mark-refused (KM3)"]),
        ("stream-numbers.12", &["retry (E2)", "hand (E3)", "hand-threw (E3)", "hand-drop (E5)", "hand-loss (E9)"]),
        ("stream-numbers.13", &["hand-late (E3)", "hand-drop (E5)", "hand-loss (E9)"]),
        ("stream-numbers.16", &["retry (E2)", "retry-part (E2)", "retry-drop (E5)", "retry-loss (E9)"]),
        (
            "stream-numbers.4",
            &[
                "asks (E2)",
                "call (E2)",
                "call-copy (E2)",
                "retry (E2)",
                "retry-part (E2)",
                "hand (E3)",
                "hand-end (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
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
                "hand (E3)",
                "hand-end (E3)",
                "hand-threw (E3)",
                "hand-late (E3)",
                "judge (E4)",
                "seal (E5)",
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
                "retry-drop (E5)",
                "apply-rows (E7)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "hand-loss (E9)",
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
                "hand (E3)",
                "hand-end (E3)",
                "hand-threw (E3)",
                "judge (E4)",
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
                "retry-drop (E5)",
                "commit (E6)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "hand-loss (E9)",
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
        ("writer-judging.11", &["drop (E5)", "call-drop (E5)", "hand-drop (E5)", "retry-drop (E5)"]),
        ("writer-judging.2", &["judge (E4)", "commit (E6)", "loss (E9)", "mark-refused (KM3)"]),
        (
            "writer-judging.3",
            &["retry-part (E2)", "call-drop (E5)", "loss (E9)", "call-loss (E9)", "hand-loss (E9)", "retry-loss (E9)"],
        ),
        (
            "writer-judging.5",
            &[
                "drop (E5)",
                "call-drop (E5)",
                "hand-drop (E5)",
                "retry-drop (E5)",
                "gain (E8)",
                "loss (E9)",
                "call-loss (E9)",
                "hand-loss (E9)",
                "mark-new-leader (KM7)",
            ],
        ),
        ("writer-judging.9", &["hand (E3)"]),
        ("writer-time.3", &["seal (E5)"]),
    ];
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src");
    let mut ids: Vec<String> = Vec::new();
    for file in std::fs::read_dir(&src).expect("the kernel's source") {
        let text = std::fs::read_to_string(file.expect("a source file").path()).expect("a source file reads");
        for (at, _) in text.match_indices("rule!(") {
            let rest = text[at + "rule!(".len()..].trim_start();
            if let Some(id) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) {
                ids.push(id.to_string());
            }
        }
    }
    ids.sort();
    ids.dedup();
    let mut named: Vec<String> = pinned.iter().map(|(id, _)| (*id).to_string()).collect();
    named.extend(node_only.iter().map(|id| (*id).to_string()));
    named.sort();
    assert_eq!(ids, named, "the kernel's ids with a marker, and the ids pinned here");
    for id in node_only {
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

#[test]
fn a_kernel_plants_part_runs_in_a_process_that_proves_it_reached_the_marker() {
    // Step B9: `lead-plants --path kernel` runs each part of a row in a
    // process of its own, `kernel-plant <id> <part>`, with `RULE_HIT_FILE`
    // naming a fresh file, which the `rule` crate makes when the id's
    // marker is first reached with the id off.
    let hit = std::env::temp_dir().join(format!("sim-run-test-hit-{}", std::process::id()));
    let _ = std::fs::remove_file(&hit);
    let out = Command::new(env!("CARGO_BIN_EXE_sim-run"))
        .args(["kernel-plant", "fold-all.1", "field-97", "--option", "kag-c0", "--writes-only"])
        .env_remove("RULE_OFF")
        .env("RULE_HIT_FILE", &hit)
        .output()
        .expect("the runner runs");
    let made = hit.exists();
    let _ = std::fs::remove_file(&hit);
    let text = String::from_utf8(out.stdout).expect("the runner prints text");
    assert_eq!((out.status.code(), text.as_str()), (Some(0), "part caught monitor by rows\n"));
    assert!(made, "the part's process reached fold-all.1's marker and made the file");
    // The whole row, each part in its own process: X7's configuration and
    // its script.
    let (code, out) =
        run(&["lead-plants", "--option", "kag-c0", "--writes-only", "--path", "kernel", "--only", "fold-all.1"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "caught fold-all.1 (X7): base: by rows at seed 1; field-97: by rows\n\
         ok lead plants kag-c0: 1 of 1 rule ids caught, writes-only, kernel path\n"
    );
}

#[test]
fn a_kernel_plant_caught_by_a_widened_monitor_is_caught() {
    // `stream-numbers.6` off, the judge takes a write past a gap, and the
    // `judge` monitor fires first. Its row named `streams` and `order`
    // before step B9's run, so that run missed it; the owner's answer on T4
    // widened the row by `judge` after the run (the kernel's design, 4.1),
    // so it is caught.
    let (code, out) =
        run(&["lead-plants", "--option", "kag-c0", "--writes-only", "--path", "kernel", "--only", "stream-numbers.6"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "caught stream-numbers.6: links: by judge at seed 1\n\
         ok lead plants kag-c0: 1 of 1 rule ids caught, writes-only, kernel path\n"
    );
}

#[test]
fn a_kernel_plant_reached_and_not_caught_is_missed() {
    // `writer-time.3` off is first caught at seed 34 of `base`, so with at
    // most 10 seeds tried its part reaches the marker and catches nothing:
    // a miss, and the run fails. A catch outside the row is read by
    // `catch_of` (its unit test in main.rs): since the owner's answer on
    // T4 no row of the kernel's is first caught outside it.
    let (code, out) = run(&[
        "lead-plants",
        "--option",
        "kag-c0",
        "--writes-only",
        "--path",
        "kernel",
        "--only",
        "writer-time.3",
        "--max",
        "10",
    ]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out,
        "missed writer-time.3: base: reached, not caught in 10 seeds\n\
         FAILED lead plants kag-c0: 0 of 1 rule ids caught, writes-only, kernel path\n"
    );
}
