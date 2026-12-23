//! Rust source read as the compiler reads it, for the tests that hold a
//! crate to its rules: each crate's `tests/rules.rs` says what the crate
//! may not name, and reads its files through here.
//!
//! A comment is left out, but a `//` inside a string starts no comment,
//! and a string, a character or a block comment ends where the compiler
//! ends it, over several lines if it must. An attribute is read whole, from
//! its `[` to the closing bracket, across lines and wherever it stands on
//! its line, and so is a `cfg!`, with any bracket, and a `cfg_attr`'s test.
//!
//! A file's unit test module does not ship: a `mod` under a `#[cfg(test)]`
//! line of its own, from that line to the module's closing brace, with only
//! blank lines, comments and lines that each hold one whole attribute
//! between the two. Every other line ships, even one under `#[cfg(test)]`,
//! and so does every line after the module, so a test-only item never hides
//! the shipped lines below it. The module ends at the brace that closes its
//! own, counted in the code, whatever each line's indent, so a module
//! rustfmt does not lay out (`#[rustfmt::skip]`) hides nothing below it.

use std::fs;
use std::path::{Path, PathBuf};

pub mod heap;
pub mod small;

/// A letter, a digit or `_`: a part of a name.
pub fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// One line of a file: its number from 1, its code with every comment
/// blanked, and its bare code, with what sits inside a string or a
/// character blanked as well. Blanks keep each line's place, but a raw
/// name is read without its `r#`, so `r#std` is `std` and `mod r#helpers;`
/// a module.
#[derive(Clone, Debug)]
pub struct Line {
    pub n: usize,
    pub code: String,
    pub bare: String,
}

/// The lines of a file. A `//` inside a string starts no comment, a
/// `/* */` comment is one, and a string, a raw string or a block comment
/// may run over lines. A `'` opens a character only when one character, or
/// an escape, and a `'` follow it; else it starts a lifetime.
///
/// # Errors
/// The line where a string or a block comment opens and never closes: no
/// scan can read such a file.
pub fn lex(text: &str) -> Result<Vec<Line>, usize> {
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
        In::Code | In::Comment => {
            let line = |(i, (code, bare)): (usize, (String, String))| {
                let (code, bare) = raw_names(&code, &bare);
                Line { n: i + 1, code, bare }
            };
            Ok(out.into_iter().enumerate().map(line).collect())
        }
        _ => Err(opened),
    }
}

/// A line's code and its bare code with each raw name's `r#` taken off
/// both, so that they still agree place for place. A raw string's `r#"` is
/// no name, nor is an `r#` inside a string, and each stays.
fn raw_names(code: &str, bare: &str) -> (String, String) {
    let cs: Vec<char> = bare.chars().collect();
    let mut keep = vec![true; cs.len()];
    let mut i = 0;
    while i < cs.len() {
        let raw = cs[i] == 'r'
            && cs.get(i + 1) == Some(&'#')
            && cs.get(i + 2).is_some_and(|&c| c.is_ascii_alphabetic() || c == '_')
            && (i == 0 || !is_ident(cs[i - 1]));
        if raw {
            keep[i..i + 2].fill(false);
        }
        i += if raw { 2 } else { 1 };
    }
    let kept = |line: &str| line.chars().zip(&keep).filter(|(_, k)| **k).map(|(c, _)| c).collect();
    (kept(code), kept(bare))
}

/// A file's code as one text, line for line: its comments blanked, and its
/// strings and characters kept as they stand.
///
/// # Panics
/// Where a string or a block comment never closes.
#[must_use]
pub fn code_of(text: &str) -> String {
    let lines = lex(text).unwrap_or_else(|n| panic!("line {n}: a string or a comment that never closes"));
    lines.into_iter().map(|l| l.code).collect::<Vec<_>>().join("\n")
}

/// Whether `word` stands alone in `code`, not inside a longer name.
#[must_use]
pub fn has_word(code: &str, word: &str) -> bool {
    !places(code, word).is_empty()
}

/// Where `word` stands alone in `code`, by byte.
#[must_use]
pub fn places(code: &str, word: &str) -> Vec<usize> {
    let alone =
        |&(at, _): &(usize, &str)| !code[..at].ends_with(is_ident) && !code[at + word.len()..].starts_with(is_ident);
    code.match_indices(word).filter(alone).map(|(at, _)| at).collect()
}

/// The lines of a file that ship: every line but those of a unit test
/// module.
///
/// # Errors
/// As [`lex`].
pub fn shipped(text: &str) -> Result<Vec<Line>, usize> {
    let lines = lex(text)?;
    let bare: Vec<&str> = lines.iter().map(|l| l.bare.as_str()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        match test_module_end(&bare, i) {
            Some(end) => i = end + 1,
            None => {
                out.push(lines[i].clone());
                i += 1;
            }
        }
    }
    Ok(out)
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

/// The index of the line after the item that starts on line `at`: past the
/// first line that leaves the brackets as the item found them and closes a
/// body or a statement. A field that is one line ends there; a `where`
/// under a head is still the item's.
///
/// # Panics
/// Where the item never closes.
#[must_use]
pub fn item(lines: &[Line], at: usize) -> usize {
    let mut depth = 0i64;
    for (k, line) in lines.iter().enumerate().skip(at) {
        for c in line.bare.chars() {
            match c {
                '{' | '[' | '(' => depth += 1,
                '}' | ']' | ')' => depth -= 1,
                _ => {}
            }
        }
        let code = line.bare.trim_end();
        if depth <= 0 && (code.ends_with(['}', ';']) || (k == at && code.ends_with(','))) {
            return k + 1;
        }
    }
    panic!("line {}: an item that never closes", lines[at].n)
}

/// Every `.rs` file under `dir`, in a fixed order, as (its path from there
/// after `from`, its path).
pub fn sources(dir: &Path, from: &str, out: &mut Vec<(String, PathBuf)>) {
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
pub const TARGET: [&str; 10] = [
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
#[derive(Debug)]
pub struct Joined {
    pub text: String,
    numbers: Vec<usize>,
}

impl Joined {
    #[must_use]
    pub fn new(lines: &[Line]) -> Self {
        let text = lines.iter().map(|l| l.bare.as_str()).collect::<Vec<_>>().join("\n");
        Joined { text, numbers: lines.iter().map(|l| l.n).collect() }
    }

    /// The line number in the file of the text's byte `at`.
    #[must_use]
    pub fn line(&self, at: usize) -> usize {
        self.numbers[self.text[..at].matches('\n').count()]
    }
}

/// Each name in `text`, with the byte where it starts: a run of letters,
/// digits and `_` that does not start with a digit.
pub fn names(text: &str) -> Vec<(usize, &str)> {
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
pub fn span(text: &str, open: usize) -> &str {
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
pub fn attributes(joined: &Joined) -> Vec<(usize, &str)> {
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
pub fn cfg_breaks(joined: &Joined) -> Vec<(usize, &str)> {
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
pub fn literals(bare: &str) -> Vec<String> {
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

/// `body` as the one line of a unit test module.
pub fn test_module(body: &str) -> String {
    format!("#[cfg(test)]\nmod tests {{\n    {body}\n}}\n")
}

/// The lines of one table of the manifest, without blank lines and comments.
pub fn table<'a>(manifest: &'a str, header: &str) -> Vec<&'a str> {
    manifest
        .lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_as_the_compiler_reads_it() {
        // What the scan reads of a line: its code with comments blanked, and its
        // bare code with strings and characters blanked as well. A lifetime is
        // not a character.
        let read = |text: &str| lex(text).unwrap().swap_remove(0);
        let Line { code, bare, .. } = read("let q = ['\"', '\\''];  let s = r#\"a\"b\"#; // c");
        assert_eq!(code, "let q = ['\"', '\\''];  let s = r#\"a\"b\"#;     ");
        assert_eq!(bare, "let q = [' ', '  '];  let s = r#\"   \"#;     ");
        let Line { bare, .. } = read("fn f<'a>(x: &'a u8, s: &str) -> bool { s == \"a\\\"b\" }");
        assert_eq!(bare, "fn f<'a>(x: &'a u8, s: &str) -> bool { s == \"    \" }");
        let Line { code, .. } = read("mod r#helpers; let s = r#\"r#a\"#;");
        assert_eq!(code, "mod helpers; let s = r#\"r#a\"#;");
        assert_eq!(lex("a\n/* b").unwrap_err(), 2);
    }

    #[test]
    fn an_item_ends_where_its_body_or_its_statement_does() {
        let ends = |text: &str| item(&lex(text).unwrap(), 0);
        assert_eq!(ends("use a::b;\nuse c;\n"), 1);
        assert_eq!(ends("fn a() -> u8 { 1 }\nfn b() {}\n"), 1);
        assert_eq!(ends("a: Vec<u8>,\nb: u8,\n}\n"), 1);
        assert_eq!(ends("const A: &[u8] = &[\n    1, // }\n];\nfn b() {}\n"), 3);
        assert_eq!(ends("fn a<T>(\n    t: T,\n) -> char\nwhere\n    T: Copy,\n{\n    '}'\n}\nfn b() {}\n"), 8);
    }
}
