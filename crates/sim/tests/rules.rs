//! The rules the sim crate keeps, checked by reading its source.
//!
//! - no hashed containers (their order can change between runs);
//! - no machine-sized integers and no floats: the only file that may name
//!   `usize` is `num.rs`, the bridge to slice positions;
//! - no `unsafe`, no `std`;
//! - no file takes code or bytes from a file the scans never read: no
//!   `#[path = ...]`, alone or in a `cfg_attr`, no `include!`,
//!   `include_str!` or `include_bytes!`, and no module declared with no body
//!   (`mod name;`) but in `lib.rs`, the crate's root. So the scans read every
//!   file the crate builds, from `src/` down, and the plain model (the wall
//!   below) cannot run another file's code, `wire`'s included, under its own
//!   name;
//! - no file names the `wire` or `kernel` crate but the two that drive the
//!   kernel, `lead_kernel.rs` and `kernel_events.rs` (the kernel's design,
//!   1.1): not in a path, an `extern crate` or anywhere in a `use`, a group
//!   included (`use {core::cmp::max, wire as w};`), and
//!   no macro crosses modules unnamed (`#[macro_use]`, `#[macro_export]`);
//! - no file writes a macro (`macro_rules!`): a macro builds code from its
//!   input where a scan of words cannot see it (a `#[path]`, a module with
//!   no body, a public `use`), and one written in `lib.rs` reaches every
//!   module after it with no module named. A raw name (`r#helpers`) is read
//!   as the name it is;
//! - the manifest holds `[package]`, `[lib]` with only `doctest = false`,
//!   `[features]`, the dependencies `raft`, `kernel` (with its `switch` and
//!   `tally` features), `wire` and `rule` (with its `switch`), and the
//!   workspace's lints, and nothing else: no dev-dependency, no build or
//!   target dependency, no crate renamed, no build script, and no other
//!   crate root than `src/lib.rs`, so the scans read what the crate builds.
//!
//! The WASM build is 32-bit and the native build is 64-bit. A machine-sized
//! number in state or in the trace would make the two disagree.
//! `crates/wasm/compare.sh` is the backstop; this scan is the first line.
//!
//! The scan reads a file as the compiler does, as the kernel's and wire's
//! walls do. A comment is left out, but a `//` inside a string starts no
//! comment, and a string, a character or a block comment ends where the
//! compiler ends it, over several lines if it must. A word inside a string
//! or a character names no crate. A file with a string or a block comment
//! that never closes cannot be read, and is reported.
//!
//! A file's unit test module is not shipped and is not scanned: a `mod` under
//! a `#[cfg(test)]` line of its own, from that line to the module's closing
//! brace, with only blank lines, comments and lines that each hold one whole
//! attribute between the two. Every other line is scanned, even one under
//! `#[cfg(test)]` (a test-only method, say), and so is every line after the
//! test module, so a test-only item never hides the shipped lines below it.
//! The module ends at the brace that closes its own, counted in the code,
//! whatever each line's indent, so a module rustfmt does not lay out
//! (`#[rustfmt::skip]`) hides nothing below it. The kernel's and wire's
//! walls read files the same way.
//!
//! The leader-path model's plain model shares no code with the paths, the
//! model's and the kernel's: the plain model's file may take from `lead.rs`
//! only the shared input and output types, and it and a path's file never
//! name each other. The plain
//! model's own SHAPES codec, `lead_plain_shapes.rs`, takes nothing from
//! either, and neither it nor the plain model names the `wire` or `kernel`
//! crate. The two other files the plain side may name, `lead.rs` and
//! `num.rs`, make no `use` public; `num.rs` names no other module, and
//! `lead.rs` names no module of the path side; so nothing of the path's
//! reaches the plain side through them by a `use` or a module named. A
//! scan of words cannot follow a call through a method of a type `lead.rs`
//! defines, nor through a module `lead.rs` names that itself names the path
//! (`lead_script` named `lead_path` until step B7, when it was made
//! generic over the path): two such hops would pass, and only a
//! reader of types would see them. Of the tests, only the slot test and
//! the test of a hand-in's two readers take from `wire`.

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
        In::Code | In::Comment => {
            Ok(out.into_iter().map(|(code, bare)| (raw_names(&code), raw_names(&bare))).collect())
        }
        _ => Err(opened),
    }
}

/// `line` with each raw name's `r#` taken off, so the scans read
/// `r#lead_path` as the name `lead_path`, and `mod r#helpers;` as a module.
/// A raw string's `r#"` is no name, and stays.
fn raw_names(line: &str) -> String {
    let cs: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < cs.len() {
        let raw = cs[i] == 'r'
            && cs.get(i + 1) == Some(&'#')
            && cs.get(i + 2).is_some_and(|&c| c.is_ascii_alphabetic() || c == '_')
            && (i == 0 || !is_ident(cs[i - 1]));
        if raw {
            i += 2;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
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

/// One line of a file that ships: its number from 1, its code with every
/// comment blanked, and its bare code, with what sits inside a string or a
/// character blanked as well.
struct Line {
    n: usize,
    code: String,
    bare: String,
}

/// The lines of a file that ship: every line but those of a unit test
/// module. `Err` holds the line where a string or a block comment opens and
/// never closes: the scan cannot read such a file.
fn shipped(text: &str) -> Result<Vec<Line>, usize> {
    let lines = lex(text)?;
    let bare: Vec<&str> = lines.iter().map(|(_, bare)| bare.as_str()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        match test_module_end(&bare, i) {
            Some(end) => i = end + 1,
            None => {
                out.push(Line { n: i + 1, code: lines[i].0.clone(), bare: lines[i].1.clone() });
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

/// What a file that cannot be read says, as `file:line: ...`.
fn unreadable(name: &str, n: usize) -> String {
    format!("{name}:{n}: a string or a comment that never closes")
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

/// The bare code of a file's shipped lines as one text, so that what runs
/// over lines is read whole, with the number each line has in the file.
struct Joined {
    text: String,
    numbers: Vec<usize>,
}

impl Joined {
    fn new(lines: &[Line]) -> Self {
        let text = lines.iter().map(|l| l.bare.as_str()).collect::<Vec<_>>().join("\n");
        Joined { text, numbers: lines.iter().map(|l| l.n).collect() }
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

/// Each module a file declares with no body (`mod name;`), as its line
/// number: its code sits in another file, which only the crate's root may
/// name, so that the scans read every file the crate builds.
fn outline_mods(joined: &Joined) -> Vec<usize> {
    let text = joined.text.as_str();
    let mut out = Vec::new();
    for (at, word) in names(text) {
        if word != "mod" {
            continue;
        }
        let rest = text[at + word.len()..].trim_start();
        let name = rest.find(|c: char| !is_ident(c)).unwrap_or(rest.len());
        if name > 0 && rest[name..].trim_start().starts_with(';') {
            out.push(joined.line(at));
        }
    }
    out
}

/// What reads a file while building, and so brings in code or bytes the
/// scans never read.
const INCLUDE: [&str; 3] = ["include", "include_bytes", "include_str"];

/// The files of `src/` that may name the `kernel` and `wire` crates: the two
/// the kernel's build adds that drive the kernel (the kernel's design, 1.1),
/// the three of the full-stack world that do (server/DESIGN.md 2.1, as
/// built at S4a) and its monitor of each batch a server proposes after a
/// lapse (`full_lapse.rs`, 2.12, as built at S5b2), the two that read the world's trace in SHAPES's bytes
/// (the stand-in journal and `tape-read`, spec/RECORDER.md 5.1, as built at
/// R4), the two that replay it (`replay.rs`, 2.7, as built at R5, and
/// `replay_hub.rs`, the line of a server of several threads), the
/// world's disk under `Inside` (`full_disk.rs`, spec/SHELL.md 5.1, as built
/// at H4c), the server of several kernel threads (`full_threads.rs`,
/// spec/SHELL.md 2.15, as built at HT3), and no other. So no other file can hand a plain-side file
/// `wire`'s or the kernel's code, whatever the manifest says.
const DRIVES_THE_KERNEL: [&str; 12] = [
    "lead_kernel.rs",
    "kernel_events.rs",
    "full.rs",
    "full_client.rs",
    "full_monitor.rs",
    "full_lapse.rs",
    "full_disk.rs",
    "full_threads.rs",
    "full_journal.rs",
    "full_trace.rs",
    "replay.rs",
    "replay_hub.rs",
];

/// What takes a macro across modules with no module named on the way: a
/// macro so taken could carry one side's code into the other unseen.
const MACRO_ACROSS: [&str; 2] = ["macro_use", "macro_export"];

/// What writes a macro. The crate writes none: a macro builds code from its
/// input where a scan of words cannot see it (`#[$a = "..."]` is a
/// `#[path]`, `mod $m;` a module with no body, `$v use` a public `use`), and
/// one written above a module in `lib.rs` reaches that module by the order
/// of the text, with no module named.
const MACRO_WRITTEN: &str = "macro_rules";

/// The lines of one file that break a rule, as `file:line: word`, in line
/// order. `name` is the file's path from `src/`. A file whose string or
/// block comment never closes is reported as such: the scan cannot read it.
fn broken_in(name: &str, text: &str) -> Vec<String> {
    let lines = match shipped(text) {
        Ok(lines) => lines,
        Err(n) => return vec![unreadable(name, n)],
    };
    let mut broken: Vec<(usize, &str)> = Vec::new();
    for line in &lines {
        let (n, code) = (line.n, line.code.as_str());
        let mut banned = vec!["HashMap", "HashSet", "isize", "f32", "f64", "unsafe", "std"];
        if name != "num.rs" {
            banned.push("usize");
        }
        broken.extend(banned.into_iter().filter(|w| has_word(code, w)).map(|w| (n, w)));
        broken.extend(INCLUDE.into_iter().filter(|w| has_word(&line.bare, w)).map(|w| (n, w)));
        if has_word(&line.bare, MACRO_WRITTEN) {
            broken.push((n, MACRO_WRITTEN));
        }
    }
    if !DRIVES_THE_KERNEL.contains(&name) {
        for krate in ["wire", "kernel"] {
            broken.extend(crate_named(&lines, krate).into_iter().map(|n| (n, krate)));
        }
    }
    let joined = Joined::new(&lines);
    for (n, text) in attributes(&joined) {
        broken.extend(["path"].into_iter().chain(MACRO_ACROSS).filter(|w| has_word(text, w)).map(|w| (n, w)));
    }
    if name != "lib.rs" {
        broken.extend(outline_mods(&joined).into_iter().map(|n| (n, "mod")));
    }
    broken.sort_unstable();
    broken.dedup();
    broken.into_iter().map(|(n, word)| format!("{name}:{n}: `{word}`")).collect()
}

/// `body` as the one line of a unit test module.
fn test_module(body: &str) -> String {
    format!("#[cfg(test)]\nmod tests {{\n    {body}\n}}\n")
}

#[test]
fn sim_source_keeps_the_rules() {
    let mut files = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), "", &mut files);
    assert!(files.len() >= 15, "found only {} source files", files.len());
    assert!(files.iter().any(|(name, _)| name == "lib.rs"), "found no src/lib.rs");
    let mut broken = Vec::new();
    for (name, path) in &files {
        broken.extend(broken_in(name, &fs::read_to_string(path).unwrap()));
    }
    assert!(broken.is_empty(), "the sim crate breaks its rules:\n{}", broken.join("\n"));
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

/// The dependencies of the manifest, line for line.
const DEPENDENCIES: [&str; 4] = [
    "raft = { path = \"../raft\" }",
    "kernel = { path = \"../kernel\", features = [\"switch\", \"tally\"] }",
    "wire = { path = \"../wire\" }",
    "rule = { path = \"../rule\", features = [\"switch\"] }",
];

/// What the manifest breaks. Its tables are `[package]`, `[lib]`,
/// `[features]`, `[dependencies]` and `[lints]`, in that order, with no key
/// before the first: so no dev, build or target dependencies, where a
/// crate could come in under another name, no `[[bin]]` or other target,
/// and no `lib.path` written above the tables. `[lib]` holds only
/// `doctest = false`, since a `path` there takes the crate's root from a
/// place the scan of `src/` never reads. No build script, which no scan
/// reads either. The dependencies are exactly `raft`, `kernel` with its
/// `switch` and `tally` features, `wire`, and `rule` with its `switch`,
/// since the kernel's path came into the leader-path world (step B1 of the
/// kernel's build); no crate is renamed (`package = ...`). The workspace's
/// lints.
fn manifest_broken(manifest: &str) -> Vec<String> {
    let lines: Vec<&str> = manifest.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let tables: Vec<&str> = lines.iter().copied().filter(|l| l.starts_with('[')).collect();
    let mut broken = Vec::new();
    let want = ["[package]", "[lib]", "[features]", "[dependencies]", "[lints]"];
    if tables != want {
        broken.push(format!("the tables are {tables:?}"));
    }
    if !lines.first().is_some_and(|l| l.starts_with('[')) {
        broken.push("a key comes before the first table".to_string());
    }
    if lines.iter().any(|l| l.split('=').next().is_some_and(|key| key.trim() == "build")) {
        broken.push("it names a build script".to_string());
    }
    if lines.iter().any(|l| has_word(l, "package") && l.contains('=')) {
        broken.push("it renames a crate".to_string());
    }
    let tables = [
        ("[lib]", &["doctest = false"][..]),
        ("[features]", &["trap-width = []"][..]),
        ("[dependencies]", &DEPENDENCIES[..]),
        ("[lints]", &["workspace = true"][..]),
    ];
    for (header, want) in tables {
        if table(manifest, header) != want {
            broken.push(format!("{header} holds {:?}, not {want:?}", table(manifest, header)));
        }
    }
    broken
}

#[test]
fn sim_manifest_keeps_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let broken = manifest_broken(&manifest);
    assert!(broken.is_empty(), "the sim crate's manifest breaks its rules:\n{}", broken.join("\n"));
    assert!(!root.join("build.rs").exists(), "the sim crate has a build script");
}

#[test]
fn the_manifest_check_can_fail() {
    let manifest = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let planted = |from: &str, to: &str| {
        assert!(manifest.contains(from), "the plant's anchor is gone: {from}");
        manifest.replacen(from, to, 1)
    };
    let bad = [
        planted("[lib]\n", "[lib]\npath = \"root/lib.rs\"\n"),
        planted("[package]\n", "lib.path = \"root/lib.rs\"\n\n[package]\n"),
        planted("[lints]\n", "[[bin]]\nname = \"sim\"\npath = \"root/main.rs\"\n\n[lints]\n"),
        planted(
            "[lints]\n",
            "[target.'cfg(all())'.dependencies]\nw = { package = \"wire\", path = \"../wire\" }\n\n[lints]\n",
        ),
        planted("[lints]\n", "[build-dependencies]\nwire = { path = \"../wire\" }\n\n[lints]\n"),
        planted("[lib]\n", "build = \"build.rs\"\n\n[lib]\n"),
        planted("[dependencies]\n", "[dependencies]\nrand = { path = \"../rand\" }\n"),
        planted("wire = { path", "w = { package = \"wire\", path"),
        planted("trap-width = []", "trap-width = []\nwide = [\"wire\"]"),
        planted("[lints]\n", "[dev-dependencies]\nwire = { path = \"../wire\" }\n\n[lints]\n"),
        planted("features = [\"switch\", \"tally\"]", "features = [\"switch\"]"),
        planted("features = [\"switch\", \"tally\"]", "features = [\"switch\", \"tally\", \"x\"]"),
        planted("rule = { path = \"../rule\", features = [\"switch\"] }", "rule = { path = \"../rule\" }"),
        planted("features = [\"switch\"] }", "features = [\"switch-env\"] }"),
        planted("rule = { path", "rule = { default-features = false, path"),
        planted("[lints]\nworkspace = true", "[lints]\nworkspace = false"),
    ];
    for (k, manifest) in bad.iter().enumerate() {
        assert!(!manifest_broken(manifest).is_empty(), "plant {k} not seen:\n{manifest}");
    }
}

/// The identifiers a file takes from `crate::lead`: in `use` statements,
/// whole (a list may span lines), and in paths written inline.
fn taken_from_lead(lines: &[Line]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut stmt = String::new();
    let mut first = 0;
    for line in lines {
        let (n, l) = (line.n, line.bare.as_str());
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
fn modules_named(lines: &[Line]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for line in lines {
        let (n, l) = (line.n, line.bare.as_str());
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

/// Whether a line of bare code names the crate `name`: a path that starts
/// with it (`name::`), or a `use` or `extern crate` of it. Bare code holds
/// no comment, string or character, so a word in one is not a crate.
fn names_crate(code: &str, name: &str) -> bool {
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

/// The lines where `lines` name the crate `name`: each line `names_crate`
/// says does, and each `use` that holds the name as a word anywhere, read
/// whole over as many lines as it runs, so a crate in a group (`use
/// {core::cmp::max, wire as w};`, `use ::{wire as w};`) is seen at the
/// `use`'s first line.
fn crate_named(lines: &[Line], name: &str) -> Vec<usize> {
    let mut out: Vec<usize> = lines.iter().filter(|l| names_crate(&l.bare, name)).map(|l| l.n).collect();
    for (n, stmt) in uses(&Joined::new(lines)) {
        if has_word(&stmt, name) {
            out.push(n);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Each `use` in `joined`, as its first line's number and its text from
/// `use` to its `;`, read across lines.
fn uses(joined: &Joined) -> Vec<(usize, String)> {
    let text = joined.text.as_str();
    let mut out = Vec::new();
    for (at, word) in names(text) {
        if word == "use" {
            let end = text[at..].find(';').map_or(text.len(), |e| at + e);
            out.push((joined.line(at), text[at..end].to_string()));
        }
    }
    out
}

/// The files of the path side, as `shared_code` reads them: the model's
/// path, and the two files that drive the kernel (the kernel's path and
/// its event tables).
const PATH_SIDE: [&str; 3] = ["lead_path.rs", "lead_kernel.rs", "kernel_events.rs"];

/// What makes the plain side and the path side share code, in words. The
/// plain side is the plain model (`plain`) and its own SHAPES codec
/// (`shapes`); the path side is each file of `paths`, by name (see
/// `PATH_SIDE`). The plain model may take from `lead.rs` only the shared
/// input and output types, and may name no module but `lead`, `num` and its
/// codec; the codec names no module but `num`; a path-side file names no
/// module but `lead` and `num`. So nothing reaches the other side through a
/// third file by a `use` or a module named (a call through a type's method
/// or through a second module is past a scan of words: see the module's
/// head). A module is never renamed on the way in. The plain side names
/// neither a path nor the `kernel` and `wire` crates; a path-side file
/// names neither the plain model nor its codec.
fn shared_code(plain: &str, shapes: &str, paths: &[(&str, &str)]) -> Vec<String> {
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
    let mut read = |name: &str, text: &str| {
        shipped(text).unwrap_or_else(|n| {
            broken.push(unreadable(name, n));
            Vec::new()
        })
    };
    let (plain, shapes) = (read("lead_plain.rs", plain), read("lead_plain_shapes.rs", shapes));
    let paths: Vec<(&str, Vec<Line>)> = paths.iter().map(|(name, text)| (*name, read(name, text))).collect();
    let mut files: Vec<(&str, &[Line], &[&str])> = vec![
        ("lead_plain.rs", &plain, &["lead", "num", "lead_plain_shapes"]),
        ("lead_plain_shapes.rs", &shapes, &["num"]),
    ];
    files.extend(paths.iter().map(|(name, lines)| (*name, lines.as_slice(), &["lead", "num"][..])));
    for (name, lines, may) in files {
        for (n, m) in modules_named(lines) {
            if !may.contains(&m.as_str()) {
                broken.push(format!("{name}:{n}: names the module `{m}`"));
            }
        }
        for (n, stmt) in uses(&Joined::new(lines)) {
            if has_word(&stmt, "as") {
                broken.push(format!("{name}:{n}: renames what it takes"));
            }
        }
    }
    for (name, lines) in [("lead_plain.rs", &plain), ("lead_plain_shapes.rs", &shapes)] {
        for line in lines {
            let (n, l) = (line.n, line.code.as_str());
            let path = ["lead_path", "ModelPath", "lead_kernel", "KernelPath", "kernel_events"];
            if path.iter().any(|w| has_word(l, w)) {
                broken.push(format!("{name}:{n}: names the path"));
            }
        }
        for krate in ["wire", "kernel"] {
            for n in crate_named(lines, krate) {
                broken.push(format!("{name}:{n}: names the crate `{krate}`"));
            }
        }
    }
    for (n, w) in taken_from_lead(&plain) {
        if !allowed.contains(&w.as_str()) {
            broken.push(format!("lead_plain.rs:{n}: takes `{w}` from lead.rs"));
        }
    }
    for (name, lines) in &paths {
        for line in lines {
            let (n, l) = (line.n, line.code.as_str());
            if has_word(l, "lead_plain") || l.contains("Plain::") || has_word(l, "Plain") && l.contains("use ") {
                broken.push(format!("{name}:{n}: names the plain model"));
            }
            if has_word(l, "lead_plain_shapes") {
                broken.push(format!("{name}:{n}: names the plain model's codec"));
            }
        }
    }
    broken
}

/// Each `use` a file makes public, as its line number: a `pub use`, or one
/// under a `pub(...)`, read across lines.
fn reexports(joined: &Joined) -> Vec<usize> {
    let text = joined.text.as_str();
    let mut out = Vec::new();
    for (at, word) in names(text) {
        if word != "use" {
            continue;
        }
        let mut before = text[..at].trim_end();
        if let Some(open) = before.strip_suffix(')').and_then(|b| b.rfind('(')) {
            before = before[..open].trim_end();
        }
        if before.strip_suffix("pub").is_some_and(|b| !b.ends_with(is_ident)) {
            out.push(joined.line(at));
        }
    }
    out
}

/// What lets a file the plain side names carry the path's code across. The
/// plain side may name `lead.rs` and `num.rs` (see `shared_code`). Neither
/// makes a `use` public, so each name the plain side takes from them is
/// made there. `num.rs` names no other module. `lead.rs`, the world, names
/// no module of the path side in its shipped code: not `lead_path`, nor the
/// kernel's `lead_kernel` and `kernel_events`. So code from the path,
/// `wire`'s CRC say, cannot reach the codec through `num.rs`.
fn bridges(lead: &str, num: &str) -> Vec<String> {
    let mut broken = Vec::new();
    for (name, text) in [("lead.rs", lead), ("num.rs", num)] {
        let lines = match shipped(text) {
            Ok(lines) => lines,
            Err(n) => {
                broken.push(unreadable(name, n));
                continue;
            }
        };
        for n in reexports(&Joined::new(&lines)) {
            broken.push(format!("{name}:{n}: makes a `use` public"));
        }
        for (n, m) in modules_named(&lines) {
            if name == "num.rs" || ["lead_path", "lead_kernel", "kernel_events"].contains(&m.as_str()) {
                broken.push(format!("{name}:{n}: names the module `{m}`"));
            }
        }
        for line in &lines {
            if has_word(&line.bare, "ModelPath") || has_word(&line.bare, "KernelPath") {
                broken.push(format!("{name}:{}: names the path", line.n));
            }
        }
    }
    broken
}

/// `lead.rs` and `num.rs`, as they are.
fn bridge_files() -> (String, String) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    (fs::read_to_string(src.join("lead.rs")).unwrap(), fs::read_to_string(src.join("num.rs")).unwrap())
}

#[test]
fn no_file_between_carries_the_path_across() {
    let (lead, num) = bridge_files();
    let broken = bridges(&lead, &num);
    assert!(broken.is_empty(), "a file the plain side names can carry the path's code:\n{}", broken.join("\n"));
}

#[test]
fn the_bridge_scan_can_fail() {
    let (lead, num) = bridge_files();
    assert!(bridges(&lead, &num).is_empty());
    let early = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\n";
    // `wire`'s CRC handed to the codec through `num.rs`, under another name.
    let in_num = [
        "pub use wire::crc::crc32 as crc_of;",
        "pub use crate::lead_path::digest as crc_of;",
        "pub fn crc_of(b: &[u8]) -> u32 { crate::lead_path::crc(b) }",
        "pub(crate) use crate::lead_monitor::Digest;",
        "pub(in crate)\n    use crate::lead::Key;",
        "use super::lead_script::SCENARIOS;",
    ];
    for bad in in_num {
        assert!(!bridges(&lead, &format!("{bad}\n{num}")).is_empty(), "not seen in num.rs: {bad}");
        assert!(!bridges(&lead, &format!("{early}{bad}\n{num}")).is_empty(), "hidden in num.rs: {bad}");
        assert!(bridges(&lead, &format!("{}{num}", test_module(bad))).is_empty(), "seen in num.rs's unit test: {bad}");
    }
    let in_lead = [
        "pub use crate::lead_path::ModelPath;",
        "pub(crate) use crate::lead_client::fixed_keys;",
        "fn f() { crate::lead_path::cut(); }",
        "use crate::lead_kernel::KernelPath;",
        "fn f() { super::kernel_events::run(); }",
        "type Shown = ModelPath;",
        "fn f() { crate::r#lead_path::cut(); }",
    ];
    for bad in in_lead {
        assert!(!bridges(&format!("{bad}\n{lead}"), &num).is_empty(), "not seen in lead.rs: {bad}");
        assert!(!bridges(&format!("{early}{bad}\n{lead}"), &num).is_empty(), "hidden in lead.rs: {bad}");
        assert!(bridges(&format!("{}{lead}", test_module(bad)), &num).is_empty(), "seen in lead.rs's unit test: {bad}");
    }
    // A plain `use`, a name with `use` in it, and words in a string or a
    // comment are fine.
    let fine = [
        "use crate::lead_monitor::Digest;",
        "pub fn reuse(used: u32) -> u32 { used }",
        "let s = \"pub use crate::lead_path::x;\"; // pub use ModelPath",
    ];
    for line in fine {
        assert!(bridges(&format!("{line}\n{lead}"), &num).is_empty(), "reported, but fine: {line}");
    }
    assert_eq!(bridges(&lead, "pub fn f() {}\npub\nuse core::cmp::max;"), ["num.rs:3: makes a `use` public"]);
}

/// The files of the wall, as they are: the plain model, its codec, and
/// each file of the path side.
fn wall_files() -> (String, String, Vec<(&'static str, String)>) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |f: &str| fs::read_to_string(src.join(f)).unwrap();
    (read("lead_plain.rs"), read("lead_plain_shapes.rs"), PATH_SIDE.iter().map(|f| (*f, read(f))).collect())
}

/// The path side's files as `shared_code` takes them.
fn side<'a>(paths: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    paths.iter().map(|(name, text)| (*name, text.as_str())).collect()
}

#[test]
fn the_plain_model_shares_no_code() {
    let (plain, shapes, paths) = wall_files();
    let broken = shared_code(&plain, &shapes, &side(&paths));
    assert!(broken.is_empty(), "the paths and the plain model share code:\n{}", broken.join("\n"));
}

#[test]
fn the_shared_code_scan_can_fail() {
    // A test-only item is read, and so is every line after it; only a unit
    // test module is left out.
    let text = "use crate::lead::{Version, slot_of};\nuse crate::lead::{\n    Key,\n    Plainly,\n};\nfn f() { crate::lead::digest_ask(); }\n#[cfg(test)]\nuse crate::lead::Early;\nfn g() { crate::lead::below(); }\n#[cfg(test)]\nmod tests {\n    use crate::lead::Hidden;\n}\n";
    let got: Vec<String> = taken_from_lead(&shipped(text).unwrap()).into_iter().map(|(_, w)| w).collect();
    assert_eq!(got, ["Version", "slot_of", "Key", "Plainly", "digest_ask", "Early", "below"]);
    let text = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\nfn f() { super::lead_path::cut(); }\n";
    assert_eq!(modules_named(&shipped(text).unwrap()), [(5, "lead_path".to_string())]);
    // The real files pass; each planted line below must be reported.
    let (plain, shapes, paths) = wall_files();
    let path = side(&paths);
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
        "fn f() { let _ = KernelPath::new_copy(0, 0, o); }",
        "fn f() { super::kernel_events::run(t, None); }",
        "use crate::lead_plain_shapes as codec;",
        "use crate::r#lead_path::ModelPath;",
        "use crate::lead::{\n    Key,\n    Version as V,\n};",
        "use {core::cmp::max, wire as w};",
    ];
    let in_shapes = [
        "use crate::lead::Key;",
        "use crate::lead_plain::Plain;",
        "fn f() { super::lead_path::cut(); }",
        "fn f() { crate::lead_kernel::arm(); }",
        "use wire::value::Value;",
        "fn f() -> u32 { wire::crc::crc32(b\"a\") }",
        "use kernel::Group;",
        "use crate::num as n;",
        "use r#wire::Reader;",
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
    // Each planted line, in each file of the path side.
    for (k, (name, text)) in path.iter().enumerate() {
        let with = |planted: &str| -> Vec<String> {
            let mut p = path.clone();
            p[k] = (name, planted);
            shared_code(&plain, &shapes, &p)
        };
        for bad in in_path {
            assert!(!with(&format!("{bad}\n{text}")).is_empty(), "not seen in {name}: {bad}");
            assert!(!with(&format!("{early}{bad}\n{text}")).is_empty(), "hidden in {name} by a test-only item: {bad}");
            assert!(with(&format!("{}{text}", test_module(bad))).is_empty(), "seen in {name}'s unit test: {bad}");
        }
    }
    // A word in a string, a character or a comment names no crate; a path
    // or a `use` does. A quote inside a character opens no string, so it
    // hides nothing after it, on its line or below.
    let named = |text: &str, krate: &str| lex(text).unwrap().iter().any(|(_, bare)| names_crate(bare, krate));
    assert!(!named("expect(\"plain: judged by no kernel\")", "kernel"));
    assert!(!named("let wired = rewire::x();", "wire"));
    assert!(named("use ::wire::Reader;", "wire"));
    assert!(named("let r = wire::Reader::new(b);", "wire"));
    assert!(!named("let s = \"say \\\"wire::x\\\" here\";", "wire"));
    assert!(named("let s = \"\\\"\"; wire::x();", "wire"));
    assert!(!named("let s = \"one\n wire::x()\"; // wire::y()", "wire"));
    assert!(!named("/* one\n wire::x() */", "wire"));
    assert!(named("Some(b'\"') => { let _ = wire::crc::crc32(b\"x\"); }", "wire"));
    assert!(named("let q = '\"';\nlet _ = wire::crc::crc32(b\"x\");", "wire"));
    assert!(named("fn f<'a>(x: &'a u8) { wire::x(); }", "wire"));
    // A file the scan cannot read is reported, not passed.
    let open = "const S: &str = \"a;\nuse wire::Reader;";
    assert_eq!(shared_code(&plain, open, &path), ["lead_plain_shapes.rs:1: a string or a comment that never closes"]);
}

/// The two test files that may name the crate `wire`. The slot test holds
/// the world's slot to the one SHAPES gives. The test of a hand-in's two
/// readers holds `wire`'s reader and the plain codec's to each other: it
/// reads the same bytes with both, and gives neither the other's code.
const WIRE_TESTS: [&str; 2] = ["hand_readers.rs", "slot.rs"];

/// The test files that name the crate `wire`, but [`WIRE_TESTS`]' two, and
/// those that name the crate `kernel`, any of them, as `file:line`. A test
/// reaches the kernel only through the world's path (`sim::lead_kernel`),
/// so a test that says it names no `wire` or `kernel` item is held to it.
fn wire_in_tests() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut out = Vec::new();
    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(file).unwrap();
        if !WIRE_TESTS.contains(&name.as_str()) {
            out.extend(wire_in(&name, &text));
        }
        out.extend(named_in(&name, &text, "kernel"));
    }
    out
}

/// Where the test file `name` names the crate `wire`, as `file:line`: its
/// every line, since a test file ships nothing.
fn wire_in(name: &str, text: &str) -> Vec<String> {
    named_in(name, text, "wire")
}

/// Where the test file `name` names the crate `krate`, as `file:line`.
fn named_in(name: &str, text: &str, krate: &str) -> Vec<String> {
    match lex(text) {
        Ok(lines) => {
            let lines: Vec<Line> =
                lines.into_iter().enumerate().map(|(i, (code, bare))| Line { n: i + 1, code, bare }).collect();
            crate_named(&lines, krate).into_iter().map(|n| format!("{name}:{n}")).collect()
        }
        Err(n) => vec![unreadable(name, n)],
    }
}

#[test]
fn only_the_slot_and_two_readers_tests_take_from_wire_and_none_from_kernel() {
    // The plain codec's golden test and the world test that runs the plain
    // model in SHAPES's form read no `wire` code, so a mistake of wire's
    // cannot pass through them. The kernel's path tests reach the kernel
    // only through the world, so they name no `kernel` item either.
    let found = wire_in_tests();
    assert!(
        found.is_empty(),
        "a test names wire (but the slot test and the two readers') or kernel: {}",
        found.join(", ")
    );
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let slot = fs::read_to_string(tests.join("slot.rs")).unwrap();
    let lines = lex(&slot).unwrap();
    assert!(lines.iter().any(|(_, bare)| names_crate(bare, "wire")), "the scan finds no wire in the slot test");
    // The test of a hand-in's two readers takes two things from `wire`,
    // each by one `use`: the hand-in's reader and the room for keys it
    // reads into. Any other line that names `wire` there is reported.
    let readers = fs::read_to_string(tests.join("hand_readers.rs")).unwrap();
    let named = wire_in("hand_readers.rs", &readers);
    let taken: Vec<&str> = readers
        .lines()
        .enumerate()
        .filter(|(i, _)| named.contains(&format!("hand_readers.rs:{}", i + 1)))
        .map(|(_, line)| line.trim())
        .collect();
    assert_eq!(taken, ["use wire::hand;", "use wire::Keys;"], "the two readers' test takes more from wire");
    // The crate in a `use` group, or renamed, is seen.
    let grouped = [
        "use {core::cmp::max, wire as w};",
        "use ::{wire as w};",
        "use {\n    core::cmp::max,\n    wire as w,\n};",
        "extern crate wire as w;",
    ];
    for text in grouped {
        assert_eq!(wire_in("plain_shapes.rs", text), ["plain_shapes.rs:1"], "not seen: {text}");
    }
    assert!(wire_in("plain_shapes.rs", "use crate::lead::Wired;\nlet s = \"use wire;\";").is_empty());
    // The kernel's crate is seen in any test file, the slot test too; the
    // world's path to it is not (the review of step B1 planted the first).
    for text in ["let c = kernel::Chunks::new();", "use kernel::{Group, Input};", "use {kernel as k};"] {
        assert_eq!(named_in("slot.rs", text, "kernel"), ["slot.rs:1"], "not seen: {text}");
    }
    assert!(named_in("kernel_path.rs", "use sim::lead_kernel::KernelPath;\n// kernel::Chunks", "kernel").is_empty());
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
    // A test module ends at the brace that closes its own, counted, not at
    // the first brace at its `mod` line's indent: one that rustfmt does not
    // lay out hides nothing below it.
    let file = "#[cfg(test)]\n#[rustfmt::skip]\nmod early {\n    #[test] fn a() {} }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("lead_client.rs", file), ["lead_client.rs:5: `usize`"]);
    let file = "#[cfg(test)]\n#[rustfmt::skip]\n#[allow(clippy::items_after_test_module)]\nmod early {\n    fn a() {}\n    }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("lead_client.rs", file), ["lead_client.rs:7: `usize`"]);
    // Code after the closing brace, on its line, ships: the whole module is
    // then scanned.
    let file = "#[cfg(test)]\nmod early {\n    use std::vec::Vec;\n} pub fn at(n: usize) {}";
    assert_eq!(broken_in("lead_client.rs", file), ["lead_client.rs:3: `std`", "lead_client.rs:4: `usize`"]);
    // What the scan cannot place is scanned: a brace that never closes.
    assert!(!broken_in("lead.rs", "#[cfg(test)]\nmod tests {\n    use std::vec::Vec;").is_empty());
    // `num.rs` is the one bridge for `usize`, and only for `usize`.
    assert!(broken_in("num.rs", "pub fn ix(i: u32) -> usize { usize::try_from(i).unwrap() }").is_empty());
    assert!(!broken_in("num.rs", "pub fn back(i: u32) -> isize { 0 }").is_empty());
    assert!(broken_in("lead.rs", "fn find_usize_free(stdin_like: u32) {}").is_empty());
    // The `wire` and `kernel` crates in any file but the two that will drive
    // the kernel, and a macro taken across modules unnamed.
    let crates = [
        ("num.rs", "pub use wire::crc::crc32 as crc_of;"),
        ("lead_client.rs", "fn f() { ::kernel::step(); }"),
        ("lead.rs", "extern crate wire;"),
        ("lead_monitor.rs", "let _ = wire::slot::slot_of(b\"a\");"),
        ("lib.rs", "#[macro_use]\npub mod lead_path;"),
        ("lead_path.rs", "#[macro_export]\nmacro_rules! shared { () => {} }"),
    ];
    for (name, line) in crates {
        assert!(!broken_in(name, line).is_empty(), "not seen in {name}: {line}");
        assert!(broken_in(name, &test_module(line)).is_empty(), "seen in {name}'s unit test: {line}");
    }
    assert_eq!(broken_in("num.rs", "pub fn f() {}\npub use wire::crc::crc32;"), ["num.rs:2: `wire`"]);
    // A crate in a `use` group, which rustfmt keeps when it holds two items,
    // over as many lines as it runs.
    let file = "use {core::cmp::max, wire as w};\npub fn crc_of(b: &[u8]) -> u32 { w::crc::crc32(b) }";
    assert_eq!(broken_in("num.rs", file), ["num.rs:1: `wire`"]);
    assert_eq!(broken_in("lead.rs", "pub fn f() {}\nuse ::{wire as w};"), ["lead.rs:2: `wire`"]);
    let file = "use {\n    core::cmp::max,\n    kernel as k,\n};";
    assert_eq!(broken_in("lead_client.rs", file), ["lead_client.rs:1: `kernel`"]);
    assert!(broken_in("lead.rs", "use crate::lead_monitor::{Digest, Wired};").is_empty());
    assert!(broken_in("lead_kernel.rs", "use wire::Reader;\nuse kernel::Group;").is_empty());
    assert!(broken_in("kernel_events.rs", "fn f() { let _ = kernel::Effects::default(); }").is_empty());
    assert!(broken_in("lead.rs", "let kernel = 1; let s = \"wire::x\"; // kernel::y").is_empty());
    // No macro is written: one could build a banned attribute, a module or
    // a public `use` from its input, or reach a later module by the order
    // of the text in `lib.rs`.
    let macros = [
        ("lead.rs", "macro_rules! here { () => {} }"),
        (
            "lead_plain_shapes.rs",
            "macro_rules! bring {\n    ($a:ident, $m:ident) => {\n        #[$a = \"../../wire/src/slot.rs\"]\n        pub mod $m;\n    };\n}\nbring!(path, from_wire);",
        ),
        ("lib.rs", "macro_rules! bridge {\n    ($b:expr) => {\n        crate::lead_path::path_secret($b)\n    };\n}\npub mod lead_plain_shapes;"),
        ("lead.rs", "macro_rules! re { ($v:vis) => { $v use crate::lead_monitor::Digest as Shown; }; }\nre!(pub);"),
        ("lead_path.rs", "macro_rules! ex { ($a:ident) => { #[$a] macro_rules! shared { () => {} } }; }\nex!(macro_export);"),
    ];
    for (name, text) in macros {
        assert!(broken_in(name, text).iter().any(|b| b.ends_with("`macro_rules`")), "not seen in {name}: {text}");
        assert!(broken_in(name, &test_module(text)).is_empty(), "seen in {name}'s unit test: {text}");
    }
    assert!(broken_in("lead.rs", "let macro_rules_seen = 0; let s = \"macro_rules!\";").is_empty());
    // Code or bytes from a file the scans never read: a `#[path]` in any
    // attribute, wherever it stands and across lines, a file read while
    // building, and a module with no body outside the crate's root.
    let elsewhere = [
        "#[path = \"../../wire/src/slot.rs\"] mod from_wire;",
        "#[path = \"../../wire/src/slot.rs\"]",
        "#[cfg_attr(test, path = \"elsewhere.rs\")]",
        "let q = '\"'; #[rustfmt::skip] #[path = \"x.rs\"] mod x {} let r = '\"';",
        "include!(\"../../wire/src/crc.rs\");",
        "const T: &[u8] = include_bytes!(\"table.bin\");",
        "const P: &str = core::include_str!(\"../../../spec/SHAPES.md\");",
        "mod from_wire;",
        "pub(crate) mod helpers ;",
        "mod r#helpers;",
    ];
    for line in elsewhere {
        assert!(!broken_in("lead_plain_shapes.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("lead_plain_shapes.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("lead_plain_shapes.rs", &test_module(line)).is_empty(), "seen in a unit test: {line}");
        let method = format!("impl Session {{\n    #[cfg(test)]\n    pub fn again(&mut self) {{}}\n    {line}\n}}");
        assert!(!broken_in("lead_plain_shapes.rs", &method).is_empty(), "hidden by a test-only method: {line}");
    }
    let file = "#[cfg_attr(\n    test,\n    path = \"elsewhere.rs\"\n)]\nmod x {}";
    assert_eq!(broken_in("lead_path.rs", file), ["lead_path.rs:1: `path`"]);
    let file = "pub fn f() {}\npub mod\n    from_wire\n;";
    assert_eq!(broken_in("lead.rs", file), ["lead.rs:2: `mod`"]);
    // The crate's root declares the modules; a field, a method or a string
    // named `path`, and an inline module, are fine.
    assert!(broken_in("lib.rs", "#![no_std]\npub mod lead;\npub mod num;").is_empty());
    assert!(!broken_in("lib.rs", "#[path = \"../../wire/src/lib.rs\"]\npub mod wire_copy;").is_empty());
    let fine = [
        "pub fn path(&self) -> &[u8] { &self.path }",
        "let whole = it.path.is_empty();",
        "#[must_use = \"the field path is lost\"]",
        "let included = 1;",
        "mod inline {\n    pub fn f() {}\n}",
        "let s = \"mod x; include!()\";",
    ];
    for line in fine {
        assert!(broken_in("lead_plain.rs", line).is_empty(), "reported, but fine: {line}");
    }
    // A line with an item after its attribute is no attribute line: the
    // `#[cfg(test)]` is that item's, and the module below it ships.
    let file = "#[cfg(test)]\n#[rustfmt::skip] fn early() {}\nmod tests {\n    use std::vec::Vec;\n}";
    assert_eq!(broken_in("lead.rs", file), ["lead.rs:4: `std`"]);
    // A string or a block comment runs over lines and ends where the
    // compiler ends it; a `//` inside a string starts no comment. A file
    // whose string or comment never closes is reported.
    let file = "const S: &str = \"one\n// two\"; use std::vec::Vec;";
    assert_eq!(broken_in("lead.rs", file), ["lead.rs:2: `std`"]);
    let file = "let s = \"//\"; use std::vec::Vec;\n/* one\n// two */ let x: f64 = 1.0;";
    assert_eq!(broken_in("lead.rs", file), ["lead.rs:1: `std`", "lead.rs:3: `f64`"]);
    let file = "let q = '\"'; let x: f64 = 1.0;";
    assert_eq!(broken_in("lead.rs", file), ["lead.rs:1: `f64`"]);
    let file = "pub fn f() {}\nconst S: &str = \"a;\nuse std::vec::Vec;";
    assert_eq!(broken_in("lead.rs", file), ["lead.rs:2: a string or a comment that never closes"]);
}
