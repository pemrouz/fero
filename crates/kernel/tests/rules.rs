//! The rules the kernel crate keeps, checked by reading its source.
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
//! - it depends on `wire`, `rule`, since step S3f `flow` (which keeps
//!   like rules, read by its own `tests/rules.rs`), and since slice 1b's
//!   step H4b `raft`, the port (spec/SHELL.md 1.2), and nothing else, with
//!   no build script and the workspace's lints; its features are `switch`
//!   (which turns on `rule`'s switch), `tally` and, since A2, `overlay`
//!   (for timing only), and none is on by default. The manifest
//!   has those tables and `[lib]`, which holds only `doctest = false`, so
//!   the crate's root is `src/lib.rs`, where this scan reads;
//! - no file names the simulator, Raft (but the files of `src/consensus/`,
//!   Node's Raft drive, the one place that may name `raft`, since step
//!   H4b; the word is read outside strings, so since G4's review a rule
//!   marker's id may name it, `raft-config.15`), a clock, a random source, a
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
//! - a change is copied from its ask once (CP2, DESIGN 5.5), by `wire`'s
//!   record writer in `batch.rs`. The take's files (`TAKE_FILES`: the
//!   judge, a call's take, the open batch, the tail and, since A2's
//!   batches, a batch judged whole) name a word that
//!   copies bytes or makes a buffer to copy
//!   them into (`COPY_WORDS`) only at the sites `COPY_SITES` lists, each
//!   with how many times and why it makes no second copy. So a change
//!   copied first into a buffer of its own, which the tally's counters
//!   cannot see, turns the scan red. It cannot see a copy made through a
//!   call it does not name.
//! - each way to a stream's layers counts the streams it hands out (PK7,
//!   DESIGN 5.5). The table's streams and their spills sit in two fields
//!   private to `streams.rs` (`STREAM_FIELDS`), so every function of that
//!   file that names one either counts, as `STREAM_WAYS` lists, and is
//!   called by the file's unit test of each way's count, or is named in
//!   `STREAM_UNCOUNTED` with why it hands out no layer. So a new way that
//!   counts nothing turns the scan red, and PK7's tests no longer rest on a
//!   list of ways by name. It cannot see a way that counts fewer streams
//!   than it hands out; the unit test checks each listed way's count. Nor
//!   does it read a `{:?}` of the table, which the derived `Debug` walks
//!   uncounted and which no step makes.
//!
//! These scans make a split less likely, not impossible. A scan of words
//! cannot see a `usize` the compiler infers (`v.len()`, or a type `wire`
//! names), nor an attribute a macro builds from its input. The backstop is a
//! compare of the native and the WASM builds with the kernel inside (risk
//! 10).
//!
//! The scan reads a file as the compiler does. A comment is left out, but a
//! `//` inside a string starts no comment, and a string, a character or a
//! block comment ends where the compiler ends it, over several lines if it
//! must; a file with a string or a block comment that never closes cannot
//! be read, and is reported. An attribute is read whole, from its `[` to the
//! closing bracket, across lines and wherever it stands on its line, and so
//! is a `cfg!`, with any bracket, and a `cfg_attr`'s test. `path` is banned
//! only in an attribute, and not inside a string, so a field named `path`
//! stays fine; `raft` is read outside strings too, so a marker's id that
//! names it stays fine; `unix`, `windows` and `panic` are banned only in a `cfg`.
//!
//! Since slice 1b's step H4b the kernel drives Raft itself, on the `raft`
//! edge, named only in `src/consensus/` (spec/SHELL.md 1.2). Nothing else
//! moved: the port's random source is its own seeded one (`raft::seeded`,
//! which reads nothing from outside, its seed an input), handed into
//! Raft's settings by a `Config` that holds it, so no kernel file names a
//! random source; and no kernel file names an `Arc` or an atomic.
//!
//! What no test here can check: that a build that ships has the `switch`
//! feature off. Cargo unifies features over one build, so a workspace-wide
//! test run turns the kernel's switch on whenever any crate in it asks.
//! `node tools/kernel-switch.mjs` checks the kernel's own graph instead.
//!
//! The same unification builds `rule` with the runner's `switch-env`, so
//! the first marker a test reaches reads `RULE_OFF` from the shell. So no
//! test file but `tests/common/mod.rs` calls `Group::new` or renames
//! `Group`: each makes its groups through `common::group`, which switches
//! every rule on first.
//!
//! A file's unit test module is not shipped and is not scanned: a `mod` under
//! a `#[cfg(test)]` line of its own, from that line to the module's closing
//! brace, with only blank lines, comments and lines that each hold one whole
//! attribute between the two. Every other line is scanned, even one under `#[cfg(test)]`, and so
//! is every line after the test module, so a test-only item never hides the
//! shipped lines below it. The module ends at the brace that closes its
//! own, counted in the code, whatever each line's indent, so a module
//! rustfmt does not lay out (`#[rustfmt::skip]`) hides nothing below it.

use std::fs;
use std::path::{Path, PathBuf};

/// A letter, a digit or `_`: a part of a name.
fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A file as the compiler reads it, one pair a line: the line's code with
/// every comment blanked, and its bare code, with what sits inside a string
/// or a character blanked as well. Blanks keep each line's place. So a `//`
/// inside a string starts no comment, a `/* */` comment is one, and a
/// string, a raw string or a block comment may run over lines. A `'` opens a
/// character only when one character, or an escape, and a `'` follow it;
/// else it starts a lifetime. `Err` holds the line where a string or a block
/// comment opens and never closes: the scan cannot read such a file, and
/// reports it.
fn lex(text: &str) -> Result<Vec<(String, String)>, usize> {
    #[derive(Clone, Copy)]
    enum In {
        Code,
        Comment,
        Block(u32),
        Str,
        Raw(usize),
        Char(usize),
    }
    let cs: Vec<char> = text.chars().collect();
    let at = |i: usize| cs.get(i).copied().unwrap_or(' ');
    let mut out = vec![(String::new(), String::new())];
    let (mut state, mut line, mut opened, mut i) = (In::Code, 1, 1, 0);
    while i < cs.len() {
        let c = cs[i];
        // How many chars this step takes, and whether they stay in the code
        // and in the bare code.
        let (len, code, bare) = match state {
            In::Code if c == '/' && at(i + 1) == '/' => {
                state = In::Comment;
                (2, false, false)
            }
            In::Code if c == '/' && at(i + 1) == '*' => {
                (state, opened) = (In::Block(1), line);
                (2, false, false)
            }
            In::Code if c == '"' => {
                // A raw string when an `r`, alone or after a `b` or a `c`,
                // stands right before the quote's `#`s and is not the end of
                // a longer name.
                let hashes = cs[..i].iter().rev().take_while(|&&h| h == '#').count();
                let r = i - hashes;
                let raw = r > 0 && cs[r - 1] == 'r' && {
                    let first = if r > 1 && matches!(cs[r - 2], 'b' | 'c') { r - 2 } else { r - 1 };
                    first == 0 || !is_ident(cs[first - 1])
                };
                (state, opened) = (if raw { In::Raw(hashes) } else { In::Str }, line);
                (1, true, true)
            }
            In::Code if c == '\'' => {
                let close = if at(i + 1) == '\\' {
                    (i + 3..cs.len()).take_while(|&k| cs[k] != '\n').find(|&k| cs[k] == '\'')
                } else {
                    (at(i + 1) != '\n' && at(i + 2) == '\'').then_some(i + 2)
                };
                if let Some(close) = close {
                    state = In::Char(close);
                }
                (1, true, true)
            }
            In::Comment if c == '\n' => {
                state = In::Code;
                (1, true, true)
            }
            In::Block(depth) if c == '/' && at(i + 1) == '*' => {
                state = In::Block(depth + 1);
                (2, false, false)
            }
            In::Block(depth) if c == '*' && at(i + 1) == '/' => {
                state = if depth == 1 { In::Code } else { In::Block(depth - 1) };
                (2, false, false)
            }
            In::Comment | In::Block(_) => (1, false, false),
            In::Str if c == '\\' => (2, true, false),
            In::Str if c == '"' => {
                state = In::Code;
                (1, true, true)
            }
            In::Raw(hashes) if c == '"' && (1..=hashes).all(|k| at(i + k) == '#') => {
                state = In::Code;
                (1, true, true)
            }
            In::Char(close) if i == close => {
                state = In::Code;
                (1, true, true)
            }
            In::Str | In::Raw(_) | In::Char(_) => (1, true, false),
            In::Code => (1, true, true),
        };
        for &c in &cs[i..cs.len().min(i + len)] {
            if c == '\n' {
                out.push((String::new(), String::new()));
                line += 1;
            } else {
                let (code_line, bare_line) = out.last_mut().unwrap();
                code_line.push(if code { c } else { ' ' });
                bare_line.push(if bare { c } else { ' ' });
            }
        }
        i += len;
    }
    match state {
        In::Code | In::Comment => Ok(out),
        _ => Err(opened),
    }
}

fn has_word(code: &str, word: &str) -> bool {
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

/// The lines of a file that ship, each as (number from 1, code, bare code):
/// every line but those of a unit test module.
fn shipped(lines: &[(String, String)]) -> Vec<(usize, &str, &str)> {
    let bare: Vec<&str> = lines.iter().map(|(_, bare)| bare.as_str()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        match test_module_end(&bare, i) {
            Some(end) => i = end + 1,
            None => {
                out.push((i + 1, lines[i].0.as_str(), bare[i]));
                i += 1;
            }
        }
    }
    out
}

/// When line `at` is a `#[cfg(test)]` line that opens a unit test module, the
/// index of the module's last line. Other attributes, comments and blank
/// lines may sit between the two, each attribute a whole line of its own: a
/// line with an item after its attribute ends the `#[cfg(test)]`'s reach, so
/// a `mod` below it ships. Anything the scan cannot place (a `mod` written
/// on one line with code in it, a brace that never closes) gives `None`, so
/// those lines are scanned. `lines` are bare code.
fn test_module_end(lines: &[&str], at: usize) -> Option<usize> {
    if lines[at].trim() != "#[cfg(test)]" {
        return None;
    }
    let only_attribute = |line: &str| {
        let line = line.trim();
        line.strip_prefix('#').is_some_and(|rest| rest.starts_with('[') && span(rest, 0).len() == rest.len())
    };
    let mut m = at + 1;
    while m < lines.len() && (lines[m].trim().is_empty() || only_attribute(lines[m])) {
        m += 1;
    }
    let mut item = lines.get(m)?.trim();
    if let Some(rest) = item.strip_prefix("pub") {
        item = rest.trim_start();
        if let Some(rest) = item.strip_prefix('(') {
            item = rest[rest.find(')')? + 1..].trim_start();
        }
    }
    let rest = item.strip_prefix("mod ")?.trim_start();
    let name = rest.find(|c: char| !is_ident(c)).unwrap_or(rest.len());
    match rest[name..].trim() {
        ";" | "{}" => Some(m),
        "{" => close_of(lines, m + 1),
        _ => None,
    }
}

/// The index of the line that holds the brace that closes one opened before
/// line `from`, counted in bare code, so a brace in a string, a character
/// or a comment does not count, and whatever the indent of each line. A
/// module rustfmt does not lay out (`#[rustfmt::skip]`) ends where the
/// compiler ends it. `None` when no brace closes it, or when code follows
/// that brace on its line: what the scan cannot place, it scans.
fn close_of(lines: &[&str], from: usize) -> Option<usize> {
    let mut depth = 1u32;
    for (k, line) in lines.iter().enumerate().skip(from) {
        for (j, c) in line.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return line[j + 1..].trim().is_empty().then_some(k);
                    }
                }
                _ => {}
            }
        }
    }
    None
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

/// The folder of Node's Raft drive, the only files that may name `raft`
/// (since step H4b).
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
fn pointer_formats(lines: &[(usize, &str, &str)]) -> Vec<usize> {
    let mut chars: Vec<(usize, char, char)> = Vec::new();
    for &(n, code, bare) in lines {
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

/// Settings of the target a `cfg` can read. The native build is 64-bit and
/// the WASM build 32-bit; code chosen by one of these could make the two
/// builds give different bytes, and the compare of the two sees that only on
/// the seeds it runs (the kernel's design, risk 10).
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

/// What a `cfg` may read: a feature, `test`, and the words that join them.
/// Anything else picks code by the target or the build: `target_*`, `unix`
/// and `windows` (`target_family` written short), `panic` (`unwind` in the
/// native build, `abort` in the WASM one), `debug_assertions`, or a macro's
/// input, which the scan cannot read.
const CFG_READS: [&str; 7] = ["feature", "test", "all", "any", "not", "true", "false"];

/// The bare code of a file's shipped lines as one text, so that what runs
/// over lines is read whole, with the number each line has in the file.
struct Joined {
    text: String,
    numbers: Vec<usize>,
}

impl Joined {
    fn new(lines: &[(usize, &str, &str)]) -> Self {
        let text = lines.iter().map(|&(_, _, bare)| bare).collect::<Vec<_>>().join("\n");
        Joined { text, numbers: lines.iter().map(|&(n, _, _)| n).collect() }
    }

    /// The line number in the file of the text's byte `at`.
    fn line(&self, at: usize) -> usize {
        self.numbers[self.text[..at].matches('\n').count()]
    }
}

/// Each name in `text`, with the byte where it starts: a run of letters,
/// digits and `_` that does not start with a digit.
fn names(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, is_ident(c)) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                if !text[s..].starts_with(|c: char| c.is_ascii_digit()) {
                    out.push((s, &text[s..i]));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// The text from the bracket at byte `open` to the bracket that closes it,
/// any kind counted, or to the text's end when none does, so a mistake here
/// reports too much, never too little.
fn span(text: &str, open: usize) -> &str {
    let mut depth = 0u32;
    for (k, c) in text[open..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &text[open..open + k + 1];
                }
            }
            _ => {}
        }
    }
    &text[open..]
}

/// Each attribute in the shipped code, as (line number, text): from its `[`
/// to the bracket that closes it, wherever it stands on its line, read
/// across lines in the bare code, so a word in a string or a comment is not
/// read as a setting.
fn attributes(joined: &Joined) -> Vec<(usize, &str)> {
    let text = joined.text.as_str();
    let mut out = Vec::new();
    for (at, _) in text.match_indices('#') {
        let rest = text[at + 1..].trim_start();
        let rest = rest.strip_prefix('!').map_or(rest, str::trim_start);
        if rest.starts_with('[') {
            out.push((joined.line(at), span(text, text.len() - rest.len())));
        }
    }
    out
}

/// The part of `text` before its first comma that sits inside no bracket.
fn first_part(text: &str) -> &str {
    let mut depth = 0u32;
    for (k, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => return &text[..k],
            _ => {}
        }
    }
    text
}

/// What each `cfg` in the shipped code reads that it may not, as (line
/// number, word): a `cfg` attribute, a `cfg!` with any bracket and the test
/// of a `cfg_attr`, read across lines, wherever they stand, a macro's body
/// included. A `cfg` or `cfg_attr` with no bracket after it, as when `cfg!`
/// is brought in under another name, is reported by its name, and so is
/// every `cfg_select!`, whose arms read the target with no `cfg` around
/// them.
fn cfg_breaks(joined: &Joined) -> Vec<(usize, &str)> {
    let text = joined.text.as_str();
    let mut out = Vec::new();
    for (at, name) in names(text) {
        if !matches!(name, "cfg" | "cfg_attr" | "cfg_select") {
            continue;
        }
        let rest = text[at + name.len()..].trim_start();
        let rest = if name == "cfg" { rest.strip_prefix('!').map_or(rest, str::trim_start) } else { rest };
        if name == "cfg_select" || !rest.starts_with(['(', '[', '{']) {
            out.push((joined.line(at), name));
            continue;
        }
        let whole = span(text, text.len() - rest.len());
        let inside = whole[1..].strip_suffix([')', ']', '}']).unwrap_or(&whole[1..]);
        let test = if name == "cfg_attr" { first_part(inside) } else { inside };
        out.extend(names(test).into_iter().filter(|(_, w)| !CFG_READS.contains(w)).map(|(_, w)| (joined.line(at), w)));
    }
    out
}

/// The number literals of a line of bare code that break a rule, each as
/// written: a float, with a type word or not (`1.5`, `2e3`, `1.0f64`), and a
/// machine-sized type word (`0usize`). A type word right after a digit is
/// part of no name, so `has_word` does not see it there. A literal starts at
/// a digit that ends no name and follows no point, so `pair.0` is a field.
fn literals(bare: &str) -> Vec<String> {
    let cs: Vec<char> = bare.chars().collect();
    let at = |i: usize| cs.get(i).copied().unwrap_or(' ');
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if !cs[i].is_ascii_digit() || (i > 0 && (is_ident(cs[i - 1]) || cs[i - 1] == '.')) {
            i += 1;
            continue;
        }
        let from = i;
        let radix = if cs[i] == '0' && matches!(at(i + 1), 'x' | 'o' | 'b') { at(i + 1) } else { 'd' };
        if radix != 'd' {
            i += 2;
        }
        let digit = |c: char| match radix {
            'x' => c.is_ascii_hexdigit() || c == '_',
            'o' => ('0'..='7').contains(&c) || c == '_',
            'b' => matches!(c, '0' | '1' | '_'),
            _ => c.is_ascii_digit() || c == '_',
        };
        let digits = |i: usize| i + cs[i.min(cs.len())..].iter().take_while(|&&c| digit(c)).count();
        i = digits(i);
        let mut float = false;
        if radix == 'd' {
            // A point makes a float when a digit follows it, or when no
            // second point (a range) and no name (a method) does.
            let next = at(i + 1);
            if at(i) == '.' && (next.is_ascii_digit() || !(next == '.' || next == '_' || next.is_ascii_alphabetic())) {
                float = true;
                i = digits(i + 1);
            }
            let sign = usize::from(matches!(at(i + 1), '+' | '-'));
            if matches!(at(i), 'e' | 'E') && (at(i + 1 + sign).is_ascii_digit() || at(i + 1 + sign) == '_') {
                float = true;
                i = digits(i + 1 + sign);
            }
        }
        let end = i + cs[i.min(cs.len())..].iter().take_while(|&&c| is_ident(c)).count();
        let suffix: String = cs[i.min(cs.len())..end].iter().collect();
        if matches!(suffix.as_str(), "usize" | "isize" | "f32" | "f64") {
            out.push(suffix);
        } else if float {
            out.push(cs[from..end].iter().collect());
        }
        i = end;
    }
    out
}

/// The lines of one file that break a rule, as `file:line: word`, in line
/// order. A file whose string or block comment never closes is reported as
/// such: the scan cannot read it.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let lines = match lex(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let lines = shipped(&lines);
    let mut broken: Vec<(usize, String)> = Vec::new();
    // Only Node's Raft drive may name the port (spec/SHELL.md 1.2). Its
    // word is read in the bare code, strings blanked, so a rule marker's
    // id that names it (`raft-config.15`) is no name of the port; the ways
    // a string is read as code or as a file (`include!`, `env!`, `#[path]`)
    // are banned by their own words.
    let drive = name.starts_with(DRIVE);
    for &(n, code, bare) in &lines {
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

fn sorted(mut lines: Vec<&str>) -> Vec<&str> {
    lines.sort_unstable();
    lines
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

/// The files the take runs an ask's change through (CP2): the judge, the
/// open batch it writes each record into, and the tail, whose row holds
/// where the change's path and value sit in the batch, never their bytes.
/// A call's take (`calls.rs`) is one too: a call holds no change, and its
/// take record copies its row key once, by the same writer. So is a
/// hand-in (`hand.rs`): it hands each change to the judge as an ask of one
/// write, read in place, and copies none of its bytes.
/// So is the check for a live run (`run_stream.rs`): it reads an ask's row
/// key in place, and copies only the partition's name of a call taken.
/// `group.rs` only hands the asks on; every other file gets from the judge
/// a key, a hash or numbers, never the change. The walk of the log end
/// (`shape.rs`) reads a key's records in the batches, folding them into
/// buffers of its own to read, never into the batch; its sites are listed
/// so a new one is seen. (Until SR2b the bytes log copied a change a
/// second time for a key with bytes; it went, DESIGN 2.5.) The seal's
/// expiries (`expiry.rs`, since slice 4's ttl) write records into the
/// open batch too: an expiry record holds a row key and no change, and its
/// sites are listed so a new one is seen.
const TAKE_FILES: [&str; 9] =
    ["batch.rs", "calls.rs", "expiry.rs", "hand.rs", "judge.rs", "run_stream.rs", "shape.rs", "tail.rs", "whole.rs"];

/// Words that copy bytes, or make or fill a buffer to copy them into: a
/// call that copies a slice, a collection built, a value pushed, a type
/// that holds a buffer, a conversion that may build one, and the kernel's
/// own `put` and `pack`. Every word that starts `put_`, `wire`'s writers,
/// is one too.
const COPY_WORDS: [&str; 37] = [
    "to_vec",
    "to_owned",
    "into_owned",
    "to_string",
    "format",
    "String",
    "Box",
    "Vec",
    "vec",
    "VecDeque",
    "extend",
    "extend_from_slice",
    "extend_from_within",
    "copy_from_slice",
    "clone_from_slice",
    "clone_from",
    "copy_within",
    "clone",
    "cloned",
    "copied",
    "collect",
    "concat",
    "join",
    "repeat",
    "push",
    "insert",
    "resize",
    "append",
    "splice",
    "into",
    "try_into",
    "From",
    "Into",
    "put",
    "pack",
    "set_at",
    "set_each",
];

/// Each copy word the take's files name: the file, the word, how many
/// times, and why none of them is a second copy of a change. A word named
/// more or fewer times than this, or one not listed, turns the scan red, so
/// a new copy is seen, and is given its reason here or taken out.
const COPY_SITES: [(&str, &str, usize, &str); 67] = [
    ("batch.rs", "Vec", 2, "the open batch's bytes, brought in and held"),
    ("batch.rs", "vec", 1, "the path that brings `Vec` in"),
    ("batch.rs", "put", 1, "`Open::put` itself, which writes one record"),
    ("batch.rs", "put_change_record", 2, "the one copy of a change, brought in and called"),
    (
        "batch.rs",
        "put_set_record",
        2,
        "an op's record (since slice 4's A2), brought in and called: it copies the change's key once, and the \
         result the judge made, never the operand",
    ),
    (
        "batch.rs",
        "put_change_record_ending",
        2,
        "a whole-row set's record with a ttl (since slice 4's ttl), brought in and called: the one copy of its \
         change, as `put_change_record`'s, and the row's end after it, a number",
    ),
    (
        "batch.rs",
        "put_set_record_ending",
        2,
        "a whole-row set's record with a ttl whose value the judge gave apart (an op's, a merge's or a touch's, \
         since slice 4's ttl), brought in and called: as `put_set_record`'s, and the row's end after it, a number",
    ),
    (
        "batch.rs",
        "put_expiry_record",
        2,
        "an expiry record (since slice 4's ttl), brought in and called: it copies a row key once, and holds no \
         change, only its numbers, a path of one byte and the reason",
    ),
    ("batch.rs", "put_outcome_record", 2, "a record with no change, which copies its row key, brought in and called"),
    ("batch.rs", "put_mark_record", 2, "a bare mark, which copies no change and no key, only its numbers and slot, brought in and called"),
    ("batch.rs", "put_u32", 2, "the seal's checksum, brought in and written after the records: four bytes, not a change"),
    (
        "calls.rs",
        "Vec",
        7,
        "brought in; the running calls, a token and numbers each; the buffers of the values kept for ends that \
         wait, the list of them and a new one; the list of those free; and the names of the running calls' \
         partitions",
    ),
    ("calls.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "calls.rs",
        "push",
        7,
        "a running call, a call handed up, the `unknown` of a loss and of a drop, a buffer given back and a new \
         buffer, and the `retry` of a call that does not fit what is left of the open batch while the batch \
         before waits (`links.4`): tokens and numbers",
    ),
    (
        "calls.rs",
        "extend_from_slice",
        1,
        "the value of an end that waits, kept until its commit: a call's return value or its refusal's reason, \
         never a change",
    ),
    ("calls.rs", "put", 1, "the take record into the open batch, which copies the call's row key: a call holds no change"),
    (
        "calls.rs",
        "copy_within",
        1,
        "the name of a running call's partition moved down when a call before it leaves: a row key's first step, \
         never a change",
    ),
    ("expiry.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "expiry.rs",
        "Vec",
        3,
        "brought in; the buffer a row's key is copied into for its expiry record, and the room a key kept in the \
         big table is read into: a key, never a change",
    ),
    (
        "expiry.rs",
        "copied",
        2,
        "a row's two ends read out of the side table by place, and an overlay key's end out of the one by id: numbers",
    ),
    (
        "expiry.rs",
        "put",
        3,
        "`Expiry::put` made, which sets a row's two ends, and called once; and the expiry record into the open \
         batch: numbers, and a record that copies a row key and no change",
    ),
    (
        "expiry.rs",
        "put_place",
        5,
        "`Expiry::put_place` made, `Expiry::put` on a place already found, and called four times: a row's two \
         ends, numbers",
    ),
    (
        "expiry.rs",
        "insert",
        3,
        "a row's two ends into the side table by place, as they change and as a loss's or a drop's reset puts \
         them back; and an overlay key's end into the one by id: numbers",
    ),
    ("expiry.rs", "put_overlay", 2, "`Expiry::put_overlay` made, which sets an overlay key's end, and called once: a number"),
    (
        "expiry.rs",
        "push",
        3,
        "an end and its row into the heap, as it is put and twice as the heap is made again: numbers",
    ),
    (
        "expiry.rs",
        "extend_from_slice",
        2,
        "the key of a row that goes, from its place or from the overlay, into the expiry's own buffer, which the \
         record writer copies once into the batch: a key, not a change, copied so the batch may be borrowed",
    ),
    (
        "hand.rs",
        "push",
        3,
        "the `unknown` of a late hand-in's change, the refusal of an outside ask that names the slot leader's \
         own stream, and a whole hand-in's `disk-full`: a token and a code each",
    ),
    (
        "judge.rs",
        "Vec",
        13,
        "the warming's four lists: the asks' hashes, the same sorted with their places, the finds, and, in a step with a bare mark, the places of the asks with a key; and since A2 the room of an op's result and of the row measured after it; and since the merges, the room of one record's key a merge or a room write makes (its change but for its value, since their review); and since the rooms, a room write's given rows' steps, where each sits, and the keys of the rows it removes, three lists, and the walk of the room's arguments and its closure's, which name two of those rooms and the room above",
    ),
    ("judge.rs", "vec", 13, "the path that names each of those `Vec`s"),
    ("judge.rs", "extend", 1, "the places of a step's asks with a key, numbers, into the warming's last list"),
    ("judge.rs", "push", 29, "into those lists, the step's answers (a write's, a bare mark's, with its switch off a lapsed session's, and since the seal at 1 MiB the `retry` of an ask that does not fit while the batch before waits) and judgements, which hold numbers, and the tail rows of a record and of a session's end, which hold numbers and where the change sits in the batch; and since A2's batches, what a batch's item changed and gave (`whole.rs`): three kinds of log-end fact, two stream notes and three versions with an op's result, numbers and at most 9 bytes each; and since the merges, the path's count of one record's change a merge makes, into the room above; and since the rooms, a room's set's row key's count and its path's count (none), a room's remove's path's count, each into the room above, where a given row's step sits, and the `retry` of a room write that does not fit while the batch before waits; and since slice 4's ttl, the `retry` of a write with a ttl that does not fit while the batch before waits, of one that needs the writer's time before its term's first seal, and of a batch item that needs it, and the log-end fact of a row's end, twice, for a place and for an overlay key: numbers"),
    (
        "judge.rs",
        "extend_from_slice",
        7,
        "the key of a merge's and a room write's record made in the judge's own room (spec/SURFACE.md 5.9): a \
         merge's row key's bytes; a room's set's room step and its row's step; a room's remove's key; each read \
         strictly and judged. Never a value: a set's value is the ask's own bytes, given apart, which the record \
         writer copies once, as it copies a plain write's change (since the merges' and rooms' review). Only the \
         key, made from the ask's steps, is copied twice (spec/SURFACE.md 7.3 item 23). And the walk of a room \
         puts each held key it removes, its length and its bytes, into a list of its own before any is judged: \
         a key, not an ask's change. And since slice 4's ttl, a touch's value, read at the log end, into the \
         judge's room, which the record writer copies once into the batch: a touch holds no value, so this is \
         no copy of an ask's change, but the row's value is copied twice (spec/SURFACE.md 5.13 As built)",
    ),
    (
        "judge.rs",
        "put_step",
        3,
        "brought in and called: a merge's record's path step, one key of the operand, into the room above, and \
         a room write's given row's step, into its list of steps",
    ),
    (
        "judge.rs",
        "put",
        12,
        "eight records into the open batch (a take, an op's set since A2, a merge's or a room write's set since the merges' and rooms' review, its value given apart, a logged refusal, a session's end, a remove of nothing, a bare mark, and since slice 4's ttl a whole-row set's with its end), one an ask, a new key into the overlay and its entry into the key index, and since slice 4's ttl a row's two ends set, twice: as a write moves them and as a batch is put back",
    ),
    (
        "judge.rs",
        "put_overlay",
        2,
        "since slice 4's ttl, an overlay key's end set as a write moves it and as a batch is put back: a number",
    ),
    (
        "judge.rs",
        "put_number",
        2,
        "an op's result (since A2), brought in and called: a number of at most 9 bytes made from the bits the judge \
         worked out, into the judge's own room, which the record and the tail row copy: no change's bytes",
    ),
    (
        "judge.rs",
        "set_at",
        2,
        "brought in and called: the row after an op's result, made only to measure it when it might pass 64 MiB \
         (`writer-judging.8`, since A2), into the judge's own room, never into the batch",
    ),
    (
        "judge.rs",
        "pack",
        2,
        "the row key packed into words on the stack, to compare: the key, not the change; since A2's batches also \
         for a refused item's key, found again once its batch is put back",
    ),
    ("judge.rs", "repeat", 3, "the judge's own `repeat`, for an ask at or below its mark, defined and called for a write and for a bare mark"),
    ("run_stream.rs", "Vec", 2, "brought in, and the buffer of the running calls' partition names a name is put into"),
    ("run_stream.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "run_stream.rs",
        "push",
        2,
        "the tag of a taken call's partition name, and the `retry` answer: a byte, and a token with a code",
    ),
    (
        "run_stream.rs",
        "extend_from_slice",
        1,
        "the payload of a taken call's partition name, the first step of its row key: a call holds no change, \
         and a write's key is only compared",
    ),
    ("shape.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "shape.rs",
        "VecDeque",
        2,
        "brought in, and the index's links: beside each row it holds, the row before of its key, its key's code \
         and its batch's number, pushed at the back as a row is indexed and let go at the front as it is applied \
         (since SR2b's review): numbers, no change's bytes",
    ),
    (
        "shape.rs",
        "Vec",
        11,
        "brought in; the index's open table, the read's chain, the kept folds, each one's value, the spare buffers \
         (a list of them, each a `Vec`), the fold's second buffer, the table made again twice the size, a new \
         spare buffer made with it, and the type a buffer's room is read from: numbers, and buffers a read folds \
         into",
    ),
    (
        "shape.rs",
        "push",
        5,
        "a row onto the read's chain, a kept fold into its list, a let-go fold's buffer onto the spares, twice \
         (the index made again, and a key let go as its rows are applied), and a new spare buffer made as the \
         table grows: numbers and buffers, no change's bytes",
    ),
    (
        "shape.rs",
        "extend_from_slice",
        2,
        "a read's start value, the applied row, and a whole-row record's value met by the fold: a read of the log \
         end at the judge (DESIGN 2.5), never into the batch, so no second copy of the take; its room is CP1's",
    ),
    ("shape.rs", "resize", 1, "the open table made again twice the size, with empty slots"),
    ("shape.rs", "set_at", 2, "the read's fold of a field write, brought in and called"),
    (
        "shape.rs",
        "set_each",
        2,
        "the read's fold of a run of field sets one step deep, a merge's, in one pass into the fold's second \
         buffer (spec/SURFACE.md 5.12), brought in and called",
    ),
    (
        "tail.rs",
        "VecDeque",
        9,
        "the tail rows and batch rows, brought in, held, and read by two helpers; and since A2 the results ops made \
         whose answers wait, held and taken out by two helpers (the first entry, then a search); and since the \
         batches' review the place of each list that waits, in the order put",
    ),
    (
        "tail.rs",
        "copy_from_slice",
        3,
        "an op's result (since A2), at most 9 bytes, kept with its answer until the commit: a number the judge made, \
         not a change's bytes; and since A2's batches the key of a batch's list written into a result's room and \
         read out of it, 8 bytes",
    ),
    (
        "tail.rs",
        "Vec",
        4,
        "the rests, brought in and held, and the room a drop builds them again in; and since A2's batches the \
         lists of client batches' answers that wait, in one buffer",
    ),
    (
        "tail.rs",
        "put",
        2,
        "since A2's batches, a client batch's answer list kept until its commit, defined and called: versions \
         and op results the judge made, never a change",
    ),
    (
        "tail.rs",
        "extend_from_slice",
        1,
        "that list into the one buffer the lists that wait share, its room kept: versions and op results, never \
         a change",
    ),
    ("tail.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "tail.rs",
        "push",
        5,
        "each of the five, in the file's order: `Tail::push` itself, which takes a tail row; in `rest`, an answer \
         sent at once when nothing is left to wait for; in `hold`, a rest kept; in `hand`, a handed-in write's own \
         answer made a rest; and in `drop_answers`, a rest a drop keeps. Each holds numbers, spans and tokens, never \
         a change's bytes. Step D2 took one site out (a rest's answer at a commit goes by `Effects::give`, which is \
         not in the take's files) and put `hand`'s in. A2 took two out: an answer sent at once when its rule is off, \
         and a record's answer sent from its tail row at the commit, both now by the file's `give`, which hands an \
         op's result on with it through `Effects`. A2's batches put one in, a list's place among those that wait, \
         which their review took out again (`push_back`, as that place is in a `VecDeque` since)",
    ),
    (
        "tail.rs",
        "copy_within",
        1,
        "since the batches' review, the lists that wait packed to the front of their one buffer, in order, once \
         the bytes let go pass theirs: versions and op results the judge made, never a change, and at most as \
         many bytes moved as were let go",
    ),
    ("tail.rs", "copied", 2, "a batch row read out of its deque: numbers"),
    ("whole.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "whole.rs",
        "Vec",
        6,
        "brought in; a batch's log-end facts, stream notes and versions, kept while it is judged; its answer list, \
         and the room of one version in it: numbers, never a change",
    ),
    ("whole.rs", "push", 3, "a client batch's answer list: an array's tag for it and for each item, and a bytes tag"),
    ("whole.rs", "put_varint", 3, "brought in, and the two arrays' lengths written"),
    ("whole.rs", "put_bytes", 2, "brought in, and an item's version written as bytes"),
    ("whole.rs", "put_position", 2, "brought in, and an item's version made a position"),
    (
        "whole.rs",
        "extend_from_slice",
        1,
        "an op's result the judge made, at most 9 bytes, into the list: a number, not a change's bytes",
    ),
];

/// Where a file of the take names a copy word other than `COPY_SITES`
/// says, as `file: word`, with how many times and how many it should. Read
/// in its shipped code, with strings and comments blanked.
fn copy_broken(name: &str, text: &str) -> Vec<String> {
    let lines = match lex(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for (_, _, bare) in shipped(&lines) {
        for word in bare.split(|c: char| !is_ident(c)) {
            if COPY_WORDS.contains(&word) || word.starts_with("put_") {
                match seen.iter_mut().find(|(w, _)| *w == word) {
                    Some((_, n)) => *n += 1,
                    None => seen.push((word, 1)),
                }
            }
        }
    }
    let sites: Vec<(&str, usize)> = COPY_SITES.iter().filter(|s| s.0 == name).map(|s| (s.1, s.2)).collect();
    let mut out = Vec::new();
    for &(word, n) in &seen {
        let want = sites.iter().find(|(w, _)| *w == word).map_or(0, |s| s.1);
        if n != want {
            out.push(format!("{name}: `{word}` {n} times, not {want}"));
        }
    }
    for &(word, want) in &sites {
        if !seen.iter().any(|(w, _)| *w == word) {
            out.push(format!("{name}: `{word}` 0 times, not {want}"));
        }
    }
    out
}

#[test]
fn the_take_copies_a_change_once() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut broken = Vec::new();
    for name in TAKE_FILES {
        broken.extend(copy_broken(name, &fs::read_to_string(src.join(name)).unwrap()));
    }
    assert!(
        broken.is_empty(),
        "the take names a copy COPY_SITES does not give a reason for (CP2):\n{}",
        broken.join("\n")
    );
    for (file, word, _, why) in COPY_SITES {
        assert!(TAKE_FILES.contains(&file) && !why.is_empty(), "{file}: `{word}` is no site of the take");
        assert!(COPY_WORDS.contains(&word) || word.starts_with("put_"), "{file}: `{word}` is no copy word");
    }
}

#[test]
fn the_copy_scan_can_fail() {
    // A change copied into a buffer of its own before the batch's write
    // passes the tally's counters: the batch still copies it once. The scan
    // must see each; the same text in a comment, a string or a unit test
    // module, it must not.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |name: &str| fs::read_to_string(src.join(name)).unwrap();
    let planted = |text: &str, from: &str, to: &str| {
        assert!(text.contains(from), "the plant's anchor is gone: {from}");
        text.replacen(from, to, 1)
    };
    let (judge, batch) = (read("judge.rs"), read("batch.rs"));
    let take = "self.open.put(&mut self.seq, slot, &numbers, Put::Change(&ch))";
    let write = "put_change_record(&mut self.bytes, s, &n, c);";
    let bad = [
        ("judge.rs", planted(&judge, "Put::Change(&ch)", "Put::Change(&Change::read(&ch.bytes().to_vec()))")),
        (
            "judge.rs",
            planted(
                &judge,
                take,
                &format!("self.held.clear();\n        self.held.extend_from_slice(ch.bytes());\n        {take}"),
            ),
        ),
        (
            "judge.rs",
            planted(
                &judge,
                take,
                &format!("for &b in ch.bytes() {{\n            self.held.push(b);\n        }}\n        {take}"),
            ),
        ),
        ("judge.rs", planted(&judge, take, &format!("let held: Held = ch.bytes().into();\n        {take}"))),
        ("judge.rs", planted(&judge, take, &format!("{take}\n        {take}"))),
        ("batch.rs", planted(&batch, write, &format!("let held = c.bytes().to_owned();\n                {write}"))),
        (
            "batch.rs",
            planted(&batch, write, &format!("self.bytes.extend_from_slice(c.bytes());\n                {write}")),
        ),
        (
            "batch.rs",
            planted(
                &batch,
                write,
                &format!("wire::text::put_bytes(&mut self.held, c.bytes());\n                {write}"),
            ),
        ),
        ("batch.rs", planted(&batch, write, &format!("{write}\n                {write}"))),
    ];
    for (k, (name, text)) in bad.iter().enumerate() {
        assert!(!copy_broken(name, text).is_empty(), "plant {k} in {name} not seen");
    }
    let copy = "self.bytes.extend_from_slice(c.bytes());";
    let fine = [
        planted(&batch, write, &format!("// {copy}\n                {write}")),
        planted(&batch, write, &format!("let why = \"{copy}\";\n                {write}")),
        format!("{batch}\n#[cfg(test)]\nmod tests {{\n    fn f(b: &mut Vec<u8>) {{\n        b.extend_from_slice(&[1]);\n    }}\n}}\n"),
    ];
    for (k, text) in fine.iter().enumerate() {
        assert!(
            copy_broken("batch.rs", text).is_empty(),
            "fine text {k} reported: {:?}",
            copy_broken("batch.rs", text)
        );
    }
    // A word counted where no site is listed, and a listed site gone.
    assert_eq!(copy_broken("end.rs", "let k = key.to_vec();"), ["end.rs: `to_vec` 1 times, not 0"]);
    assert_eq!(
        copy_broken("batch.rs", ""),
        [
            "batch.rs: `Vec` 0 times, not 2",
            "batch.rs: `vec` 0 times, not 1",
            "batch.rs: `put` 0 times, not 1",
            "batch.rs: `put_change_record` 0 times, not 2",
            "batch.rs: `put_set_record` 0 times, not 2",
            "batch.rs: `put_change_record_ending` 0 times, not 2",
            "batch.rs: `put_set_record_ending` 0 times, not 2",
            "batch.rs: `put_expiry_record` 0 times, not 2",
            "batch.rs: `put_outcome_record` 0 times, not 2",
            "batch.rs: `put_mark_record` 0 times, not 2",
            "batch.rs: `put_u32` 0 times, not 2",
        ]
    );
}

/// The files the leader's apply from tail rows runs through (CP4): the
/// door that hands the entry on, the apply, the tail rows it reads, the
/// fold, and the tables and buffers it writes, the key index and the
/// window among them.
/// The judge's files hash each ask's key by design, and the apply reaches
/// none of them.
const APPLY_FILES: [&str; 13] = [
    "group.rs",
    "apply.rs",
    "tail.rs",
    "fold.rs",
    "streams.rs",
    "overlay.rs",
    "index.rs",
    "place.rs",
    "big.rs",
    "chunks.rs",
    "seq.rs",
    "time.rs",
    "window.rs",
];

/// Words that hash a key or read a record: the kernel's key hash and the
/// SipHash-1-3 under it, the stream table's hash of a stream and a slot
/// under the same key, `wire`'s FNV-1a, the slot's hash, `wire`'s two batch readers
/// and the walk of a read batch's records, and its reader of records,
/// changes and steps. A word counts where it is called (`read(`, or
/// `read::<` with its types named), where a function is made under it
/// (`fn read`), where a `use` brings it in, and where a path names it as
/// its last step (`Room::read`, `crate::index::hash`), so a function
/// taken as a value under another name counts too. In a file whose `use`
/// brings a word in, the word counts wherever it stands but after a `.`,
/// so `let rd = read;` counts. Elsewhere a field, a variable or a type of
/// the same name does not, since `open`, `read` and `slot` are also the
/// tail's and the tables' own names. `Reader` counts wherever it stands:
/// it is called through `Reader::new`.
const HASH_READ_WORDS: [&str; 10] =
    ["hash", "sip13", "stream_hash", "fnv1a64", "slot_of", "slot", "read", "open", "records", "Reader"];

/// Each hash or read word the apply's files name: the file, the word, how
/// many times, and why none is a hash or a read on the leader's apply from
/// its tail rows. A word named more or fewer times than this, or one not
/// listed, turns the scan red, so a new hash or read is seen, and is given
/// its reason here or taken out (CP4). The counters inside the key index's
/// hash and the apply's read see a hash or a read made through them; this
/// scan sees one made around them, with `wire`'s own functions or the
/// index's free hash.
const HASH_READ_SITES: [(&str, &str, usize, &str); 12] = [
    (
        "apply.rs",
        "read",
        4,
        "`wire`'s batch read, brought in and called once, inside `Room::read`, which counts each record it reads; `Room::read` made, and called once, by the apply from bytes",
    ),
    (
        "apply.rs",
        "open",
        4,
        "`wire`'s batch open, brought in and called once, inside `Room::open`; `Room::open` made, and called once, by the apply from bytes of a batch the link's read read strictly and marked (`Input::Opened`): it runs no checksum and reads no record, and the records it then walks are counted as `records` is",
    ),
    (
        "apply.rs",
        "records",
        2,
        "the apply from bytes walks its read batch's records twice: their keys hashed first, then applied; a run's later records (spec/SURFACE.md 5.14) are read for its one pass from a copy of the second walk, which then goes on past them, so each is still read twice, but for the run's second, read once more to know a run starts, and, on a row that is not an object, each, read once more to be folded alone",
    ),
    ("apply.rs", "hash", 2, "the key index's counted hash, by the apply from bytes; and the overlay's kept hash, which moves a key's index entry with no new hash"),
    ("apply.rs", "slot", 1, "the slot from the partition's step, by the apply from bytes; the tail row carries it for the apply from tail rows"),
    ("apply.rs", "slot_of", 1, "`record-key.1`'s off form, by the apply from bytes"),
    (
        "apply.rs",
        "Reader",
        4,
        "brought in, and the field path read over its tail row's span, once, for the fold: the one read the apply from tail rows makes, of a path, not a record; and the same read in `path_of`, of a run's later rows' paths (spec/SURFACE.md 5.14), each once as the run's one pass takes its set, or, on a row that is not an object, as each is folded alone; and since slice 4's ttl, a whole-row set's end read as one number right after its value's span, only for a tail row that has one (`Kind::Ending`): a number, not a record",
    ),
    ("overlay.rs", "hash", 1, "the hash the judge kept for an overlay key, given back, not made"),
    (
        "index.rs",
        "hash",
        3,
        "the free hash made, for the tests and the bench; and `Index::hash` made, which counts each hash and then calls the free one: the one hash of a key the kernel's code makes, called by the judge and the apply from bytes",
    ),
    (
        "index.rs",
        "sip13",
        4,
        "SipHash-1-3 made, and called once inside the free hash; and twice inside `Key::group`, which Node calls once for each group it makes, never the apply",
    ),
    (
        "index.rs",
        "stream_hash",
        1,
        "made: the stream table's keyed start, SipHash-1-3 of a stream's id and a slot, which hashes no key; called only by `streams.rs`",
    ),
    (
        "streams.rs",
        "stream_hash",
        2,
        "brought in, and called once inside `start`, which the stream table's find and its growth call: the judge's find, a follower's apply from bytes, and a gain's and a drop's fold; the apply from tail rows holds each record's stream number and finds no stream (CP3)",
    ),
];

/// How many times each hash or read word is called, made, brought in by
/// a `use` or named by a path, in a file's shipped code, and in a file
/// whose `use` brings it in, named anywhere but after a `.`; with strings
/// and comments blanked.
fn hash_read_words(text: &str) -> Result<Vec<(&'static str, usize)>, usize> {
    let lines = lex(text)?;
    // Each hash or read word, with the code before it and after it on its
    // line, and whether it stands in a `use`.
    let mut found: Vec<(&'static str, &str, &str, bool)> = Vec::new();
    let mut in_use = false;
    for (_, _, bare) in shipped(&lines) {
        let head = bare.trim_start();
        let head = head.strip_prefix("pub(crate) ").or_else(|| head.strip_prefix("pub ")).unwrap_or(head);
        in_use = in_use || head.starts_with("use ");
        for (start, name) in names(bare) {
            if let Some(&w) = HASH_READ_WORDS.iter().find(|w| **w == name) {
                let end = start + name.len();
                found.push((w, bare[..start].trim_end(), bare[end..].trim_start(), in_use));
            }
        }
        if bare.contains(';') {
            in_use = false;
        }
    }
    // A step on the way to a path's last name: a module, not what it holds.
    let step = |after: &str| after.starts_with("::") && !after.starts_with("::<");
    let brought: Vec<&str> = found.iter().filter(|f| f.3 && !step(f.2)).map(|f| f.0).collect();
    let mut seen: Vec<(&'static str, usize)> = Vec::new();
    for &(w, before, after, used) in &found {
        let called = after.starts_with('(') || after.starts_with("::<");
        let made = before.strip_suffix("fn").is_some_and(|b| !b.ends_with(is_ident));
        let path = before.ends_with("::") && !step(after);
        let named = brought.contains(&w) && !before.ends_with('.');
        if !(called || made || path || (used && !step(after)) || named || w == "Reader") {
            continue;
        }
        match seen.iter_mut().find(|(x, _)| *x == w) {
            Some((_, n)) => *n += 1,
            None => seen.push((w, 1)),
        }
    }
    Ok(seen)
}

/// Where a file of the apply names a hash or read word other than
/// `HASH_READ_SITES` says, as `file: word`, with how many times and how
/// many it should.
fn hash_read_broken(name: &str, text: &str) -> Vec<String> {
    let seen = match hash_read_words(text) {
        Ok(seen) => seen,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let sites: Vec<(&str, usize)> = HASH_READ_SITES.iter().filter(|s| s.0 == name).map(|s| (s.1, s.2)).collect();
    let mut out = Vec::new();
    for &(word, n) in &seen {
        let want = sites.iter().find(|(w, _)| *w == word).map_or(0, |s| s.1);
        if n != want {
            out.push(format!("{name}: `{word}` {n} times, not {want}"));
        }
    }
    for &(word, want) in &sites {
        if !seen.iter().any(|(w, _)| *w == word) {
            out.push(format!("{name}: `{word}` 0 times, not {want}"));
        }
    }
    out
}

/// The CP4 scan over every file of the apply, as the source holds it, but
/// for one file whose text `plant` gives in place of its own.
fn apply_broken(plant: Option<(&str, &str)>) -> Vec<String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut broken = Vec::new();
    for name in APPLY_FILES {
        let text = match plant {
            Some((file, text)) if file == name => text.to_string(),
            _ => fs::read_to_string(src.join(name)).unwrap(),
        };
        broken.extend(hash_read_broken(name, &text));
    }
    broken
}

#[test]
fn the_apply_hashes_and_reads_only_where_named() {
    let broken = apply_broken(None);
    assert!(
        broken.is_empty(),
        "the apply names a hash or a read HASH_READ_SITES does not give a reason for (CP4):\n{}",
        broken.join("\n")
    );
    for (file, word, _, why) in HASH_READ_SITES {
        assert!(APPLY_FILES.contains(&file) && !why.is_empty(), "{file}: `{word}` is no file of the apply");
        assert!(HASH_READ_WORDS.contains(&word), "{file}: `{word}` is no hash or read word");
    }
}

#[test]
fn the_hash_and_read_scan_can_fail() {
    // A hash or a read planted in the leader's apply from tail rows with
    // `wire`'s or the index's own functions passes the counters, which sit
    // inside the kernel's counted hash and read. So does one made in a file
    // the apply runs through, as a new function of the key index that
    // calls its free hash, and one taken as a value under another name.
    // The scan, run over the apply's files with one of them planted, must
    // see each; the same text in a comment, a string or a unit test module,
    // it must not.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |name: &str| fs::read_to_string(src.join(name)).unwrap();
    let planted = |text: &str, from: &str, to: &str| {
        assert!(text.contains(from), "the plant's anchor is gone: {from}");
        text.replacen(from, to, 1)
    };
    let (apply, tail, index) = (read("apply.rs"), read("tail.rs"), read("index.rs"));
    let at = "let value = (ty == Type::Update).then(|| span(e, r.value));";
    let plant = |code: &str| planted(&apply, at, &format!("{code}\n            {at}"));
    let made = "impl Index {\n";
    let bad = [
        ("apply.rs", plant("core::hint::black_box(crate::index::hash(span(e, r.value)));")),
        (
            "apply.rs",
            plant("if let Ok(b) = read(e.data, &mut room.keys) { for rec in b.records() { core::hint::black_box(&rec.body); } }"),
        ),
        ("apply.rs", plant("core::hint::black_box(wire::slot::fnv1a64(span(e, r.value)));")),
        ("apply.rs", plant("core::hint::black_box(wire::slot::slot_of(span(e, r.path), 1));")),
        ("apply.rs", plant("core::hint::black_box(wire::batch::open(e.data, checked));")),
        ("apply.rs", plant("core::hint::black_box(Reader::new(e.data).record(&mut room.keys));")),
        ("apply.rs", plant("let whole = path.slot(1);")),
        ("apply.rs", planted(&apply, "use wire::num::ix;", "use wire::num::ix;\nuse wire::batch::read as whole;")),
        ("tail.rs", planted(&tail, "let (mut read, mut kept) = (0, 0);", "let (mut read, mut kept) = (wire::batch::read(e, k).is_ok(), 0);")),
        // A function taken as a value, then called under another name.
        ("apply.rs", plant("let rd = read;\n            core::hint::black_box(rd(e.data, &mut room.keys).is_ok());")),
        ("apply.rs", plant("let h = crate::index::hash;\n            core::hint::black_box(h(span(e, r.value)));")),
        ("apply.rs", plant("let h = Index::hash;\n            core::hint::black_box(h(index, span(e, r.value)));")),
        // A new function of the key index that hashes with no count, which
        // the apply could call by a name no list holds.
        (
            "index.rs",
            planted(&index, made, &format!("{made}    pub(crate) fn rehash(&self, key: &[u8]) -> u32 {{\n        hash(key)\n    }}\n\n")),
        ),
        ("index.rs", planted(&index, made, &format!("{made}    pub(crate) fn mix(key: &[u8]) -> u64 {{\n        fnv1a64(key)\n    }}\n\n"))),
        ("index.rs", planted(&index, made, &format!("{made}    pub(crate) fn mix(&self, key: &[u8]) -> u64 {{\n        sip13(self.key.k, key)\n    }}\n\n"))),
    ];
    for (k, (name, text)) in bad.iter().enumerate() {
        assert!(!apply_broken(Some((name, text))).is_empty(), "plant {k} in {name} not seen");
    }
    let call = "core::hint::black_box(crate::index::hash(span(e, r.value)));";
    let fine = [
        plant(&format!("// {call}")),
        plant(&format!("let why = \"{call}\";")),
        format!("{apply}\n#[cfg(test)]\nmod more {{\n    fn f(e: &[u8]) -> u32 {{\n        crate::index::hash(e)\n    }}\n}}\n"),
        // A field or a variable of a word's name, where no `use` brings in
        // a function of that name.
        plant("let slot = r.slot;\n            core::hint::black_box(slot);"),
    ];
    for (k, text) in fine.iter().enumerate() {
        assert!(
            apply_broken(Some(("apply.rs", text))).is_empty(),
            "fine text {k} reported: {:?}",
            apply_broken(Some(("apply.rs", text)))
        );
    }
    // The tail's own names are no reads: its count of rests read, its
    // open batch number.
    assert!(hash_read_broken("tail.rs", &tail).is_empty());
    // A word counted where no site is listed, and a listed site gone.
    assert_eq!(hash_read_broken("fold.rs", "let h = crate::index::hash(key);"), ["fold.rs: `hash` 1 times, not 0"]);
    assert_eq!(hash_read_broken("overlay.rs", ""), ["overlay.rs: `hash` 0 times, not 1"]);
}

/// The stream table's fields that hold its streams and their spills (PK7,
/// DESIGN 5.5). Both are private to `streams.rs`, so outside that file a
/// stream's layers, their kept answers and their spills are reached only
/// through a function of the file that names one of them.
const STREAM_FIELDS: [&str; 2] = ["list", "spills"];

/// Each function of `streams.rs` that counts the streams it hands out
/// (PK7): the type its `impl` is for, its name, and what it counts, as
/// its call of `hand` is written: one stream for a way to one stream,
/// every stream for a walk. A function that counts must be here, with this
/// count, and `streams.rs`'s unit test
/// `each_way_to_a_layer_counts_the_streams_it_hands_out` must call it, so
/// each way is listed, counted and run.
const STREAM_WAYS: [(&str, &str, &str); 12] = [
    ("Streams", "get", "1"),
    ("Streams", "layers", "1"),
    ("Streams", "stream_of", "1"),
    ("Streams", "note", "1"),
    ("Streams", "kept", "1"),
    ("Streams", "settle", "1"),
    ("Streams", "reset_end", "1"),
    ("Streams", "each", "1"),
    ("Streams", "mark", "1"),
    ("Streams", "all", "self.every()"),
    ("Streams", "reset_ends", "self.every()"),
    ("Streams", "marks_of", "self.every()"),
];

/// Each function of `streams.rs` that names a field of `STREAM_FIELDS`
/// and counts nothing, with why it hands out no stream's layers. Any other
/// such function turns the scan red, so a new way to a stream's layers
/// that counts nothing is seen, as `each` was not until the review of step
/// B9a's cuts, and a `layer_of` planted at the check of that review's
/// fixes was not either.
const STREAM_UNCOUNTED: [(&str, &str, &str); 9] = [
    ("SpillOf", "get", "a layer's spill, reached only through a `SpillOf`, which only a counted way makes"),
    ("SpillAt", "get", "a layer's spill, reached only through a `SpillAt`, which only a counted way makes"),
    ("Streams", "room", "the tally's own measure of room (CP1), built only with it: the room the spills hold, not their answers"),
    ("Streams", "new", "the empty table"),
    ("Streams", "every", "how many streams the table holds, the count of a walk"),
    (
        "Streams",
        "find",
        "its probe reads streams' names, not their layers, and counts as a find (CP3); a new stream's layers are made empty",
    ),
    ("Streams", "grow", "puts each stream's name in the doubled index again, called only by `find`"),
    (
        "Streams",
        "id_of",
        "`find`'s probe, read only: it reads streams' names, not their layers, and makes no stream; a cut's `keep` calls it",
    ),
    ("Streams", "count", "how many streams the table holds, no layer"),
];

/// Where the brackets that open at the `<` that starts `text` close, any
/// kind counted: the byte after the closing one, or the text's end.
fn after_angles(text: &str) -> usize {
    let mut depth = 0u32;
    for (k, c) in text.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return k + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// Each function with a body in `text`, bare code, as (the type of the
/// `impl` it stands in, or "" for one in none; its name; its body, from
/// its `{` to the brace that closes it). An `impl` counts as a block only
/// where an item starts, so an `impl Trait` in a return type is none; its
/// type is the one after `for`, or else the first name after its own
/// generics. A `fn` with a bracket right after it is a pointer type.
fn functions(text: &str) -> Vec<(&str, &str, &str)> {
    let words = names(text);
    let mut impls: Vec<(&str, usize, usize)> = Vec::new();
    for &(at, word) in &words {
        let item = matches!(text[..at].trim_end().chars().next_back(), None | Some('}' | ';' | ']' | '{'));
        if word != "impl" || !item {
            continue;
        }
        let Some(open) = text[at..].find('{').map(|i| at + i) else { continue };
        let head = &text[at + "impl".len()..open];
        let head = match names(head).iter().rev().find(|&&(_, w)| w == "for") {
            Some(&(i, _)) => &head[i + "for".len()..],
            None => head,
        };
        let head = head.trim_start();
        let head = if head.starts_with('<') { &head[after_angles(head)..] } else { head };
        let ty = names(head).first().map_or("", |&(_, w)| w);
        impls.push((ty, open, open + span(text, open).len()));
    }
    let mut out = Vec::new();
    for (k, &(at, word)) in words.iter().enumerate() {
        let Some(&(name_at, name)) = words.get(k + 1) else { continue };
        if word != "fn" || !text[at + "fn".len()..name_at].trim().is_empty() {
            continue;
        }
        // The body opens at the first `{` outside a bracket, unless a `;`
        // ends a declaration with none first.
        let mut depth = 0u32;
        let mut open = None;
        for (i, c) in text[name_at..].char_indices() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                '{' | ';' if depth == 0 => {
                    open = (c == '{').then_some(name_at + i);
                    break;
                }
                _ => {}
            }
        }
        let Some(open) = open else { continue };
        let ty =
            impls.iter().filter(|&&(_, s, e)| s < at && at < e).max_by_key(|&&(_, s, _)| s).map_or("", |&(t, _, _)| t);
        out.push((ty, name, span(text, open)));
    }
    out
}

/// What each call of `hand` in a function's body counts, as written, with
/// no blanks.
fn hands(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, word) in names(body) {
        let rest = &body[at + word.len()..];
        let open = at + word.len() + (rest.len() - rest.trim_start().len());
        if word == "hand" && body[open..].starts_with('(') {
            let call = span(body, open);
            out.push(call[1..call.len() - 1].split_whitespace().collect());
        }
    }
    out
}

/// Where `streams.rs` hands out a stream's layers, their kept answers or a
/// spill with no count, or with a count `STREAM_WAYS` does not give, and
/// each way its unit test of PK7's count does not call (PK7). Read in the
/// file's shipped code, with strings and comments blanked; the unit test
/// in the whole file.
fn stream_ways_broken(text: &str) -> Vec<String> {
    let lines = match lex(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("streams.rs:{n}: a string or a comment that never closes")],
    };
    let joined = Joined::new(&shipped(&lines));
    let mut out = Vec::new();
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for (ty, name, body) in functions(&joined.text) {
        let counted = hands(body);
        let reaches = names(body).iter().any(|(_, w)| STREAM_FIELDS.contains(w));
        let way = STREAM_WAYS.iter().find(|w| (w.0, w.1) == (ty, name));
        let uncounted = STREAM_UNCOUNTED.iter().any(|u| (u.0, u.1) == (ty, name));
        match way {
            Some(&(_, _, n)) if counted != [n] => {
                out.push(format!("streams.rs: `{ty}::{name}` counts {counted:?}, not [{n:?}] as STREAM_WAYS lists"));
            }
            Some(_) => {}
            None if !counted.is_empty() => {
                out.push(format!("streams.rs: `{ty}::{name}` counts {counted:?}, and STREAM_WAYS does not list it"));
            }
            None if reaches && !uncounted => out.push(format!(
                "streams.rs: `{ty}::{name}` reaches the streams or their spills and counts nothing, with no reason in STREAM_UNCOUNTED"
            )),
            None => {}
        }
        if way.is_some() || (reaches && uncounted && counted.is_empty()) {
            seen.push((ty, name));
        }
    }
    for (ty, name) in STREAM_WAYS.iter().map(|w| (w.0, w.1)).chain(STREAM_UNCOUNTED.iter().map(|u| (u.0, u.1))) {
        if !seen.contains(&(ty, name)) {
            out.push(format!("streams.rs: `{ty}::{name}` is listed, but no such function reaches the streams"));
        }
    }
    // The unit test that counts each way calls each, as `.name(` or
    // `Streams::name`.
    let all: Vec<(usize, &str, &str)> =
        lines.iter().enumerate().map(|(i, (code, bare))| (i + 1, code.as_str(), bare.as_str())).collect();
    let whole = Joined::new(&all);
    let test = "each_way_to_a_layer_counts_the_streams_it_hands_out";
    match functions(&whole.text).into_iter().find(|f| f.1 == test) {
        None => out.push(format!("streams.rs: the unit test `{test}` is gone")),
        Some((_, _, body)) => {
            let called = names(body);
            for (_, name, _) in STREAM_WAYS {
                if !called.iter().any(|&(at, w)| w == name && (body[..at].ends_with('.') || body[..at].ends_with("::")))
                {
                    out.push(format!("streams.rs: `{test}` does not call `{name}`"));
                }
            }
        }
    }
    out
}

#[test]
fn every_way_to_a_streams_layers_counts_it() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let broken = stream_ways_broken(&fs::read_to_string(src.join("streams.rs")).unwrap());
    assert!(
        broken.is_empty(),
        "the stream table hands out a stream with no count STREAM_WAYS lists or reason STREAM_UNCOUNTED gives (PK7):\n{}",
        broken.join("\n")
    );
    for (ty, name, why) in STREAM_UNCOUNTED {
        assert!(!why.is_empty(), "`{ty}::{name}` has no reason");
    }
}

#[test]
fn the_stream_ways_scan_can_fail() {
    // A way to a stream's layers that counts nothing passes PK7's tests
    // when no test calls it: `each` did until the review of step B9a's
    // cuts, and a `layer_of`, planted at the check of that review's fixes
    // and walked at the loss, passed PK7's test and the unit test that
    // takes each listed way. The scan must see each plant; the same text
    // in a comment, a string or a unit test module, it must not.
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/streams.rs")).unwrap();
    let planted = |from: &str, to: &str| {
        assert!(text.contains(from), "the plant's anchor is gone: {from}");
        text.replacen(from, to, 1)
    };
    let walk = "    /// Every stream, in the order they were made.\n";
    let free = "/// Whether a kept answer's record has committed";
    let layer_of = "pub(crate) fn layer_of(&self, id: u32, side: Side) -> &Layer {\n        let s = &self.list[ix(id)];\n        \
                    match side {\n            Side::End => &s.end,\n            Side::Applied => &s.applied,\n        }\n    }";
    let each = "        self.hand(1);\n        let (s, spill) = (&self.list[ix(id)], SpillAt { spills: &self.spills, id, side });\n        let l = ";
    let bad = [
        // `each` as it stood before the review of B9a's cuts.
        planted(each, &each.replacen("        self.hand(1);\n", "", 1)),
        // The check's plant.
        planted(walk, &format!("    {layer_of}\n\n{walk}")),
        // A free function, a spill handed out, and a way with no count.
        planted(free, &format!("pub(crate) fn first(s: &Streams) -> Option<&Stream> {{\n    s.list.first()\n}}\n\n{free}")),
        planted(
            walk,
            &format!("    pub(crate) fn spill(&self, id: u32) -> SpillAt<'_> {{\n        SpillAt {{ spills: &self.spills, id, side: Side::End }}\n    }}\n\n{walk}"),
        ),
        planted("        self.hand(self.every());\n        for (s, spill)", "        for (s, spill)"),
        // A walk counted as one stream, and a new way counted but not listed.
        planted("        self.hand(self.every());\n        &self.list", "        self.hand(1);\n        &self.list"),
        planted(
            walk,
            &format!("    pub(crate) fn applied_mark(&self, id: u32) -> u64 {{\n        self.hand(1);\n        self.list[ix(id)].applied.mark\n    }}\n\n{walk}"),
        ),
        // The unit test no longer calls a way.
        planted("            (\"mark\", |s| assert_eq!(s.mark(2), 0), 1),\n", ""),
    ];
    for (k, text) in bad.iter().enumerate() {
        assert!(!stream_ways_broken(text).is_empty(), "plant {k} not seen");
    }
    let fine = [
        planted(walk, &format!("    /* {layer_of} */\n\n{walk}")),
        planted(walk, &format!("    const WHY: &str = \"{}\";\n\n{walk}", layer_of.replace('"', "\\\""))),
        format!("{text}\n#[cfg(test)]\nmod more {{\n    use super::*;\n\n    fn first(s: &Streams) -> &Layer {{\n        &s.list[0].end\n    }}\n}}\n"),
        // A function pointer type is no function. (An `impl` in a return
        // type, which is no block, the file holds already, in `each`.)
        planted(free, &format!("type Walk = fn(&Streams) -> u64;\n\n{free}")),
    ];
    for (k, text) in fine.iter().enumerate() {
        assert!(stream_ways_broken(text).is_empty(), "fine text {k} reported: {:?}", stream_ways_broken(text));
    }
    assert_eq!(
        stream_ways_broken(&planted(each, &each.replacen("        self.hand(1);\n", "", 1))),
        ["streams.rs: `Streams::each` counts [], not [\"1\"] as STREAM_WAYS lists"]
    );
    assert_eq!(
        stream_ways_broken(&planted(walk, &format!("    {layer_of}\n\n{walk}"))),
        [
            "streams.rs: `Streams::layer_of` reaches the streams or their spills and counts nothing, with no reason in STREAM_UNCOUNTED"
        ]
    );
}

/// Where a test file makes a group itself, as `file:line`: `Group::new`,
/// with any blanks around the `::`, or `Group` brought in under another
/// name, which could hide one. A kernel test makes its groups through
/// `tests/common`'s `group`, which switches every rule on first, so a
/// stray `RULE_OFF` in the shell cannot turn it red. The code is read
/// as tokens, with strings and comments blanked.
fn group_made(name: &str, text: &str) -> Vec<String> {
    let lines = match lex(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let mut tokens: Vec<(usize, String)> = Vec::new();
    for (i, (_, bare)) in lines.iter().enumerate() {
        let cs: Vec<char> = bare.chars().collect();
        let mut k = 0;
        while k < cs.len() {
            let len = if is_ident(cs[k]) {
                cs[k..].iter().take_while(|&&c| is_ident(c)).count()
            } else if cs[k] == ':' && cs.get(k + 1) == Some(&':') {
                2
            } else {
                1
            };
            if !cs[k].is_whitespace() {
                tokens.push((i + 1, cs[k..k + len].iter().collect()));
            }
            k += len;
        }
    }
    let at = |k: usize| tokens.get(k).map_or("", |(_, t)| t.as_str());
    let mut out = Vec::new();
    for (k, (n, token)) in tokens.iter().enumerate() {
        if token == "Group" && ((at(k + 1) == "::" && at(k + 2) == "new") || at(k + 1) == "as") {
            out.push(format!("{name}:{n}"));
        }
    }
    out
}

#[test]
fn every_test_file_makes_its_groups_through_common() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("tests"), "", &mut files);
    assert!(files.iter().any(|(name, _)| name == "common/mod.rs"), "found no tests/common/mod.rs");
    let mut made = Vec::new();
    for (name, path) in files.iter().filter(|(name, _)| name != "common/mod.rs") {
        made.extend(group_made(name, &fs::read_to_string(path).unwrap()));
    }
    assert!(made.is_empty(), "a test makes a group itself, not through common::group: {}", made.join(", "));
    let common = fs::read_to_string(root.join("tests/common/mod.rs")).unwrap();
    assert!(!group_made("common/mod.rs", &common).is_empty(), "the scan finds no group made in common");
    // Each must be seen, and none of the fine ones.
    let bad = [
        "let g = Group::new(&o);",
        "let g = kernel::Group :: new(&o);",
        "let g = kernel::Group\n    ::new(&o);",
        "use kernel::Group as G;",
        "use kernel::{Chunks, Group as G};",
    ];
    for text in bad {
        assert_eq!(group_made("store.rs", text), ["store.rs:1"], "not seen: {text}");
    }
    let fine = [
        "let g = common::group(&o);",
        "fn fill(g: &mut kernel::Group) {}",
        "let o = GroupOpts::new();",
        "// Group::new",
        "let s = \"Group::new\";",
        "use kernel::{Group, GroupOpts};",
    ];
    for text in fine {
        assert!(group_made("store.rs", text).is_empty(), "seen, but fine: {text}");
    }
}

/// What the manifest breaks. Its tables are `[package]`, `[lib]`,
/// `[features]`, `[dependencies]`, `[dev-dependencies]` and `[lints]`, in
/// that order, with no key before the first: so no build or target
/// dependencies, no `[[bin]]` or other target, and no `lib.path` written above the tables. `[lib]`
/// holds only `doctest = false`, since a `path` there takes the crate's
/// root from any place, where the scan of `src/` never reads it. No build
/// script, which runs on the building machine with `std`. The kernel
/// depends on `wire`, `rule`, `flow` and `raft` only, with no feature of theirs
/// turned on; its features are `switch`, `tally` and, since A2, `overlay`
/// (for timing only, spec/SURFACE.md 5.6), none on by default and none
/// turning on another crate's feature but `switch`; its tests add only
/// `rule`'s runner of plants, which turns no switch on; it takes the
/// workspace's lints.
fn manifest_broken(manifest: &str) -> Vec<String> {
    let lines: Vec<&str> = manifest.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let tables: Vec<&str> = lines.iter().copied().filter(|l| l.starts_with('[')).collect();
    let mut broken = Vec::new();
    if tables != ["[package]", "[lib]", "[features]", "[dependencies]", "[dev-dependencies]", "[lints]"] {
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
    let deps = sorted(table(manifest, "[dependencies]"));
    let want = [
        "flow = { path = \"../flow\" }",
        "raft = { path = \"../raft\" }",
        "rule = { path = \"../rule\" }",
        "wire = { path = \"../wire\" }",
    ];
    if deps != want {
        broken.push(format!("the dependencies are {deps:?}, not wire, rule, flow and raft with no feature of theirs"));
    }
    let dev = table(manifest, "[dev-dependencies]");
    if dev != ["rule = { path = \"../rule\", features = [\"plants\"] }"] {
        broken.push(format!("the tests depend on {dev:?}, not on `rule`'s runner of plants alone"));
    }
    let features = sorted(table(manifest, "[features]"));
    if features != ["overlay = []", "switch = [\"rule/switch\"]", "tally = []"] {
        broken.push(format!(
            "the features are {features:?}, not `overlay`, `switch` and `tally` with none on by default"
        ));
    }
    if table(manifest, "[lints]") != ["workspace = true"] {
        broken.push("it does not take the workspace's lints".to_string());
    }
    broken
}

#[test]
fn kernel_manifest_keeps_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let broken = manifest_broken(&manifest);
    assert!(broken.is_empty(), "the kernel's manifest breaks its rules:\n{}", broken.join("\n"));
    assert!(!root.join("build.rs").exists(), "the kernel crate has a build script");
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
        planted("[lints]\n", "[[bin]]\nname = \"judge\"\npath = \"elsewhere/main.rs\"\n\n[lints]\n"),
        planted("[lints]\n", "[target.'cfg(unix)'.dependencies]\nrule = { path = \"../rule\" }\n\n[lints]\n"),
        planted("[dev-dependencies]\n", "[dev-dependencies]\nsim = { path = \"../sim\" }\n"),
        planted("[\"plants\"]", "[\"plants\", \"switch\"]"),
        planted("[lib]\n", "build = \"build.rs\"\n\n[lib]\n"),
        planted("wire = { path = \"../wire\" }", "wire = { path = \"../wire\", features = [\"x\"] }"),
        planted("flow = { path = \"../flow\" }", "flow = { path = \"../flow\", features = [\"switch\"] }"),
        planted("flow = { path = \"../flow\" }\n", ""),
        planted("raft = { path = \"../raft\" }\n", ""),
        planted("raft = { path = \"../raft\" }", "raft = { path = \"../raft\", features = [\"x\"] }"),
        planted("tally = []", "tally = []\ndefault = [\"switch\"]"),
        planted("overlay = []", "overlay = []\ndefault = [\"overlay\"]"),
        planted("overlay = []", "overlay = [\"rule/switch\"]"),
        planted("[lints]\nworkspace = true", "[lints]\nworkspace = false"),
    ];
    for (k, manifest) in bad.iter().enumerate() {
        assert!(!manifest_broken(manifest).is_empty(), "plant {k} not seen:\n{manifest}");
    }
}

#[test]
fn switched_says_whether_the_switch_is_built_in() {
    // On only in a test build that asks for `switch`, directly or through a
    // crate that turns it on. Whether a build that ships has it off is
    // `tools/kernel-switch.mjs`'s check, not this one's.
    assert_eq!(kernel::SWITCHED, cfg!(feature = "switch"));
}

#[test]
fn tallied_says_whether_the_counters_are_built_in() {
    // The bench against best asserts it false (DESIGN 5.5, CP6), since a
    // count on the hot path would time the counters with the kernel.
    assert_eq!(kernel::TALLIED, cfg!(feature = "tally"));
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
        // CP7: no state outside the group, no lock, no address. The
        // review of step B1 planted the first three, and each passed.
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
        // escapes. The check of step B1's fixes planted the first two.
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
    // What the scan reads of a line: its code with comments blanked, and its
    // bare code with strings and characters blanked as well. A lifetime is
    // not a character.
    let read = |text: &str| lex(text).unwrap().swap_remove(0);
    let (code, bare) = read("let q = ['\"', '\\''];  let s = r#\"a\"b\"#; // c");
    assert_eq!(code, "let q = ['\"', '\\''];  let s = r#\"a\"b\"#;     ");
    assert_eq!(bare, "let q = [' ', '  '];  let s = r#\"   \"#;     ");
    let (_, bare) = read("fn f<'a>(x: &'a u8, s: &str) -> bool { s == \"a\\\"b\" }");
    assert_eq!(bare, "fn f<'a>(x: &'a u8, s: &str) -> bool { s == \"    \" }");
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

/// Words that read a frame, an ask or a Raft verb: since slice 1b's H6
/// the links' file walks the parts a link thread read, or reads parts by
/// `wire`'s one function, and runs no read of its own (`links.8`;
/// spec/SHELL.md 2.2). Since H6's review the scan reads every kernel file,
/// the imports that name a read, and a read through a module imported under
/// another name (2.2).
const LINK_READS: [&str; 4] = ["frame::read", "ask::ask", "raft::read", "wire::again"];

/// The kernel files that run a read `LINK_READS` names, each with its
/// reads and why (spec/SHELL.md 2.2). The list is exact: a new site, or one
/// gone, turns the wall red.
const NAMED_READS: [(&str, &[&str], &str); 7] = [
    ("consensus/mod.rs", &["frame::read", "raft::read"], "the tape's pointer form reads a member's APPEND (SHELL 2.2)"),
    ("consensus/verbs.rs", &["raft::read"], "a member's Raft verb, read through its check: no ask"),
    ("handoff.rs", &["ask::ask"], "an attempt held through a lapse, read again as it came at form 7 (SHELL 2.15)"),
    ("hub.rs", &["ask::ask"], "the router's read of an ASK's id and slot, before any thread steps it (SHELL 2.15)"),
    ("line.rs", &["ask::ask"], "call 1's own asks, handed in by the main thread, not from a link"),
    ("relay.rs", &["ask::ask"], "a kept ask's fields, SHELL 2.2's read"),
    ("route.rs", &["ask::ask"], "a kept ask's fields, SHELL 2.2's read"),
];

/// Whether `bare` names `word` whole: no name character just before it or
/// just after it.
fn names_word(bare: &str, word: &str) -> bool {
    bare.match_indices(word).any(|(i, _)| {
        let before = bare[..i].chars().next_back().is_some_and(is_ident);
        let after = bare[i + word.len()..].chars().next().is_some_and(is_ident);
        !before && !after
    })
}

/// The paths a `use` tree brings in, each with its name here when renamed:
/// `wire::ask::{ask as read, Item}` gives `wire::ask::ask` as `read` and
/// `wire::ask::Item`; `self` names its module. `tree` has no spaces, and
/// `@` stands for ` as `.
fn use_paths(prefix: &str, tree: &str, out: &mut Vec<(String, Option<String>)>) {
    if let Some(open) = tree.find('{') {
        let head = format!("{prefix}{}", &tree[..open]);
        let inner = tree[open + 1..].strip_suffix('}').unwrap_or(&tree[open + 1..]);
        let (mut depth, mut from) = (0u32, 0);
        for (i, c) in inner.char_indices().chain([(inner.len(), ',')]) {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    let item = &inner[from..i];
                    if !item.is_empty() {
                        use_paths(&head, item, out);
                    }
                    from = i + 1;
                }
                _ => {}
            }
        }
        return;
    }
    let (path, alias) = match tree.split_once('@') {
        Some((p, a)) => (p, Some(a.to_string())),
        None => (tree, None),
    };
    let full = format!("{prefix}{path}");
    let full = full.strip_suffix("::self").map_or(full.clone(), str::to_string);
    out.push((full, alias));
}

/// The reads `text`'s shipped lines name, each with its line and its word
/// of `LINK_READS`: a word in the code; an import of a read, renamed or
/// not, or a glob of a module that holds one; and a read through a module
/// of them imported under another name.
fn link_reads(text: &str) -> Result<Vec<(usize, &'static str)>, usize> {
    let lines = lex(text)?;
    let shipped = shipped(&lines);
    let mut found = Vec::new();
    // Each `use` statement, its lines joined, at its first line.
    let mut uses: Vec<(usize, String)> = Vec::new();
    let mut open: Option<(usize, String)> = None;
    for &(at, _, bare) in &shipped {
        let code = bare.trim();
        if open.is_none() {
            let rest = ["use ", "pub use ", "pub(crate) use "].iter().find_map(|p| code.strip_prefix(p));
            if let Some(rest) = rest {
                open = Some((at, String::from(rest)));
            }
        } else if let Some((_, s)) = &mut open {
            s.push(' ');
            s.push_str(code);
        }
        if open.as_ref().is_some_and(|(_, s)| s.contains(';')) {
            uses.extend(open.take());
        }
    }
    // Reads named through a renamed module: (the name used, its word).
    let mut renamed: Vec<(String, &'static str)> = Vec::new();
    for (at, s) in &uses {
        let s = s.split(';').next().unwrap_or("");
        let tree: String = s.split_whitespace().collect::<Vec<_>>().join(" ").replace(" as ", "@").replace(' ', "");
        let mut paths = Vec::new();
        use_paths("", &tree, &mut paths);
        for (path, alias) in paths {
            let word = match path.as_str() {
                "wire::ask::ask" | "wire::ask::*" => Some("ask::ask"),
                "wire::frame::read" | "wire::frame::*" => Some("frame::read"),
                "wire::raft::read" | "wire::raft::*" => Some("raft::read"),
                p if p == "wire::again" || p.starts_with("wire::again::") => Some("wire::again"),
                _ => None,
            };
            if let Some(w) = word {
                found.push((*at, w));
            }
            let module = match path.as_str() {
                "wire::ask" => Some(("ask", "ask", "ask::ask")),
                "wire::frame" => Some(("frame", "read", "frame::read")),
                "wire::raft" => Some(("raft", "read", "raft::read")),
                _ => None,
            };
            if let (Some((own, read, word)), Some(name)) = (module, alias) {
                if name != own {
                    renamed.push((format!("{name}::{read}"), word));
                }
            }
        }
    }
    for &(at, _, bare) in &shipped {
        for word in LINK_READS {
            if names_word(bare, word) {
                found.push((at, word));
            }
        }
        for (name, word) in &renamed {
            if names_word(bare, name) {
                found.push((at, *word));
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

#[test]
fn the_kernel_reads_no_frame_and_no_ask_but_where_named() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, "", &mut files);
    let mut seen: Vec<(String, Vec<&str>)> = Vec::new();
    for (name, path) in files {
        let text = fs::read_to_string(path).unwrap();
        let found = link_reads(&text).unwrap_or_else(|at| panic!("{name}: the scan cannot read line {at}"));
        let mut words: Vec<&str> = found.iter().map(|&(_, w)| w).collect();
        words.sort_unstable();
        words.dedup();
        if !words.is_empty() {
            seen.push((name, words));
        }
    }
    let named: Vec<(String, Vec<&str>)> =
        NAMED_READS.iter().map(|(f, words, _)| ((*f).to_string(), words.to_vec())).collect();
    assert_eq!(seen, named, "the kernel's reads of frames, asks and Raft verbs are not the named ones (links.8)");
}

#[test]
fn the_link_read_scan_can_fail() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(root.join("src/link.rs")).unwrap();
    assert_eq!(link_reads(&text), Ok(vec![]), "src/link.rs reads a frame or an ask itself (links.8)");
    for (plant, word) in [
        ("fn f(b: &[u8]) -> bool {\n    wire::frame::read(b, 9).is_ok()\n}\n", "frame::read"),
        ("fn f(b: &[u8], k: &mut wire::Keys) -> bool {\n    wire::ask::ask(0, b, k).is_ok()\n}\n", "ask::ask"),
        (
            "fn f(b: &[u8], r: &mut alloc::vec::Vec<u8>) -> bool {\n    wire::again::ask(0, b, r).is_ok()\n}\n",
            "wire::again",
        ),
        ("fn f(v: u8, b: &[u8]) -> bool {\n    wire::raft::read(v, 0, b, 9).is_ok()\n}\n", "raft::read"),
        ("use wire::ask::ask;\n", "ask::ask"),
        ("use wire::ask::ask as a_read;\n", "ask::ask"),
        ("use wire::ask::{\n    Item,\n    ask as a_read,\n};\n", "ask::ask"),
        ("use wire::{ask::{AskKind, ask}, Keys};\n", "ask::ask"),
        ("use wire::frame::{CAP, read};\n", "frame::read"),
        ("use wire::raft::*;\n", "raft::read"),
        ("use wire::again;\n", "wire::again"),
        ("use wire::frame as f;\nfn g(b: &[u8]) -> bool {\n    f::read(b, 9).is_ok()\n}\n", "frame::read"),
        (
            "use wire::raft::{self as v, Kind};\nfn g(b: &[u8]) -> bool {\n    v::read(1, 0, b, 9).is_ok()\n}\n",
            "raft::read",
        ),
    ] {
        let planted = format!("{text}\n{plant}");
        let found = link_reads(&planted).unwrap();
        assert!(found.iter().any(|&(_, w)| w == word), "the plant naming {word} was not seen: {plant}\n{found:?}");
    }
    // Names that only start like a read are not one.
    for fine in ["fn f() { wire::frame::read_head(); wire::raft::reader(); }\n", "use wire::ask::{AskKind, asks};\n"] {
        assert_eq!(link_reads(&format!("{text}\n{fine}")), Ok(vec![]), "reported, but fine: {fine}");
    }
    // A unit test module may read frames: it does not ship.
    let tested = format!("{text}\n#[cfg(test)]\nmod tests {{\n    fn f(b: &[u8]) -> bool {{\n        wire::frame::read(b, 9).is_ok()\n    }}\n}}\n");
    assert_eq!(link_reads(&tested), Ok(vec![]));
}
