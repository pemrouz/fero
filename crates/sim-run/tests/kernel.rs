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
fn a_seed_on_the_kernels_path_stops_at_its_first_input_not_built() {
    // Step B1: the door is built and no input's function is. The stand-in's
    // first take is a seed's first input; with a listener on, each new copy
    // is first told to listen.
    let (code, out) = run(&["lead", "base", "1", "2", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
    assert_eq!(code, Some(1));
    assert_eq!(
        out,
        "FAIL lead base kag-c0 seed 1: kernel: Input::Take is not built yet; step B8 builds it (DESIGN 6)\n"
    );
    let (code, out) = run(&["lead", "listen", "1", "1", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
    assert_eq!(code, Some(1));
    assert_eq!(
        out,
        "FAIL lead listen kag-c0 seed 1: kernel: Input::Listen is not built yet; step B8 builds it (DESIGN 6)\n"
    );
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
    assert_eq!(code, Some(1));
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines.first(),
        Some(&"FAIL lead sweep kag-c0 base seed 1: kernel: Input::Take is not built yet; step B8 builds it (DESIGN 6)")
    );
    assert!(lines.contains(&"path base kernel"));
    assert_eq!(lines.last(), Some(&"FAIL lead sweep kag-c0: 0 seeds, 1 red, writes-only, kernel path"));
}

#[test]
fn the_scripts_run_on_the_kernels_path_with_no_plant() {
    // Step B7: the scripts run on the kernel's path, each with no plant,
    // since the kernel's plants come at B9. Each script's stand-in takes
    // before its point, and the take is B8's, so each stops there.
    let (code, out) = run(&["lead-scripts", "--option", "kag-c0", "--writes-only", "--path", "kernel"]);
    assert_eq!(code, Some(1));
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 11, "one line a script, no plant runs, and the last: {out}");
    assert!(
        lines.contains(
            &"FAIL scenario transfer-drop: kernel: Input::Take is not built yet; step B8 builds it (DESIGN 6)"
        ),
        "{out}"
    );
    assert_eq!(lines.last(), Some(&"FAILED lead scripts kag-c0: 0 of 10, writes-only, kernel path"));
}

#[test]
fn the_event_tables_are_green_and_a_rule_no_marker_holds_does_not_bite() {
    let (code, out) = run(&["kernel-events"]);
    assert_eq!(code, Some(0));
    assert!(out.ends_with("ok kernel-events: 12 of 12 tables green\n"), "{out}");
    // No marker holds this id, so switched off it changes nothing: no table
    // goes red, and the run says the rule does not bite.
    let (code, out) = run(&["kernel-events", "--off", "no-such-rule.1"]);
    assert_eq!(code, Some(1));
    assert!(out.contains("table new-copy (E12): green, and green with no-such-rule.1 off\n"), "{out}");
    assert!(out.ends_with("FAIL kernel-events --off no-such-rule.1: no table goes red, of 12\n"), "{out}");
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
    // after: 6.
    for id in ["fold-all.1", "row-version.1", "row-store.1"] {
        let (code, out) = run(&["kernel-events", "--off", id]);
        assert_eq!(code, Some(0), "{out}");
        for table in ["apply-bytes (E7)", "apply-rows (E7)", "follower (E11)"] {
            assert!(out.contains(&format!("table {table}: green, and red with {id} off: ")), "{id}: {out}");
        }
        assert!(out.contains(&format!("table new-copy (E12): green, and green with {id} off\n")), "{id}: {out}");
        let reds = match id {
            "fold-all.1" => 4,
            "row-version.1" => 5,
            _ => 6,
        };
        assert!(
            out.ends_with(&format!("ok kernel-events --off {id}: it bites: {reds} of 12 tables red\n")),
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
    // new copy stays green.
    let ids: [(&str, &[&str]); 4] = [
        ("writer-judging.3", &["loss (E9)"]),
        ("writer-judging.5", &["drop (E5)", "gain (E8)", "loss (E9)"]),
        ("writer-judging.11", &["drop (E5)"]),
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
            out.ends_with(&format!("ok kernel-events --off {id}: it bites: {reds} of 12 tables red\n")),
            "{id}: {out}"
        );
    }
}
