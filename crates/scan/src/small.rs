//! The rules of a small crate in the kernel's graph, `flow` and
//! `directory`, and of `solo`, which steps the kernel, whole:
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed container of `std`'s, no floats, no `unsafe`;
//! - no machine-sized integer named, in any file: a slice position comes
//!   from `wire`'s number bridge;
//! - no `static`, and nothing that reads a clock, the environment or a
//!   file while building, and no `cfg` of the target's;
//! - it depends on `wire` and `rule` and nothing else (`solo`, on `kernel`
//!   and `wire`), with the workspace's
//!   lints, no build script, and none of its features on by default.

use super::{has_word, lex, sources};
use std::fs;
use std::path::Path;

const BANNED: [&str; 16] = [
    "std",
    "usize",
    "isize",
    "unsafe",
    "HashMap",
    "HashSet",
    "f32",
    "f64",
    "static",
    "Instant",
    "SystemTime",
    "include",
    "include_bytes",
    "include_str",
    "env",
    "option_env",
];

/// What the crate at `root` breaks of this file's rules.
///
/// # Panics
/// When a file of it cannot be read.
#[must_use]
pub fn broken(root: &Path) -> Vec<String> {
    broken_on(root, &["rule", "wire"])
}

/// As [`broken`], for a crate that stands on the crates `on`, in order.
///
/// # Panics
/// When a file of it cannot be read.
#[must_use]
pub fn broken_on(root: &Path, on: &[&str]) -> Vec<String> {
    let mut files = Vec::new();
    sources(&root.join("src"), "", &mut files);
    let mut out = Vec::new();
    for (name, path) in files {
        out.extend(broken_in(&name, &fs::read_to_string(path).unwrap()));
    }
    out.extend(manifest_broken(&fs::read_to_string(root.join("Cargo.toml")).unwrap(), on));
    if root.join("build.rs").exists() {
        out.push("a build script".into());
    }
    out
}

fn broken_in(name: &str, text: &str) -> Vec<String> {
    let lines = match lex(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let mut out = Vec::new();
    if name == "lib.rs" && !lines.iter().any(|l| l.code.trim() == "#![no_std]") {
        out.push("lib.rs: not `#![no_std]`".into());
    }
    for l in &lines {
        out.extend(BANNED.iter().filter(|w| has_word(&l.code, w)).map(|w| format!("{name}:{}: `{w}`", l.n)));
        if l.code.contains("cfg(target") {
            out.push(format!("{name}:{}: a `cfg` of the target's", l.n));
        }
    }
    out
}

fn manifest_broken(toml: &str, on: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    if deps(toml) != on {
        out.push(format!("it depends on {:?}, not on {on:?} alone", deps(toml)));
    }
    if !toml.contains("[lints]\nworkspace = true") {
        out.push("it does not take the workspace's lints".into());
    }
    out.extend(["default =", "build ="].iter().filter(|w| toml.contains(**w)).map(|w| format!("Cargo.toml: `{w}`")));
    out
}

/// The names a `Cargo.toml` depends on outside its tests: every section
/// that names dependencies (plain, build, per target, or one dependency a
/// section, per target too) but `dev-dependencies`.
fn deps(toml: &str) -> Vec<String> {
    const KINDS: [&str; 2] = ["dependencies", "build-dependencies"];
    let mut out = Vec::new();
    // Whether the lines of the section being read name dependencies.
    let mut listing = false;
    for line in toml.lines().map(str::trim) {
        if let Some(head) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let parts: Vec<&str> = head.trim().split('.').collect();
            listing = parts.last().is_some_and(|p| KINDS.contains(p));
            // `[dependencies.name]`, or a target's: the header names one.
            if let Some(k) = parts.iter().position(|p| KINDS.contains(p)) {
                if k + 1 < parts.len() {
                    out.push(parts[k + 1..].join("."));
                }
            }
            continue;
        }
        if listing && !line.is_empty() && !line.starts_with('#') {
            out.push(line.split('=').next().unwrap_or("").trim().to_string());
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_check_can_fail() {
        assert_eq!(broken_in("lib.rs", "#![no_std]\n// usize, in a comment\nlet my_usize_like = 1;"), [""; 0]);
        assert_eq!(broken_in("lib.rs", "let n: usize = 1;"), ["lib.rs: not `#![no_std]`", "lib.rs:1: `usize`"]);
        assert_eq!(broken_in("a.rs", "\n#[cfg(target_os = \"linux\")]"), ["a.rs:2: a `cfg` of the target's"]);
        assert_eq!(broken_in("a.rs", "\"never closed"), ["a.rs:1: a string or a comment that never closes"]);
    }

    #[test]
    fn the_manifest_check_can_fail() {
        let base = "[dependencies]\nrule = { path = \"../rule\" }\nwire = { path = \"../wire\" }\n";
        let lints = "[lints]\nworkspace = true\n";
        let alone = |toml: &str| manifest_broken(toml, &["rule", "wire"]);
        assert_eq!(alone(&format!("{base}{lints}")), [""; 0]);
        assert_eq!(alone(&format!("{base}[dev-dependencies]\nx = \"1\"\n{lints}")), [""; 0]);
        assert_eq!(manifest_broken(&format!("{base}{lints}"), &["wire"]).len(), 1);
        for more in [
            "[build-dependencies]\nx = \"1\"\n",
            "[target.'cfg(unix)'.dependencies]\nx = \"1\"\n",
            "[dependencies.x]\nversion = \"1\"\n",
            "[target.'cfg(unix)'.dependencies.x]\nversion = \"1\"\n",
            "[target.'cfg(unix)'.build-dependencies]\nx = \"1\"\n",
        ] {
            assert_eq!(deps(&format!("{base}{more}")), ["rule", "wire", "x"], "{more}");
        }
        assert_eq!(alone(base), ["it does not take the workspace's lints"]);
        assert_eq!(alone(&format!("{base}{lints}default = []\n")), ["Cargo.toml: `default =`"]);
    }
}
