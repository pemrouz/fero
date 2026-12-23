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
//! The scan reads a file as the compiler does. A comment is left out, but a
//! `//` inside a string starts no comment, and a string, a character or a
//! block comment ends where the compiler ends it, over several lines if it
//! must; a file with a string or a block comment that never closes cannot
//! be read, and is reported. An attribute is read whole, from its `[` to the
//! closing bracket, across lines and wherever it stands on its line, and so
//! is a `cfg!`, with any bracket, and a `cfg_attr`'s test. `path` is banned
//! only in an attribute, and not inside a string, so a field named `path`
//! stays fine; `unix`, `windows` and `panic` are banned only in a `cfg`.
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
    let mut banned = vec!["HashMap", "HashSet", "f32", "f64", "unsafe", "std"];
    banned.extend(["env", "option_env", "include", "include_bytes", "include_str"]);
    banned.extend(TARGET);
    if name != "num.rs" {
        banned.extend(["usize", "isize"]);
    }
    let mut broken: Vec<(usize, String)> = Vec::new();
    for &(n, code, bare) in &lines {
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

/// What the manifest breaks. Its tables are `[package]`, `[lib]`,
/// `[dependencies]` and `[lints]`, in that order, with no key before the
/// first: so no dev, build or target dependencies, no `[[bin]]` or other
/// target, and no `lib.path` written above the tables. `[lib]` holds only
/// `doctest = false`, since a `path` there takes the crate's root from any
/// place, where the scan of `src/` never reads it. No build script, which
/// runs on the building machine with `std`. No dependency, and the
/// workspace's lints.
fn manifest_broken(manifest: &str) -> Vec<String> {
    let lines: Vec<&str> = manifest.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let tables: Vec<&str> = lines.iter().copied().filter(|l| l.starts_with('[')).collect();
    let mut broken = Vec::new();
    if tables != ["[package]", "[lib]", "[dependencies]", "[lints]"] {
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
