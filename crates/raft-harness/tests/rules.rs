// Licensed under the Apache License, Version 2.0.

//! The rules the raft crate keeps, checked by reading its source.
//!
//! - no hashed containers (their order can change between runs);
//! - no machine-sized integers and no floats: the only file that may name
//!   `usize` is `num.rs`, the bridge to slice positions;
//! - no `unsafe`, no `std`, no outside crates;
//! - no atomic but the one in `seeded.rs`, the seeded random source a host
//!   that replays gives each copy (spec/SHELL.md 1.2). It is one of the
//!   four files that are not Go's, with `num.rs`, `gostd.rs` and
//!   `raftpb/data.rs`, an entry's shared data, whose `Rc` holds no atomic.
//!
//! Test files (`*_test.rs`) are not shipped and are not scanned.

use std::fs;
use std::path::{Path, PathBuf};

use scan::{has_word, lex, sources};

fn raft_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("raft")
}

#[test]
fn raft_source_keeps_the_rules() {
    let mut files = Vec::new();
    sources(&raft_dir().join("src"), "src/", &mut files);
    assert!(files.len() >= 20, "found only {} source files", files.len());

    let banned = ["HashMap", "HashSet", "isize", "f32", "f64", "unsafe", "std"];
    let mut bad = Vec::new();
    for (name, path) in &files {
        let is_num = name.ends_with("/num.rs");
        let is_seeded = name.ends_with("/seeded.rs");
        // A `_test.rs` file is test code: it is not in the shipped crate, and
        // it may use `std` (to catch a panic).
        if name.ends_with("_test.rs") {
            continue;
        }
        let lines = lex(&fs::read_to_string(path).unwrap());
        for l in lines.unwrap_or_else(|n| panic!("{name}:{n}: a string or a comment that never closes")) {
            let (n, c) = (l.n, l.code.as_str());
            // `#![no_std]` and `#![forbid(unsafe_code)]` say the rule; they do not break it.
            if c.contains("#![no_std]") || c.contains("#![forbid(unsafe_code)]") {
                continue;
            }
            for w in banned {
                if has_word(c, w) {
                    bad.push(format!("{name}:{n}: `{w}`"));
                }
            }
            if !is_num && has_word(c, "usize") {
                bad.push(format!("{name}:{n}: `usize` outside num.rs"));
            }
            if !is_seeded && (has_word(c, "atomic") || c.contains("Atomic")) {
                bad.push(format!("{name}:{n}: an atomic outside seeded.rs"));
            }
        }
    }
    assert!(bad.is_empty(), "the raft crate breaks its rules:\n{}", bad.join("\n"));

    let lib = fs::read_to_string(raft_dir().join("src").join("lib.rs")).unwrap();
    assert!(lib.contains("#![no_std]") && lib.contains("#![forbid(unsafe_code)]"));
}

#[test]
fn raft_has_no_outside_crates() {
    let manifest = fs::read_to_string(raft_dir().join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_deps = line.contains("dependencies");
            continue;
        }
        assert!(!(in_deps && !line.is_empty() && !line.starts_with('#')), "raft has a dependency: {line}");
    }
}
