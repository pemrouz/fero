//! The rules the wire crate keeps, checked by reading its source.
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed containers (their order can change between runs);
//! - no floats;
//! - no `unsafe`;
//! - no machine-sized integers: the only file that may name `usize` or
//!   `isize` is `src/num.rs`, the bridge to slice positions;
//! - no build-time setting and no file read while building: no `env!`,
//!   `option_env!`, `include!`, `include_bytes!` or `include_str!`. The
//!   kernel's fold calls this crate's edits and takes a partition's slot from
//!   it, so a setting here would reach the fold (`fold-all.3`: the fold never
//!   reads local settings), and an included file is code or bytes this scan
//!   never reads. A clock or a random source cannot reach this crate without
//!   `std`, `unsafe` or a dependency, which are banned already;
//! - no `#[path = ...]`, alone or in a `cfg_attr`: it takes a module's file
//!   from any place, as `include!` does, so the scan would never read it;
//! - no code picked by the target, in any file, the bridge included: no
//!   `cfg` reads `target_pointer_width`, `target_arch`, `target_os`,
//!   `target_family`, `target_endian` or the target's other settings, nor
//!   `unix` or `windows`, their short forms. A `cfg` on a feature is fine;
//! - no dependency of any kind, no build script, and the workspace's lints.
//!
//! The WASM build is 32-bit and the native build is 64-bit. A machine-sized
//! number in a byte form would make the two disagree. The bytes are fero's
//! wire and its log, so the two builds must agree to the byte. So the same
//! code runs in both: none is picked by the target. An attribute is read
//! whole, from `#[` to its closing bracket, across lines. `path`, `unix` and
//! `windows` are banned only there and inside a `cfg!`, and not inside an
//! attribute's string, so a field named `path` stays fine.
//!
//! A file's unit test module is not shipped and is not scanned: a `mod` under
//! a `#[cfg(test)]` line of its own, from that line to the module's closing
//! brace. Every other line is scanned, even one under `#[cfg(test)]`, and so
//! is every line after the test module, so a test-only item never hides the
//! shipped lines below it. The scan reads the layout rustfmt gives: a
//! module's closing brace sits at its `mod` line's indent.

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

/// Settings of the target a `cfg` can read. The native build is 64-bit and
/// the WASM build 32-bit; code chosen by one of these could make the two
/// builds give different bytes, and P2's byte check does not run this crate
/// (the kernel's design, risk 10).
const TARGET: [&str; 10] = [
    "target_pointer_width",
    "target_arch",
    "target_os",
    "target_family",
    "target_endian",
    "target_env",
    "target_vendor",
    "target_abi",
    "target_feature",
    "target_has_atomic",
];

/// Words banned only inside an attribute or a `cfg!`, where they would be
/// settings: `path` takes a module's file from any place (`#[path = ...]`,
/// or inside `cfg_attr`), and `unix` and `windows` are `target_family`
/// written short. Elsewhere they are fine names.
const SETTINGS: [&str; 3] = ["path", "unix", "windows"];

/// The attributes among a file's shipped lines, each as (line number, text):
/// from `#[` or `#![` to the bracket that closes it, across lines, with
/// what sits inside a string blanked, so a word in a string is not read as
/// a setting. An attribute that never closes runs on to the file's end, so
/// a mistake here reports too much, never too little.
fn attributes(lines: &[(usize, &str)]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (k, &(n, line)) in lines.iter().enumerate() {
        let first = code(line);
        let start = first.trim_start();
        if !(start.starts_with("#[") || start.starts_with("#![")) {
            continue;
        }
        let mut text = String::new();
        let mut depth = 0u32;
        let mut from = first.len() - start.len();
        'lines: for &(_, next) in &lines[k..] {
            let (mut in_str, mut escaped) = (false, false);
            for c in code(next)[from..].chars() {
                if in_str {
                    match c {
                        _ if escaped => escaped = false,
                        '\\' => escaped = true,
                        '"' => in_str = false,
                        _ => {}
                    }
                    text.push(if in_str { ' ' } else { c });
                    continue;
                }
                text.push(c);
                match c {
                    '"' => in_str = true,
                    '[' => depth += 1,
                    ']' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break 'lines;
                        }
                    }
                    _ => {}
                }
            }
            text.push('\n');
            from = 0;
        }
        out.push((n, text));
    }
    out
}

/// What each `cfg!` on a line reads: the text between its brackets.
fn cfg_calls(code: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = code[from..].find("cfg!") {
        let at = from + i;
        from = at + 4;
        if code[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let rest = code[from..].trim_start();
        if !rest.starts_with('(') {
            continue;
        }
        let mut depth = 0u32;
        let mut end = rest.len();
        for (j, c) in rest.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = j + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push(&rest[..end]);
    }
    out
}

/// The lines of one file that break a rule, as `file:line: word`, in line
/// order.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let lines = shipped(text);
    let mut broken = Vec::new();
    for &(n, line) in &lines {
        let code = code(line);
        let mut banned = vec!["HashMap", "HashSet", "f32", "f64", "unsafe", "std"];
        banned.extend(["env", "option_env", "include", "include_bytes", "include_str"]);
        banned.extend(TARGET);
        if name != "num.rs" {
            banned.extend(["usize", "isize"]);
        }
        for word in banned {
            if has_word(code, word) {
                broken.push((n, word));
            }
        }
        for call in cfg_calls(code) {
            broken.extend(SETTINGS.iter().filter(|w| has_word(call, w)).map(|w| (n, *w)));
        }
    }
    for (n, attr) in attributes(&lines) {
        broken.extend(SETTINGS.iter().filter(|w| has_word(&attr, w)).map(|w| (n, *w)));
    }
    broken.sort_by_key(|&(n, _)| n);
    broken.into_iter().map(|(n, word)| format!("{name}:{n}: `{word}`")).collect()
}

/// `body` as the one line of a unit test module.
fn test_module(body: &str) -> String {
    format!("#[cfg(test)]\nmod tests {{\n    {body}\n}}\n")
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
    // unit test module must not be. A test-only item, or a test module, above
    // it must not hide it.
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
        "const AT: &str = env!(\"HOME\");",
        "const SLOTS: Option<&str> = option_env!(\"FERO_SLOTS\");",
        "include!(\"parts.rs\");",
        "const TABLE: &[u8] = include_bytes!(\"slots.bin\");",
        "const PAGE: &str = include_str!(\"../../../spec/SHAPES.md\");",
        "#[path = \"../../kernel/src/fold.rs\"]",
        "#[cfg_attr(feature = \"slow\", path = \"slow.rs\")]",
        "#[cfg(target_pointer_width = \"64\")]",
        "#[cfg(target_arch = \"wasm32\")]",
        "if cfg!(target_os = \"linux\") { return; }",
        "#[cfg(target_family = \"wasm\")]",
        "#[cfg(target_endian = \"big\")]",
        "#[cfg(not(target_feature = \"simd128\"))]",
        "#[cfg(unix)]",
        "#[cfg(any(windows, target_vendor = \"apple\"))]",
        "let wide = cfg!(windows);",
    ];
    for line in bad {
        assert!(!broken_in("value.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("value.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("value.rs", &test_module(line)).is_empty(), "seen in a unit test: {line}");
        let early = format!("#[cfg(test)]\n#[test]\nfn early() {{}}\n{line}");
        assert!(!broken_in("value.rs", &early).is_empty(), "hidden by a test-only item above it: {line}");
        let item = format!("#[cfg(test)]\n{line}");
        assert!(!broken_in("value.rs", &item).is_empty(), "a test-only item not scanned: {line}");
        let after = format!("{}{line}", test_module("use super::*;"));
        assert!(!broken_in("value.rs", &after).is_empty(), "hidden by a test module above it: {line}");
    }
    // Only the test module is left out, and the lines keep their numbers.
    let file = "#[cfg(test)]\nuse std::vec::Vec;\n#[cfg(test)]\nmod tests {}\npub struct Span { at: usize }";
    assert_eq!(broken_in("value.rs", file), ["value.rs:2: `std`", "value.rs:5: `usize`"]);
    let file = "mod text {\n    #[cfg(test)]\n    mod tests {\n        use std::vec::Vec;\n    }\n    pub fn at(n: usize) {}\n}";
    assert_eq!(broken_in("value.rs", file), ["value.rs:6: `usize`"]);
    // What the scan cannot place is scanned: a brace that never closes.
    assert!(!broken_in("value.rs", "#[cfg(test)]\nmod tests {\n    use std::vec::Vec;").is_empty());
    assert!(broken_in("num.rs", "pub fn ix(i: u32) -> usize { usize::try_from(i).unwrap() }").is_empty());
    assert_eq!(broken_in("value/num.rs", "pub fn ix(i: u32) -> usize { 0 }").len(), 1, "only src/num.rs is the bridge");
    assert!(broken_in("lib.rs", "#![no_std]\nfn find_usize_free(stdin_like: u32) {}").is_empty());
    assert!(broken_in("value.rs", "pub fn included(&self) -> bool { self.envelope.include_all }").is_empty());
    assert!(!broken_in("num.rs", "const N: Option<&str> = option_env!(\"N\");").is_empty(), "num.rs is no exception");
    // The bridge picks no code by the target either: the same code runs in
    // both builds.
    let width = "#[cfg(target_pointer_width = \"32\")]\npub fn ix(i: u32) -> usize { i as usize }";
    assert_eq!(broken_in("num.rs", width), ["num.rs:1: `target_pointer_width`"]);
    // An attribute is read whole, across lines, and is reported at its first
    // line; one that never closes is read to the file's end. A word in a
    // string, and a field named `path` or `windows`, are fine.
    let file = "#[cfg_attr(\n    feature = \"slow\",\n    path = \"slow.rs\"\n)]\nmod slow;";
    assert_eq!(broken_in("value.rs", file), ["value.rs:1: `path`"]);
    assert!(!broken_in("value.rs", "#[doc = \"a ]\nfn f(path: u32) {}").is_empty());
    for line in [
        "pub fn path(&self) -> &[u8] { &self.path }",
        "let windows = self.unix_ms;",
        "#[must_use = \"the field path is lost\"]",
        "#[derive(Clone, Copy, Debug)]",
    ] {
        assert!(broken_in("value.rs", line).is_empty(), "reported, but fine: {line}");
    }
    let manifest = "[dependencies]\nraft = { path = \"../raft\" }\n\n[lints]\nworkspace = true\n";
    assert_eq!(table(manifest, "[dependencies]"), ["raft = { path = \"../raft\" }"]);
}
