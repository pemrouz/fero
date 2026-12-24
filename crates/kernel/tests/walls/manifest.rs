//! The manifest: what the crate depends on, its features and its lints.
//!
//! What no test here can check: that a build that ships has the `switch`
//! feature off. Cargo unifies features over one build, so a workspace-wide
//! test run turns the kernel's switch on whenever any crate in it asks.
//! `node tools/kernel-switch.mjs` checks the kernel's own graph instead.

use std::fs;
use std::path::Path;

use scan::table;

fn sorted(mut lines: Vec<&str>) -> Vec<&str> {
    lines.sort_unstable();
    lines
}

/// What the manifest breaks. Its tables are `[package]`, `[lib]`,
/// `[features]`, `[dependencies]`, `[dev-dependencies]` and `[lints]`, in
/// that order, with no key before the first: so no build or target
/// dependencies, no `[[bin]]` or other target, and no `lib.path` written above the tables. `[lib]`
/// holds only `doctest = false`, since a `path` there takes the crate's
/// root from any place, where the scan of `src/` never reads it. No build
/// script, which runs on the building machine with `std`. The kernel
/// depends on `wire`, `rule`, `flow` and `raft` only, with no feature of theirs
/// turned on; its features are `switch`, `tally` and `overlay`
/// (for timing only, spec/SURFACE.md 5.6), none on by default and none
/// turning on another crate's feature but `switch`; its tests add only
/// `rule`'s runner of plants, which turns no switch on, and the reader of
/// source this file uses; it takes the workspace's lints.
fn manifest_broken(manifest: &str) -> Vec<String> {
    let lines: Vec<&str> = manifest.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let tables: Vec<&str> = lines.iter().copied().filter(|l| l.starts_with('[')).collect();
    let mut broken = Vec::new();
    if tables != ["[package]", "[lib]", "[features]", "[dependencies]", "[dev-dependencies]", "[lints]"] {
        broken.push(format!("the tables are {tables:?}"));
    }
    if !lines.first().is_some_and(|l| l.starts_with('[')) {
        broken.push("a key comes before the first table".to_string());
    }
    if lines.iter().any(|l| l.split('=').next().is_some_and(|key| key.trim() == "build")) {
        broken.push("it names a build script".to_string());
    }
    if table(manifest, "[lib]") != ["doctest = false"] {
        broken.push(format!("[lib] holds {:?}, not only `doctest = false`", table(manifest, "[lib]")));
    }
    let deps = sorted(table(manifest, "[dependencies]"));
    let want = [
        "flow = { path = \"../flow\" }",
        "raft = { path = \"../raft\" }",
        "rule = { path = \"../rule\" }",
        "wire = { path = \"../wire\" }",
    ];
    if deps != want {
        broken.push(format!("the dependencies are {deps:?}, not wire, rule, flow and raft with no feature of theirs"));
    }
    let dev = table(manifest, "[dev-dependencies]");
    if dev != ["rule = { path = \"../rule\", features = [\"plants\"] }", "scan = { path = \"../scan\" }"] {
        broken.push(format!("the tests depend on {dev:?}, not on `rule`'s runner of plants and `scan` alone"));
    }
    let features = sorted(table(manifest, "[features]"));
    if features != ["overlay = []", "switch = [\"rule/switch\"]", "tally = []"] {
        broken.push(format!(
            "the features are {features:?}, not `overlay`, `switch` and `tally` with none on by default"
        ));
    }
    if table(manifest, "[lints]") != ["workspace = true"] {
        broken.push("it does not take the workspace's lints".to_string());
    }
    broken
}

#[test]
fn kernel_manifest_keeps_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let broken = manifest_broken(&manifest);
    assert!(broken.is_empty(), "the kernel's manifest breaks its rules:\n{}", broken.join("\n"));
    assert!(!root.join("build.rs").exists(), "the kernel crate has a build script");
}

#[test]
fn the_manifest_check_can_fail() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let planted = |from: &str, to: &str| {
        assert!(manifest.contains(from), "the plant's anchor is gone: {from}");
        manifest.replacen(from, to, 1)
    };
    let bad = [
        planted("[lib]\n", "[lib]\npath = \"elsewhere/lib.rs\"\n"),
        planted("[lib]\n", "[ lib ]\n"),
        planted("[package]\n", "lib.path = \"elsewhere/lib.rs\"\n\n[package]\n"),
        planted("[lints]\n", "[[bin]]\nname = \"judge\"\npath = \"elsewhere/main.rs\"\n\n[lints]\n"),
        planted("[lints]\n", "[target.'cfg(unix)'.dependencies]\nrule = { path = \"../rule\" }\n\n[lints]\n"),
        planted("[dev-dependencies]\n", "[dev-dependencies]\nsim = { path = \"../sim\" }\n"),
        planted("[\"plants\"]", "[\"plants\", \"switch\"]"),
        planted("[lib]\n", "build = \"build.rs\"\n\n[lib]\n"),
        planted("wire = { path = \"../wire\" }", "wire = { path = \"../wire\", features = [\"x\"] }"),
        planted("flow = { path = \"../flow\" }", "flow = { path = \"../flow\", features = [\"switch\"] }"),
        planted("flow = { path = \"../flow\" }\n", ""),
        planted("raft = { path = \"../raft\" }\n", ""),
        planted("raft = { path = \"../raft\" }", "raft = { path = \"../raft\", features = [\"x\"] }"),
        planted("tally = []", "tally = []\ndefault = [\"switch\"]"),
        planted("overlay = []", "overlay = []\ndefault = [\"overlay\"]"),
        planted("overlay = []", "overlay = [\"rule/switch\"]"),
        planted("[lints]\nworkspace = true", "[lints]\nworkspace = false"),
    ];
    for (k, manifest) in bad.iter().enumerate() {
        assert!(!manifest_broken(manifest).is_empty(), "plant {k} not seen:\n{manifest}");
    }
}

#[test]
fn switched_says_whether_the_switch_is_built_in() {
    // On only in a test build that asks for `switch`, directly or through a
    // crate that turns it on. Whether a build that ships has it off is
    // `tools/kernel-switch.mjs`'s check, not this one's.
    assert_eq!(kernel::SWITCHED, cfg!(feature = "switch"));
}

#[test]
fn tallied_says_whether_the_counters_are_built_in() {
    // The bench against best asserts it false (DESIGN 5.5, CP6), since a
    // count on the hot path would time the counters with the kernel.
    assert_eq!(kernel::TALLIED, cfg!(feature = "tally"));
}
