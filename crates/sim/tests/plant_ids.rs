//! Each leader-path plant row names the ledger id its plant breaks.
//!
//! The page's rule (models/leader-path, "The planted mistakes"): a plant is
//! named by the ledger id it breaks, or by the model's own `new:` name where
//! the ledger holds no rule of that form. The ledger's evidence names the
//! leader-path plants that show each rule, so the two can be held together:
//!
//! - a row's id that is not a `new:` name is a record of spec/ledger.json;
//! - a plant that a record's evidence names under models/leader-path is in a
//!   row naming that record's id, or the id of another record that names it
//!   there too (X5 shows two rules).
//!
//! The kernel's switches are named by ledger id, and the plants each switch
//! stands for are found by these rows, so a row that keeps an old name maps
//! a switch to no plant.

use std::fs;
use std::path::Path;

use sim::lead::PLANTS;

/// The JSON string that starts at `s[0]` (a `"`), unescaped, and the rest.
fn json_string(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.strip_prefix('"')?.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &s[i + 2..])),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| chars.next().map(|(_, h)| h)).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// The value of the next `"key":` in `s`: a string, or `None` for `null`,
/// and the text after it.
fn next_field<'a>(s: &'a str, key: &str) -> Option<(Option<String>, &'a str)> {
    let at = s.find(&format!("\"{key}\""))?;
    let rest = s[at + key.len() + 2..].trim_start().strip_prefix(':')?.trim_start();
    if let Some(after) = rest.strip_prefix("null") {
        return Some((None, after));
    }
    let (v, after) = json_string(rest)?;
    Some((Some(v), after))
}

/// Each record's id and evidence, in the ledger's order. Every record holds
/// `id` before `evidence` (spec/README.md, the fields).
fn records(text: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let mut s = text;
    while let Some((Some(id), rest)) = next_field(s, "id") {
        let (evidence, rest) = next_field(rest, "evidence").expect("a record has an evidence field after its id");
        out.push((id, evidence));
        s = rest;
    }
    out
}

/// Whether `word` stands alone in `text`, not inside a longer name.
fn has_word(text: &str, word: &str) -> bool {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back().is_some_and(is_name);
        let after = text[i + word.len()..].chars().next().is_some_and(is_name);
        !before && !after
    })
}

/// The plants among `ids` that `evidence` names in what it says of
/// models/leader-path: each part of it from `models/leader-path` to the next
/// `models/`.
fn leader_path_plants<'a>(evidence: &str, ids: &[&'a str]) -> Vec<&'a str> {
    let parts: Vec<&str> = evidence.split("models/").skip(1).filter(|p| p.starts_with("leader-path")).collect();
    ids.iter().copied().filter(|id| parts.iter().any(|p| has_word(p, id))).collect()
}

/// Every row, as (plant id, the id it breaks), that the ledger says another
/// way, as one line each.
fn misnamed(rows: &[(&str, &str)], ledger: &[(String, Option<String>)]) -> Vec<String> {
    let ids: Vec<&str> = rows.iter().map(|r| r.0).collect();
    let mut broken = Vec::new();
    for (plant, breaks) in rows {
        if !breaks.starts_with("new:") && !ledger.iter().any(|(id, _)| id == breaks) {
            broken.push(format!("{plant} names {breaks}, which the ledger does not hold"));
        }
        let named: Vec<&str> = ledger
            .iter()
            .filter(|(_, e)| e.as_deref().is_some_and(|e| leader_path_plants(e, &ids).contains(plant)))
            .map(|(id, _)| id.as_str())
            .collect();
        if !named.is_empty() && !named.contains(breaks) {
            broken.push(format!("{plant} names {breaks}, but the ledger names it as evidence of {}", named.join(", ")));
        }
    }
    broken
}

fn ledger() -> Vec<(String, Option<String>)> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/ledger.json");
    let ledger = records(&fs::read_to_string(file).expect("spec/ledger.json"));
    assert!(ledger.len() > 800, "read only {} ledger records", ledger.len());
    ledger
}

#[test]
fn each_plant_row_names_the_ledger_id_it_breaks() {
    let rows: Vec<(&str, &str)> = PLANTS.iter().map(|r| (r.id, r.breaks)).collect();
    let broken = misnamed(&rows, &ledger());
    assert!(broken.is_empty(), "plant rows that do not name the ledger id they break:\n{}", broken.join("\n"));
}

#[test]
fn the_plant_id_check_can_fail() {
    let ledger = ledger();
    // The rows as they stood before 2026-12-03: five plants the ledger holds
    // the rule of, named by the model's own name or a clause since split off.
    let old = [
        ("s01", "new:number.rechain"),
        ("s02", "new:number.rechain"),
        ("s09", "new:run.stream"),
        ("s13", "new:run.stream"),
        ("s17", "route-forward.1"),
    ];
    let rows: Vec<(&str, &str)> =
        PLANTS.iter().map(|r| old.iter().find(|o| o.0 == r.id).map_or((r.id, r.breaks), |o| *o)).collect();
    let broken = misnamed(&rows, &ledger);
    for (plant, _) in old {
        assert!(broken.iter().any(|b| b.starts_with(&format!("{plant} "))), "not seen: {plant}");
    }
    assert_eq!(broken.len(), old.len(), "{broken:?}");
    // An id the ledger does not hold, which also leaves the ledger's own id
    // for G3 unnamed; a plant the ledger shows under another id. X5 is shown
    // under two ids, so either may name it.
    let rows = [("G3", "judged-writes.99"), ("X5", "writer-judging.10"), ("D1", "writer-judging.3")];
    let broken = misnamed(&rows, &ledger);
    assert_eq!(broken.len(), 3, "{broken:?}");
    assert!(broken[0].starts_with("G3 ") && broken[0].contains("does not hold"), "{broken:?}");
    assert!(broken[1].starts_with("G3 ") && broken[1].ends_with("as evidence of judged-writes.6"), "{broken:?}");
    assert!(broken[2].starts_with("D1 ") && broken[2].ends_with("as evidence of writer-judging.11"), "{broken:?}");
    // The reader takes escapes and `null`, and a name inside a longer one is
    // not the name.
    let text = r#"[{"id":"a.1","evidence":"models/leader-path (plant M1p \"x\")"},{"id":"b.2","evidence":null}]"#;
    let got = records(text);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].1.as_deref(), Some(r#"models/leader-path (plant M1p "x")"#));
    assert_eq!(got[1], (String::from("b.2"), None));
    assert_eq!(leader_path_plants(got[0].1.as_deref().unwrap_or_default(), &["M1", "M1p"]), ["M1p"]);
    assert!(leader_path_plants("models/call-stream (plant s01); E-20", &["s01"]).is_empty());
}
