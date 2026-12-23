//! What no file of the crate may hold:
//!
//! - no `std`: the crate is `#![no_std]` and no line names `std`;
//! - no hashed containers (their order can change between runs);
//! - no floats: no `f32` or `f64`, and no float literal, with a type word or
//!   not (`1.5`, `2e3`, `1.0f64`);
//! - no `unsafe`;
//! - no machine-sized integers, in any file, as a type or as a literal's type
//!   word (`0usize`). The kernel has no bridge of its own: a slice position
//!   comes from `wire`'s `num.rs`, the one bridge, so `usize` and `isize`
//!   are never named in the kernel. (A second bridge would be a change to
//!   the kernel's design, named here when made.)
//! - no file names the simulator, Raft (but the files of `src/consensus/`,
//!   Node's Raft drive, the one place that may name `raft`;
//!   the word is read outside strings, so a rule marker's id may name
//!   it, `raft-config.15`), a clock, a random source, a
//!   build-time setting or a file read while building (`include!`,
//!   `include_bytes!`, `include_str!`, which also bring in code or bytes
//!   this scan never reads). The kernel reads only its inputs: a clock reading
//!   comes in as a number, never from a clock. This holds `fold-all.3` (the
//!   fold never reads the local clock, randomness or local settings) and the
//!   part of `writer-judging.4` that is structure: the kernel cannot reach a
//!   source that would make a replay differ.
//! - no state outside the group, no lock and no address (CP7: the kernel
//!   takes no lock). No `static` (a `'static` lifetime is fine), nothing
//!   from `core::sync` (no atomic, no `Arc`), no lock or once-cell type, and
//!   no address read: no `ptr`, `addr`, raw pointer (`*const`, `*mut`,
//!   `&raw`), `as_ptr`, `into_raw`, `NonNull`, `UnsafeCell` (its `get`
//!   gives a raw pointer with none named) or pointer format. A pointer
//!   format is a `{:p}` with any width or precision (`{:w$p}`, `{:1$p}`,
//!   `{:.*p}`), found in a string read whole, with its escapes read
//!   (`"{:\x70}"`). No `concat!` or `stringify!`, which build a format
//!   from pieces no one string holds, and no `*` in a `use`, which brings
//!   in names the scan never reads (`core::fmt::Pointer`, whose `.fmt`
//!   prints an address). A static keeps state from step to step and from
//!   seed to seed in one process; an atomic is half a lock; an address
//!   differs from run to run and between the native and the WASM build, so
//!   a replay could differ. A scan of words cannot see what a function
//!   pointer's address gives: a function cast to a number, or printed with
//!   `{:?}`, which may be a value the compiler makes from two functions
//!   with no `fn` type named. That needs a reader of types;
//! - no `#[path = ...]`, alone or in a `cfg_attr`: it takes a module's file
//!   from any place, as `include!` does, so the scan would never read it;
//! - no code picked by the target or the build: a `cfg` reads only a
//!   feature and `test`, joined by `all`, `any` and `not`. So no `cfg` reads
//!   `target_pointer_width`, `target_arch` or the target's other settings,
//!   `unix` or `windows` (their short forms), `panic` (`unwind` in the
//!   native build, `abort` in the WASM one), `debug_assertions` or a
//!   macro's input. No `cfg_select!`, whose arms read the target with no
//!   `cfg`, and no `cfg!` brought in under another name. The target's
//!   settings are also banned as words in any code. The native build is
//!   64-bit and the WASM build 32-bit, and the two must not split. The
//!   compare of the two builds (gate 4) sees a split only on the seeds it
//!   runs (the kernel's design, risk 10).
//!
//! These scans make a split less likely, not impossible. A scan of words
//! cannot see a `usize` the compiler infers (`v.len()`, or a type `wire`
//! names), nor an attribute a macro builds from its input. The backstop is a
//! compare of the native and the WASM builds with the kernel inside (risk
//! 10).
//!
//! The kernel drives Raft itself, on the `raft` edge, named only in
//! `src/consensus/` (spec/SHELL.md 1.2). The port's random source is its
//! own seeded one (`raft::seeded`, which reads nothing from outside, its
//! seed an input), handed into Raft's settings by a `Config` that holds it,
//! so no kernel file names a random source.
//!
//! `scan` reads the files as the compiler does, and says what ships. A file
//! it cannot read (a string or a block comment that never closes) is
//! reported. `path` is banned only in an attribute, and not inside a string,
//! so a field named `path` stays fine; `raft` is read outside strings too,
//! so a marker's id that names it stays fine; `unix`, `windows` and `panic`
//! are banned only in a `cfg`.

use std::fs;
use std::path::Path;

use scan::{attributes, cfg_breaks, has_word, is_ident, literals, shipped, sources, test_module, Joined, Line, TARGET};

/// The folder of Node's Raft drive, the only files that may name `raft`.
const DRIVE: &str = "consensus/";

/// The words no kernel file may name in its code.
const BANNED: [&str; 8] = ["HashMap", "HashSet", "f32", "f64", "unsafe", "std", "usize", "isize"];

/// What would let a replay differ: the simulator, Raft, a clock, a random
/// source, a setting or a file read while building.
const OUTSIDE: [&str; 20] = [
    "sim",
    "raft",
    "Instant",
    "SystemTime",
    "UNIX_EPOCH",
    "_rdtsc",
    "__rdtscp",
    "rand",
    "rng",
    "Rng",
    "RngCore",
    "random",
    "getrandom",
    "RandomState",
    "OsRng",
    "env",
    "option_env",
    "include",
    "include_bytes",
    "include_str",
];

/// What would keep state outside the group, take a lock, or read an
/// address (CP7): a static, `core::sync` and its atomics, their methods and
/// orderings, a lock or a once-cell, and the ways to a pointer's address:
/// among them `UnsafeCell`, whose `get` gives a raw pointer with none
/// named, and `concat!` and `stringify!`, which build a format while
/// compiling from pieces no one string holds. Any name that starts with
/// `Atomic` is banned too, and a raw pointer type, a pointer format and a
/// `*` in a `use`.
const SHARED: [&str; 37] = [
    "static",
    "sync",
    "atomic",
    "compare_exchange",
    "compare_exchange_weak",
    "fetch_update",
    "Relaxed",
    "Acquire",
    "Release",
    "AcqRel",
    "SeqCst",
    "Arc",
    "Mutex",
    "RwLock",
    "Once",
    "OnceCell",
    "OnceLock",
    "LazyCell",
    "LazyLock",
    "spin_loop",
    "ptr",
    "addr",
    "addr_of",
    "addr_of_mut",
    "as_ptr",
    "as_mut_ptr",
    "as_ptr_range",
    "as_mut_ptr_range",
    "into_raw",
    "from_raw",
    "expose_provenance",
    "with_exposed_provenance",
    "NonNull",
    "Pointer",
    "UnsafeCell",
    "concat",
    "stringify",
];

/// The name in `code` that starts with `prefix`, if one does: `Atomic`
/// finds `AtomicU64` and `AtomicBool`.
fn prefixed<'a>(code: &'a str, prefix: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = code[from..].find(prefix) {
        let start = from + i;
        if !code[..start].chars().next_back().is_some_and(is_ident) {
            let len = code[start..].find(|c: char| !is_ident(c)).unwrap_or(code.len() - start);
            return Some(&code[start..start + len]);
        }
        from = start + prefix.len();
    }
    None
}

/// A raw pointer in bare code: `*const`, `*mut`, `&raw const` or `&raw
/// mut`, whatever the space between the two.
fn raw_pointer(bare: &str) -> Option<&'static str> {
    for (lead, name) in [("*", "*const or *mut"), ("raw", "&raw")] {
        let mut from = 0;
        while let Some(i) = bare[from..].find(lead) {
            let end = from + i + lead.len();
            let word_start = lead != "raw" || !bare[..from + i].chars().next_back().is_some_and(is_ident);
            let rest = bare[end..].trim_start();
            let next = rest.find(|c: char| !is_ident(c)).map_or(rest, |k| &rest[..k]);
            let ends = lead != "raw" || !bare[end..].starts_with(is_ident);
            if word_start && ends && (next == "const" || next == "mut") {
                return Some(name);
            }
            from = end;
        }
    }
    None
}

/// The line where each string of `lines` opens whose text holds a format
/// that prints an address. A string is read whole, over as many lines as
/// it runs, and its escapes are read as the compiler reads them (a raw
/// string has none), so `"{:\x70}"`, `"{:\u{70}}"` and a `\` that ends a
/// line hide nothing. `lines` are a file's shipped lines; a quote in the
/// bare code opens or closes a string, since the bare code blanks every
/// quote inside one, and inside a character.
fn pointer_formats(lines: &[Line]) -> Vec<usize> {
    let mut chars: Vec<(usize, char, char)> = Vec::new();
    for &Line { n, ref code, ref bare } in lines {
        chars.extend(code.chars().zip(bare.chars()).map(|(c, b)| (n, c, b)));
        chars.push((n, '\n', '\n'));
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].2 != '"' {
            i += 1;
            continue;
        }
        let hashes = chars[..i].iter().rev().take_while(|c| c.2 == '#').count();
        let raw = i > hashes && chars[i - hashes - 1].2 == 'r';
        let end = (i + 1..chars.len()).find(|&k| chars[k].2 == '"').unwrap_or(chars.len());
        let text: String = chars[i + 1..end].iter().map(|c| c.1).collect();
        if pointer_format(&if raw { text } else { unescaped(&text) }) {
            out.push(chars[i].0);
        }
        i = end + 1;
    }
    out
}

/// A string's text with its escapes read as the compiler reads them: `\x70`
/// and `\u{70}` are `p`, a `\` that ends a line drops the line's end and the
/// blanks after it, and `\n`, `\t`, `\r`, `\0`, `\\`, `\'` and `\"` are the
/// one character each stands for.
fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut cs = text.chars().peekable();
    while let Some(c) = cs.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match cs.next() {
            Some('x') => {
                let hex: String = cs.by_ref().take(2).collect();
                out.push(u8::from_str_radix(&hex, 16).map_or(char::REPLACEMENT_CHARACTER, char::from));
            }
            Some('u') => {
                let hex: String = cs.by_ref().skip(1).take_while(|&c| c != '}').filter(|&c| c != '_').collect();
                let c = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32);
                out.push(c.unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            Some('\n') => while cs.next_if(|c| c.is_whitespace()).is_some() {},
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// Whether a string's text holds a format that prints an address: a
/// `{...}` whose spec after its last `:` ends in `p`, blanks aside. That is
/// the type `p` after any fill and align, sign, `#`, `0`, width and
/// precision, however the width and the precision are written (`8`, `w$`,
/// `1$`, `*`). No other type ends in `p`, and a width or a precision named
/// by an argument ends in `$`. `{{` is a brace, not a format.
fn pointer_format(text: &str) -> bool {
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        rest = &rest[i + 1..];
        if let Some(after) = rest.strip_prefix('{') {
            rest = after;
            continue;
        }
        let Some(end) = rest.find('}') else { break };
        if rest[..end].rsplit_once(':').is_some_and(|(_, spec)| spec.trim().ends_with('p')) {
            return true;
        }
        rest = &rest[end + 1..];
    }
    false
}

/// The line of each `*` in a `use` (`use core::fmt::*;`). A glob brings in
/// names the scan never reads: `core::fmt::Pointer` so brought in prints an
/// address through `.fmt`, with no banned word on any line. A `*` is a glob
/// when the code before it ends in `::`, `{` or `,` and the code after it
/// starts with `;`, `,` or `}`, blanks and line ends aside; a product or a
/// dereference never stands so.
fn globs(joined: &Joined) -> Vec<usize> {
    let text = &joined.text;
    let mut out = Vec::new();
    for (i, _) in text.match_indices('*') {
        let before = text[..i].trim_end();
        let after = text[i + 1..].trim_start();
        let opens = before.ends_with("::") || before.ends_with(['{', ',']);
        if opens && after.starts_with([';', ',', '}']) {
            out.push(joined.line(i));
        }
    }
    out
}

/// The lines of one file that break a rule, as `file:line: word`, in line
/// order. A file whose string or block comment never closes is reported as
/// such: the scan cannot read it.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let lines = match shipped(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let mut broken: Vec<(usize, String)> = Vec::new();
    // Only Node's Raft drive may name the port (spec/SHELL.md 1.2). Its
    // word is read in the bare code, strings blanked, so a rule marker's
    // id that names it (`raft-config.15`) is no name of the port; the ways
    // a string is read as code or as a file (`include!`, `env!`, `#[path]`)
    // are banned by their own words.
    let drive = name.starts_with(DRIVE);
    for &Line { n, ref code, ref bare } in &lines {
        for word in BANNED.iter().chain(OUTSIDE.iter()).chain(TARGET.iter()) {
            if drive && *word == "raft" {
                continue;
            }
            let text = if *word == "raft" { bare } else { code };
            if has_word(text, word) {
                broken.push((n, word.to_string()));
            }
        }
        broken.extend(literals(bare).into_iter().map(|literal| (n, literal)));
        let unlifetimed = code.replace("'static", "       ");
        for word in SHARED {
            if has_word(&unlifetimed, word) {
                broken.push((n, word.to_string()));
            }
        }
        if let Some(name) = prefixed(code, "Atomic") {
            broken.push((n, name.to_string()));
        }
        if let Some(name) = raw_pointer(bare) {
            broken.push((n, name.to_string()));
        }
    }
    broken.extend(pointer_formats(&lines).into_iter().map(|n| (n, "{:p}".to_string())));
    let joined = Joined::new(&lines);
    let paths = attributes(&joined).into_iter().filter(|(_, text)| has_word(text, "path"));
    broken.extend(paths.map(|(n, _)| (n, "path".to_string())));
    broken.extend(cfg_breaks(&joined).into_iter().map(|(n, word)| (n, word.to_string())));
    broken.extend(globs(&joined).into_iter().map(|n| (n, "::*".to_string())));
    broken.sort_unstable();
    broken.dedup();
    broken.into_iter().map(|(n, word)| format!("{name}:{n}: `{word}`")).collect()
}

#[test]
fn kernel_source_keeps_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), "", &mut files);
    assert!(files.iter().any(|(name, _)| name == "lib.rs"), "found no src/lib.rs");
    let mut broken = Vec::new();
    for (name, path) in &files {
        broken.extend(broken_in(name, &fs::read_to_string(path).unwrap()));
    }
    assert!(broken.is_empty(), "the kernel crate breaks its rules:\n{}", broken.join("\n"));
    let lib = fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(lib.lines().any(|l| l.trim() == "#![no_std]"), "src/lib.rs is not `#![no_std]`");
}

#[test]
fn the_kernel_scan_can_fail() {
    // Each planted line must be reported; the same text as a comment or in a
    // unit test module must not be. A test-only item, or a test module, above
    // it must not hide it.
    let bad = [
        "use std::vec::Vec;",
        "let m: HashMap<u32, u32> = HashMap::new();",
        "let s = HashSet::new();",
        "let x: f64 = 1.0;",
        "unsafe { core::hint::unreachable_unchecked() }",
        "pub struct Span { at: usize }",
        "fn back(n: isize) {}",
        "use sim::lead::Key;",
        "fn f(n: &mut raft::RawNode) {}",
        "let t = Instant::now();",
        "let t = SystemTime::now().duration_since(UNIX_EPOCH);",
        "let c = core::arch::x86_64::_rdtsc();",
        "let r = rand::random::<u64>();",
        "fn pick(rng: &mut Rng) {}",
        "const AT: &str = env!(\"HOME\");",
        "const AT: Option<&str> = option_env!(\"FERO_SLOTS\");",
        "include!(\"parts.rs\");",
        "const TABLE: &[u8] = include_bytes!(\"slots.bin\");",
        "const PAGE: &str = include_str!(\"../../../spec/SHAPES.md\");",
        "#[path = \"../../../outside/judge.rs\"]",
        "#[cfg_attr(feature = \"tally\", path = \"tally.rs\")]",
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
        "#[cfg_attr(all(), doc = \"//\", path = \"../../outside.rs\")]",
        "let s = \"//\"; use std::vec::Vec;",
        "let s = r#\"\"//\"#; use std::vec::Vec;",
        "let q = '\"'; #[path = \"../../outside.rs\"] mod outside; let r = '\"';",
        "/* // */ use std::vec::Vec;",
        "#[rustfmt::skip] #[path = \"../../outside.rs\"] mod outside;",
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
        // CP7: no state outside the group, no lock, no address.
        "pub static PLANTED_NEXT: AtomicU64 = AtomicU64::new(0);",
        "while self.held.compare_exchange(false, true, Acquire, Relaxed).is_err() {}",
        "let at = core::ptr::from_ref(g).addr() as u64;",
        "held: AtomicBool,",
        "use core::sync::atomic::Ordering;",
        "let shared = alloc::sync::Arc::new(rows);",
        "let p = &raw const self.applied;",
        "let at = self.rows.as_ptr() as u64;",
        "let at = &self.applied as *const u64 as u64;",
        "fn first(p: *mut u8) -> u8 { 0 }",
        "let leaked = Box::into_raw(rows);",
        "let page = format!(\"{:p}\", self);",
        "let page = format!(\"{self:#p}\");",
        "let same = ptr::eq(a, b);",
        // A pointer format whatever its width, its precision or its
        // escapes.
        "let page = format!(\"{:w$p}\", self, w = 1);",
        "let page = format!(\"{:1$p}\", self, 1);",
        "let page = format!(\"{self:>w$p}\", w = 20);",
        "let page = format!(\"{:.1p}\", self);",
        "let page = format!(\"{:.*p}\", 2, self);",
        "let page = format!(\"{: >+#08p}\", self);",
        "let page = format!(\"{:\\x70}\", self);",
        "let page = format!(\"{:\\u{70}}\", self);",
        "let page = format!(\"{\\x3a\\x70}\", self);",
        "let page = format!(r#\"{:p}\"#, self);",
        "s.push_str(\"r#in\"); write!(s, \"{:p}\", self);",
        "let page = format!(\"{{{:p}\", self);",
        // A format built while compiling, a raw pointer with none named, and
        // `Pointer` brought in by a glob: each printed an address.
        "let page = format!(concat!(\"{:\", \"p}\"), self);",
        "let page = format!(stringify!({:p}), self);",
        "let cell = core::cell::UnsafeCell::new(0u8);",
        "use core::fmt::*;",
        "use core::fmt::{self, *};",
        "pub use crate::view::*;",
    ];
    for line in bad {
        assert!(!broken_in("judge.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("judge.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("judge.rs", &test_module(line)).is_empty(), "seen in a unit test: {line}");
        let early = format!("#[cfg(test)]\n#[test]\nfn early() {{}}\n{line}");
        assert!(!broken_in("judge.rs", &early).is_empty(), "hidden by a test-only item above it: {line}");
        let item = format!("#[cfg(test)]\n{line}");
        assert!(!broken_in("judge.rs", &item).is_empty(), "a test-only item not scanned: {line}");
        let after = format!("{}{line}", test_module("use super::*;"));
        assert!(!broken_in("judge.rs", &after).is_empty(), "hidden by a test module above it: {line}");
    }
    // The port is named only in Node's Raft drive, `src/consensus/`, and
    // the drive keeps every other rule: no random source, no `Arc`, no
    // atomic, no `std`.
    let port = "fn f(n: &mut raft::RawNode<Log>) {}";
    for name in ["judge.rs", "node.rs", "link.rs", "consensusx.rs", "consensus.rs", "x/consensus/mod.rs"] {
        assert_eq!(broken_in(name, port), [format!("{name}:1: `raft`")], "{name} may not name the port");
    }
    for name in ["consensus/mod.rs", "consensus/verbs.rs"] {
        assert!(broken_in(name, port).is_empty(), "{name} may name the port");
        for line in [
            "let r = rand::random::<u64>();",
            "let shared = alloc::sync::Arc::new(rows);",
            "use core::sync::atomic::Ordering;",
            "use std::vec::Vec;",
        ] {
            assert!(!broken_in(name, line).is_empty(), "{name} took: {line}");
        }
    }
    // Only the test module is left out, and the lines keep their numbers.
    let file = "#[cfg(test)]\nuse std::vec::Vec;\n#[cfg(test)]\nmod tests {}\npub struct Span { at: usize }";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:2: `std`", "judge.rs:5: `usize`"]);
    let file = "#[cfg(test)]\n#[allow(clippy::unwrap_used)]\n\n/// Tests.\npub(crate) mod tests {\n    use std::vec::Vec;\n}\n";
    assert!(broken_in("judge.rs", file).is_empty(), "a test module after its attributes is scanned");
    // A line with an item after its attribute is no attribute line: the
    // `#[cfg(test)]` is that item's, and the module below it ships.
    let file = "#[cfg(test)]\n#[rustfmt::skip] fn early() {}\nmod tests {\n    use std::vec::Vec;\n}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:4: `std`"]);
    let file = "#[cfg(test)]\nmod tests;\nfn back(n: isize) {}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:3: `isize`"]);
    // A test module inside a module ends at its own closing brace.
    let file = "mod place {\n    #[cfg(test)]\n    mod tests {\n        use std::vec::Vec;\n    }\n    pub fn at(n: usize) {}\n}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:6: `usize`"]);
    // A test module ends at the brace that closes its own, counted, not at
    // the first brace at its `mod` line's indent: one that rustfmt does not
    // lay out hides nothing below it.
    let file = "#[cfg(test)]\n#[rustfmt::skip]\nmod early {\n    #[test] fn a() {} }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:5: `usize`"]);
    let file = "#[cfg(test)]\n#[rustfmt::skip]\n#[allow(clippy::items_after_test_module)]\nmod early {\n    fn a() {}\n    }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:7: `usize`"]);
    // Code after the closing brace, on its line, ships: the whole module is
    // then scanned.
    let file = "#[cfg(test)]\nmod early {\n    use std::vec::Vec;\n} pub fn at(n: usize) {}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:3: `std`", "judge.rs:4: `usize`"]);
    // What the scan cannot place is scanned: a brace that never closes,
    // and code on the `mod` line itself.
    assert!(!broken_in("judge.rs", "#[cfg(test)]\nmod tests {\n    use std::vec::Vec;").is_empty());
    assert!(!broken_in("judge.rs", "#[cfg(test)]\nmod tests { use std::vec::Vec;\n}").is_empty());
    // An attribute, or a `cfg!`, is read whole, across lines, and is
    // reported at its first line; one that never closes is read to the
    // file's end.
    let file = "#[cfg_attr(\n    feature = \"tally\",\n    path = \"tally.rs\"\n)]\nmod tally;";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:1: `path`"]);
    let file = "pub fn f() {}\n#[cfg(any(\n    unix,\n    windows\n))]\nfn g() {}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:2: `unix`", "judge.rs:2: `windows`"]);
    let file = "let wide = cfg!(\n    windows\n);";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:1: `windows`"]);
    assert!(!broken_in("judge.rs", "#[cfg_attr(feature = \"tally\",\nfn f(path: u32) {}").is_empty());
    // A string or a block comment runs over lines, and ends where the
    // compiler ends it; one that never closes makes a file the scan cannot
    // read, and is reported.
    let file = "const S: &str = \"one\n// two\"; use std::vec::Vec;";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:2: `std`"]);
    let file = "/* one\n// two */ use std::vec::Vec;\nconst S: &str = \"/*\";\nuse core::f64;";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:2: `std`", "judge.rs:4: `f64`"]);
    let file = "/* /* nested */ still a comment */ use std::vec::Vec;";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:1: `std`"]);
    let file = "const S: &str = \"a ]\nfn f(path: u32) {}";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:1: a string or a comment that never closes"]);
    let file = "pub fn f() {}\n/* one\nuse std::vec::Vec;";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:2: a string or a comment that never closes"]);
    // A string is read whole for a pointer format, over lines and through a
    // `\` that ends a line, and is reported at the line where it opens.
    let file = "let page = format!(\"{:\\\n        p}\", self);";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:1: `{:p}`"]);
    let file = "pub fn f() {}\nlet page = format!(\"one\ntwo {:p}\", self);";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:2: `{:p}`"]);
    // A glob is seen over lines, at the line of its `*`.
    let file = "use core::fmt::{\n    Display,\n    *\n};";
    assert_eq!(broken_in("judge.rs", file), ["judge.rs:3: `::*`"]);
    // The kernel has no bridge file of its own.
    assert!(!broken_in("num.rs", "pub fn ix(i: u32) -> usize { 0 }").is_empty());
    // A clock reading handed in, the writer's time and names that only hold
    // a banned word inside them are fine.
    let fine = [
        "#![no_std]",
        "Seal { clock: u64 },",
        "pub fn writer_time(&self) -> u64 { self.time }",
        "let simple = raft_index + 1;",
        "let at = wire::num::at(self.len32);",
        "pub fn included(&self) -> bool { self.envelope.include_all }",
        "pub fn path(&self) -> &[u8] { &self.path }",
        "let windows = self.unix_ms;",
        "#[derive(Clone, Copy, Debug)]",
        "#[cfg(feature = \"tally\")]",
        "pub const SWITCHED: bool = cfg!(feature = \"switch\");",
        "#[cfg(all(feature = \"tally\", not(test)))]",
        "#[cfg_attr(feature = \"tally\", derive(Debug))]",
        "panic!(\"the tail holds no record at {at}\");",
        "let second = pair.0.1;",
        "for at in 0..5 {}",
        "let top = 1u64.max(2);",
        "let hex = 0x1f32 + 0xcbf2_9ce4_8422_2325;",
        "let bits = 0b1010_u8;",
        "let id = \"fold-all.3\";",
        "#[must_use = \"the field path is lost\"]",
        "let url = \"one://two\"; // the std of a comment",
        "fn first<'a>(rows: &'a [u8]) -> &'a u8 { &rows[0] }",
        "let q = ['\"', '\\'', '/'];",
        "pub fn name(&self) -> &'static str { \"place\" }",
        "const TABLES: [Table; 1] = [Table { name: \"e12\" }];",
        "let statics = self.addresses + self.pointers;",
        "let mut held = Point { x: p, y: q };",
        "let n = *count;",
        "let m = a * mutual;",
        "panic!(\"kernel: {at:p2}\");",
        "let shown = format!(\"{at:?} {step:>4} {mark:#x} {p}\");",
        "let brace = \"{{:p}}\";",
        "let n = f(a, *count);",
        "let pair = [*first, *second];",
        "let total = { *count } * 2;",
        "use crate::view::{EndItem, RowVisit};",
        "let raw = r\"{:\\x70}\";",
    ];
    for line in fine {
        assert!(broken_in("judge.rs", line).is_empty(), "reported, but fine: {line}");
    }
}

/// A rule marker's id is a string, not code, so one that names the port's
/// word (`raft-config.15`, `raft-snapshot.4`) passes in any kernel file;
/// the port itself stays named only in Node's Raft drive, in every form a
/// file could name it, and the ways a string becomes code or a file stay
/// banned by their own words (G4's review, point 5).
#[test]
fn a_marker_may_name_the_ports_word_and_the_port_stays_walled() {
    for fine in [
        "let keep = rule!(\"raft-config.15\", None, off = Some(1));",
        "rule!(\"raft-snapshot.4\", { floor = 1; });",
        "let floor = rule!(\n    \"raft-snapshot.5\",\n    a,\n    off = b\n);",
        "let word = \"raft\";",
    ] {
        assert!(broken_in("members.rs", fine).is_empty(), "reported, but fine: {fine}");
    }
    for port in
        ["use raft::Ready;", "fn f(r: &raft::Ready) {}", "extern crate raft as port;", "fn f(r: &r#raft::Ready) {}"]
    {
        assert_eq!(broken_in("members.rs", port), ["members.rs:1: `raft`"], "the port named: {port}");
        assert_eq!(broken_in("snap.rs", &format!("const S: &str = \"raft\";\n{port}")), ["snap.rs:2: `raft`"]);
        assert!(broken_in("consensus/mod.rs", port).is_empty(), "the drive may name the port: {port}");
    }
    for (line, word) in [
        ("include!(\"raft.rs\");", "include"),
        ("const S: &str = include_str!(\"../../raft/src/lib.rs\");", "include_str"),
        ("const B: &[u8] = include_bytes!(\"raft.bin\");", "include_bytes"),
        ("const A: &str = env!(\"raft\");", "env"),
        ("#[path = \"../../raft/src/lib.rs\"]\nmod port;", "path"),
    ] {
        assert_eq!(broken_in("members.rs", line), [format!("members.rs:1: `{word}`")], "not seen: {line}");
    }
}
