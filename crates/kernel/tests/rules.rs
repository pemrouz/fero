//! The rules the kernel crate keeps, checked by reading its source.
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed containers (their order can change between runs);
//! - no floats;
//! - no `unsafe`;
//! - no machine-sized integers, in any file. The kernel has no bridge of its
//!   own: a slice position comes from `wire`'s `num.rs`, the one bridge, so
//!   `usize` and `isize` never sit in the kernel's state. (A second bridge
//!   would be a change to the kernel's design, named here when made.)
//! - it depends on `wire` and `rule` and nothing else, with no build script
//!   and the workspace's lints; its features are `switch` (which turns on
//!   `rule`'s switch) and `tally`, and none is on by default;
//! - no file names the simulator, Raft, a clock, a random source or a
//!   build-time setting. The kernel reads only its inputs: a clock reading
//!   comes in as a number, never from a clock. This holds `fold-all.3` (the
//!   fold never reads the local clock, randomness or local settings) and the
//!   part of `writer-judging.4` that is structure: the kernel cannot reach a
//!   source that would make a replay differ.
//!
//! In 1b the kernel drives Raft itself and gains the `raft` edge; this wall
//! changes then, with the design.
//!
//! What no test here can check: that a build that ships has the `switch`
//! feature off. Cargo unifies features over one build, so a workspace-wide
//! test run turns the kernel's switch on whenever any crate in it asks.
//! `node tools/kernel-switch.mjs` checks the kernel's own graph instead.
//!
//! A file's unit tests (everything from `#[cfg(test)]` down) are not shipped
//! and are not scanned.

use std::fs;
use std::path::{Path, PathBuf};

/// The code of a line: the part before a `//` comment.
fn code(line: &str) -> &str {
    match line.find("//") {
        Some(i) => &line[..i],
        None => line,
    }
}

fn has_word(code: &str, word: &str) -> bool {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut from = 0;
    while let Some(i) = code[from..].find(word) {
        let start = from + i;
        let end = start + word.len();
        let before = code[..start].chars().next_back().is_some_and(is_ident);
        let after = code[end..].chars().next().is_some_and(is_ident);
        if !before && !after {
            return true;
        }
        from = end;
    }
    false
}

/// Every `.rs` file under `dir`, in a fixed order, as (path from `src/`, path).
fn sources(dir: &Path, from: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        let name = format!("{from}{}", p.file_name().unwrap().to_string_lossy());
        if p.is_dir() {
            sources(&p, &format!("{name}/"), out);
        } else if name.ends_with(".rs") {
            out.push((name, p));
        }
    }
}

/// The words no kernel file may name in its code.
const BANNED: [&str; 8] = ["HashMap", "HashSet", "f32", "f64", "unsafe", "std", "usize", "isize"];

/// What would let a replay differ: the simulator, Raft, a clock, a random
/// source, a setting read while building.
const OUTSIDE: [&str; 17] = [
    "sim",
    "raft",
    "Instant",
    "SystemTime",
    "UNIX_EPOCH",
    "_rdtsc",
    "__rdtscp",
    "rand",
    "rng",
    "Rng",
    "RngCore",
    "random",
    "getrandom",
    "RandomState",
    "OsRng",
    "env",
    "option_env",
];

/// The lines of one file that break a rule, as `file:line: word`.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let mut broken = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim() == "#[cfg(test)]" {
            break;
        }
        let code = code(line);
        for word in BANNED.iter().chain(OUTSIDE.iter()) {
            if has_word(code, word) {
                broken.push(format!("{name}:{}: `{word}`", n + 1));
            }
        }
    }
    broken
}

/// The lines of one table of the manifest, without blank lines and comments.
fn table<'a>(manifest: &'a str, header: &str) -> Vec<&'a str> {
    manifest
        .lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .collect()
}

fn sorted(mut lines: Vec<&str>) -> Vec<&str> {
    lines.sort_unstable();
    lines
}

#[test]
fn kernel_source_keeps_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), "", &mut files);
    assert!(files.iter().any(|(name, _)| name == "lib.rs"), "found no src/lib.rs");
    let mut broken = Vec::new();
    for (name, path) in &files {
        broken.extend(broken_in(name, &fs::read_to_string(path).unwrap()));
    }
    assert!(broken.is_empty(), "the kernel crate breaks its rules:\n{}", broken.join("\n"));
    let lib = fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(lib.lines().any(|l| l.trim() == "#![no_std]"), "src/lib.rs is not `#![no_std]`");
}

#[test]
fn kernel_depends_on_wire_and_rule_only() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert_eq!(
        sorted(table(&manifest, "[dependencies]")),
        ["rule = { path = \"../rule\" }", "wire = { path = \"../wire\" }"],
        "the kernel depends on the wire and rule crates only, with no feature of theirs turned on"
    );
    // No other way in for outside code: dev, build and target dependencies,
    // and a build script, which runs on the building machine with `std`.
    for line in manifest.lines() {
        let l = line.trim();
        assert!(!(l.starts_with('[') && l.contains("dependencies") && l != "[dependencies]"), "the manifest has {l}");
        assert!(!l.starts_with("build ="), "the manifest names a build script");
    }
    assert!(!root.join("build.rs").exists(), "the kernel crate has a build script");
    assert_eq!(table(&manifest, "[lints]"), ["workspace = true"], "the kernel crate takes the workspace's lints");
    assert_eq!(
        sorted(table(&manifest, "[features]")),
        ["switch = [\"rule/switch\"]", "tally = []"],
        "the kernel's features are `switch` and `tally`, and none is on by default"
    );
}

#[test]
fn switched_says_whether_the_switch_is_built_in() {
    // On only in a test build that asks for `switch`, directly or through a
    // crate that turns it on. Whether a build that ships has it off is
    // `tools/kernel-switch.mjs`'s check, not this one's.
    assert_eq!(kernel::SWITCHED, cfg!(feature = "switch"));
}

#[test]
fn the_kernel_scan_can_fail() {
    // Each planted line must be reported; the same text as a comment or in a
    // unit test must not be.
    let bad = [
        "use std::vec::Vec;",
        "let m: HashMap<u32, u32> = HashMap::new();",
        "let s = HashSet::new();",
        "let x: f64 = 1.0;",
        "unsafe { core::hint::unreachable_unchecked() }",
        "pub struct Span { at: usize }",
        "fn back(n: isize) {}",
        "use sim::lead::Key;",
        "fn f(n: &mut raft::RawNode) {}",
        "let t = Instant::now();",
        "let t = SystemTime::now().duration_since(UNIX_EPOCH);",
        "let c = core::arch::x86_64::_rdtsc();",
        "let r = rand::random::<u64>();",
        "fn pick(rng: &mut Rng) {}",
        "const AT: &str = env!(\"HOME\");",
        "const AT: Option<&str> = option_env!(\"FERO_SLOTS\");",
    ];
    for line in bad {
        assert!(!broken_in("judge.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("judge.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("judge.rs", &format!("#[cfg(test)]\n{line}")).is_empty(), "seen in a unit test: {line}");
    }
    // The kernel has no bridge file of its own.
    assert!(!broken_in("num.rs", "pub fn ix(i: u32) -> usize { 0 }").is_empty());
    // A clock reading handed in, the writer's time and names that only hold
    // a banned word inside them are fine.
    let fine = [
        "#![no_std]",
        "Seal { clock: u64 },",
        "pub fn writer_time(&self) -> u64 { self.time }",
        "let simple = raft_index + 1;",
        "let at = wire::num::at(self.len32);",
    ];
    for line in fine {
        assert!(broken_in("judge.rs", line).is_empty(), "reported, but fine: {line}");
    }
}
