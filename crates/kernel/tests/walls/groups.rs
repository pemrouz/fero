//! A test makes its groups through `common::group`. Cargo unifies features
//! over one build, so `rule` is built with the runner's `switch-env`, and
//! the first marker a test reaches reads `RULE_OFF` from the shell. So no
//! test file but `tests/common/mod.rs` calls `Group::new` or renames
//! `Group`: each makes its groups through `common::group`, which switches
//! every rule on first.

use std::fs;
use std::path::Path;

use scan::{is_ident, lex, sources, Line};

/// Where a test file makes a group itself, as `file:line`: `Group::new`,
/// with any blanks around the `::`, or `Group` brought in under another
/// name, which could hide one. The code is read as tokens, with strings
/// and comments blanked.
fn group_made(name: &str, text: &str) -> Vec<String> {
    let lines = match lex(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let mut tokens: Vec<(usize, String)> = Vec::new();
    for Line { n, bare, .. } in &lines {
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
                tokens.push((*n, cs[k..k + len].iter().collect()));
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
