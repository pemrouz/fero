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
fn shape_rule_2_bites_in_the_judges_table_alone() {
    // SR2b's marker (V5-59; the kernel's design, 4.1 and 5.4 gate 10):
    // switched off, a field write below a text, null or an array by a name
    // is taken, and so is a step `__proto__` and a remove of an array's
    // own item, which turns E4's table red and no other, since no other
    // table writes such a path.
    let id = "shape-rule.2";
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
    // switched copy of `tests/node.rs`, `tests/tape.rs` or, since the
    // server's S5b, `tests/sessions.rs` instead (the kernel's README, "Node,
    // the tape and the links"). Since slice 1b's H4b the source has a folder,
    // `src/consensus/`, walked too; its ids are Node's, and bite in a
    // switched copy of `tests/raft_door.rs`.
    let node_only: [&str; 22] = [
        "client-sessions.14",
        "cluster-version.1",
        "input-recorder.1",
        "input-recorder.2",
        "input-recorder.3",
        "input-recorder.6",
        "link-pings.1",
        "links.1",
        "links.2",
        "links.3",
        "links.5",
        "links.7",
        "main-wake.1",
        "presence-rows.2",
        "presence-rows.3",
        "route-forward.1",
        "route-forward.2",
        "route-forward.3",
        "slot-table.3",
        "subscribe.4",
        "subscribe.6",
        "writer-time.6",
    ];
    // Stage L's ids: no world of the simulator feeds a lapse, so each is
    // pinned as turning no table red, and bites in a switched copy of
    // `tests/lapse.rs` instead (the kernel's DESIGN 6, stage L, pick 7).
    let unfed: [&str; 2] = ["client-sessions.5", "client-sessions.9"];
    // The full API's ids (spec/SURFACE.md 7.2 item 14): no world of the
    // simulator draws an op, a field's guard, a batch, a merge or a room
    // write, so each is pinned as turning no table red. A2's four bite in a
    // switched copy of the kernel's `tests/values.rs` instead,
    // `writer-judging.6` in one of `tests/batches.rs` and `tests/hand.rs`,
    // and `field-records.1` and the two `room-write` ids in one of
    // `tests/expand.rs`; A3's ttl step's four (`writer-time.4`, `.5`,
    // `judged-writes.5` and `field-records.2`), as no world draws a ttl
    // or a touch, in one of `tests/ttl.rs`.
    let undrawn: [&str; 12] = [
        "field-guards.1",
        "judged-writes.2",
        "judged-writes.3",
        "writer-judging.8",
        "writer-judging.6",
        "field-records.1",
        "room-write.1",
        "room-write.2",
        "writer-time.4",
        "writer-time.5",
        "judged-writes.5",
        "field-records.2",
    ];
    // The seal at 1 MiB, the batch's half of `links.4` (spec/SHELL.md 2.6,
    // "Before H4c's switch"): no world of the simulator fills a batch near
    // 1 MiB, so it is pinned as turning no table red, and bites in a
    // switched copy of `tests/raft_door.rs` instead (rows D27 to D29).
    let unfilled: [&str; 1] = ["links.4"];
    // `journal.7`'s marker at Node's storage append (spec/SHELL.md 5.1, as
    // built at H4c): no table of the simulator's drives Node's own Raft, so
    // it is pinned as turning no table red, and bites in a switched copy
    // of `tests/raft_door.rs` instead (row D26).
    let unstored: [&str; 1] = ["journal.7"];
    // Slice 2's kernel files, built beside step HT and not yet called by
    // Node (spec/HEAL.md 6): no world of the simulator reaches them, so
    // each id is pinned as turning no table red, and bites in a switched
    // copy of its own plants test instead (`tests/members_plants.rs`,
    // `tests/snap_plants.rs`, `tests/home_plants.rs`, `tests/heal_plants.rs`,
    // `tests/quiet_plants.rs`, `tests/found_plants.rs`).
    let healing: [&str; 97] = [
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
        "link-pings.2",
        "link-pings.3",
        "link-pings.4",
        "meta-catalog.1",
        "meta-catalog.2",
        "meta-catalog.3",
        "meta-catalog.4",
        "meta-catalog.5",
        "meta-directory.1",
        "meta-directory.4",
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
        "raft-config.15",
        "raft-prevote-checkquorum.7",
        "raft-snapshot.1",
        "raft-snapshot.4",
        "raft-snapshot.5",
        "raft-snapshot.9",
        "soft-directory.10",
        "tier.10",
        "tier.8",
        "watchdog.1",
        "watchdog.2",
        "watchdog.3",
    ];
    let pinned: [(&str, &[&str]); 37] = [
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
        ("shape-rule.2", &["judge (E4)"]),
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
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src")];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("the kernel's source") {
            let path = entry.expect("a source entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                files.push(path);
            }
        }
    }
    let mut ids: Vec<String> = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(file).expect("a source file reads");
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

// Step D4: the page's record with calls on the kernel's path (the kernel's
// design, 4.2 and 5.3; models/leader-path, "The frame of the kernel's
// record with calls").

/// Runs the runner with `args` and `RULE_HIT_FILE` naming a fresh file:
/// its exit code, its standard output, and whether the file was made.
fn run_part(args: &[&str]) -> (Option<i32>, String, bool) {
    let name: String = args.iter().map(|a| a.replace('.', "-")).collect::<Vec<_>>().join("-");
    let hit = std::env::temp_dir().join(format!("sim-run-test-hit-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&hit);
    let out = Command::new(env!("CARGO_BIN_EXE_sim-run"))
        .args(args)
        .env_remove("RULE_OFF")
        .env("RULE_HIT_FILE", &hit)
        .output()
        .expect("the runner runs");
    let made = hit.exists();
    let _ = std::fs::remove_file(&hit);
    (out.status.code(), String::from_utf8(out.stdout).expect("the runner prints text"), made)
}

#[test]
fn each_row_the_record_with_calls_changes_or_adds_bites_in_every_part() {
    // The seven rows of the design's 4.2 ("At D4"): each part, its
    // configuration's seeds or its script, in a process of its own with
    // the id off, as `lead-plants` runs it. Each reaches the id's marker
    // and is caught by a monitor of its row. The first catch of each part
    // is pinned.
    let parts = [
        ("stream-numbers.5", "base", "part caught monitor by append at seed 1\n"),
        ("stream-numbers.5", "tail", "part caught monitor by append at seed 1\n"),
        ("stream-numbers.5", "late-hand-in", "part caught monitor by append\n"),
        ("stream-numbers.8", "tail", "part caught monitor by answers at seed 1\n"),
        ("stream-numbers.8", "call-unknown", "part caught monitor by answers\n"),
        ("writer-judging.10", "base", "part caught monitor by answers at seed 1\n"),
        ("writer-judging.10", "calls", "part caught monitor by answers at seed 1\n"),
        ("writer-judging.10", "answer-timing", "part caught monitor by answers\n"),
        ("stream-numbers.12", "calls", "part caught monitor by judge at seed 1\n"),
        ("stream-numbers.13", "calls", "part caught monitor by judge at seed 24\n"),
        ("stream-numbers.13", "late-hand-in", "part caught monitor by judge\n"),
        ("writer-judging.9", "calls", "part caught monitor by judge at seed 1\n"),
        ("writer-judging.9", "sell-race", "part caught monitor by judge\n"),
        ("stream-numbers.16", "calls", "part caught monitor by judge at seed 1\n"),
        ("stream-numbers.16", "call-behind", "part caught monitor by judge\n"),
    ];
    for (id, part, line) in parts {
        let (code, out, made) = run_part(&["kernel-plant", id, part, "--option", "kag-c0"]);
        assert_eq!((code, out.as_str()), (Some(0), line), "{id} on {part}");
        assert!(made, "{id} on {part}: the part's process reached the marker");
    }
}

#[test]
fn a_row_of_stage_d_is_no_row_writes_only_and_a_writes_only_world_never_reaches_it() {
    // The writes-only reading keeps stage B's 29 rows: the four ids of
    // stage D are no rows there, and `tail` is no part of
    // `stream-numbers.5`'s row.
    for (id, part) in [("stream-numbers.16", "calls"), ("stream-numbers.12", "calls"), ("stream-numbers.5", "tail")] {
        let (code, out, made) = run_part(&["kernel-plant", id, part, "--option", "kag-c0", "--writes-only"]);
        assert_eq!((code, out.as_str(), made), (Some(2), "", false), "{id} on {part}");
    }
    // Stage B's own part of `stream-numbers.5` still runs writes-only.
    let (code, out, made) =
        run_part(&["kernel-plant", "stream-numbers.5", "base", "--option", "kag-c0", "--writes-only"]);
    assert_eq!((code, made), (Some(0), true), "{out}");
    assert!(out.starts_with("part caught monitor by "), "{out}");
    // The control takes no kernel plant.
    let (code, out, made) = run_part(&["kernel-plant", "stream-numbers.16", "calls", "--option", "ka-c0"]);
    assert_eq!((code, out.as_str(), made), (Some(2), "", false));
}

#[test]
fn the_plants_with_calls_run_a_row_and_the_worlds_plant_and_count_both() {
    // `lead-plants --path kernel` with calls: a rule id's row, each part
    // in its own process, then a plant of the world's with every rule on,
    // by its own row on the page.
    let (code, out) =
        run(&["lead-plants", "--option", "kag-c0", "--path", "kernel", "--only", "stream-numbers.16,s13"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "caught stream-numbers.16 (s19): calls: by judge at seed 1; call-behind: by judge\n\
         caught s13 stream-numbers.15 caught by finish at seed 1 of calls; scenario nested: caught by finish\n\
         ok lead plants kag-c0: 1 of 1 rule ids caught, 1 of 1 of the client's and the world's plants caught, kernel path\n"
    );
    // The row that carries two of the page's plants, X5 and s15, on three
    // parts.
    let (code, out) = run(&["lead-plants", "--option", "kag-c0", "--path", "kernel", "--only", "writer-judging.10"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "caught writer-judging.10 (X5, s15): base: by answers at seed 1; calls: by answers at seed 1; answer-timing: by answers\n\
         ok lead plants kag-c0: 1 of 1 rule ids caught, 0 of 0 of the client's and the world's plants caught, kernel path\n"
    );
    // A part not caught in the seeds tried fails the run: X4's row is
    // first caught at seed 2 of `calls`.
    let (code, out) =
        run(&["lead-plants", "--option", "kag-c0", "--path", "kernel", "--only", "stream-numbers.13", "--max", "1"]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out,
        "missed stream-numbers.13 (X4): calls: reached, not caught in 1 seeds; late-hand-in: by judge\n\
         FAILED lead plants kag-c0: 0 of 1 rule ids caught, 0 of 0 of the client's and the world's plants caught, kernel path\n"
    );
}

#[test]
fn the_control_flag_goes_with_the_control_option_and_only_with_it() {
    // `--control` says a sweep or a cover is the control's: the sweep's
    // lines and the cover's checks differ for it. The flag and the option
    // must agree, or nothing runs. A review took the check out of
    // `lead-sweep` and every test passed: no test gave one without the
    // other. Each mode, each way round, on both paths.
    for mode in ["lead-sweep", "lead-cover"] {
        for named in [&["--option", "kag-c0", "--control"][..], &["--option", "ka-c0"][..]] {
            for path in [&[][..], &["--path", "kernel"][..]] {
                let out = Command::new(env!("CARGO_BIN_EXE_sim-run"))
                    .arg(mode)
                    .args(named)
                    .args(["--configs", "calls", "--count", "1"])
                    .args(path)
                    .env_remove("RULE_OFF")
                    .env_remove("RULE_HIT_FILE")
                    .output()
                    .expect("the runner runs");
                let said =
                    (out.status.code(), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
                let refused =
                    format!("sim-run {mode}: --control goes with the control option ka-c0, and only with it\n");
                assert_eq!(said, (Some(2), "".into(), refused.into()), "{mode} {named:?} {path:?}");
            }
        }
    }
}

#[test]
fn the_control_runs_the_clients_two_plants_and_no_kernel_plant() {
    // `ka-c0` on the kernel's path: `stream-numbers.16` off for the whole
    // run, so no kernel plant. Of the three plants that switch nothing,
    // s13 does not apply to the control.
    let (code, out) = run(&["lead-plants", "--option", "ka-c0", "--path", "kernel"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "caught s01 stream-numbers.14 caught by finish at seed 1 of links; scenario call-unknown: caught by finish\n\
         caught s02 stream-numbers.14 caught by streams at seed 1 of links; scenario call-unknown: caught by streams\n\
         ok lead plants ka-c0: 2 of 2 of the client's and the world's plants caught, no kernel plant under the control, kernel path\n"
    );
    // The same two under the pick, where s13 applies too.
    let (code, out) = run(&["lead-plants", "--option", "kag-c0", "--path", "kernel", "--only", "s01,s02"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.ends_with(
            "ok lead plants kag-c0: 0 of 0 rule ids caught, 2 of 2 of the client's and the world's plants caught, kernel path\n"
        ),
        "{out}"
    );
}

#[test]
fn a_plant_of_the_clients_or_the_worlds_that_is_not_caught_fails_the_plants_run_on_the_kernels_path() {
    // The run's last line counts two things: the rule ids' rows, and the
    // client's and the world's plants. A review dropped the second from
    // the verdict and every test passed: no test missed one of those
    // plants. With a heal of one calm tick every seed is red without the
    // plant too, so the hunt skips its seeds and ends with nothing
    // caught (reading E13 and its dated line). The plant's script, which
    // keeps its own heal, still catches it; the plant is missed all the
    // same, and the run must fail. No rule id is read here, so the rows
    // count 0 of 0 and only the plant can fail the run.
    let (code, out) =
        run(&["lead-plants", "--option", "kag-c0", "--path", "kernel", "--only", "s13", "--max", "2", "--heal", "1"]);
    assert_eq!(code, Some(1), "{out}");
    assert_eq!(
        out,
        "FAIL plant s13 stream-numbers.15: NOT caught in 0 seeds of calls (skipped, red without the plant: seed 1, 2); \
         scenario nested: caught by finish\n\
         FAILED lead plants kag-c0: 0 of 0 rule ids caught, 0 of 1 of the client's and the world's plants caught, kernel path\n"
    );
    // The control runs those plants alone.
    let (code, out) = run(&["lead-plants", "--option", "ka-c0", "--path", "kernel", "--max", "1", "--heal", "1"]);
    assert_eq!(code, Some(1), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert!(
        lines[0].starts_with("FAIL plant s01 stream-numbers.14: NOT caught in 0 seeds of links (skipped, "),
        "{out}"
    );
    assert!(
        lines[1].starts_with("FAIL plant s02 stream-numbers.14: NOT caught in 0 seeds of links (skipped, "),
        "{out}"
    );
    assert_eq!(
        lines[2],
        "FAILED lead plants ka-c0: 0 of 2 of the client's and the world's plants caught, no kernel plant under the control, kernel path"
    );
}

#[test]
fn the_cost_behind_a_call_is_read_on_the_kernels_path() {
    // `lead-path --path kernel` (condition 6 of the stage-D reading): the
    // pick refuses the two writes behind the live call `retry` until it
    // ends, the model's cost; the control takes them at once.
    let (code, out) = run(&["lead-path", "--option", "kag-c0", "--path", "kernel"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "path kag-c0 write-p copies 4 commits 4 ticks 13; write-q copies 4 commits 4 ticks 13; cost 12\n\
         ok lead path, kernel path\n"
    );
    let (code, out) = run(&["lead-path", "--option", "ka-c0", "--path", "kernel"]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(
        out,
        "path ka-c0 write-p copies 1 commits 1 ticks 4; write-q copies 1 commits 1 ticks 4; cost 0\n\
         ok lead path, kernel path\n"
    );
    // The model's path prints as before.
    let (code, model) = run(&["lead-path", "--option", "kag-c0"]);
    assert_eq!(code, Some(0), "{model}");
    assert!(model.ends_with("; cost 12\nok lead path\n"), "{model}");
    // No other option runs on the kernel's path.
    let (code, out) = run(&["lead-path", "--option", "ka-c1", "--path", "kernel"]);
    assert_eq!((code, out.as_str()), (Some(2), ""));
}

/// A file of this test run's own, holding `text`.
fn kept(name: &str, text: &str) -> std::path::PathBuf {
    let file = std::env::temp_dir().join(format!("sim-run-test-{}-{name}", std::process::id()));
    std::fs::write(&file, text).expect("the file is written");
    file
}

#[test]
fn the_scripts_run_is_read_as_the_record_reads_it() {
    // The scripts' run on the kernel's path ends `FAILED ... 20 of 21`
    // with exit 1. `lead-scripts-read` reads its lines and passes only on
    // exactly that, under each option.
    for o in ["kag-c0", "ka-c0"] {
        let (code, out) = run(&["lead-scripts", "--option", o, "--path", "kernel"]);
        assert_eq!(code, Some(1), "{out}");
        let file = kept(&format!("scripts-{o}"), &out);
        let path = file.to_str().expect("a path of text");
        let (code, read) = run(&["lead-scripts-read", "--option", o, path]);
        assert_eq!(code, Some(0), "{read}");
        assert_eq!(
            read,
            format!("ok lead scripts-read {o}: 20 of 21 pass, and remove-add-write fails for the free list alone, kernel path\n")
        );
        // The other option's run is not this option's.
        let other = if o == "kag-c0" { "ka-c0" } else { "kag-c0" };
        let (code, read) = run(&["lead-scripts-read", "--option", other, path]);
        assert_eq!(code, Some(1), "{read}");
        assert!(read.starts_with(&format!("FAILED lead scripts-read {other}: its last line is not ")), "{read}");
        // A run with a second script failing is bad.
        let worse = out.replacen("scenario chain: passes: ", "FAIL scenario chain: ", 1);
        assert_ne!(worse, out);
        std::fs::write(&file, worse).expect("the file is written");
        let (code, read) = run(&["lead-scripts-read", "--option", o, path]);
        assert_eq!(code, Some(1), "{read}");
        assert!(read.starts_with(&format!("FAILED lead scripts-read {o}: a line that is not a pass")), "{read}");
        let _ = std::fs::remove_file(&file);
    }
    // The model's path's run, 21 of 21 and more lines with plants, is not
    // the kernel's record.
    let (code, model) = run(&["lead-scripts", "--option", "kag-c0", "--writes-only"]);
    assert_eq!(code, Some(0), "{model}");
    let file = kept("scripts-model", &model);
    let (code, read) = run(&["lead-scripts-read", "--option", "kag-c0", file.to_str().expect("a path of text")]);
    let _ = std::fs::remove_file(&file);
    assert_eq!(code, Some(1), "{read}");
}

#[test]
fn a_sweep_with_calls_on_the_kernels_path_counts_the_call_asks_judged_a_repeat() {
    // The stage-D reading's point 3: the runner prints the count. One
    // line a configuration in a shard, on the kernel's path with calls
    // only; `lead-cover` sums them and fails on a count above 0 or a
    // shard with none.
    let sweep = |more: &[&str]| {
        let mut a = vec!["lead-sweep", "--option", "kag-c0", "--configs", "calls,links", "--count", "6"];
        a.extend(more);
        run(&a)
    };
    let (code, out) = sweep(&["--path", "kernel"]);
    assert_eq!(code, Some(0), "{out}");
    let repeats: Vec<&str> = out.lines().filter(|l| l.starts_with("repeats ")).collect();
    assert_eq!(repeats.len(), 2, "one line a configuration: {out}");
    for (line, config) in repeats.iter().zip(["calls", "links"]) {
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(words.len(), 14, "{line}");
        assert_eq!((words[1], words[2], words[4], words[6]), (config, "asks", "seeds", "first"), "{line}");
        assert_eq!((words[8], words[10], words[12]), ("taken", "taken-seeds", "taken-first"), "{line}");
        assert!([3, 5, 9, 11].iter().all(|i| words[*i].parse::<u64>().is_ok()), "{line}");
    }
    // The model's path prints no such line, so no line of its files
    // moves; nor does a writes-only sweep on the kernel's path.
    let (_, model) = sweep(&[]);
    assert!(model.lines().all(|l| !l.starts_with("repeats ")), "{model}");
    let (_, wo) = sweep(&["--path", "kernel", "--writes-only"]);
    assert!(wo.lines().all(|l| !l.starts_with("repeats ")), "{wo}");
    // The cover sums the shard's counts.
    let cover = |file: &std::path::Path| {
        run(&[
            "lead-cover",
            "--option",
            "kag-c0",
            "--path",
            "kernel",
            "--sweep-only",
            "--configs",
            "calls,links",
            "--count",
            "6",
            file.to_str().expect("a path of text"),
        ])
    };
    let file = kept("sweep-repeats", &out);
    let (code, read) = cover(&file);
    let lines: Vec<&str> = read.lines().collect();
    let counted: Vec<&&str> = lines.iter().filter(|l| l.starts_with("repeats ")).collect();
    assert_eq!(counted.len(), 2, "{read}");
    assert!(counted[0].starts_with("repeats calls kag-c0: call asks judged a repeat "), "{read}");
    assert!(counted[0].contains(" of 6 seeds; the first such seed: "), "{read}");
    assert!(counted[0].contains("; of them copies of a call a leader took "), "{read}");
    let none = lines.iter().all(|l| !l.starts_with("repeats ") || l.contains("judged a repeat 0, in 0 of 6 seeds"));
    if none {
        assert_eq!(code, Some(0), "{read}");
        assert_eq!(
            lines.last(),
            Some(
                &"ok lead repeats kag-c0: 0 call asks judged a repeat in 12 seeds, 0 of them copies of a call a leader took, kernel path"
            )
        );
    } else {
        assert_eq!(code, Some(0), "{read}");
        assert!(lines.last().is_some_and(|l| l.starts_with("ok lead repeats kag-c0: ")), "{read}");
    }
    // A shard whose first count is above 0, with a second count of 0, does
    // not fail the cover: the first count is printed and judges nothing
    // (point 3 as written again, V5-52; the frame's (p)).
    let with = |calls: &'static str| -> String {
        out.lines().map(|l| if l.starts_with("repeats calls ") { calls } else { l }).map(|l| format!("{l}\n")).collect()
    };
    let planted = with("repeats calls asks 2 seeds 1 first 4 taken 0 taken-seeds 0 taken-first none");
    std::fs::write(&file, planted).expect("the file is written");
    let (code, read) = cover(&file);
    assert_eq!(code, Some(0), "{read}");
    assert!(
        read.contains(
            "repeats calls kag-c0: call asks judged a repeat 2, in 1 of 6 seeds; the first such seed: seed 4; \
             of them copies of a call a leader took 0, in 0 seeds; the first such seed: none\n"
        ),
        "{read}"
    );
    assert_eq!(
        read.lines().last(),
        Some(
            "ok lead repeats kag-c0: 2 call asks judged a repeat in 1 of 12 seeds, 0 of them copies of a call a leader took, \
             kernel path; the first of each configuration: calls seed 4"
        ),
        "{read}"
    );
    assert!(!read.contains("FAIL lead repeats") && !read.contains("repeats-taken"), "{read}");
    // The second count (the frame's (m)) fails the cover by itself. This
    // line holds a copy of a call a leader took and no first count, which
    // no sweep prints: it shows the cover fails by the second count alone.
    // (These six seeds of `calls` and of `links` count none of their own.)
    assert!(none, "{out}");
    let planted = with("repeats calls asks 0 seeds 0 first none taken 1 taken-seeds 1 taken-first 5");
    std::fs::write(&file, planted).expect("the file is written");
    let (code, read) = cover(&file);
    assert_eq!(code, Some(1), "{read}");
    assert!(
        read.contains(
            "repeats calls kag-c0: call asks judged a repeat 0, in 0 of 6 seeds; the first such seed: none; \
             of them copies of a call a leader took 1, in 1 seeds; the first such seed: seed 5\n"
        ),
        "{read}"
    );
    assert_eq!(
        read.lines().last(),
        Some(
            "FAIL lead repeats-taken kag-c0: 1 copies of a call a leader took judged a repeat in 1 of 12 seeds, \
             kernel path; the first of each configuration: calls seed 5"
        ),
        "{read}"
    );
    assert!(!read.contains("ok lead repeats") && !read.contains("FAIL lead repeats kag-c0"), "{read}");
    // Both counts above 0: a line each, the second count's first, and the
    // last line holds both.
    let planted = with("repeats calls asks 3 seeds 2 first 2 taken 2 taken-seeds 1 taken-first 5");
    std::fs::write(&file, planted).expect("the file is written");
    let (code, read) = cover(&file);
    assert_eq!(code, Some(1), "{read}");
    let fails: Vec<&str> = read.lines().filter(|l| l.starts_with("FAIL lead repeats")).collect();
    assert_eq!(fails.len(), 2, "{read}");
    assert!(
        fails[0].starts_with("FAIL lead repeats-taken kag-c0: ")
            && fails[0].contains(" copies of a call a leader took judged a repeat in "),
        "{read}"
    );
    assert!(fails[0].ends_with("calls seed 5"), "{read}");
    assert!(
        fails[1].starts_with("FAIL lead repeats kag-c0: ")
            && fails[1].contains(" of them copies of a call a leader took, kernel path; "),
        "{read}"
    );
    assert_eq!(read.lines().last(), Some(fails[1]), "{read}");
    // A shard's line in the form before the second count gave no count.
    let planted = with("repeats calls asks 0 seeds 0 first none");
    std::fs::write(&file, planted).expect("the file is written");
    let (code, read) = cover(&file);
    assert_eq!(code, Some(1), "{read}");
    assert!(
        read.contains("FAIL lead repeats kag-c0: calls has a count from 0 of its 1 shards, kernel path\n"),
        "{read}"
    );
    assert!(!read.contains("ok lead repeats"), "{read}");
    // A shard with no count fails it too.
    let gone: String = out.lines().filter(|l| !l.starts_with("repeats links ")).map(|l| format!("{l}\n")).collect();
    std::fs::write(&file, gone).expect("the file is written");
    let (code, read) = cover(&file);
    let _ = std::fs::remove_file(&file);
    assert_eq!(code, Some(1), "{read}");
    assert!(
        read.contains("FAIL lead repeats kag-c0: links has a count from 0 of its 1 shards, kernel path\n"),
        "{read}"
    );
    assert!(!read.contains("ok lead repeats"), "{read}");
}

#[test]
fn the_cover_with_calls_on_the_kernels_path_reads_31_minima() {
    // Condition 5 of the stage-D reading: 31 of the page's 33, since the
    // free list's two wait for slice 3. A few seeds meet few minima, so
    // the cover fails here; what is pinned is which minima it reads.
    for (o, control) in [("kag-c0", false), ("ka-c0", true)] {
        let mut sweep = vec!["lead-sweep", "--option", o, "--count", "3", "--path", "kernel"];
        let mut cover = vec!["lead-cover", "--option", o, "--count", "3", "--path", "kernel"];
        if control {
            sweep.push("--control");
            cover.push("--control");
        }
        let (code, out) = run(&sweep);
        assert_eq!(code, Some(0), "{out}");
        let file = kept(&format!("sweep-cover-{o}"), &out);
        cover.push(file.to_str().expect("a path of text"));
        let (code, read) = run(&cover);
        let _ = std::fs::remove_file(&file);
        assert_eq!(code, Some(1), "three seeds meet few minima: {read}");
        let minima: Vec<&str> = read.lines().filter(|l| l.starts_with("minimum ")).collect();
        assert_eq!(minima.len(), 31, "{read}");
        assert!(!read.contains("minimum places-given") && !read.contains("minimum places-held"), "{read}");
        assert_eq!(read.contains("minimum control-order in calls: "), control, "{read}");
        assert_eq!(read.contains("minimum ok-then-change "), !control, "the one under test: {read}");
        let last = read.lines().last().expect("a last line");
        assert!(last.starts_with(&format!("FAILED lead cover {o}: ")), "{read}");
        assert!(last.ends_with(" of 31 minima met, kernel path"), "{read}");
        assert!(read.contains(&format!("ok lead sweep {o}: 24 seeds, 0 red, kernel path\n")), "{read}");
        // Seed 3 of `lag` has one late copy of a call no judge took on the
        // kernel's own option, and the control has none (the seeds' runs
        // moved when `shape-rule.2` began to refuse writes below a null, a
        // number or a text, which they draw).
        let repeats = if control {
            format!("ok lead repeats {o}: 0 call asks judged a repeat in 24 seeds, 0 of them copies of a call a leader took, kernel path\n")
        } else {
            format!(
                "ok lead repeats {o}: 1 call asks judged a repeat in 1 of 24 seeds, 0 of them copies of a call a leader took, \
                 kernel path; the first of each configuration: lag seed 3\n"
            )
        };
        assert!(read.contains(&repeats), "{read}");
    }
    // The model's path reads the page's 33, as before.
    let (_, out) = run(&["lead-sweep", "--option", "kag-c0", "--count", "3"]);
    let file = kept("sweep-cover-model", &out);
    let (_, read) = run(&["lead-cover", "--option", "kag-c0", "--count", "3", file.to_str().expect("a path of text")]);
    let _ = std::fs::remove_file(&file);
    assert_eq!(read.lines().filter(|l| l.starts_with("minimum ")).count(), 33, "{read}");
    let counts = read.lines().any(|l| l.starts_with("repeats ") || l.contains("lead repeats"));
    assert!(!counts, "the model's path counts none: {read}");
}

#[test]
fn a_cover_fails_on_a_shard_of_another_option_and_on_an_order_break_of_an_option_under_test() {
    // The frame's (n). A review covered the control's shards with
    // `--option kag-c0`, and the sweep's line read `ok`.
    let sweep = |o: &str, more: &[&str]| {
        let mut a = vec!["lead-sweep", "--option", o, "--configs", "calls", "--count", "3"];
        a.extend(more);
        let (code, out) = run(&a);
        assert_eq!(code, Some(0), "{out}");
        out
    };
    let cover = |o: &str, more: &[&str], file: &std::path::Path| {
        let mut a = vec!["lead-cover", "--option", o, "--sweep-only", "--configs", "calls", "--count", "3"];
        a.extend(more);
        a.push(file.to_str().expect("a path of text"));
        run(&a)
    };
    let (pick, control) = (sweep("kag-c0", &["--path", "kernel"]), sweep("ka-c0", &["--path", "kernel", "--control"]));
    let file = kept("cover-option", &pick);
    let name = file.to_str().expect("a path of text").to_string();
    // The pick's own shard passes, and prints no new line.
    let (code, read) = cover("kag-c0", &["--path", "kernel"], &file);
    assert_eq!(code, Some(0), "{read}");
    assert!(read.contains("ok lead sweep kag-c0: 3 seeds, 0 red, kernel path\n"), "{read}");
    assert_eq!(read.lines().count(), 5, "sweep, order, repeats, the sweep's line, the counts' line: {read}");
    // The control's shard under the pick's name fails the sweep's own
    // line, by the shard's name. The control's cover reads it well.
    std::fs::write(&file, &control).expect("the file is written");
    let (code, read) = cover("kag-c0", &["--path", "kernel"], &file);
    assert_eq!(code, Some(1), "{read}");
    assert!(read.contains(&format!("FAIL lead sweep kag-c0: the shard {name} ran ka-c0, not kag-c0\n")), "{read}");
    assert!(read.contains("FAIL lead sweep kag-c0: 3 seeds, 0 red, kernel path\n"), "{read}");
    assert!(!read.contains("ok lead sweep"), "{read}");
    let (code, read) = cover("ka-c0", &["--path", "kernel", "--control"], &file);
    assert_eq!(code, Some(0), "{read}");
    assert!(read.contains("ok lead sweep ka-c0: 3 seeds, 0 red, kernel path\n"), "{read}");
    // A shard cut short of its last line names no option.
    let cut: String = pick.lines().filter(|l| !l.starts_with("ok lead sweep ")).map(|l| format!("{l}\n")).collect();
    assert_ne!(cut, pick);
    std::fs::write(&file, cut).expect("the file is written");
    let (code, read) = cover("kag-c0", &["--path", "kernel"], &file);
    assert_eq!(code, Some(1), "{read}");
    assert!(
        read.contains(&format!("FAIL lead sweep kag-c0: the shard {name} does not end with a sweep's last line\n")),
        "{read}"
    );
    assert!(!read.contains("ok lead sweep"), "{read}");
    // An option under test with an `order` count after a definite answer
    // above 0 fails its sweep's line, on either path. The control, whose
    // count must be above 0, does not.
    let broken = |out: &str| -> String {
        let line = "order calls definite 2 unknown 0 pairs 50 first-definite 7@22 first-unknown none";
        let with: String = out
            .lines()
            .map(|l| if l.starts_with("order calls ") { line } else { l })
            .map(|l| format!("{l}\n"))
            .collect();
        assert_ne!(with, out);
        with
    };
    let model = sweep("kag-c0", &[]);
    for (shard, path, on) in [(&pick, &["--path", "kernel"][..], ", kernel path"), (&model, &[][..], "")] {
        std::fs::write(&file, broken(shard)).expect("the file is written");
        let (code, read) = cover("kag-c0", path, &file);
        assert_eq!(code, Some(1), "{read}");
        assert!(
            read.contains(
                "FAIL lead sweep kag-c0: calls has 2 pairs broken after a definite answer, and kag-c0 is under test\n"
            ),
            "{read}"
        );
        assert!(read.contains(&format!("FAIL lead sweep kag-c0: 3 seeds, 0 red{on}\n")), "{read}");
        assert!(!read.contains("ok lead sweep"), "{read}");
    }
    std::fs::write(&file, broken(&control)).expect("the file is written");
    let (code, read) = cover("ka-c0", &["--path", "kernel", "--control"], &file);
    let _ = std::fs::remove_file(&file);
    assert_eq!(code, Some(0), "{read}");
    assert!(read.contains("ok lead sweep ka-c0: 3 seeds, 0 red, kernel path\n"), "{read}");
    assert!(!read.contains("under test"), "{read}");
}

#[test]
fn a_seed_replayed_on_the_kernels_path_prints_its_count_of_call_asks_judged_a_repeat() {
    // `lead` prints the count on its error stream on the kernel's path,
    // and nothing of it on the model's, whose lines do not move.
    let lead = |more: &[&str]| {
        let mut a = vec!["lead", "calls", "1", "2", "--option", "kag-c0"];
        a.extend(more);
        let out = Command::new(env!("CARGO_BIN_EXE_sim-run"))
            .args(&a)
            .env_remove("RULE_OFF")
            .env_remove("RULE_HIT_FILE")
            .output()
            .expect("the runner runs");
        (out.status.code(), String::from_utf8(out.stderr).expect("the runner prints text"))
    };
    let (code, err) = lead(&["--path", "kernel"]);
    assert_eq!(code, Some(0), "{err}");
    let line = err.lines().find(|l| l.starts_with("call asks judged a repeat: ")).expect("the count's line");
    let (first, second) = line["call asks judged a repeat: ".len()..]
        .split_once(", of them copies of a call a leader took: ")
        .expect("both");
    assert!(first.parse::<u64>().is_ok() && second.parse::<u64>().is_ok(), "{line}");
    let (code, err) = lead(&[]);
    assert_eq!(code, Some(0), "{err}");
    assert!(!err.contains("judged a repeat"), "{err}");
}

/// The error stream of `lead <config> <from> <count> --option kag-c0
/// --path kernel`, which must end well.
fn replayed(config: &str, from: &str, count: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_sim-run"))
        .args(["lead", config, from, count, "--option", "kag-c0", "--path", "kernel"])
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .expect("the runner runs");
    assert_eq!(out.status.code(), Some(0));
    String::from_utf8(out.stderr).expect("the runner prints text")
}

#[test]
fn the_two_counts_of_a_seed_of_the_record_are_pinned_and_start_again_with_each_seed() {
    // Seed 3 of `lag` is the first seed of the kernel's record where a
    // call ask is judged a repeat: one late copy of a call no judge ever
    // took, so the first count is 1 and the second 0. No other test held
    // a count above 0, so a counter that never counted passed them all.
    // (It was seed 18 before `shape-rule.2` refused writes below a null,
    // a number or a text: the seeds draw such writes, so their runs moved.)
    let counts = |err: &str| err.lines().find(|l| l.starts_with("call asks judged a repeat: ")).map(str::to_string);
    let one = Some("call asks judged a repeat: 1, of them copies of a call a leader took: 0".to_string());
    let none = Some("call asks judged a repeat: 0, of them copies of a call a leader took: 0".to_string());
    assert_eq!(counts(&replayed("lag", "3", "1")), one);
    // Seed 4 counts none, and so do seeds 3 and 4 together count one:
    // each seed starts its counts again.
    assert_eq!(counts(&replayed("lag", "4", "1")), none);
    assert_eq!(counts(&replayed("lag", "3", "2")), one);
    assert_eq!(counts(&replayed("lag", "2", "3")), one);
    // The sweep's line of those seeds, and the cover's reading of it: it
    // fails on the first count as the reading's point 3 is written, and
    // not on the second.
    let (code, out) = run(&[
        "lead-sweep",
        "--option",
        "kag-c0",
        "--configs",
        "lag",
        "--from",
        "2",
        "--count",
        "3",
        "--path",
        "kernel",
    ]);
    assert_eq!(code, Some(0), "{out}");
    let line = out.lines().find(|l| l.starts_with("repeats ")).expect("the counts' line");
    assert_eq!(line, "repeats lag asks 1 seeds 1 first 3 taken 0 taken-seeds 0 taken-first none");
    let file = kept("sweep-lag-3", &out);
    let (code, read) = run(&[
        "lead-cover",
        "--option",
        "kag-c0",
        "--path",
        "kernel",
        "--sweep-only",
        "--configs",
        "lag",
        "--count",
        "3",
        file.to_str().expect("a path of text"),
    ]);
    let _ = std::fs::remove_file(&file);
    assert_eq!(code, Some(0), "{read}");
    assert!(
        read.contains(
            "repeats lag kag-c0: call asks judged a repeat 1, in 1 of 3 seeds; the first such seed: seed 3; \
             of them copies of a call a leader took 0, in 0 seeds; the first such seed: none\n"
        ),
        "{read}"
    );
    assert_eq!(
        read.lines().last(),
        Some(
            "ok lead repeats kag-c0: 1 call asks judged a repeat in 1 of 3 seeds, 0 of them copies of a call a leader took, \
             kernel path; the first of each configuration: lag seed 3"
        ),
        "{read}"
    );
    assert!(read.contains("ok lead sweep kag-c0: 3 seeds, 0 red, kernel path\n"), "{read}");
    assert!(!read.contains("repeats-taken"), "{read}");
}
