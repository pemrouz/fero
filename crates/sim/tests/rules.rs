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
//! A file's unit test module is not shipped and is not scanned: a `mod` under
//! a `#[cfg(test)]` line of its own, from that line to the module's closing
//! brace. Every other line is scanned, even one under `#[cfg(test)]` (a
//! test-only method, say), and so is every line after the test module, so a
//! test-only item never hides the shipped lines below it. The scan reads the
//! layout rustfmt gives: a module's closing brace sits at its `mod` line's
//! indent. The kernel's and wire's walls read files the same way.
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

/// The lines of a file that ship, each with its number from 1: every line but
/// those of a unit test module.
fn shipped(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        match test_module_end(&lines, i) {
            Some(end) => i = end + 1,
            None => {
                out.push((i + 1, lines[i]));
                i += 1;
            }
        }
    }
    out
}

/// When line `at` is a `#[cfg(test)]` line that opens a unit test module, the
/// index of the module's last line. Other attributes, comments and blank
/// lines may sit between the two. Anything the scan cannot place (a `mod`
/// written on one line with code in it, a brace that never closes) gives
/// `None`, so those lines are scanned.
fn test_module_end(lines: &[&str], at: usize) -> Option<usize> {
    if code(lines[at]).trim() != "#[cfg(test)]" {
        return None;
    }
    let mut m = at + 1;
    while m < lines.len() && (code(lines[m]).trim().is_empty() || code(lines[m]).trim().starts_with("#[")) {
        m += 1;
    }
    let line = code(lines.get(m)?).trim_end();
    let indent = &line[..line.len() - line.trim_start().len()];
    let mut item = line.trim_start();
    if let Some(rest) = item.strip_prefix("pub") {
        item = rest.trim_start();
        if let Some(rest) = item.strip_prefix('(') {
            item = rest[rest.find(')')? + 1..].trim_start();
        }
    }
    let rest = item.strip_prefix("mod ")?.trim_start();
    let name = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
    match rest[name..].trim() {
        ";" | "{}" => Some(m),
        "{" => {
            let close = format!("{indent}}}");
            (m + 1..lines.len()).find(|&k| code(lines[k]).trim_end() == close)
        }
        _ => None,
    }
}

/// The lines of one file that break a rule, as `file:line: word`.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let mut broken = Vec::new();
    for (n, line) in shipped(text) {
        let code = code(line);
        let mut banned = vec!["HashMap", "HashSet", "isize", "f32", "f64", "unsafe", "std"];
        if name != "num.rs" {
            banned.push("usize");
        }
        for word in banned {
            if has_word(code, word) {
                broken.push(format!("{name}:{n}: `{word}`"));
            }
        }
    }
    broken
}

/// `body` as the one line of a unit test module.
fn test_module(body: &str) -> String {
    format!("#[cfg(test)]\nmod tests {{\n    {body}\n}}\n")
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
        broken.extend(broken_in(&name, &fs::read_to_string(file).unwrap()));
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
    for (n, line) in shipped(text) {
        let l = code(line);
        if stmt.is_empty() && l.trim_start().starts_with("use ") {
            first = n;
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
            out.push((n, w));
            from += i + 6;
        }
    }
    out
}

/// The modules a file names: the first step after each `crate::` or
/// `super::` in its shipped code.
fn modules_named(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (n, line) in shipped(text) {
        let l = code(line);
        for root in ["crate::", "super::"] {
            let mut from = 0;
            while let Some(i) = l[from..].find(root) {
                let rest = &l[from + i + root.len()..];
                let w: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                out.push((n, w));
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
        for (n, line) in shipped(text) {
            let l = code(line);
            if l.trim_start().starts_with("use ") && has_word(l, "as") {
                broken.push(format!("{name}:{n}: renames what it takes"));
            }
        }
    }
    for (n, line) in shipped(plain) {
        let l = code(line);
        if has_word(l, "lead_path") || has_word(l, "ModelPath") {
            broken.push(format!("lead_plain.rs:{n}: names the path"));
        }
    }
    for (n, w) in taken_from_lead(plain) {
        if !allowed.contains(&w.as_str()) {
            broken.push(format!("lead_plain.rs:{n}: takes `{w}` from lead.rs"));
        }
    }
    for (n, line) in shipped(path) {
        let l = code(line);
        if has_word(l, "lead_plain") || l.contains("Plain::") || has_word(l, "Plain") && l.contains("use ") {
            broken.push(format!("lead_path.rs:{n}: names the plain model"));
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
    // A test-only item is read, and so is every line after it; only a unit
    // test module is left out.
    let text = "use crate::lead::{Version, slot_of};\nuse crate::lead::{\n    Key,\n    Plainly,\n};\nfn f() { crate::lead::digest_ask(); }\n#[cfg(test)]\nuse crate::lead::Early;\nfn g() { crate::lead::below(); }\n#[cfg(test)]\nmod tests {\n    use crate::lead::Hidden;\n}\n";
    let got: Vec<String> = taken_from_lead(text).into_iter().map(|(_, w)| w).collect();
    assert_eq!(got, ["Version", "slot_of", "Key", "Plainly", "digest_ask", "Early", "below"]);
    let text = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\nfn f() { super::lead_path::cut(); }\n";
    assert_eq!(modules_named(text), [(5, "lead_path".to_string())]);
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
    // A test-only item above a planted line must not hide it; a unit test
    // module may hold it.
    let early = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\n";
    for bad in in_plain {
        let p = format!("{bad}\n{plain}");
        assert!(!shared_code(&p, &path).is_empty(), "not seen in the plain model: {bad}");
        let p = format!("{early}{bad}\n{plain}");
        assert!(!shared_code(&p, &path).is_empty(), "hidden in the plain model by a test-only item: {bad}");
        let p = format!("{}{plain}", test_module(bad));
        assert!(shared_code(&p, &path).is_empty(), "seen in the plain model's unit test: {bad}");
    }
    let in_path =
        ["use crate::lead_plain::Plain;", "fn f() { let _ = Plain::new(2); }", "use crate::lead_script::SCENARIOS;"];
    for bad in in_path {
        let p = format!("{bad}\n{path}");
        assert!(!shared_code(&plain, &p).is_empty(), "not seen in the path: {bad}");
        let p = format!("{early}{bad}\n{path}");
        assert!(!shared_code(&plain, &p).is_empty(), "hidden in the path by a test-only item: {bad}");
        let p = format!("{}{path}", test_module(bad));
        assert!(shared_code(&plain, &p).is_empty(), "seen in the path's unit test: {bad}");
    }
}

#[test]
fn the_sim_scan_can_fail() {
    // Each planted line must be reported; the same text as a comment or in a
    // unit test module must not be. A test-only item (a test function, or a
    // test-only method in an impl, as lead_client.rs has), or a test module,
    // above it must not hide it.
    let bad = [
        "use std::vec::Vec;",
        "let m: HashMap<u32, u32> = HashMap::new();",
        "let s = HashSet::new();",
        "let x: f64 = 1.0;",
        "fn f(a: f32) {}",
        "unsafe { core::hint::unreachable_unchecked() }",
        "pub struct Span { at: usize }",
        "fn back(n: isize) {}",
    ];
    for line in bad {
        assert!(!broken_in("lead_client.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("lead_client.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("lead_client.rs", &test_module(line)).is_empty(), "seen in a unit test: {line}");
        let early = format!("#[cfg(test)]\n#[test]\nfn early() {{}}\n{line}");
        assert!(!broken_in("lead_client.rs", &early).is_empty(), "hidden by a test-only item above it: {line}");
        let method = format!("impl Session {{\n    #[cfg(test)]\n    pub fn again(&mut self) {{}}\n    {line}\n}}");
        assert!(!broken_in("lead_client.rs", &method).is_empty(), "hidden by a test-only method above it: {line}");
        let after = format!("{}{line}", test_module("use super::*;"));
        assert!(!broken_in("lead_client.rs", &after).is_empty(), "hidden by a test module above it: {line}");
    }
    // Only the test module is left out, and the lines keep their numbers.
    let file = "impl Session {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n    pub fn at(&self) -> usize { 0 }\n}\n#[cfg(test)]\nmod tests {\n    use std::vec::Vec;\n}\nfn back(n: isize) {}";
    assert_eq!(broken_in("lead_client.rs", file), ["lead_client.rs:4: `usize`", "lead_client.rs:10: `isize`"]);
    // What the scan cannot place is scanned: a brace that never closes.
    assert!(!broken_in("lead.rs", "#[cfg(test)]\nmod tests {\n    use std::vec::Vec;").is_empty());
    // `num.rs` is the one bridge for `usize`, and only for `usize`.
    assert!(broken_in("num.rs", "pub fn ix(i: u32) -> usize { usize::try_from(i).unwrap() }").is_empty());
    assert!(!broken_in("num.rs", "pub fn back(i: u32) -> isize { 0 }").is_empty());
    assert!(broken_in("lead.rs", "fn find_usize_free(stdin_like: u32) {}").is_empty());
}
