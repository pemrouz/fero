//! The rules the flow crate keeps, checked by reading its source, as the
//! kernel's `tests/rules.rs` does for the kernel (flow sits in the kernel's
//! graph once Node owns it):
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed containers, no floats, no `unsafe`;
//! - no machine-sized integer named, in any file: a slice position comes
//!   from `wire`'s number bridge;
//! - no state outside a `Links` (no `static`), and nothing that reads a
//!   clock, the environment or a file while building;
//! - it depends on `wire` and `rule` and nothing else, with the workspace's
//!   lints, and none of its features is on by default.

use std::fs;
use std::path::Path;

/// Each source file's code, its comments taken out, with its name.
fn sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    for f in fs::read_dir(dir).unwrap() {
        let path = f.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        let code: Vec<&str> = text.lines().map(|l| l.split("//").next().unwrap_or("")).collect();
        out.push((path.file_name().unwrap().to_string_lossy().into_owned(), code.join("\n")));
    }
    out
}

/// Whether `word` stands alone in `code`, not inside a longer name.
fn names(code: &str, word: &str) -> bool {
    let b = code.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    code.match_indices(word).any(|(i, _)| {
        let before = i == 0 || !ident(b[i - 1]);
        let after = b.get(i + word.len()).is_none_or(|&c| !ident(c));
        before && after
    })
}

#[test]
fn the_crate_is_no_std() {
    let lib = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    assert!(lib.contains("#![no_std]"));
}

#[test]
fn no_file_names_what_flow_must_not_use() {
    let words = [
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
    let mut found = Vec::new();
    for (file, code) in sources() {
        for w in words {
            if names(&code, w) {
                found.push(format!("{file}: {w}"));
            }
        }
        if code.contains("cfg(target") {
            found.push(format!("{file}: cfg(target"));
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_check_can_fail() {
    assert!(names("let n: usize = 1;", "usize"));
    assert!(!names("my_usize_like", "usize"));
}

#[test]
fn it_depends_on_wire_and_rule_only() {
    let toml = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let deps = toml.split("[dependencies]").nth(1).unwrap().split('[').next().unwrap();
    let names: Vec<&str> = deps
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split('=').next().unwrap().trim())
        .collect();
    assert_eq!(names, ["rule", "wire"]);
    assert!(toml.contains("[lints]\nworkspace = true"));
    assert!(!toml.contains("default ="));
    assert!(!toml.contains("build ="));
}
