//! The rules the sim crate keeps, checked by reading its source.
//!
//! - no hashed containers (their order can change between runs);
//! - no machine-sized integers and no floats: the only file that may name
//!   `usize` is `num.rs`, the bridge to slice positions;
//! - no `unsafe`, no `std`;
//! - no file takes code or bytes from a file the scans never read: no
//!   `#[path = ...]`, alone or in a `cfg_attr`, no `include!`,
//!   `include_str!` or `include_bytes!`, and no module declared with no body
//!   (`mod name;`) but in `lib.rs`, the crate's root, and in `beside.rs` and
//!   `kernel_events.rs`, whose parts are files of their folders. So the scans read every
//!   file the crate builds, from `src/` down, and the plain model (the wall
//!   below) cannot run another file's code, `wire`'s included, under its own
//!   name;
//! - no file names the `wire` or `kernel` crate but those that drive the
//!   kernel (`DRIVES_THE_KERNEL`): not in a path, an `extern crate` or anywhere in a `use`, a group
//!   included (`use {core::cmp::max, wire as w};`), and
//!   no macro crosses modules unnamed (`#[macro_use]`, `#[macro_export]`);
//! - no file writes a macro (`macro_rules!`): a macro builds code from its
//!   input where a scan of words cannot see it (a `#[path]`, a module with
//!   no body, a public `use`), and one written in `lib.rs` reaches every
//!   module after it with no module named. A raw name (`r#helpers`) is read
//!   as the name it is;
//! - the manifest holds `[package]`, `[lib]` with only `doctest = false`,
//!   `[features]`, the dependencies `raft`, `kernel` (with its `switch` and
//!   `tally` features), `wire` and `rule` (with its `switch`), the tests'
//!   own `rule` (with its `plants`) and `scan`, and the workspace's lints,
//!   and nothing else: no build or target dependency, no crate renamed, no
//!   build script, and no other crate root than `src/lib.rs`, so the scans
//!   read what the crate builds.
//!
//! The WASM build is 32-bit and the native build is 64-bit. A machine-sized
//! number in state or in the trace would make the two disagree.
//! `crates/wasm/compare.sh` is the backstop; this scan is the first line.
//!
//! `scan` reads the files as the compiler does, and says what ships. A word
//! inside a string or a character names no crate. A file it cannot read (a
//! string or a block comment that never closes) is reported.
//!
//! The plain model the kernel runs beside shares no code with the kernel's
//! path: neither side's files name the other's, and the plain side's (`PLAIN`)
//! name neither the `wire` nor the `kernel` crate. Both sides may name
//! `words.rs`, whose types and constants they share, and `num.rs`. Neither of
//! those makes a `use` public; `num.rs` names no other module, and `words.rs`
//! names no module of the kernel's side and holds one function, `slot_of`, which
//! the kernel's side may not take. A scan of words cannot follow a call through a
//! method of a type `words.rs` defines, nor through a module `words.rs` names
//! that itself names the path: only a reader of types would see those. Of the
//! tests, only the slot test and the test of a question's two readers take from
//! `wire`.

use std::fs;
use std::path::Path;

use scan::{attributes, has_word, is_ident, lex, names, shipped, sources, table, test_module, Joined, Line};

/// What a file that cannot be read says, as `file:line: ...`.
fn unreadable(name: &str, n: usize) -> String {
    format!("{name}:{n}: a string or a comment that never closes")
}

/// Each module a file declares with no body (`mod name;`), as its line
/// number: its code sits in another file, which only the files of
/// `DECLARES` may name, so that the scans read every file the crate builds.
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

/// The files that declare modules with no body: the crate's root, and the runs
/// beside the plain model and the event tables, whose modules are in their own
/// folders, `beside/` and `kernel_events/`.
const DECLARES: [&str; 3] = ["lib.rs", "beside.rs", "kernel_events.rs"];

/// What reads a file while building, and so brings in code or bytes the
/// scans never read.
const INCLUDE: [&str; 3] = ["include", "include_bytes", "include_str"];

/// The files of `src/` that may name the `kernel` and `wire` crates, a
/// module's folder with its file: the two that drive one group (the kernel's
/// design, 1.1), the three of the full-stack world that do (server/DESIGN.md 2.1)
/// and its monitor of each batch a server proposes after a lapse
/// (`full_lapse.rs`, 2.12), the two that read the world's trace in SHAPES's
/// bytes (the stand-in journal and `tape-read`, spec/RECORDER.md 5.1), the
/// two that replay it (`replay.rs`, 2.7, and `replay_hub.rs`, the line of a
/// server of several threads), the world's disk (`full_disk.rs`,
/// spec/SHELL.md 5.1), the server of several kernel threads
/// (`full_threads.rs`, spec/SHELL.md 2.15), the world's soft directory
/// (`full_directory.rs`, spec/HEAL.md 5.1) and its store (`full_found.rs`,
/// 2.3), its machines' peer ids (`full_machines.rs`), its config
/// monitors (`full_voters.rs`, 5.1), a client link's credit and socket
/// (`full_credit.rs`, spec/SURFACE.md 5.19), the log a kernel thread's
/// Node feeds on (`full_feed.rs`, spec/LOG.md pick 5), the root its servers
/// share, those that follow in it and how they share its groups
/// (`full_root.rs`, `full_follow.rs`, `full_share.rs`, spec/DISK.md 5.1), its
/// monitor of fresh reads (`full_fresh.rs`, the same), its groups' saves
/// (`full_saves.rs`, the same) and those sent to another computer
/// (`full_far.rs`, 5.2), and no other. So no other file can hand a
/// plain-side file `wire`'s or the kernel's code, whatever the manifest says.
const DRIVES_THE_KERNEL: [&str; 25] = [
    "beside/kernel_copy.rs",
    "kernel_events.rs",
    "full.rs",
    "full_ahead.rs",
    "full_client.rs",
    "full_credit.rs",
    "full_far.rs",
    "full_feed.rs",
    "full_follow.rs",
    "full_monitor.rs",
    "full_lapse.rs",
    "full_disk.rs",
    "full_threads.rs",
    "full_directory.rs",
    "full_found.rs",
    "full_fresh.rs",
    "full_journal.rs",
    "full_machines.rs",
    "full_root.rs",
    "full_saves.rs",
    "full_share.rs",
    "full_trace.rs",
    "full_voters.rs",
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
    let drives =
        |f: &&str| name == *f || name.split_once('/').is_some_and(|(folder, _)| f.strip_suffix(".rs") == Some(folder));
    if !DRIVES_THE_KERNEL.iter().any(drives) {
        for krate in ["wire", "kernel"] {
            broken.extend(crate_named(&lines, krate).into_iter().map(|n| (n, krate)));
        }
    }
    let joined = Joined::new(&lines);
    for (n, text) in attributes(&joined) {
        broken.extend(["path"].into_iter().chain(MACRO_ACROSS).filter(|w| has_word(text, w)).map(|w| (n, w)));
    }
    if !DECLARES.contains(&name) {
        broken.extend(outline_mods(&joined).into_iter().map(|n| (n, "mod")));
    }
    broken.sort_unstable();
    broken.dedup();
    broken.into_iter().map(|(n, word)| format!("{name}:{n}: `{word}`")).collect()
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

/// The dependencies of the manifest, line for line.
const DEPENDENCIES: [&str; 5] = [
    "raft = { path = \"../raft\" }",
    "kernel = { path = \"../kernel\", features = [\"switch\", \"tally\"] }",
    "directory = { path = \"../directory\" }",
    "wire = { path = \"../wire\" }",
    "rule = { path = \"../rule\", features = [\"switch\"] }",
];
const DEV_DEPENDENCIES: [&str; 2] =
    ["rule = { path = \"../rule\", features = [\"plants\"] }", "scan = { path = \"../scan\" }"];

/// What the manifest breaks. Its tables are `[package]`, `[lib]`,
/// `[features]`, `[dependencies]`, `[dev-dependencies]`, which holds only
/// the tests' own two, the runner of plants and this file's reader of
/// source, and `[lints]`, in that order, with no key before the first: so
/// no build or target dependencies, where a crate could come in under
/// another name, no `[[bin]]` or other target, and no `lib.path` written
/// above the tables. `[lib]` holds only
/// `doctest = false`, since a `path` there takes the crate's root from a
/// place the scan of `src/` never reads. No build script, which no scan
/// reads either. The dependencies are exactly `raft`, `kernel` with its
/// `switch` and `tally` features, `wire`, and `rule` with its `switch`,
/// since `sim` drives the kernel itself; no crate is renamed (`package =
/// ...`). The workspace's lints.
fn manifest_broken(manifest: &str) -> Vec<String> {
    let lines: Vec<&str> = manifest.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let tables: Vec<&str> = lines.iter().copied().filter(|l| l.starts_with('[')).collect();
    let mut broken = Vec::new();
    let want = ["[package]", "[lib]", "[features]", "[dependencies]", "[dev-dependencies]", "[lints]"];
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
        ("[dev-dependencies]", &DEV_DEPENDENCIES[..]),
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
        planted("features = [\"switch\"] }", "features = [\"plants\"] }"),
        planted("rule = { path", "rule = { default-features = false, path"),
        planted("[lints]\nworkspace = true", "[lints]\nworkspace = false"),
    ];
    for (k, manifest) in bad.iter().enumerate() {
        assert!(!manifest_broken(manifest).is_empty(), "plant {k} not seen:\n{manifest}");
    }
}

/// The identifiers a file takes from `crate::words`: in `use` statements,
/// whole (a list may span lines), and in paths written inline.
fn taken_from_words(lines: &[Line]) -> Vec<(usize, String)> {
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
            if let Some(i) = stmt.find("words::") {
                for w in stmt[i + 7..].split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '*')) {
                    if !w.is_empty() {
                        out.push((first, w.to_string()));
                    }
                }
            }
            stmt.clear();
            continue;
        }
        let mut from = 0;
        while let Some(i) = l[from..].find("words::") {
            let rest = &l[from + i + 7..];
            let w: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            out.push((n, w));
            from += i + 7;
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

/// The event tables' folder. With `kernel_events.rs` and `beside/kernel_copy.rs`,
/// the kernel's path, its files are the kernel's side, as `shared_code` reads it.
const TABLES: &str = "kernel_events/";

/// The plain side: the plain model's files, and last its own SHAPES codec,
/// two files.
const PLAIN: [&str; 6] =
    ["beside/plain.rs", "beside/record.rs", "beside/state.rs", "beside/tree.rs", "beside/shapes.rs", "beside/codes.rs"];

/// The module a file is, by the last part of its name.
fn module(file: &str) -> &str {
    file.rsplit('/').next().and_then(|f| f.strip_suffix(".rs")).unwrap_or(file)
}

/// What makes the plain side and the kernel's side share code, in words. Each
/// side is its files, by name (see `PLAIN` and `TABLES`). A file may name no
/// module but `words`, `num` and its own side's; the codec `codes` and `num` alone. So
/// nothing reaches the other side through a third file by a `use` or a module
/// named (a call through a type's method or through a second module is past a
/// scan of words: see the module's head). A module is never renamed on the
/// way in. The path side may not take `slot_of` from `words.rs`: the kernel
/// computes a slot on its own.
fn shared_code(plain: &[(&str, &str)], paths: &[(&str, &str)]) -> Vec<String> {
    let mut broken = Vec::new();
    let mut read = |files: &[(&str, &str)]| -> Vec<(String, Vec<Line>)> {
        let mut out = Vec::new();
        for (name, text) in files {
            match shipped(text) {
                Ok(lines) => out.push(((*name).to_string(), lines)),
                Err(n) => broken.push(unreadable(name, n)),
            }
        }
        out
    };
    let (plain, paths) = (read(plain), read(paths));
    let of_plain: Vec<&str> = PLAIN.iter().map(|f| module(f)).chain(["words", "num"]).collect();
    let mut of_path = vec!["words", "num"];
    of_path.extend(paths.iter().filter(|(name, _)| name.starts_with(TABLES)).map(|(name, _)| module(name)));
    for (name, lines) in plain.iter().chain(&paths) {
        let may = match name.as_str() {
            f if PLAIN[4..].contains(&f) => &["codes", "num"],
            f if PLAIN.contains(&f) => &of_plain[..],
            f if f.starts_with(TABLES) => &of_path[..],
            _ => &of_path[..2],
        };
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
    for (name, lines) in &plain {
        for line in lines {
            let path = ["kernel_copy", "KernelCopy", "kernel_events"];
            if path.iter().any(|w| has_word(&line.code, w)) {
                broken.push(format!("{name}:{}: names the path", line.n));
            }
        }
        for krate in ["wire", "kernel"] {
            for n in crate_named(lines, krate) {
                broken.push(format!("{name}:{n}: names the crate `{krate}`"));
            }
        }
    }
    for (name, lines) in &paths {
        for line in lines {
            let (n, l) = (line.n, line.code.as_str());
            if l.contains("Plain::") || has_word(l, "Plain") && l.contains("use ") {
                broken.push(format!("{name}:{n}: names the plain model"));
            }
            if has_word(l, module(PLAIN[4])) {
                broken.push(format!("{name}:{n}: names the plain model's codec"));
            }
        }
        for (n, w) in taken_from_words(lines) {
            if w == "slot_of" {
                broken.push(format!("{name}:{n}: takes `{w}` from words.rs"));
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
/// plain side may name `words.rs` and `num.rs` (see `shared_code`). Neither
/// makes a `use` public, so each name the plain side takes from them is
/// made there. `num.rs` names no other module. `words.rs`, the shared types, names
/// no module of the kernel's side in its shipped code: not `kernel_copy`, nor
/// `kernel_events`. So code from the path,
/// `wire`'s CRC say, cannot reach the codec through `num.rs`. And `words.rs`
/// holds no free function but `slot_of`, which the kernel's side may not take
/// (see `shared_code`): one that both sides call would judge for both, and
/// they would agree on its mistake.
fn bridges(words: &str, num: &str) -> Vec<String> {
    let mut broken = Vec::new();
    for (name, text) in [("words.rs", words), ("num.rs", num)] {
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
            if name == "num.rs" || ["beside", "kernel_events"].contains(&m.as_str()) {
                broken.push(format!("{name}:{n}: names the module `{m}`"));
            }
        }
        for line in &lines {
            if has_word(&line.bare, "KernelCopy") {
                broken.push(format!("{name}:{}: names the path", line.n));
            }
            let free = !line.code.starts_with(' ') && has_word(&line.code, "fn");
            if name == "words.rs" && free && !has_word(&line.code, "slot_of") {
                broken.push(format!("{name}:{}: a function both sides could call", line.n));
            }
        }
    }
    broken
}

/// `words.rs` and `num.rs`, as they are.
fn bridge_files() -> (String, String) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    (fs::read_to_string(src.join("words.rs")).unwrap(), fs::read_to_string(src.join("num.rs")).unwrap())
}

#[test]
fn no_file_between_carries_the_path_across() {
    let (words, num) = bridge_files();
    let broken = bridges(&words, &num);
    assert!(broken.is_empty(), "a file the plain side names can carry the path's code:\n{}", broken.join("\n"));
}

#[test]
fn the_bridge_scan_can_fail() {
    let (words, num) = bridge_files();
    assert!(bridges(&words, &num).is_empty());
    let early = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\n";
    // `wire`'s CRC handed to the codec through `num.rs`, under another name.
    let in_num = [
        "pub use wire::crc::crc32 as crc_of;",
        "pub use crate::beside::kernel_copy::digest as crc_of;",
        "pub fn crc_of(b: &[u8]) -> u32 { crate::beside::kernel_copy::crc(b) }",
        "pub(crate) use crate::trace::Sum;",
        "pub(in crate)\n    use crate::words::Key;",
        "use super::beside::KINDS;",
    ];
    for bad in in_num {
        assert!(!bridges(&words, &format!("{bad}\n{num}")).is_empty(), "not seen in num.rs: {bad}");
        assert!(!bridges(&words, &format!("{early}{bad}\n{num}")).is_empty(), "hidden in num.rs: {bad}");
        assert!(bridges(&words, &format!("{}{num}", test_module(bad))).is_empty(), "seen in num.rs's unit test: {bad}");
    }
    let in_words = [
        "pub use crate::beside::kernel_copy::KernelCopy;",
        "pub(crate) use crate::beside::run;",
        "fn f() { crate::beside::kernel_copy::cut(); }",
        "use crate::beside::kernel_copy::KernelCopy;",
        "fn f() { super::kernel_events::run(); }",
        "type Shown = KernelCopy;",
        "fn f() { crate::beside::r#kernel_copy::cut(); }",
        "pub fn judge(a: &Ask) -> u8 { 0 }",
    ];
    for bad in in_words {
        assert!(!bridges(&format!("{bad}\n{words}"), &num).is_empty(), "not seen in words.rs: {bad}");
        assert!(!bridges(&format!("{early}{bad}\n{words}"), &num).is_empty(), "hidden in words.rs: {bad}");
        assert!(
            bridges(&format!("{}{words}", test_module(bad)), &num).is_empty(),
            "seen in words.rs's unit test: {bad}"
        );
    }
    // A plain `use`, a name with `use` in it, and words in a string or a
    // comment are fine.
    let fine = [
        "use crate::trace::Sum;",
        "pub struct Reuse { used: u32 }",
        "let s = \"pub use crate::beside::kernel_copy::x;\"; // pub use KernelCopy",
    ];
    for line in fine {
        assert!(bridges(&format!("{line}\n{words}"), &num).is_empty(), "reported, but fine: {line}");
    }
    assert_eq!(bridges(&words, "pub fn f() {}\npub\nuse core::cmp::max;"), ["num.rs:3: makes a `use` public"]);
}

/// A side's files, each its name and its text.
type Side = Vec<(String, String)>;

/// The files of the wall, as they are: the plain side, and the kernel's side.
fn wall_files() -> (Side, Side) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, "", &mut files);
    let read = |(name, path)| (name, fs::read_to_string(path).unwrap());
    let path = |f: &str| f == "beside/kernel_copy.rs" || f == "kernel_events.rs" || f.starts_with(TABLES);
    let paths: Side = files.into_iter().filter(|(f, _)| path(f)).map(read).collect();
    assert!(paths.len() >= 9, "found only {} files of the kernel's side", paths.len());
    (PLAIN.iter().map(|f| read(((*f).to_string(), src.join(f)))).collect(), paths)
}

/// A side as `shared_code` takes it.
fn side(files: &Side) -> Vec<(&str, &str)> {
    files.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect()
}

#[test]
fn the_plain_model_shares_no_code() {
    let (plain, paths) = wall_files();
    let broken = shared_code(&side(&plain), &side(&paths));
    assert!(broken.is_empty(), "the paths and the plain model share code:\n{}", broken.join("\n"));
}

/// Plants each line of `bad` in the `k`th file of `files`: on top, under a
/// test-only item, which must not hide it, and in a unit test module, which
/// may hold it.
fn planted(files: &Side, k: usize, bad: &[&str], broken: impl Fn(&[(&str, &str)]) -> Vec<String>) {
    let early = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\n";
    let (name, text) = &files[k];
    let with = |top: &str| {
        let (mut all, text) = (side(files), format!("{top}{text}"));
        all[k].1 = &text;
        broken(&all)
    };
    for bad in bad {
        assert!(!with(&format!("{bad}\n")).is_empty(), "not seen in {name}: {bad}");
        assert!(!with(&format!("{early}{bad}\n")).is_empty(), "hidden in {name} by a test-only item: {bad}");
        assert!(with(&test_module(bad)).is_empty(), "seen in {name}'s unit test: {bad}");
    }
}

#[test]
fn the_shared_code_scan_can_fail() {
    // A test-only item is read, and so is every line after it; only a unit
    // test module is left out.
    let text = "use crate::words::{Version, slot_of};\nuse crate::words::{\n    Key,\n    Plainly,\n};\nfn f() { crate::words::digest_ask(); }\n#[cfg(test)]\nuse crate::words::Early;\nfn g() { crate::words::below(); }\n#[cfg(test)]\nmod tests {\n    use crate::words::Hidden;\n}\n";
    let got: Vec<String> = taken_from_words(&shipped(text).unwrap()).into_iter().map(|(_, w)| w).collect();
    assert_eq!(got, ["Version", "slot_of", "Key", "Plainly", "digest_ask", "Early", "below"]);
    let text = "impl S {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n}\nfn f() { super::kernel_copy::cut(); }\n";
    assert_eq!(modules_named(&shipped(text).unwrap()), [(5, "kernel_copy".to_string())]);
    // Each planted line must be reported, in each file of its side.
    let (plain, paths) = wall_files();
    let in_plain = [
        "use crate::words as shared;",
        "use crate::beside::run;",
        "use crate::trace::Sum;",
        "use super::copy::Copy;",
        "use wire::Reader;",
        "fn f() -> u32 { wire::crc::crc32(b\"a\") }",
        "fn f() { ::kernel::step(); }",
        "extern crate kernel;",
        "use crate::beside::kernel_copy::KernelCopy;",
        "fn f() { let _ = KernelCopy::new_copy(0, 0, o); }",
        "fn f() { super::kernel_events::run(t, None); }",
        "use super::shapes as codec;",
        "use crate::beside::r#kernel_copy::KernelCopy;",
        "use crate::words::{\n    Key,\n    Version as V,\n};",
        "use {core::cmp::max, wire as w};",
    ];
    for k in 0..PLAIN.len() {
        planted(&plain, k, &in_plain, |p| shared_code(p, &side(&paths)));
    }
    for k in 4..PLAIN.len() {
        planted(&plain, k, &["use crate::words::Key;", "use super::plain::Plain;"], |p| shared_code(p, &side(&paths)));
    }
    let in_path = [
        "use crate::beside::Plain;",
        "fn f() { let _ = Plain::new(2, log); }",
        "use crate::beside::KINDS;",
        "use super::shapes::put_batch;",
        "fn f() -> u32 { shapes::crc32(b\"a\") }",
        "use crate::words::{Key, slot_of};",
        "fn f() -> u32 { crate::words::slot_of(b\"a\") }",
    ];
    for k in 0..paths.len() {
        planted(&paths, k, &in_path, |p| shared_code(&side(&plain), p));
    }
    // A word in a string, a character or a comment names no crate; a path
    // or a `use` does. A quote inside a character opens no string, so it
    // hides nothing after it, on its line or below.
    let named = |text: &str, krate: &str| lex(text).unwrap().iter().any(|l| names_crate(&l.bare, krate));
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
    let broken = shared_code(&[(PLAIN[0], open)], &[]);
    assert_eq!(broken, ["beside/plain.rs:1: a string or a comment that never closes"]);
}

/// The two test files that may name the crate `wire`. The slot test holds
/// `sim`'s slot to the one SHAPES gives. The test of a question's two
/// readers holds `wire`'s reader and the plain codec's to each other: it
/// reads the same bytes with both, and gives neither the other's code.
const WIRE_TESTS: [&str; 2] = ["slot.rs", "step_readers.rs"];

/// The test files that name the crate `wire`, but [`WIRE_TESTS`]' two, and
/// those that name the crate `kernel`, any of them, as `file:line`. A test
/// reaches the kernel only through `sim`'s own runs (`sim::beside::run`),
/// so a test that says it names no `wire` or `kernel` item is held to it.
fn wire_in_tests() -> Vec<String> {
    let mut files = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"), "", &mut files);
    let mut out = Vec::new();
    for (name, file) in &files {
        let text = fs::read_to_string(file).unwrap();
        if !WIRE_TESTS.contains(&name.as_str()) {
            out.extend(wire_in(name, &text));
        }
        out.extend(named_in(name, &text, "kernel"));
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
        Ok(lines) => crate_named(&lines, krate).into_iter().map(|n| format!("{name}:{n}")).collect(),
        Err(n) => vec![unreadable(name, n)],
    }
}

#[test]
fn only_the_slot_and_two_readers_tests_take_from_wire_and_none_from_kernel() {
    // The plain codec's golden test and the runs beside the plain model
    // read no `wire` code, so a mistake of wire's cannot pass through them.
    // They reach the kernel only through `sim`, so they name no `kernel`
    // item either.
    let found = wire_in_tests();
    assert!(
        found.is_empty(),
        "a test names wire (but the slot test and the two readers') or kernel: {}",
        found.join(", ")
    );
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let slot = fs::read_to_string(tests.join("slot.rs")).unwrap();
    let lines = lex(&slot).unwrap();
    assert!(lines.iter().any(|l| names_crate(&l.bare, "wire")), "the scan finds no wire in the slot test");
    // The test of a question's two readers takes two things from `wire`,
    // each by one `use`: its reader and the room for keys it reads into. Any other line that names `wire` there is reported.
    let readers = fs::read_to_string(tests.join("step_readers.rs")).unwrap();
    let named = wire_in("step_readers.rs", &readers);
    let taken: Vec<&str> = readers
        .lines()
        .enumerate()
        .filter(|(i, _)| named.contains(&format!("step_readers.rs:{}", i + 1)))
        .map(|(_, line)| line.trim())
        .collect();
    assert_eq!(taken, ["use wire::Keys;", "use wire::Reader;"], "the two readers' test takes more from wire");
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
    assert!(wire_in("plain_shapes.rs", "use crate::words::Wired;\nlet s = \"use wire;\";").is_empty());
    // The kernel's crate is seen in any test file, the slot test too;
    // `sim`'s path to it is not.
    for text in ["let c = kernel::Chunks::new();", "use kernel::{Group, Input};", "use {kernel as k};"] {
        assert_eq!(named_in("slot.rs", text, "kernel"), ["slot.rs:1"], "not seen: {text}");
    }
    assert!(
        named_in("kernel_path.rs", "use sim::beside::kernel_copy::KernelCopy;\n// kernel::Chunks", "kernel").is_empty()
    );
}

#[test]
fn the_sim_scan_can_fail() {
    // Each planted line must be reported; the same text as a comment or in a
    // unit test module must not be. A test-only item (a test function, or a
    // test-only method in an impl, as full_node.rs may have), or a test module,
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
        assert!(!broken_in("full_node.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("full_node.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("full_node.rs", &test_module(line)).is_empty(), "seen in a unit test: {line}");
        let early = format!("#[cfg(test)]\n#[test]\nfn early() {{}}\n{line}");
        assert!(!broken_in("full_node.rs", &early).is_empty(), "hidden by a test-only item above it: {line}");
        let method = format!("impl Node {{\n    #[cfg(test)]\n    pub fn again(&mut self) {{}}\n    {line}\n}}");
        assert!(!broken_in("full_node.rs", &method).is_empty(), "hidden by a test-only method above it: {line}");
        let after = format!("{}{line}", test_module("use super::*;"));
        assert!(!broken_in("full_node.rs", &after).is_empty(), "hidden by a test module above it: {line}");
    }
    // Only the test module is left out, and the lines keep their numbers.
    let file = "impl Node {\n    #[cfg(test)]\n    pub fn again(&mut self) {}\n    pub fn at(&self) -> usize { 0 }\n}\n#[cfg(test)]\nmod tests {\n    use std::vec::Vec;\n}\nfn back(n: isize) {}";
    assert_eq!(broken_in("full_node.rs", file), ["full_node.rs:4: `usize`", "full_node.rs:10: `isize`"]);
    // A test module ends at the brace that closes its own, counted, not at
    // the first brace at its `mod` line's indent: one that rustfmt does not
    // lay out hides nothing below it.
    let file = "#[cfg(test)]\n#[rustfmt::skip]\nmod early {\n    #[test] fn a() {} }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("full_node.rs", file), ["full_node.rs:5: `usize`"]);
    let file = "#[cfg(test)]\n#[rustfmt::skip]\n#[allow(clippy::items_after_test_module)]\nmod early {\n    fn a() {}\n    }\npub fn at(n: usize) {\n}";
    assert_eq!(broken_in("full_node.rs", file), ["full_node.rs:7: `usize`"]);
    // Code after the closing brace, on its line, ships: the whole module is
    // then scanned.
    let file = "#[cfg(test)]\nmod early {\n    use std::vec::Vec;\n} pub fn at(n: usize) {}";
    assert_eq!(broken_in("full_node.rs", file), ["full_node.rs:3: `std`", "full_node.rs:4: `usize`"]);
    // What the scan cannot place is scanned: a brace that never closes.
    assert!(!broken_in("words.rs", "#[cfg(test)]\nmod tests {\n    use std::vec::Vec;").is_empty());
    // `num.rs` is the one bridge for `usize`, and only for `usize`.
    assert!(broken_in("num.rs", "pub fn ix(i: u32) -> usize { usize::try_from(i).unwrap() }").is_empty());
    assert!(!broken_in("num.rs", "pub fn back(i: u32) -> isize { 0 }").is_empty());
    assert!(broken_in("words.rs", "fn find_usize_free(stdin_like: u32) {}").is_empty());
    // The `wire` and `kernel` crates in any file but the two that will drive
    // the kernel, and a macro taken across modules unnamed.
    let crates = [
        ("num.rs", "pub use wire::crc::crc32 as crc_of;"),
        ("full_node.rs", "fn f() { ::kernel::step(); }"),
        ("words.rs", "extern crate wire;"),
        ("trace.rs", "let _ = wire::slot::slot_of(b\"a\");"),
        ("lib.rs", "#[macro_use]\npub mod kernel_copy;"),
        ("beside/kernel_copy.rs", "#[macro_export]\nmacro_rules! shared { () => {} }"),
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
    assert_eq!(broken_in("words.rs", "pub fn f() {}\nuse ::{wire as w};"), ["words.rs:2: `wire`"]);
    let file = "use {\n    core::cmp::max,\n    kernel as k,\n};";
    assert_eq!(broken_in("full_node.rs", file), ["full_node.rs:1: `kernel`"]);
    assert!(broken_in("words.rs", "use crate::trace::{Sum, Wired};").is_empty());
    assert!(broken_in("beside/kernel_copy.rs", "use wire::Reader;\nuse kernel::Group;").is_empty());
    assert!(broken_in("kernel_events.rs", "mod bench;\nfn f() { let _ = kernel::Effects::default(); }").is_empty());
    assert!(broken_in("kernel_events/bench.rs", "use kernel::Group;").is_empty());
    assert!(!broken_in("kernel_events/bench.rs", "mod more;").is_empty());
    assert!(!broken_in("words/bench.rs", "use kernel::Group;").is_empty());
    assert!(broken_in("words.rs", "let kernel = 1; let s = \"wire::x\"; // kernel::y").is_empty());
    // No macro is written: one could build a banned attribute, a module or
    // a public `use` from its input, or reach a later module by the order
    // of the text in `lib.rs`.
    let macros = [
        ("words.rs", "macro_rules! here { () => {} }"),
        (
            "beside/shapes.rs",
            "macro_rules! bring {\n    ($a:ident, $m:ident) => {\n        #[$a = \"../../wire/src/slot.rs\"]\n        pub mod $m;\n    };\n}\nbring!(path, from_wire);",
        ),
        ("lib.rs", "macro_rules! bridge {\n    ($b:expr) => {\n        crate::beside::kernel_copy::path_secret($b)\n    };\n}\npub mod shapes;"),
        ("words.rs", "macro_rules! re { ($v:vis) => { $v use crate::trace::Sum as Shown; }; }\nre!(pub);"),
        ("beside/kernel_copy.rs", "macro_rules! ex { ($a:ident) => { #[$a] macro_rules! shared { () => {} } }; }\nex!(macro_export);"),
    ];
    for (name, text) in macros {
        assert!(broken_in(name, text).iter().any(|b| b.ends_with("`macro_rules`")), "not seen in {name}: {text}");
        assert!(broken_in(name, &test_module(text)).is_empty(), "seen in {name}'s unit test: {text}");
    }
    assert!(broken_in("words.rs", "let macro_rules_seen = 0; let s = \"macro_rules!\";").is_empty());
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
        assert!(!broken_in("beside/shapes.rs", line).is_empty(), "not seen: {line}");
        assert!(broken_in("beside/shapes.rs", &format!("// {line}")).is_empty(), "seen in a comment: {line}");
        assert!(broken_in("beside/shapes.rs", &test_module(line)).is_empty(), "seen in a unit test: {line}");
        let method = format!("impl Node {{\n    #[cfg(test)]\n    pub fn again(&mut self) {{}}\n    {line}\n}}");
        assert!(!broken_in("beside/shapes.rs", &method).is_empty(), "hidden by a test-only method: {line}");
    }
    let file = "#[cfg_attr(\n    test,\n    path = \"elsewhere.rs\"\n)]\nmod x {}";
    assert_eq!(broken_in("beside/kernel_copy.rs", file), ["beside/kernel_copy.rs:1: `path`"]);
    let file = "pub fn f() {}\npub mod\n    from_wire\n;";
    assert_eq!(broken_in("words.rs", file), ["words.rs:2: `mod`"]);
    // The crate's root declares the modules; a field, a method or a string
    // named `path`, and an inline module, are fine.
    assert!(broken_in("lib.rs", "#![no_std]\npub mod words;\npub mod num;").is_empty());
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
        assert!(broken_in("beside/plain.rs", line).is_empty(), "reported, but fine: {line}");
    }
    // A line with an item after its attribute is no attribute line: the
    // `#[cfg(test)]` is that item's, and the module below it ships.
    let file = "#[cfg(test)]\n#[rustfmt::skip] fn early() {}\nmod tests {\n    use std::vec::Vec;\n}";
    assert_eq!(broken_in("words.rs", file), ["words.rs:4: `std`"]);
    // A string or a block comment runs over lines and ends where the
    // compiler ends it; a `//` inside a string starts no comment. A file
    // whose string or comment never closes is reported.
    let file = "const S: &str = \"one\n// two\"; use std::vec::Vec;";
    assert_eq!(broken_in("words.rs", file), ["words.rs:2: `std`"]);
    let file = "let s = \"//\"; use std::vec::Vec;\n/* one\n// two */ let x: f64 = 1.0;";
    assert_eq!(broken_in("words.rs", file), ["words.rs:1: `std`", "words.rs:3: `f64`"]);
    let file = "let q = '\"'; let x: f64 = 1.0;";
    assert_eq!(broken_in("words.rs", file), ["words.rs:1: `f64`"]);
    let file = "pub fn f() {}\nconst S: &str = \"a;\nuse std::vec::Vec;";
    assert_eq!(broken_in("words.rs", file), ["words.rs:2: a string or a comment that never closes"]);
}
