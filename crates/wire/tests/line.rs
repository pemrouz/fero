//! `wire::line` against the page: the numbers of SHAPES 10.1's calls,
//! 10.3's items and 10.5's rows are read from the page and the constants
//! from the source, so neither is written out here. A constant's doc starts
//! with the page's words for it, in backticks.

use std::fs;
use std::path::Path;

fn text(at: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(at)).unwrap()
}

/// A section of the page, up to the next.
fn section(title: &str) -> String {
    let page = text("../../spec/SHAPES.md");
    let from = page.split(&format!("\n### {title}\n")).nth(1).unwrap_or_else(|| panic!("SHAPES {title}"));
    from.split("\n### ").next().unwrap().to_string()
}

/// A module's constants: each one's number and its doc's words in the first
/// backticks.
fn constants(module: &str) -> Vec<(u8, String)> {
    let source = text("src/line.rs");
    let body = source.split(&format!("\npub mod {module} {{\n")).nth(1).unwrap().split("\n}\n").next().unwrap();
    let mut out = Vec::new();
    let mut words = None;
    for l in body.lines().map(str::trim) {
        if let Some(doc) = l.strip_prefix("/// `") {
            words = words.or(doc.split('`').next().map(str::to_string));
        } else if let Some(c) = l.strip_prefix("pub const ").filter(|c| !c.starts_with("fn ")) {
            let number = c.trim_end_matches(';').rsplit(' ').next().unwrap().parse().unwrap();
            out.push((number, words.take().unwrap_or_else(|| panic!("{c} has no words of the page"))));
        }
    }
    out
}

#[test]
fn the_calls_are_the_page_s() {
    let page = section("10.1 The calls");
    let rows = page.lines().filter_map(|l| {
        let mut cells = l.strip_prefix("| ")?.split(" | ");
        Some((cells.next()?.parse().ok()?, cells.next()?.to_string()))
    });
    assert_eq!(constants("call"), rows.collect::<Vec<(u8, String)>>());
}

#[test]
fn each_item_kind_is_the_page_s() {
    let page = section("10.3 Items coming up");
    let named: Vec<&str> = page.lines().filter_map(|l| l.strip_prefix("| ")?.split(" | ").next()).collect();
    let items = constants("item");
    assert!(items.len() > 9, "the constants were not read: {items:?}");
    for (number, words) in items {
        assert!(named.contains(&format!("{number} {words}").as_str()), "{number} {words} is not on the page");
    }
}

#[test]
fn each_health_row_s_kind_is_the_page_s() {
    let page = section("10.5 Health");
    let row = page.lines().find(|l| l.starts_with("| 1 | row kind |")).expect("the row kinds");
    let rows = constants("health");
    assert_eq!(rows.len(), 5);
    for (number, words) in rows {
        assert!(row.contains(&format!("{number} {words}")), "{number} {words} is not on the page");
    }
}
