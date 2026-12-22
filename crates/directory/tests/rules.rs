//! The rules the directory crate keeps, checked by reading its source, as
//! flow's `tests/rules.rs` does for flow:
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed container of `std`'s, no floats, no `unsafe`. The table's
//!   own indexes hash with a seed the caller gives, and nothing the table
//!   gives depends on their order (the table's row
//!   `same_inputs_any_seed_same_effects`);
//! - no machine-sized integer named, in any file: a slice position comes
//!   from `wire`'s number bridge;
//! - no state outside a `Directory` (no `static`), and nothing that reads a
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
fn no_file_names_what_the_directory_must_not_use() {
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

#[test]
fn it_depends_on_wire_and_rule_only() {
    let toml = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    assert_eq!(deps(&toml), ["rule", "wire"]);
    assert!(toml.contains("[lints]\nworkspace = true"));
    assert!(!toml.contains("default ="));
    assert!(!toml.contains("build ="));
}

#[test]
fn the_dependency_check_can_fail() {
    let base = "[dependencies]\nrule = { path = \"../rule\" }\nwire = { path = \"../wire\" }\n";
    assert_eq!(deps(base), ["rule", "wire"]);
    assert_eq!(deps(&format!("{base}[dev-dependencies]\nx = \"1\"\n")), ["rule", "wire"]);
    for more in [
        "[build-dependencies]\nx = \"1\"\n",
        "[target.'cfg(unix)'.dependencies]\nx = \"1\"\n",
        "[dependencies.x]\nversion = \"1\"\n",
        "[target.'cfg(unix)'.dependencies.x]\nversion = \"1\"\n",
        "[target.'cfg(unix)'.build-dependencies]\nx = \"1\"\n",
    ] {
        assert_eq!(deps(&format!("{base}{more}")), ["rule", "wire", "x"], "{more}");
    }
}
