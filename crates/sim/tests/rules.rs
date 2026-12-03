//! The rules the sim crate keeps, checked by reading its source.
//!
//! - no hashed containers (their order can change between runs);
//! - no machine-sized integers and no floats: the only file that may name
//!   `usize` is `num.rs`, the bridge to slice positions;
//! - no `unsafe`, no `std`.
//!
//! The WASM build is 32-bit and the native build is 64-bit. A machine-sized
//! number in state or in the trace would make the two disagree. Probe P2's
//! byte check is the backstop; this scan is the first line.
//!
//! A file's unit tests (everything from `#[cfg(test)]` down) are not shipped
//! and are not scanned.
//!
//! The leader-path model's plain model shares no code with its path: the
//! plain model's file may take from `lead.rs` only the shared input and
//! output types, and the two files never name each other.

use std::fs;
use std::path::Path;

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

#[test]
fn sim_source_keeps_the_rules() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<_> = fs::read_dir(&src).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    assert!(files.len() >= 14, "found only {} source files", files.len());
    let mut broken = Vec::new();
    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            if line.trim() == "#[cfg(test)]" {
                break;
            }
            let code = code(line);
            let mut banned = vec!["HashMap", "HashSet", "isize", "f32", "f64", "unsafe", "std"];
            if name != "num.rs" {
                banned.push("usize");
            }
            for word in banned {
                if has_word(code, word) {
                    broken.push(format!("{name}:{}: `{word}`", n + 1));
                }
            }
        }
    }
    assert!(broken.is_empty(), "the sim crate breaks its rules:\n{}", broken.join("\n"));
    let manifest = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let deps: Vec<&str> = manifest
        .lines()
        .skip_while(|l| l.trim() != "[dependencies]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.trim().is_empty())
        .collect();
    // When the kernel's path comes into the leader-path world, this list
    // becomes exactly `raft`, `kernel` (with its `switch` and `tally`
    // features), `wire` and `rule`, and not before.
    assert_eq!(deps, ["raft = { path = \"../raft\" }"], "the sim crate depends on the raft crate only");
}

/// The identifiers a file takes from `crate::lead`: in `use` statements,
/// whole (a list may span lines), and in paths written inline.
fn taken_from_lead(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut stmt = String::new();
    let mut first = 0;
    for (n, line) in text.lines().enumerate() {
        if line.trim() == "#[cfg(test)]" {
            break;
        }
        let l = code(line);
        if stmt.is_empty() && l.trim_start().starts_with("use ") {
            first = n + 1;
        }
        if !stmt.is_empty() || l.trim_start().starts_with("use ") {
            stmt.push_str(l);
            stmt.push(' ');
            if !l.contains(';') {
                continue;
            }
            if let Some(i) = stmt.find("lead::") {
                for w in stmt[i + 6..].split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '*')) {
                    if !w.is_empty() {
                        out.push((first, w.to_string()));
                    }
                }
            }
            stmt.clear();
            continue;
        }
        let mut from = 0;
        while let Some(i) = l[from..].find("lead::") {
            let rest = &l[from + i + 6..];
            let w: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            out.push((n + 1, w));
            from += i + 6;
        }
    }
    out
}

/// The modules a file names: the first step after each `crate::` or
/// `super::` in its shipped code.
fn modules_named(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim() == "#[cfg(test)]" {
            break;
        }
        let l = code(line);
        for root in ["crate::", "super::"] {
            let mut from = 0;
            while let Some(i) = l[from..].find(root) {
                let rest = &l[from + i + root.len()..];
                let w: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                out.push((n + 1, w));
                from += i + root.len();
            }
        }
    }
    out
}

/// What makes the plain model and the path share code, in words. The plain
/// model (`plain`) may take from `lead.rs` only the shared input and output
/// types; each file may name no module but `lead` and `num`, so nothing
/// reaches the other through a third file; a module is never renamed on
/// the way in; and neither file names the other.
///
/// Two files join this wall when they exist, and not before: the plain
/// model's own byte codec, `lead_plain_shapes.rs`, on the plain side, and
/// the kernel's path, `lead_kernel.rs`, on the path side. Then the plain
/// side names none of `kernel`, `wire`, `lead_path` and `lead_kernel`, and
/// the path side names neither `lead_plain` nor `lead_plain_shapes`.
fn shared_code(plain: &str, path: &str) -> Vec<String> {
    // Plain data the world hands in, and the shapes the monitors compare.
    let allowed = [
        "Answer",
        "AnswerOut",
        "EndItem",
        "EntryFacts",
        "Judged",
        "RecFact",
        "TableItem",
        "Verdict",
        "Ask",
        "AskBody",
        "Change",
        "ChangeKind",
        "Guard",
        "Key",
        "Val",
        "Version",
        "Writer",
        "HandIn",
        "HandOutcome",
        "Method",
        "StreamOption",
        "Kernel",
        "ClientRule",
        "LogEntry",
    ];
    let mut broken = Vec::new();
    for (name, text) in [("lead_plain.rs", plain), ("lead_path.rs", path)] {
        for (n, m) in modules_named(text) {
            if m != "lead" && m != "num" {
                broken.push(format!("{name}:{n}: names the module `{m}`"));
            }
        }
        for (n, line) in text.lines().enumerate() {
            if line.trim() == "#[cfg(test)]" {
                break;
            }
            let l = code(line);
            if l.trim_start().starts_with("use ") && has_word(l, "as") {
                broken.push(format!("{name}:{}: renames what it takes", n + 1));
            }
        }
    }
    for (n, line) in plain.lines().enumerate() {
        if line.trim() == "#[cfg(test)]" {
            break;
        }
        let l = code(line);
        if has_word(l, "lead_path") || has_word(l, "ModelPath") {
            broken.push(format!("lead_plain.rs:{}: names the path", n + 1));
        }
    }
    for (n, w) in taken_from_lead(plain) {
        if !allowed.contains(&w.as_str()) {
            broken.push(format!("lead_plain.rs:{n}: takes `{w}` from lead.rs"));
        }
    }
    for (n, line) in path.lines().enumerate() {
        if line.trim() == "#[cfg(test)]" {
            break;
        }
        let l = code(line);
        if has_word(l, "lead_plain") || l.contains("Plain::") || has_word(l, "Plain") && l.contains("use ") {
            broken.push(format!("lead_path.rs:{}: names the plain model", n + 1));
        }
    }
    broken
}

#[test]
fn the_plain_model_shares_no_code() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let plain = fs::read_to_string(src.join("lead_plain.rs")).unwrap();
    let path = fs::read_to_string(src.join("lead_path.rs")).unwrap();
    let broken = shared_code(&plain, &path);
    assert!(broken.is_empty(), "the path and the plain model share code:\n{}", broken.join("\n"));
}

#[test]
fn the_shared_code_scan_can_fail() {
    let text = "use crate::lead::{Version, slot_of};\nuse crate::lead::{\n    Key,\n    Plainly,\n};\nfn f() { crate::lead::digest_ask(); }\n#[cfg(test)]\nuse crate::lead::Hidden;\n";
    let got: Vec<String> = taken_from_lead(text).into_iter().map(|(_, w)| w).collect();
    assert_eq!(got, ["Version", "slot_of", "Key", "Plainly", "digest_ask"]);
    // The real files pass; each planted line below must be reported.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let plain = fs::read_to_string(src.join("lead_plain.rs")).unwrap();
    let path = fs::read_to_string(src.join("lead_path.rs")).unwrap();
    assert!(shared_code(&plain, &path).is_empty());
    let in_plain = [
        "use crate::lead_path::ModelPath;",
        "use crate::lead::{Key, slot_of};",
        "fn f() -> u32 { crate::lead::slot_of(b\"a\") }",
        "use crate::lead as shared;",
        "use crate::lead_client::fixed_keys;",
        "use crate::lead_monitor::Digest;",
        "fn f() -> u32 { super::lead::stream_slot(&k) }",
    ];
    for bad in in_plain {
        let p = format!("{bad}\n{plain}");
        assert!(!shared_code(&p, &path).is_empty(), "not seen in the plain model: {bad}");
    }
    let in_path =
        ["use crate::lead_plain::Plain;", "fn f() { let _ = Plain::new(2); }", "use crate::lead_script::SCENARIOS;"];
    for bad in in_path {
        let p = format!("{bad}\n{path}");
        assert!(!shared_code(&plain, &p).is_empty(), "not seen in the path: {bad}");
    }
}
