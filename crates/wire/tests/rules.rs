//! The rules the wire crate keeps, checked by reading its source.
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed containers (their order can change between runs);
//! - no floats: no `f32` or `f64`, and no float literal, with a type word or
//!   not (`1.5`, `2e3`, `1.0f64`), the bridge included;
//! - no `unsafe`;
//! - no machine-sized integers: the only file that may name `usize` or
//!   `isize`, as a type or as a literal's type word (`0usize`), is
//!   `src/num.rs`, the bridge to slice positions;
//! - no build-time setting and no file read while building: no `env!`,
//!   `option_env!`, `include!`, `include_bytes!` or `include_str!`. The
//!   kernel's fold calls this crate's edits and takes a partition's slot from
//!   it, so a setting here would reach the fold (`fold-all.3`: the fold never
//!   reads local settings), and an included file is code or bytes this scan
//!   never reads. A clock or a random source cannot reach this crate without
//!   `std`, `unsafe` or a dependency, which are banned already;
//! - no `#[path = ...]`, alone or in a `cfg_attr`: it takes a module's file
//!   from any place, as `include!` does, so the scan would never read it;
//! - no code picked by the target or the build, in any file, the bridge
//!   included: a `cfg` reads only a feature and `test`, joined by `all`,
//!   `any` and `not`. So no `cfg` reads `target_pointer_width`,
//!   `target_arch` or the target's other settings, `unix` or `windows`
//!   (their short forms), `panic` (`unwind` in the native build, `abort` in
//!   the WASM one), `debug_assertions` or a macro's input. No
//!   `cfg_select!`, whose arms read the target with no `cfg`, and no `cfg!`
//!   brought in under another name. The target's settings are also banned
//!   as words in any code;
//! - no dependency of any kind, no build script, and the workspace's lints.
//!   The manifest has those tables and `[lib]`, which holds only `doctest =
//!   false`, so the crate's root is `src/lib.rs`, where this scan reads.
//!
//! The WASM build is 32-bit and the native build is 64-bit. A machine-sized
//! number in a byte form would make the two disagree. The bytes are fero's
//! wire and its log, so the two builds must agree to the byte. So no code is
//! picked by the target. These scans make a split less likely, not
//! impossible: a scan of words cannot see a `usize` the compiler infers
//! (`v.len()`), nor an attribute a macro builds from its input. The backstop
//! is a compare of the two builds with the kernel inside (the kernel's
//! design, risk 10).
//!
//! `scan` reads the files as the compiler does, and says what ships. A file
//! it cannot read (a string or a block comment that never closes) is
//! reported. `path` is banned only in an attribute, and not inside a string,
//! so a field named `path` stays fine; `unix`, `windows` and `panic` are
//! banned only in a `cfg`.

use std::fs;
use std::path::Path;

use scan::{attributes, cfg_breaks, has_word, literals, shipped, sources, table, test_module, Joined, Line, TARGET};

/// The lines of one file that break a rule, as `file:line: word`, in line
/// order. A file whose string or block comment never closes is reported as
/// such: the scan cannot read it.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let lines = match shipped(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let mut banned = vec!["HashMap", "HashSet", "f32", "f64", "unsafe", "std"];
    banned.extend(["env", "option_env", "include", "include_bytes", "include_str"]);
    banned.extend(TARGET);
    if name != "num.rs" {
        banned.extend(["usize", "isize"]);
    }
    let mut broken: Vec<(usize, String)> = Vec::new();
    for &Line { n, ref code, ref bare } in &lines {
        broken.extend(banned.iter().filter(|w| has_word(code, w)).map(|w| (n, w.to_string())));
        let literals =
            literals(bare).into_iter().filter(|l| name != "num.rs" || !matches!(l.as_str(), "usize" | "isize"));
        broken.extend(literals.map(|literal| (n, literal)));
    }
    let joined = Joined::new(&lines);
    let paths = attributes(&joined).into_iter().filter(|(_, text)| has_word(text, "path"));
    broken.extend(paths.map(|(n, _)| (n, "path".to_string())));
    broken.extend(cfg_breaks(&joined).into_iter().map(|(n, word)| (n, word.to_string())));
    broken.sort_unstable();
    broken.dedup();
    broken.into_iter().map(|(n, word)| format!("{name}:{n}: `{word}`")).collect()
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

/// What the manifest breaks. Its tables are `[package]`, `[lib]`,
/// `[dependencies]`, `[dev-dependencies]` and `[lints]`, in that order, with
/// no key before the first: so no build or target dependencies, no `[[bin]]` or other
/// target, and no `lib.path` written above the tables. `[lib]` holds only
/// `doctest = false`, since a `path` there takes the crate's root from any
/// place, where the scan of `src/` never reads it. No build script, which
/// runs on the building machine with `std`. No dependency but its
/// tests' reader of source, and the workspace's lints.
fn manifest_broken(manifest: &str) -> Vec<String> {
    let lines: Vec<&str> = manifest.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let tables: Vec<&str> = lines.iter().copied().filter(|l| l.starts_with('[')).collect();
    let mut broken = Vec::new();
    if tables != ["[package]", "[lib]", "[dependencies]", "[dev-dependencies]", "[lints]"] {
        broken.push(format!("the tables are {tables:?}"));
    }
    if !lines.first().is_some_and(|l| l.starts_with('[')) {
        broken.push("a key comes before the first table".to_string());
    }
    if lines.iter().any(|l| l.split('=').next().is_some_and(|key| key.trim() == "build")) {
        broken.push("it names a build script".to_string());
    }
    if table(manifest, "[lib]") != ["doctest = false"] {
        broken.push(format!("[lib] holds {:?}, not only `doctest = false`", table(manifest, "[lib]")));
    }
    if !table(manifest, "[dependencies]").is_empty() {
        broken.push("the wire crate has a dependency".to_string());
    }
    let dev = table(manifest, "[dev-dependencies]");
    if dev != ["scan = { path = \"../scan\" }"] {
        broken.push(format!("its tests depend on {dev:?}, not on `scan` alone"));
    }
    if table(manifest, "[lints]") != ["workspace = true"] {
        broken.push("it does not take the workspace's lints".to_string());
    }
    broken
}

#[test]
fn wire_manifest_keeps_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let broken = manifest_broken(&manifest);
    assert!(broken.is_empty(), "the wire crate's manifest breaks its rules:\n{}", broken.join("\n"));
    assert!(!root.join("build.rs").exists(), "the wire crate has a build script");
}

#[test]
fn the_manifest_check_can_fail() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let planted = |from: &str, to: &str| {
        assert!(manifest.contains(from), "the plant's anchor is gone: {from}");
        manifest.replacen(from, to, 1)
    };
    let bad = [
        planted("[lib]\n", "[lib]\npath = \"elsewhere/lib.rs\"\n"),
        planted("[lib]\n", "[ lib ]\n"),
        planted("[package]\n", "lib.path = \"elsewhere/lib.rs\"\n\n[package]\n"),
        planted("[lints]\n", "[[bin]]\nname = \"bytes\"\npath = \"elsewhere/main.rs\"\n\n[lints]\n"),
        planted("[lints]\n", "[target.'cfg(unix)'.dependencies]\nrule = { path = \"../rule\" }\n\n[lints]\n"),
        planted("[lints]\n", "[dev-dependencies]\nkernel = { path = \"../kernel\" }\n\n[lints]\n"),
        planted("[lib]\n", "build = \"build.rs\"\n\n[lib]\n"),
        planted("[dependencies]\n", "[dependencies]\nraft = { path = \"../raft\" }\n"),
        planted("[lints]\nworkspace = true", "[lints]\nworkspace = false"),
    ];
    for (k, manifest) in bad.iter().enumerate() {
        assert!(!manifest_broken(manifest).is_empty(), "plant {k} not seen:\n{manifest}");
    }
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
        // A `//` or a quote inside a string or a character hides nothing,
        // nor does a `//` inside a block comment; an attribute need not
        // start its line, and a `cfg!` may take any bracket.
        "#[cfg_attr(all(), doc = \"//\", path = \"../../kernel/src/fold.rs\")]",
        "let s = \"//\"; use std::vec::Vec;",
        "let s = r#\"\"//\"#; use std::vec::Vec;",
        "let q = '\"'; #[path = \"../../kernel/src/fold.rs\"] mod fold; let r = '\"';",
        "/* // */ use std::vec::Vec;",
        "#[rustfmt::skip] #[path = \"../../kernel/src/fold.rs\"] mod fold;",
        "let wide = cfg![windows];",
        // A `cfg` reads only a feature and `test`: not the panic strategy,
        // which differs between the two builds, nor the build's profile,
        // nor a setting a macro hands in. No `cfg_select!`, and no `cfg!`
        // under another name.
        "#[cfg(panic = \"abort\")]",
        "if cfg!(panic = \"unwind\") { return; }",
        "#[cfg(target_has_atomic_primitive_alignment = \"8\")]",
        "#[cfg(debug_assertions)]",
        "#[cfg_attr(feature = \"tally\", cfg(unix))]",
        "macro_rules! pick { ($k:ident) => { #[cfg($k)] fn f() {} } }",
        "cfg_select! { unix => { fn f() {} } _ => { fn f() {} } }",
        "use core::cfg as pick;",
        // A type word right after a digit, and a float with no type word.
        "let n = 0usize;",
        "let m = 0xffusize;",
        "let back = -1isize;",
        "let w = 1.0f64;",
        "let s = 1_000f32;",
        "let r = 1.5;",
        "let e = 2e3;",
        "let h = scale(1.);",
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
    // A line with an item after its attribute is no attribute line: the
    // `#[cfg(test)]` is that item's, and the module below it ships.
    let file = "#[cfg(test)]\n#[rustfmt::skip] fn early() {}\nmod tests {\n    use std::vec::Vec;\n}";
    assert_eq!(broken_in("value.rs", file), ["value.rs:4: `std`"]);
    let file = "mod text {\n    #[cfg(test)]\n    mod tests {\n        use std::vec::Vec;\n    }\n    pub fn at(n: usize) {}\n}";
    assert_eq!(broken_in("value.rs", file), ["value.rs:6: `usize`"]);
    // A test module ends at the brace that closes its own, counted, not at
    // the first brace at its `mod` line's indent: one that rustfmt does not
    // lay out hides nothing below it.
    let file = "#[cfg(test)]\n#[rustfmt::skip]\nmod early {\n    #[test] fn a() {} }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("value.rs", file), ["value.rs:5: `usize`"]);
    let file = "#[cfg(test)]\n#[rustfmt::skip]\n#[allow(clippy::items_after_test_module)]\nmod early {\n    fn a() {}\n    }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("value.rs", file), ["value.rs:7: `usize`"]);
    // Code after the closing brace, on its line, ships: the whole module is
    // then scanned.
    let file = "#[cfg(test)]\nmod early {\n    use std::vec::Vec;\n} pub fn at(n: usize) {}";
    assert_eq!(broken_in("value.rs", file), ["value.rs:3: `std`", "value.rs:4: `usize`"]);
    // What the scan cannot place is scanned: a brace that never closes.
    assert!(!broken_in("value.rs", "#[cfg(test)]\nmod tests {\n    use std::vec::Vec;").is_empty());
    assert!(broken_in("num.rs", "pub fn ix(i: u32) -> usize { usize::try_from(i).unwrap() }").is_empty());
    assert!(broken_in("num.rs", "pub const NONE: usize = 0usize;").is_empty());
    assert_eq!(broken_in("num.rs", "pub fn half(n: u32) -> u32 { n * 1.5 }"), ["num.rs:1: `1.5`"]);
    assert_eq!(broken_in("value/num.rs", "pub fn ix(i: u32) -> usize { 0 }").len(), 1, "only src/num.rs is the bridge");
    assert!(broken_in("lib.rs", "#![no_std]\nfn find_usize_free(stdin_like: u32) {}").is_empty());
    assert!(broken_in("value.rs", "pub fn included(&self) -> bool { self.envelope.include_all }").is_empty());
    assert!(!broken_in("num.rs", "const N: Option<&str> = option_env!(\"N\");").is_empty(), "num.rs is no exception");
    // The bridge picks no code by the target either: the same code runs in
    // both builds.
    let width = "#[cfg(target_pointer_width = \"32\")]\npub fn ix(i: u32) -> usize { i as usize }";
    assert_eq!(broken_in("num.rs", width), ["num.rs:1: `target_pointer_width`"]);
    // An attribute, or a `cfg!`, is read whole, across lines, and is
    // reported at its first line; one that never closes is read to the
    // file's end. A word in a string, and a field named `path` or `windows`,
    // are fine.
    let file = "#[cfg_attr(\n    feature = \"slow\",\n    path = \"slow.rs\"\n)]\nmod slow;";
    assert_eq!(broken_in("value.rs", file), ["value.rs:1: `path`"]);
    let file = "let wide = cfg!(\n    windows\n);";
    assert_eq!(broken_in("value.rs", file), ["value.rs:1: `windows`"]);
    assert!(!broken_in("value.rs", "#[cfg_attr(feature = \"slow\",\nfn f(path: u32) {}").is_empty());
    // A string or a block comment runs over lines, and ends where the
    // compiler ends it; one that never closes makes a file the scan cannot
    // read, and is reported.
    let file = "const S: &str = \"one\n// two\"; use std::vec::Vec;";
    assert_eq!(broken_in("value.rs", file), ["value.rs:2: `std`"]);
    let file = "/* one\n// two */ use std::vec::Vec;\nconst S: &str = \"/*\";\nuse core::f64;";
    assert_eq!(broken_in("value.rs", file), ["value.rs:2: `std`", "value.rs:4: `f64`"]);
    let file = "/* /* nested */ still a comment */ use std::vec::Vec;";
    assert_eq!(broken_in("value.rs", file), ["value.rs:1: `std`"]);
    let file = "const S: &str = \"a ]\nfn f(path: u32) {}";
    assert_eq!(broken_in("value.rs", file), ["value.rs:1: a string or a comment that never closes"]);
    let file = "pub fn f() {}\n/* one\nuse std::vec::Vec;";
    assert_eq!(broken_in("value.rs", file), ["value.rs:2: a string or a comment that never closes"]);
    for line in [
        "pub fn path(&self) -> &[u8] { &self.path }",
        "let windows = self.unix_ms;",
        "#[must_use = \"the field path is lost\"]",
        "#[derive(Clone, Copy, Debug)]",
        "#[cfg(all(feature = \"slow\", not(test)))]",
        "#[cfg_attr(feature = \"slow\", derive(Debug))]",
        "panic!(\"a varint of {n} bytes\");",
        "let second = pair.0.1;",
        "for at in 0..5 {}",
        "let top = 1u64.max(2);",
        "let hex = 0x1f32 + 0xcbf2_9ce4_8422_2325;",
        "let bits = 0b1010_u8;",
        "let id = \"fold-all.3\";",
        "let url = \"one://two\"; // the std of a comment",
        "fn first<'a>(rows: &'a [u8]) -> &'a u8 { &rows[0] }",
        "let q = ['\"', '\\'', '/'];",
    ] {
        assert!(broken_in("value.rs", line).is_empty(), "reported, but fine: {line}");
    }
}
