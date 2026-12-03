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
//! output types, and the two files never name each other. The plain
//! model's own SHAPES codec, `lead_plain_shapes.rs`, takes nothing from
//! either, and neither it nor the plain model names the `wire` or `kernel`
//! crate. Of the tests, only the slot test takes from `wire`.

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
    assert!(files.len() >= 15, "found only {} source files", files.len());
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

/// A line of code with what its string literals hold left out: the quotes
/// stay, so `"a wire::b"` becomes `""`. An escaped quote does not end a
/// string.
fn without_strings(code: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match (inside, c) {
            (true, '\\') => {
                chars.next();
            }
            (_, '"') => {
                inside = !inside;
                out.push(c);
            }
            (false, _) => out.push(c),
            (true, _) => {}
        }
    }
    out
}

/// Whether a line of code names the crate `name`: a path that starts with
/// it (`name::`), or a `use` or `extern crate` of it. A word in a string or
/// a comment is not a crate.
fn names_crate(code: &str, name: &str) -> bool {
    let code = without_strings(code);
    let code = code.as_str();
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let t = code.trim_start();
    for lead in ["use ", "extern crate "] {
        if let Some(rest) = t.strip_prefix(lead) {
            let rest = rest.trim_start().trim_start_matches("::");
            if rest.strip_prefix(name).is_some_and(|r| !r.starts_with(is_ident)) {
                return true;
            }
        }
    }
    let root = format!("{name}::");
    let mut from = 0;
    while let Some(i) = code[from..].find(&root) {
        let start = from + i;
        if !code[..start].chars().next_back().is_some_and(is_ident) {
            return true;
        }
        from = start + root.len();
    }
    false
}

/// What makes the plain side and the path share code, in words. The plain
/// side is the plain model (`plain`) and its own SHAPES codec (`shapes`).
/// The plain model may take from `lead.rs` only the shared input and output
/// types, and may name no module but `lead`, `num` and its codec; the codec
/// names no module but `num`; the path names no module but `lead` and
/// `num`. So nothing reaches the other side through a third file. A module
/// is never renamed on the way in. The plain side names neither the path
/// nor the `kernel` and `wire` crates; the path names neither the plain
/// model nor its codec.
///
/// The kernel's path, `lead_kernel.rs`, joins the path side when it
/// exists, and not before.
fn shared_code(plain: &str, shapes: &str, path: &str) -> Vec<String> {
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
        "Bytes",
    ];
    let mut broken = Vec::new();
    let files: [(&str, &str, &[&str]); 3] = [
        ("lead_plain.rs", plain, &["lead", "num", "lead_plain_shapes"]),
        ("lead_plain_shapes.rs", shapes, &["num"]),
        ("lead_path.rs", path, &["lead", "num"]),
    ];
    for (name, text, may) in files {
        for (n, m) in modules_named(text) {
            if !may.contains(&m.as_str()) {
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
    for (name, text) in [("lead_plain.rs", plain), ("lead_plain_shapes.rs", shapes)] {
        for (n, line) in shipped(text) {
            let l = code(line);
            if has_word(l, "lead_path") || has_word(l, "ModelPath") || has_word(l, "lead_kernel") {
                broken.push(format!("{name}:{n}: names the path"));
            }
            for krate in ["wire", "kernel"] {
                if names_crate(l, krate) {
                    broken.push(format!("{name}:{n}: names the crate `{krate}`"));
                }
            }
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
        if has_word(l, "lead_plain_shapes") {
            broken.push(format!("lead_path.rs:{n}: names the plain model's codec"));
        }
    }
    broken
}

/// The three files of the wall, as they are.
fn wall_files() -> (String, String, String) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |f: &str| fs::read_to_string(src.join(f)).unwrap();
    (read("lead_plain.rs"), read("lead_plain_shapes.rs"), read("lead_path.rs"))
}

#[test]
fn the_plain_model_shares_no_code() {
    let (plain, shapes, path) = wall_files();
    let broken = shared_code(&plain, &shapes, &path);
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
    let (plain, shapes, path) = wall_files();
    assert!(shared_code(&plain, &shapes, &path).is_empty());
    let in_plain = [
        "use crate::lead_path::ModelPath;",
        "use crate::lead::{Key, slot_of};",
        "fn f() -> u32 { crate::lead::slot_of(b\"a\") }",
        "use crate::lead as shared;",
        "use crate::lead_client::fixed_keys;",
        "use crate::lead_monitor::Digest;",
        "fn f() -> u32 { super::lead::stream_slot(&k) }",
        "use wire::Reader;",
        "fn f() -> u32 { wire::crc::crc32(b\"a\") }",
        "fn f() { ::kernel::step(); }",
        "extern crate kernel;",
        "use crate::lead_kernel::KernelPath;",
        "use crate::lead_plain_shapes as codec;",
    ];
    let in_shapes = [
        "use crate::lead::Key;",
        "use crate::lead_plain::Plain;",
        "fn f() { super::lead_path::cut(); }",
        "use wire::value::Value;",
        "fn f() -> u32 { wire::crc::crc32(b\"a\") }",
        "use kernel::Group;",
        "use crate::num as n;",
    ];
    // A test-only item above a planted line must not hide it; a unit test
    // module may hold it.
    let early = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\n";
    for bad in in_plain {
        let p = format!("{bad}\n{plain}");
        assert!(!shared_code(&p, &shapes, &path).is_empty(), "not seen in the plain model: {bad}");
        let p = format!("{early}{bad}\n{plain}");
        assert!(!shared_code(&p, &shapes, &path).is_empty(), "hidden in the plain model by a test-only item: {bad}");
        let p = format!("{}{plain}", test_module(bad));
        assert!(shared_code(&p, &shapes, &path).is_empty(), "seen in the plain model's unit test: {bad}");
    }
    for bad in in_shapes {
        let c = format!("{bad}\n{shapes}");
        assert!(!shared_code(&plain, &c, &path).is_empty(), "not seen in the codec: {bad}");
        let c = format!("{early}{bad}\n{shapes}");
        assert!(!shared_code(&plain, &c, &path).is_empty(), "hidden in the codec by a test-only item: {bad}");
        let c = format!("{}{shapes}", test_module(bad));
        assert!(shared_code(&plain, &c, &path).is_empty(), "seen in the codec's unit test: {bad}");
    }
    let in_path = [
        "use crate::lead_plain::Plain;",
        "fn f() { let _ = Plain::new(2); }",
        "use crate::lead_script::SCENARIOS;",
        "use crate::lead_plain_shapes::put_batch;",
        "fn f() -> u32 { lead_plain_shapes::crc32(b\"a\") }",
    ];
    for bad in in_path {
        let p = format!("{bad}\n{path}");
        assert!(!shared_code(&plain, &shapes, &p).is_empty(), "not seen in the path: {bad}");
        let p = format!("{early}{bad}\n{path}");
        assert!(!shared_code(&plain, &shapes, &p).is_empty(), "hidden in the path by a test-only item: {bad}");
        let p = format!("{}{path}", test_module(bad));
        assert!(shared_code(&plain, &shapes, &p).is_empty(), "seen in the path's unit test: {bad}");
    }
    // A word in a string or a comment names no crate; a path or a `use` does.
    assert!(!names_crate("expect(\"plain: judged by no kernel\")", "kernel"));
    assert!(!names_crate("let wired = rewire::x();", "wire"));
    assert!(names_crate("use ::wire::Reader;", "wire"));
    assert!(names_crate("let r = wire::Reader::new(b);", "wire"));
    assert!(!names_crate("let s = \"say \\\"wire::x\\\" here\";", "wire"));
    assert!(names_crate("let s = \"\\\"\"; wire::x();", "wire"));
}

/// The test files that name the crate `wire`, but the slot test, which
/// `Cargo.toml`'s dev-dependency is for, as `file:line`.
fn wire_in_tests() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut out = Vec::new();
    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        if name == "slot.rs" {
            continue;
        }
        for (n, line) in fs::read_to_string(file).unwrap().lines().enumerate() {
            if names_crate(code(line), "wire") {
                out.push(format!("{name}:{}", n + 1));
            }
        }
    }
    out
}

#[test]
fn only_the_slot_test_takes_from_wire() {
    // The plain codec's golden test and the world test that runs the plain
    // model in SHAPES's form read no `wire` code, so a mistake of wire's
    // cannot pass through them.
    let found = wire_in_tests();
    assert!(found.is_empty(), "a test other than the slot test names wire: {}", found.join(", "));
    let slot = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/slot.rs")).unwrap();
    assert!(slot.lines().any(|l| names_crate(code(l), "wire")), "the scan finds no wire in the slot test");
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
