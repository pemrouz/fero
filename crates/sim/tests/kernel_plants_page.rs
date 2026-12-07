//! The kernel's plants in `sim` are the ones its two pages write out.
//!
//! The kernel's design (crates/kernel/DESIGN.md, 4.1) fixes the 29 rule ids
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
//!
//! Since step D4 a second table, `KERNEL_PLANTS_CALLS`, holds the 33 rows
//! of the record with calls. The design's 4.2 ("At D4") and the page's
//! frame ("The frame of the kernel's record with calls", (b)) fix the
//! seven rows that change or are new, before any run of them; the other 26
//! are stage B's. This test holds that table to both pages the same way,
//! and holds each of its rows to the union of its stage-B row and the rows
//! of the page's plants it carries.

use std::fs;
use std::path::Path;

use sim::lead::{Config, KernelPlantRow, Plant, StreamOption, KERNEL_PLANTS, KERNEL_PLANTS_CALLS};
use sim::lead::{KERNEL_WORLD_PLANTS, MINIMA, MINIMA_WRITES_ONLY, PLANTS};
use sim::lead_kernel::BUILT;
use sim::lead_script::{SCENARIOS, SCRIPTS_WRITES_ONLY};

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
    let lines = part(design, "### 4.1 Stage B: 29 switchable ids", "### 4.2");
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

/// A cell's names, cut at commas and semicolons.
fn names(cell: &str) -> Vec<String> {
    cell.split([',', ';']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

/// The first id in backticks in each row's first cell.
fn first_ids(table: &[Vec<&str>]) -> Vec<String> {
    table.iter().map(|c| ticked(c[0]).first().copied().unwrap_or_default().to_string()).collect()
}

/// The rows the record with calls changes or adds, over stage B's. The
/// design's 4.2 ("At D4") gives each its page plants and its monitors; the
/// leader-path page's frame, (b), its configurations and scripts. A row of
/// stage B is replaced; a new id comes after 4.1's, in the table's order.
fn place_calls(design: &str, page: &str, rows: &mut Vec<Paged>, out: &mut Vec<String>) {
    let d = cells(&part(
        design,
        "*At D4, before its code and before any run of it:* no site and no id is new",
        "Their configurations and scripts are on the leader-path page",
    ));
    let p = cells(&part(page, "(b) **The rows with calls.**", "(c) **The client's and the world's plants.**"));
    if first_ids(&d) != first_ids(&p) {
        out.push(format!("the rows with calls differ: 4.2's {:?}, the page's {:?}", first_ids(&d), first_ids(&p)));
    }
    for c in &d {
        assert_eq!(c.len(), 3, "a row of 4.2's rows with calls has three cells: {c:?}");
        let id = ticked(c[0]).first().copied().unwrap_or_default().to_string();
        let (monitors, faults, minimum) = catches(c[2], &id);
        let new = Paged { id: id.clone(), plants: names(c[1]), monitors, faults, minimum, ..Paged::default() };
        match rows.iter_mut().find(|r| r.id == id) {
            Some(r) => *r = new,
            None => rows.push(new),
        }
    }
    for c in &p {
        let id = ticked(c[0]).first().copied().unwrap_or_default();
        if c.len() != 5 {
            out.push(format!("a row of the page's rows with calls has {} cells: {c:?}", c.len()));
            continue;
        }
        let Some(r) = rows.iter_mut().find(|r| r.id == id) else {
            out.push(format!("the page's rows with calls name {id}, which the design does not"));
            continue;
        };
        if r.placed {
            out.push(format!("{id}: the page's rows with calls name it, and 4.2's do not, or name it twice"));
        }
        r.placed = true;
        if sorted_owned(names(c[1])) != sorted_owned(r.plants.clone()) {
            out.push(format!("{id}: the page's plants with calls {:?}, 4.2's {:?}", names(c[1]), r.plants));
        }
        r.configs = c[2].split([';', ',']).flat_map(ticked).map(String::from).collect();
        r.if_reached = c[2].contains("counted only if reached");
        r.scripts = ticked(c[3]).into_iter().map(String::from).collect();
        let (monitors, faults, minimum) = catches(c[4], id);
        if (&monitors, &faults, &minimum) != (&r.monitors, &r.faults, &r.minimum) {
            out.push(format!(
                "{id}: the page's catches with calls {:?}, 4.2's {:?}",
                (monitors, faults, minimum),
                (&r.monitors, &r.faults, &r.minimum)
            ));
        }
    }
    for r in rows.iter().filter(|r| !r.placed) {
        out.push(format!("{}: the page's rows with calls give it no configuration", r.id));
    }
}

/// A row with calls against the rule that makes it: the union of its
/// stage-B row, if it has one, and the rows of the page's plants it
/// carries, their scripts with calls among them. It keeps its stage-B
/// row's faults and minimum, and it is counted only if reached when its
/// stage-B row is and it carries no page plant, since each of the page's
/// plants must be caught (the stage-D reading, condition 4).
fn union_calls(r: &KernelPlantRow, rows: &[KernelPlantRow], out: &mut Vec<String>) {
    let id = r.id;
    let base = KernelPlantRow::named(id);
    let own: Vec<_> = r.plants.iter().filter_map(|p| Plant::parse(p).and_then(Plant::row)).collect();
    if own.len() != r.plants.len() {
        out.push(format!("{id}: a page plant of {:?} is not built", r.plants));
        return;
    }
    for o in &own {
        let on: Vec<&str> = rows.iter().filter(|x| x.plants.contains(&o.id)).map(|x| x.id).collect();
        if o.breaks != id && !(on.len() > 1 && on.contains(&o.breaks)) {
            out.push(format!("{id}: its plant {} breaks {}", o.id, o.breaks));
        }
    }
    let join = |b: &[&'static str], f: &dyn Fn(&sim::lead::PlantRow) -> Vec<&'static str>| -> Vec<String> {
        let mut all: Vec<&str> = b.iter().copied().chain(own.iter().flat_map(|o| f(o))).collect();
        all.sort_unstable();
        all.dedup();
        all.into_iter().map(String::from).collect()
    };
    let of = |f: &dyn Fn(&KernelPlantRow) -> &'static [&'static str]| base.map_or(&[][..], f);
    let mut want = |what: &str, ours: Vec<String>, theirs: Vec<String>| {
        if ours != theirs {
            out.push(format!("{id}: sim's {what} with calls {ours:?}, its stage-B row's and its plants' {theirs:?}"));
        }
    };
    let config = |o: &sim::lead::PlantRow| if o.config.is_empty() { Vec::new() } else { vec![o.config] };
    want("configurations", sorted(r.configs), join(of(&|b| b.configs), &config));
    want("scripts", sorted(r.scripts), join(of(&|b| b.scripts), &|o| o.scenarios.to_vec()));
    want("monitors", sorted(r.monitors), join(of(&|b| b.monitors), &|o| o.monitors.to_vec()));
    want("faults", sorted(r.faults), sorted(of(&|b| b.faults)));
    want(
        "minimum",
        r.minimum.iter().map(|m| (*m).to_string()).collect(),
        base.and_then(|b| b.minimum).iter().map(|m| (*m).to_string()).collect(),
    );
    if let Some(gone) = of(&|b| b.plants).iter().find(|p| !r.plants.contains(p)) {
        out.push(format!("{id}: its stage-B plant {gone} is gone with calls"));
    }
    if r.if_reached != (base.is_some_and(|b| b.if_reached) && r.plants.is_empty()) {
        out.push(format!("{id}: counted only if reached with calls, but not as the rule gives it"));
    }
}

/// Where `rows` and the pages differ, one line each: stage B's rows, or
/// with `calls` the rows of the record with calls.
fn gaps(design: &str, page: &str, rows: &[KernelPlantRow], calls: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut paged = design_rows(design);
    place(page, &mut paged, &mut out);
    if calls {
        place_calls(design, page, &mut paged, &mut out);
    }
    let ids: Vec<&str> = paged.iter().map(|p| p.id.as_str()).collect();
    let ours: Vec<&str> = rows.iter().map(|r| r.id).collect();
    if ids != ours {
        out.push(format!("the ids differ: {}'s {ids:?}, sim's {ours:?}", if calls { "the pages" } else { "4.1" }));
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
        if calls {
            union_calls(r, rows, &mut out);
            continue;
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
    assert_eq!(design_rows(&design).len(), 29, "4.1 lists 29 ids");
    let found = gaps(&design, &page, &KERNEL_PLANTS, false);
    assert!(found.is_empty(), "KERNEL_PLANTS and the pages differ:\n{}", found.join("\n"));
}

#[test]
fn the_kernels_plants_with_calls_are_the_pages() {
    // The 33 rows of the record with calls: 4.1's 29, as the pages write
    // them or as 4.2 ("At D4") and the page's frame change them, then the
    // four ids of stage D.
    let (design, page) = pages();
    let found = gaps(&design, &page, &KERNEL_PLANTS_CALLS, true);
    assert!(found.is_empty(), "KERNEL_PLANTS_CALLS and the pages differ:\n{}", found.join("\n"));
    let ids = |rows: &[KernelPlantRow]| -> Vec<&str> { rows.iter().map(|r| r.id).collect() };
    assert_eq!(ids(&KERNEL_PLANTS_CALLS)[..29], ids(&KERNEL_PLANTS)[..], "stage B's 29, in 4.1's order");
    assert_eq!(
        ids(&KERNEL_PLANTS_CALLS)[29..],
        ["stream-numbers.12", "stream-numbers.13", "writer-judging.9", "stream-numbers.16"],
        "then stage D's four, in 4.2's order"
    );
    // 26 of stage B's rows run with calls as they are.
    let same = |a: &KernelPlantRow, b: &KernelPlantRow| format!("{a:?}") == format!("{b:?}");
    let changed: Vec<&str> =
        KERNEL_PLANTS.iter().zip(&KERNEL_PLANTS_CALLS).filter(|(a, b)| !same(a, b)).map(|(a, _)| a.id).collect();
    assert_eq!(changed, ["stream-numbers.5", "stream-numbers.8", "writer-judging.10"]);
}

#[test]
fn each_row_with_calls_runs_what_is_built_and_the_rows_carry_the_27_plants() {
    for r in &KERNEL_PLANTS_CALLS {
        for c in r.configs {
            assert!(Config::named(c).is_some(), "{}: no configuration {c}", r.id);
        }
        for s in r.scripts {
            assert!(SCENARIOS.contains(s), "{}: {s} is not one of the page's scripts", r.id);
        }
        if let Some(m) = r.minimum {
            assert!(MINIMA.iter().any(|x| x.id == m), "{}: {m} is not one of the page's minima", r.id);
        }
        assert!(!r.configs.is_empty() || !r.scripts.is_empty(), "{}: a row runs at least one part", r.id);
        assert_eq!(r.plant(), Plant::RuleOff(r.id));
        assert!(KernelPlantRow::named_in(false, r.id).is_some_and(|n| n.id == r.id));
    }
    assert!(KernelPlantRow::named_in(true, "stream-numbers.16").is_none(), "no row of stage D writes-only");
    assert_eq!(KernelPlantRow::table(true).len(), 29);
    assert_eq!(KernelPlantRow::table(false).len(), 33);
    // The page's plants that apply to the pick and run on the kernel are
    // 30 (the kernel's design, 4.4): the 35 the model ran, less the five
    // that are not plantable. 27 ride the rows, and three are the client's
    // or the world's.
    let not_plantable = [Plant::M4, Plant::M2c, Plant::M2t, Plant::S14, Plant::S09];
    let runs = |p: Plant, opt: StreamOption| Plant::BUILT.contains(&p) && p.applies(opt);
    let model: Vec<Plant> = PLANTS.iter().map(|r| r.plant).filter(|p| runs(*p, BUILT)).collect();
    assert_eq!(model.len(), 35, "the model's record ran 35 for the pick");
    let mut want: Vec<&str> = model.iter().filter(|p| !not_plantable.contains(p)).map(|p| p.id()).collect();
    let mut on_rows: Vec<&str> = KERNEL_PLANTS_CALLS.iter().flat_map(|r| r.plants.iter().copied()).collect();
    on_rows.sort_unstable();
    on_rows.dedup();
    assert_eq!(on_rows.len(), 27, "{on_rows:?}");
    let mut have = on_rows.clone();
    have.extend(KERNEL_WORLD_PLANTS.iter().map(|p| p.id()));
    have.sort_unstable();
    want.sort_unstable();
    assert_eq!(have, want, "the 30 runnable plants");
    assert!(KERNEL_WORLD_PLANTS.iter().all(|p| !on_rows.contains(&p.id())), "the three ride no row");
    // Under the control only the client's two apply.
    let control: Vec<&str> =
        KERNEL_WORLD_PLANTS.iter().filter(|p| runs(**p, StreamOption::CONTROL)).map(|p| p.id()).collect();
    assert_eq!(control, ["s01", "s02"]);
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
    // `row-version.1` widened by `judge`.
    let rows = with("row-version.1", &|r| KernelPlantRow { monitors: &["rows", "judge"], ..r });
    assert_eq!(
        gaps(&design, &page, &rows, false),
        ["row-version.1: sim's monitors [\"judge\", \"rows\"], the pages' [\"rows\"]"]
    );
    // `row-store.9` without its fault.
    let rows = with("row-store.9", &|r| KernelPlantRow { faults: &[], ..r });
    assert_eq!(gaps(&design, &page, &rows, false), ["row-store.9: sim's faults [], the pages' [\"row-store.2\"]"]);
    // `stream-numbers.6` on `base`, not the page's `links`.
    let rows = with("stream-numbers.6", &|r| KernelPlantRow { configs: &["base"], ..r });
    assert_eq!(
        gaps(&design, &page, &rows, false),
        ["stream-numbers.6: sim's configurations [\"base\"], the pages' [\"links\"]"]
    );
    // `writer-judging.5` without `cut-and-replace`: the pages and its
    // plants M2r and X3 both tell.
    let rows = with("writer-judging.5", &|r| KernelPlantRow { scripts: &["gain-fold"], ..r });
    let found = gaps(&design, &page, &rows, false);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("writer-judging.5: sim's scripts [\"gain-fold\"]"), "{found:?}");
    // `stream-numbers.8` counted whether reached or not.
    let rows = with("stream-numbers.8", &|r| KernelPlantRow { if_reached: false, ..r });
    let found = gaps(&design, &page, &rows, false);
    assert!(found.iter().any(|f| f == "stream-numbers.8: counted only if reached on one side only"), "{found:?}");
    // Two rows swapped out of 4.1's order.
    let mut rows = KERNEL_PLANTS.to_vec();
    rows.swap(0, 1);
    let found = gaps(&design, &page, &rows, false);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("the ids differ"), "{found:?}");
}

#[test]
fn the_page_check_of_the_rows_with_calls_can_fail() {
    let (design, page) = pages();
    let with = |id: &str, f: &dyn Fn(KernelPlantRow) -> KernelPlantRow| -> Vec<KernelPlantRow> {
        KERNEL_PLANTS_CALLS.iter().map(|&r| if r.id == id { f(r) } else { r }).collect()
    };
    // s19's row widened by a monitor: the pages and its plant both tell.
    let rows = with("stream-numbers.16", &|r| KernelPlantRow { monitors: &["order", "judge", "calls"], ..r });
    let found = gaps(&design, &page, &rows, true);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("stream-numbers.16: sim's monitors [\"calls\", \"judge\", \"order\"]"), "{found:?}");
    assert!(found[1].starts_with("stream-numbers.16: sim's monitors with calls"), "{found:?}");
    // `stream-numbers.5` left as stage B has it: no s03, no `tail`.
    let rows = with("stream-numbers.5", &|_| *KernelPlantRow::named("stream-numbers.5").expect("a stage-B row"));
    let found = gaps(&design, &page, &rows, true);
    assert!(found.iter().any(|f| f.starts_with("stream-numbers.5: sim's plants []")), "{found:?}");
    assert!(found.iter().any(|f| f.starts_with("stream-numbers.5: sim's configurations [\"base\"]")), "{found:?}");
    // s10's row without its own script.
    let rows = with("stream-numbers.8", &|r| KernelPlantRow { scripts: &[], ..r });
    let found = gaps(&design, &page, &rows, true);
    assert!(found.iter().any(|f| f.starts_with("stream-numbers.8: sim's scripts []")), "{found:?}");
    // s10's row counted only if reached, as at stage B.
    let rows = with("stream-numbers.8", &|r| KernelPlantRow { if_reached: true, ..r });
    let found = gaps(&design, &page, &rows, true);
    assert!(found.iter().any(|f| f == "stream-numbers.8: counted only if reached on one side only"), "{found:?}");
    assert!(found.iter().any(|f| f.ends_with("but not as the rule gives it")), "{found:?}");
    // A row of stage D left out.
    let rows: Vec<KernelPlantRow> =
        KERNEL_PLANTS_CALLS.iter().copied().filter(|r| r.id != "writer-judging.9").collect();
    let found = gaps(&design, &page, &rows, true);
    assert!(found.iter().any(|f| f.starts_with("the ids differ")), "{found:?}");
    // Stage B's table is not the record's.
    let found = gaps(&design, &page, &KERNEL_PLANTS, true);
    assert!(found.iter().any(|f| f.starts_with("the ids differ")), "{found:?}");
}
