//! The codec guard's wall (spec/SHELL.md 5.6): a test binary never
//! shipped, on `kernel`, `wire` and `rule` alone.
//!
//! - its dependencies are exactly `DEPS`, all in this workspace, so the
//!   guard reaches no outside crate (the allow-list gate,
//!   `tools/crates-gate.mjs`, fails on one too);
//! - it is never published (`publish.workspace`, which is false);
//! - no file names `unsafe`, beside the lint that forbids it;
//! - nothing hides code from this scan: no `#[path]` and no `include!`.

use std::fs;
use std::path::Path;

/// The crate's dependencies, each a path in this workspace.
const DEPS: [&str; 3] = ["kernel", "wire", "rule"];

fn manifest() -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).expect("the manifest reads")
}

/// The names under `[dependencies]`, in order, each with whether it is a
/// path in this workspace.
fn deps(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[dependencies]";
            continue;
        }
        if inside && !line.is_empty() && !line.starts_with('#') {
            let name = line.split('=').next().unwrap_or_default().trim().to_string();
            out.push((name, line.contains("path = \"../")));
        }
    }
    out
}

fn sources() -> Vec<(String, String)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    for e in fs::read_dir(src).expect("src reads") {
        let p = e.expect("an entry").path();
        out.push((p.display().to_string(), fs::read_to_string(&p).expect("a file reads")));
    }
    out
}

/// Breaks the wall finds in `manifest` and the source files.
fn breaks(manifest: &str, files: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    let found = deps(manifest);
    let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    if names != DEPS {
        out.push(format!("dependencies {names:?}, not {DEPS:?}"));
    }
    for (name, _) in found.iter().filter(|(_, path)| !path) {
        out.push(format!("{name} is not a path in this workspace"));
    }
    if !manifest.contains("publish.workspace = true") {
        out.push("the crate may be published".to_string());
    }
    if !manifest.contains("unsafe_code = \"forbid\"") {
        out.push("unsafe code is not forbidden".to_string());
    }
    for (name, text) in files {
        for word in ["unsafe", "#[path", "include!", "include_bytes!", "include_str!"] {
            if text.contains(word) {
                out.push(format!("{name} names {word}"));
            }
        }
    }
    out
}

#[test]
fn the_guard_keeps_its_wall() {
    assert_eq!(breaks(&manifest(), &sources()), Vec::<String>::new());
}

#[test]
fn the_checks_can_fail() {
    let m = manifest();
    let files = sources();
    let plant = |m: &str, f: &[(String, String)]| breaks(m, f).len();
    assert_eq!(plant(&m.replace("rule = { path", "mio = \"1\"\nrule = { path"), &files), 2, "an outside crate");
    assert_eq!(plant(&m.replace("publish.workspace = true", ""), &files), 1, "published");
    assert_eq!(plant(&m.replace("unsafe_code = \"forbid\"", ""), &files), 1, "unsafe allowed");
    let mut more = files.clone();
    more.push(("planted.rs".to_string(), format!("{} {{}}", "unsafe")));
    assert_eq!(plant(&m, &more), 1, "a file with unsafe");
}
