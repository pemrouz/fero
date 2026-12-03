//! The writes-only reading's lists in `sim` are the ones its page writes out.
//!
//! models/leader-path's page fixes the kernel's writes-only reading ("Stage
//! B: writes-only") before any run of it: the 19 minima it reads, its 10
//! scripts and its 21 stage-B plants. `sim` holds the same lists
//! (`MINIMA_WRITES_ONLY`, `SCRIPTS_WRITES_ONLY`, `Plant::STAGE_B`,
//! `Plant::IF_REACHED`), and sim-run runs by them. If the two drift apart,
//! a run reads something other than what the page fixed and can still end
//! `ok`, so this test reads the page and compares:
//!
//! - each minimum's counter, configuration and number;
//! - the scripts, in the page's order;
//! - the plants, each with the ledger id of its row, its configuration,
//!   its scripts of the reading, and its monitors among its id's row;
//! - the plants counted only if reached.

use std::fs;
use std::path::Path;

use sim::lead::{Plant, MINIMA, MINIMA_WRITES_ONLY};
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

/// One row of the stage-B plants' table, as the page writes it.
struct Row {
    ids: Vec<String>,
    /// The plants, in groups split by `;`.
    plants: Vec<Vec<String>>,
    /// The configuration of each group (empty: scripted only), and
    /// whether the row is counted only if reached.
    configs: Vec<String>,
    if_reached: bool,
    /// The scripts of each group.
    scripts: Vec<Vec<String>>,
    monitors: Vec<String>,
}

fn page_rows(b: &str) -> Vec<Row> {
    let lines = part(b, "**The stage-B plants: ", |l| l.starts_with("s10's own script"));
    let groups = |cell: &str| -> Vec<String> { cell.split(';').map(|g| g.trim().to_string()).collect() };
    let mut rows = Vec::new();
    for l in lines.iter().filter(|l| l.starts_with("| `")) {
        let cells: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
        assert_eq!(cells.len(), 5, "a row has five cells: {l}");
        rows.push(Row {
            ids: ticked(cells[0]).into_iter().map(String::from).collect(),
            plants: groups(cells[1]).iter().map(|g| g.split(',').map(|p| p.trim().to_string()).collect()).collect(),
            configs: groups(cells[2])
                .iter()
                .map(|g| ticked(g).first().copied().unwrap_or_default().to_string())
                .collect(),
            if_reached: cells[2].contains("counted only if reached"),
            scripts: groups(cells[3]).iter().map(|g| ticked(g).into_iter().map(String::from).collect()).collect(),
            monitors: cells[4].split([',', ';']).map(|m| m.trim().to_string()).collect(),
        });
    }
    rows
}

/// Where `sim`'s lists and the page's differ, one line each.
fn gaps(text: &str, minima: &[&str], scripts: &[&str], plants: &[Plant], if_reached: &[Plant]) -> Vec<String> {
    let b = stage_b(text);
    let mut out = Vec::new();
    // The minima: each of sim's by its counter's words, configuration and
    // number, and no other.
    let mut page = page_minima(&b);
    for id in minima {
        let Some(m) = MINIMA.iter().find(|m| m.id == *id) else {
            out.push(format!("minimum {id} is not one of the page's 33"));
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
    // The plants: each of the page's is one of sim's, on the row the page
    // gives it, and sim has no other.
    let mut named = Vec::new();
    for row in page_rows(&b) {
        for (g, group) in row.plants.iter().enumerate() {
            for id in group {
                named.push(id.clone());
                let Some(p) = Plant::parse(id) else {
                    out.push(format!("the page's plant {id} is not built"));
                    continue;
                };
                if !plants.contains(&p) {
                    out.push(format!("the page's plant {id} is not in sim's stage-B list"));
                }
                if if_reached.contains(&p) != row.if_reached {
                    out.push(format!("plant {id}: counted only if reached on one side only"));
                }
                let r = p.row().expect("a built plant has a row");
                if row.ids.first() != Some(&r.breaks.to_string()) {
                    out.push(format!("plant {id} breaks {}, but sits on the page's row of {:?}", r.breaks, row.ids));
                }
                let config = row.configs.get(g).or(row.configs.first()).cloned().unwrap_or_default();
                if r.config != config {
                    out.push(format!("plant {id} runs on {:?}, the page says {config:?}", r.config));
                }
                for m in r.monitors.iter().filter(|m| !row.monitors.iter().any(|x| x == *m)) {
                    out.push(format!("plant {id}'s monitor {m} is not in its id's row on the page"));
                }
            }
        }
    }
    // The scripts of each group of plants: the page writes those of all
    // the group's plants in one cell.
    for row in page_rows(&b) {
        for (g, group) in row.plants.iter().enumerate() {
            let mut want: Vec<&str> = group
                .iter()
                .filter_map(|id| Plant::parse(id).and_then(Plant::row))
                .flat_map(|r| r.scenarios.iter().copied().filter(|s| scripts.contains(s)))
                .collect();
            want.sort_unstable();
            want.dedup();
            let mut got = row.scripts.get(g).or(row.scripts.first()).cloned().unwrap_or_default();
            got.sort_unstable();
            if got != want {
                out.push(format!("the scripts of {}: the page's {got:?}, sim's {want:?}", group.join(", ")));
            }
        }
    }
    for p in plants.iter().filter(|p| !named.iter().any(|n| n == p.id())) {
        out.push(format!("sim's stage-B plant {} is not on the page", p.id()));
    }
    out
}

#[test]
fn the_writes_only_lists_are_the_pages() {
    let text = page();
    let b = stage_b(&text);
    assert_eq!(page_minima(&b).len(), 19, "the page lists 19 minima");
    assert_eq!(page_scripts(&b).len(), 10, "the page lists 10 scripts");
    let named: usize = page_rows(&b).iter().map(|r| r.plants.iter().map(Vec::len).sum::<usize>()).sum();
    assert_eq!(named, 21, "the page lists 21 plants");
    let found = gaps(&text, &MINIMA_WRITES_ONLY, &SCRIPTS_WRITES_ONLY, &Plant::STAGE_B, &Plant::IF_REACHED);
    assert!(found.is_empty(), "sim's writes-only lists and the page's differ:\n{}", found.join("\n"));
}

#[test]
fn the_writes_only_page_check_can_fail() {
    let text = page();
    let swap = |list: &[Plant], from: Plant, to: Plant| -> Vec<Plant> {
        list.iter().map(|&p| if p == from { to } else { p }).collect()
    };
    // M2c in M2's place: M2c is on the page's not-plantable list.
    let plants = swap(&Plant::STAGE_B, Plant::M2, Plant::M2c);
    let found = gaps(&text, &MINIMA_WRITES_ONLY, &SCRIPTS_WRITES_ONLY, &plants, &Plant::IF_REACHED);
    assert_eq!(
        found,
        ["the page's plant M2 is not in sim's stage-B list", "sim's stage-B plant M2c is not on the page"],
        "{found:?}"
    );
    // `rechains`, which only a call drives, in `proposals-dropped`'s place.
    let minima: Vec<&str> =
        MINIMA_WRITES_ONLY.iter().map(|&m| if m == "proposals-dropped" { "rechains" } else { m }).collect();
    let found = gaps(&text, &minima, &SCRIPTS_WRITES_ONLY, &Plant::STAGE_B, &Plant::IF_REACHED);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("minimum rechains ") && found[1].contains("proposals Raft dropped"), "{found:?}");
    // A script left out, and s10 no longer counted only if reached.
    let found = gaps(&text, &MINIMA_WRITES_ONLY, &SCRIPTS_WRITES_ONLY[1..], &Plant::STAGE_B, &[]);
    assert!(found[0].starts_with("the scripts differ"), "{found:?}");
    let m1 = "the scripts of M1, G1: the page's [\"lag-two-writes\", \"remove-tail\"], sim's [\"remove-tail\"]";
    assert!(found.iter().any(|f| f == m1), "{found:?}");
    assert!(found.iter().any(|f| f == "plant s10: counted only if reached on one side only"), "{found:?}");
}
