//! The kernel's plants in `sim` are the ones its two pages write out.
//!
//! The kernel's design (crates/kernel/DESIGN.md, 4.1) fixes the 28 rule ids
//! the kernel's switch turns off, each with the page's plants it carries
//! and what must catch it. The leader-path page (models/leader-path,
//! "Stage B: writes-only") fixes, before any run of them, where each runs:
//! its configurations and its scripts. `sim` holds the same table
//! (`KERNEL_PLANTS`), and `sim-run lead-plants --path kernel` runs by it. If
//! the table and the pages drift apart, a run reads something other than
//! what the pages fixed and can still end `ok`, so this test reads both
//! pages and compares, row by row:
//!
//! - the ids, in 4.1's order, and the page's plants each carries;
//! - the monitors, the kernel faults and the minimum that catch it;
//! - its configurations and scripts, and whether it counts only if reached;
//! - each of its page plants' own rows (`PLANTS`), whose union it is.

use std::fs;
use std::path::Path;

use sim::lead::{Config, KernelPlantRow, Plant, KERNEL_PLANTS, MINIMA_WRITES_ONLY, PLANTS};
use sim::lead_script::SCRIPTS_WRITES_ONLY;

fn read(path: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    fs::read_to_string(&file).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The words inside backticks in `s`, in order.
fn ticked(s: &str) -> Vec<&str> {
    s.split('`').skip(1).step_by(2).collect()
}

/// The lines from the one that starts with `head` up to the first after it
/// that starts with `end` (not that line).
fn part<'a>(text: &'a str, head: &str, end: &str) -> Vec<&'a str> {
    let mut lines = text.lines().skip_while(|l| !l.starts_with(head));
    let first = lines.next().into_iter();
    first.chain(lines.take_while(|l| !l.starts_with(end))).collect()
}

/// A table's rows that start with an id in backticks, cut into cells.
fn cells<'a>(lines: &[&'a str]) -> Vec<Vec<&'a str>> {
    let rows = lines.iter().filter(|l| l.starts_with("| `"));
    rows.map(|l| l.trim_matches('|').split('|').map(str::trim).collect()).collect()
}

/// What a row's catch cell names: (monitors, faults, minimum). The
/// monitors come before the first `;`, unless that part names a minimum;
/// after it, a kernel fault naming an id, or naming the row's own.
fn catches(cell: &str, id: &str) -> (Vec<String>, Vec<String>, Option<String>) {
    let (head, rest) = cell.split_once(';').unwrap_or((cell, ""));
    let (mut monitors, mut minimum) = (Vec::new(), None);
    if head.ends_with(" minimum") {
        minimum = ticked(head).first().map(|m| (*m).to_string());
    } else {
        monitors = head.split(',').map(|m| m.trim().to_string()).collect();
    }
    let faults = match rest.split_once("kernel fault naming ") {
        Some((_, named)) => ticked(named).first().map(|f| vec![(*f).to_string()]).unwrap_or_default(),
        None if rest.contains("kernel fault that names the id") => vec![id.to_string()],
        None => Vec::new(),
    };
    (monitors, faults, minimum)
}

fn sorted(v: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = v.iter().map(|s| (*s).to_string()).collect();
    out.sort_unstable();
    out
}

fn sorted_owned(mut v: Vec<String>) -> Vec<String> {
    v.sort_unstable();
    v
}

/// One kernel id as the pages write it.
#[derive(Debug, Default)]
struct Paged {
    id: String,
    plants: Vec<String>,
    monitors: Vec<String>,
    faults: Vec<String>,
    minimum: Option<String>,
    configs: Vec<String>,
    scripts: Vec<String>,
    if_reached: bool,
    /// Whether the leader-path page has a row for it.
    placed: bool,
}

/// The design's 4.1 table, in its order.
fn design_rows(design: &str) -> Vec<Paged> {
    let lines = part(design, "### 4.1 Stage B: 28 switchable ids", "### 4.2");
    let mut out = Vec::new();
    for c in cells(&lines) {
        assert_eq!(c.len(), 5, "a row of 4.1 has five cells: {c:?}");
        let id = ticked(c[0]).first().copied().unwrap_or_default().to_string();
        let plants = if c[3] == "none" { Vec::new() } else { c[3].split(',').map(|p| p.trim().to_string()).collect() };
        let (monitors, faults, minimum) = catches(c[4], &id);
        out.push(Paged { id, plants, monitors, faults, minimum, ..Paged::default() });
    }
    out
}

/// Fills each id's configurations and scripts from the leader-path page's
/// two tables of the kernel's ids, and checks the catches those give.
fn place(page: &str, rows: &mut [Paged], out: &mut Vec<String>) {
    let lines = part(page, "**The stage-B plants: ", "**Not plantable on the kernel**");
    for c in cells(&lines) {
        let ids = ticked(c[0]);
        let first = ids.first().copied().unwrap_or_default();
        let stem = first.split_once('.').map_or(first, |(s, _)| s);
        let ids: Vec<String> =
            ids.iter().map(|i| if i.starts_with('.') { format!("{stem}{i}") } else { (*i).to_string() }).collect();
        let (plants, config, scripts, catch) = match c.len() {
            5 => (Some(c[1]), c[2], c[3], c[4]),
            3 => (None, c[1], "", c[2]),
            n => {
                out.push(format!("a row of the page's kernel tables has {n} cells: {c:?}"));
                continue;
            }
        };
        for id in &ids {
            let Some(r) = rows.iter_mut().find(|r| r.id == *id) else {
                out.push(format!("the page names {id}, which 4.1 does not"));
                continue;
            };
            if r.placed {
                out.push(format!("the page has two rows for {id}"));
            }
            r.placed = true;
            let named: Vec<String> =
                plants.map(|p| p.split([',', ';']).map(|x| x.trim().to_string()).collect()).unwrap_or_default();
            if sorted_owned(named.clone()) != sorted_owned(r.plants.clone()) {
                out.push(format!("{id}: the page's plants {named:?}, 4.1's {:?}", r.plants));
            }
            r.configs = config.split([';', ',']).flat_map(ticked).map(String::from).collect();
            r.if_reached = config.contains("counted only if reached");
            r.scripts = ticked(scripts).into_iter().map(String::from).collect();
            let (monitors, faults, minimum) = catches(catch, id);
            if (&monitors, &faults, &minimum) != (&r.monitors, &r.faults, &r.minimum) {
                out.push(format!(
                    "{id}: the page's catches {:?}, 4.1's {:?}",
                    (monitors, faults, minimum),
                    (&r.monitors, &r.faults, &r.minimum)
                ));
            }
        }
    }
    for r in rows.iter().filter(|r| !r.placed) {
        out.push(format!("{}: the page gives it no configuration", r.id));
    }
}

/// Where `rows` and the pages differ, one line each.
fn gaps(design: &str, page: &str, rows: &[KernelPlantRow]) -> Vec<String> {
    let mut out = Vec::new();
    let mut paged = design_rows(design);
    place(page, &mut paged, &mut out);
    let ids: Vec<&str> = paged.iter().map(|p| p.id.as_str()).collect();
    let ours: Vec<&str> = rows.iter().map(|r| r.id).collect();
    if ids != ours {
        out.push(format!("the ids differ: 4.1's {ids:?}, sim's {ours:?}"));
    }
    for r in rows {
        let Some(p) = paged.iter().find(|p| p.id == r.id) else { continue };
        let id = r.id;
        let want = |what: &str, ours: Vec<String>, theirs: Vec<String>, out: &mut Vec<String>| {
            if ours != theirs {
                out.push(format!("{id}: sim's {what} {ours:?}, the pages' {theirs:?}"));
            }
        };
        want("plants", sorted(r.plants), sorted_owned(p.plants.clone()), &mut out);
        want("monitors", sorted(r.monitors), sorted_owned(p.monitors.clone()), &mut out);
        want("faults", sorted(r.faults), sorted_owned(p.faults.clone()), &mut out);
        want(
            "minimum",
            r.minimum.iter().map(|m| (*m).to_string()).collect(),
            p.minimum.iter().cloned().collect(),
            &mut out,
        );
        want("configurations", sorted(r.configs), sorted_owned(p.configs.clone()), &mut out);
        want("scripts", sorted(r.scripts), sorted_owned(p.scripts.clone()), &mut out);
        if r.if_reached != p.if_reached {
            out.push(format!("{id}: counted only if reached on one side only"));
        }
        // The row is the union of its page plants' own rows, writes-only.
        if r.plants.is_empty() {
            continue;
        }
        let own: Vec<_> = r.plants.iter().filter_map(|p| Plant::parse(p).and_then(Plant::row)).collect();
        if own.len() != r.plants.len() {
            out.push(format!("{id}: a page plant of {:?} is not built", r.plants));
            continue;
        }
        // A plant breaks its row's id, or, sitting on several rows (X5, on
        // `writer-judging.2` and `.10`), the id of one of them.
        for o in own.iter() {
            let on: Vec<&str> = rows.iter().filter(|x| x.plants.contains(&o.id)).map(|x| x.id).collect();
            if o.breaks != id && !(on.len() > 1 && on.contains(&o.breaks)) {
                out.push(format!("{id}: its plant {} breaks {}", o.id, o.breaks));
            }
        }
        let union = |f: &dyn Fn(&sim::lead::PlantRow) -> Vec<&'static str>| -> Vec<String> {
            let mut all: Vec<&str> = own.iter().flat_map(|o| f(o)).collect();
            all.sort_unstable();
            all.dedup();
            all.into_iter().map(String::from).collect()
        };
        let configs = union(&|o| if o.config.is_empty() { Vec::new() } else { vec![o.config] });
        let scripts = union(&|o| o.scenarios.iter().copied().filter(|s| SCRIPTS_WRITES_ONLY.contains(s)).collect());
        let monitors = union(&|o| o.monitors.to_vec());
        want("configurations, against its plants'", sorted(r.configs), configs, &mut out);
        want("scripts, against its plants'", sorted(r.scripts), scripts, &mut out);
        want("monitors, against its plants'", sorted(r.monitors), monitors, &mut out);
        let reached = r.plants.iter().filter_map(|p| Plant::parse(p)).any(|p| Plant::IF_REACHED.contains(&p));
        if reached != r.if_reached {
            out.push(format!("{id}: counted only if reached, but not as its plants are"));
        }
    }
    out
}

fn pages() -> (String, String) {
    (read("../kernel/DESIGN.md"), read("../../models/leader-path/README.md"))
}

#[test]
fn the_kernels_plants_are_the_pages() {
    let (design, page) = pages();
    assert_eq!(design_rows(&design).len(), 28, "4.1 lists 28 ids");
    let found = gaps(&design, &page, &KERNEL_PLANTS);
    assert!(found.is_empty(), "KERNEL_PLANTS and the pages differ:\n{}", found.join("\n"));
}

#[test]
fn each_kernel_row_runs_what_the_writes_only_reading_holds() {
    // Every part a row names exists in the writes-only reading, and the
    // stage-B plants are each carried by some row.
    for r in &KERNEL_PLANTS {
        for c in r.configs {
            assert!(Config::named(c).is_some(), "{}: no configuration {c}", r.id);
        }
        for s in r.scripts {
            assert!(SCRIPTS_WRITES_ONLY.contains(s), "{}: {s} is not a writes-only script", r.id);
        }
        if let Some(m) = r.minimum {
            assert!(MINIMA_WRITES_ONLY.contains(&m), "{}: {m} is not a writes-only minimum", r.id);
        }
        assert!(!r.configs.is_empty() || !r.scripts.is_empty(), "{}: a row runs at least one part", r.id);
        assert_eq!(r.plant(), Plant::RuleOff(r.id));
        assert_eq!(r.plant().id(), r.id, "a kernel plant is named by its id");
        assert!(KernelPlantRow::named(r.id).is_some_and(|n| n.id == r.id));
    }
    for p in Plant::STAGE_B {
        assert!(KERNEL_PLANTS.iter().any(|r| r.plants.contains(&p.id())), "{} is on no kernel row", p.id());
    }
    assert!(KERNEL_PLANTS.iter().all(|r| Plant::parse(r.id).is_none()), "a rule id is not a page plant");
    assert_eq!(PLANTS.iter().filter(|p| Plant::STAGE_B.contains(&p.plant)).count(), 21);
}

#[test]
fn the_kernel_plants_page_check_can_fail() {
    let (design, page) = pages();
    let with = |id: &str, f: &dyn Fn(KernelPlantRow) -> KernelPlantRow| -> Vec<KernelPlantRow> {
        KERNEL_PLANTS.iter().map(|&r| if r.id == id { f(r) } else { r }).collect()
    };
    // `writer-time.3` widened by `append`.
    let rows = with("writer-time.3", &|r| KernelPlantRow { monitors: &["time", "append"], ..r });
    assert_eq!(
        gaps(&design, &page, &rows),
        ["writer-time.3: sim's monitors [\"append\", \"time\"], the pages' [\"time\"]"]
    );
    // `row-store.9` without its fault.
    let rows = with("row-store.9", &|r| KernelPlantRow { faults: &[], ..r });
    assert_eq!(gaps(&design, &page, &rows), ["row-store.9: sim's faults [], the pages' [\"row-store.2\"]"]);
    // `stream-numbers.6` on `base`, not the page's `links`.
    let rows = with("stream-numbers.6", &|r| KernelPlantRow { configs: &["base"], ..r });
    assert_eq!(
        gaps(&design, &page, &rows),
        ["stream-numbers.6: sim's configurations [\"base\"], the pages' [\"links\"]"]
    );
    // `writer-judging.5` without `cut-and-replace`: the pages and its
    // plants M2r and X3 both tell.
    let rows = with("writer-judging.5", &|r| KernelPlantRow { scripts: &["gain-fold"], ..r });
    let found = gaps(&design, &page, &rows);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("writer-judging.5: sim's scripts [\"gain-fold\"]"), "{found:?}");
    // `stream-numbers.8` counted whether reached or not.
    let rows = with("stream-numbers.8", &|r| KernelPlantRow { if_reached: false, ..r });
    let found = gaps(&design, &page, &rows);
    assert!(found.iter().any(|f| f == "stream-numbers.8: counted only if reached on one side only"), "{found:?}");
    // Two rows swapped out of 4.1's order.
    let mut rows = KERNEL_PLANTS.to_vec();
    rows.swap(0, 1);
    let found = gaps(&design, &page, &rows);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("the ids differ"), "{found:?}");
}
