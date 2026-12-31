//! A link thread reads each frame and each ask once, so a kernel file that
//! reads one again is named here with why (`links.8`; spec/SHELL.md 2.2).

use std::fs;
use std::path::Path;

use scan::{is_ident, shipped, sources, Line};

/// Words that read a frame, an ask or a Raft verb:
/// the links' file walks the parts a link thread read, or reads parts by
/// `wire`'s one function, and runs no read of its own (`links.8`;
/// spec/SHELL.md 2.2). The scan reads every kernel file,
/// the imports that name a read, and a read through a module imported under
/// another name (2.2).
const LINK_READS: [&str; 4] = ["frame::read", "ask::ask", "raft::read", "wire::again"];

/// The kernel files that run a read `LINK_READS` names, each with its
/// reads and why (spec/SHELL.md 2.2). The list is exact: a new site, or one
/// gone, turns the wall red.
const NAMED_READS: [(&str, &[&str], &str); 8] = [
    ("checks.rs", &["ask::ask"], "an ask that waits for the app's check, read again as it came (spec/RULES.md 3)"),
    ("consensus/rows.rs", &["raft::read"], "the tape's pointer form reads a member's APPEND (SHELL 2.2)"),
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
    let shipped = shipped(text)?;
    let mut found = Vec::new();
    // Each `use` statement, its lines joined, at its first line.
    let mut uses: Vec<(usize, String)> = Vec::new();
    let mut open: Option<(usize, String)> = None;
    for Line { n, bare, .. } in &shipped {
        let (at, code) = (*n, bare.trim());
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
    for &Line { n: at, ref bare, .. } in &shipped {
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
