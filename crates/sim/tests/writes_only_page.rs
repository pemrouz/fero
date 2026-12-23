//! The writes-only reading's lists in `sim` are the ones its page writes out.
//!
//! models/leader-path's page fixes the kernel's writes-only reading ("Stage
//! B: writes-only") before any run of it: among them the 19 minima it reads
//! and its 10 scripts. `sim` holds the same lists (`MINIMA_WRITES_ONLY`,
//! `SCRIPTS_WRITES_ONLY`), and sim-run runs by them. If the two drift apart,
//! a run reads something other than what the page fixed and can still end
//! `ok`, so this test reads the page and compares each minimum's counter,
//! configuration and number, and the scripts, in the page's order. (The
//! plants of the reading are held by `kernel_plants_page.rs`.)

use std::fs;
use std::path::Path;

use sim::lead::{MINIMA, MINIMA_WRITES_ONLY};
use sim::lead_script::SCRIPTS_WRITES_ONLY;

fn page() -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/leader-path/README.md");
    fs::read_to_string(file).expect("models/leader-path/README.md")
}

/// The words inside backticks in `s`, in order.
fn ticked(s: &str) -> Vec<&str> {
    s.split('`').skip(1).step_by(2).collect()
}

/// The part of the page from the line that starts with `head` to the
/// first line after it that `end` says ends it (not that line).
fn part<'a>(text: &'a str, head: &str, end: impl Fn(&str) -> bool) -> Vec<&'a str> {
    let mut lines = text.lines().skip_while(|l| !l.starts_with(head));
    let first = lines.next().into_iter();
    first.chain(lines.take_while(|l| !end(l))).collect()
}

/// The stage-B section of the page.
fn stage_b(text: &str) -> String {
    part(text, "### Stage B: writes-only", |l| l.starts_with("### ")).join("\n")
}

/// The minima the page lists: (configuration, counter's words, number).
fn page_minima(b: &str) -> Vec<(String, String, u64)> {
    let bullets = b
        .lines()
        .skip_while(|l| !l.starts_with("**The minima: "))
        .skip(1)
        .skip_while(|l| !l.starts_with("- "))
        .take_while(|l| l.starts_with("- "));
    let mut out = Vec::new();
    for l in bullets.filter_map(|l| l.strip_prefix("- ")) {
        let (head, rest) = l.split_once(": ").expect("a bullet names its configuration first");
        let config = ticked(head).first().copied().unwrap_or_default().to_string();
        for item in rest.trim_end_matches('.').split("; ") {
            let (words, n) = item.rsplit_once(" (").expect("each counter ends with its number");
            let n = n.trim_end_matches(')').replace(',', "").parse().expect("a number");
            out.push((config.clone(), words.replace('`', ""), n));
        }
    }
    out
}

/// The scripts the page names, in its order.
fn page_scripts(b: &str) -> Vec<String> {
    let line = part(b, "**The scripts: ", |l| l.is_empty()).join(" ");
    let (_, list) = line.split_once("free list: ").expect("the scripts follow `free list:`");
    let (list, _) = list.split_once(". ").expect("the list ends a sentence");
    ticked(list).into_iter().map(String::from).collect()
}

/// Where `sim`'s lists and the page's differ, one line each.
fn gaps(text: &str, minima: &[&str], scripts: &[&str]) -> Vec<String> {
    let b = stage_b(text);
    let mut out = Vec::new();
    // The minima: each of sim's by its counter's words, configuration and
    // number, and no other.
    let mut page = page_minima(&b);
    for id in minima {
        let Some(m) = MINIMA.iter().find(|m| m.id == *id) else {
            out.push(format!("minimum {id} is not in sim's `MINIMA`"));
            continue;
        };
        let want = (m.config.to_string(), m.words.to_string(), m.min);
        match page.iter().position(|p| *p == want) {
            Some(i) => {
                page.remove(i);
            }
            None => out.push(format!("minimum {id} ({}, {}, {}) is not in the page's list", m.config, m.words, m.min)),
        }
    }
    out.extend(page.iter().map(|p| format!("the page's minimum {p:?} is not in sim's list")));
    // The scripts, in order.
    if page_scripts(&b) != scripts {
        out.push(format!("the scripts differ: the page's {:?}, sim's {scripts:?}", page_scripts(&b)));
    }
    out
}

#[test]
fn the_writes_only_lists_are_the_pages() {
    let text = page();
    let b = stage_b(&text);
    assert_eq!(page_minima(&b).len(), 19, "the page lists 19 minima");
    assert_eq!(page_scripts(&b).len(), 10, "the page lists 10 scripts");
    let found = gaps(&text, &MINIMA_WRITES_ONLY, &SCRIPTS_WRITES_ONLY);
    assert!(found.is_empty(), "sim's writes-only lists and the page's differ:\n{}", found.join("\n"));
}

#[test]
fn the_writes_only_page_check_can_fail() {
    let text = page();
    // `rechains`, which only a call drives, in `proposals-dropped`'s place.
    let minima: Vec<&str> =
        MINIMA_WRITES_ONLY.iter().map(|&m| if m == "proposals-dropped" { "rechains" } else { m }).collect();
    let found = gaps(&text, &minima, &SCRIPTS_WRITES_ONLY);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("minimum rechains ") && found[1].contains("proposals Raft dropped"), "{found:?}");
    // A script left out.
    let found = gaps(&text, &MINIMA_WRITES_ONLY, &SCRIPTS_WRITES_ONLY[1..]);
    assert!(found.len() == 1 && found[0].starts_with("the scripts differ"), "{found:?}");
}
