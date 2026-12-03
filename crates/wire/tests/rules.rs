//! The rules the wire crate keeps, checked by reading its source.
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed containers (their order can change between runs);
//! - no floats;
//! - no `unsafe`;
//! - no machine-sized integers: the only file that may name `usize` or
//!   `isize` is `src/num.rs`, the bridge to slice positions;
//! - no dependency of any kind, no build script, and the workspace's lints.
//!
//! The WASM build is 32-bit and the native build is 64-bit. A machine-sized
//! number in a byte form would make the two disagree. The bytes are fero's
//! wire and its log, so the two builds must agree to the byte.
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

/// The lines of one file that break a rule, as `file:line: word`.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let mut broken = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim() == "#[cfg(test)]" {
            break;
        }
        let code = code(line);
        let mut banned = vec!["HashMap", "HashSet", "f32", "f64", "unsafe", "std"];
        if name != "num.rs" {
            banned.extend(["usize", "isize"]);
        }
        for word in banned {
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

#[test]
fn wire_source_keeps_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), "", &mut files);
    assert!(files.iter().any(|(name, _)| name == "lib.rs"), "found no src/lib.rs");
    let mut broken = Vec::new();
    for (name, path) in &files {
        broken.extend(broken_in(name, &fs::read_to_string(path).unwrap()));
    }
    assert!(broken.is_empty(), "the wire crate breaks its rules:\n{}", broken.join("\n"));
    let lib = fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(lib.lines().any(|l| l.trim() == "#![no_std]"), "src/lib.rs is not `#![no_std]`");
}

#[test]
fn wire_depends_on_nothing() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(manifest.lines().any(|l| l.trim() == "[dependencies]"), "no [dependencies] table");
    assert!(table(&manifest, "[dependencies]").is_empty(), "the wire crate has no dependency");
    // No other way in for outside code: dev, build and target dependencies,
    // and a build script, which runs on the building machine with `std`.
    for line in manifest.lines() {
        let l = line.trim();
        assert!(!(l.starts_with('[') && l.contains("dependencies") && l != "[dependencies]"), "the manifest has {l}");
        assert!(!l.starts_with("build ="), "the manifest names a build script");
    }
    assert!(!root.join("build.rs").exists(), "the wire crate has a build script");
    assert_eq!(table(&manifest, "[lints]"), ["workspace = true"], "the wire crate takes the workspace's lints");
}

#[test]
fn the_wire_scan_can_fail() {
    // Each planted line must be reported; the same text as a comment or in a
    // unit test must not be.
    let bad = [
        "use std::vec::Vec;",
        "extern crate std;",
        "let m: HashMap<u32, u32> = HashMap::new();",
        "let s = HashSet::new();",
        "let x: f64 = 1.0;",
        "fn f(a: f32) {}",
        "unsafe { core::hint::unreachable_unchecked() }",
        "pub struct Span { at: usize }",
        "fn back(n: isize) {}",
    ];
    for line in bad {
        assert!(!broken_in("value.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("value.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("value.rs", &format!("#[cfg(test)]\n{line}")).is_empty(), "seen in a unit test: {line}");
    }
    assert!(broken_in("num.rs", "pub fn ix(i: u32) -> usize { usize::try_from(i).unwrap() }").is_empty());
    assert_eq!(broken_in("value/num.rs", "pub fn ix(i: u32) -> usize { 0 }").len(), 1, "only src/num.rs is the bridge");
    assert!(broken_in("lib.rs", "#![no_std]\nfn find_usize_free(stdin_like: u32) {}").is_empty());
    let manifest = "[dependencies]\nraft = { path = \"../raft\" }\n\n[lints]\nworkspace = true\n";
    assert_eq!(table(manifest, "[dependencies]"), ["raft = { path = \"../raft\" }"]);
}
