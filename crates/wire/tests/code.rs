//! `wire::code` against the page: SHAPES 11.7's table is read from the page
//! and the constants from the source, so neither is written out here.

use std::fs;
use std::path::Path;

fn text(at: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(at)).unwrap()
}

/// 11.7's codes: each number with its name.
fn page() -> Vec<(u8, String)> {
    let page = text("../../spec/SHAPES.md");
    let section = page.split("\n### 11.7 Refusal codes\n").nth(1).expect("SHAPES 11.7");
    let rows = section
        .split("\n### ")
        .next()
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("| ") && l[2..].starts_with(|c: char| c.is_ascii_digit()));
    let cells = rows.flat_map(|row| row.trim_matches('|').rsplit('|').next().unwrap().trim().split(", "));
    let codes = cells.map(|item| {
        let (number, name) = item.split_once(' ').unwrap_or_else(|| panic!("a code of SHAPES 11.7: {item}"));
        (number.parse().unwrap(), name.trim_matches('`').to_string())
    });
    codes.collect()
}

#[test]
fn each_constant_is_the_number_the_page_gives_its_name() {
    let page = page();
    let source = text("src/code.rs");
    let mut read = 0;
    for l in source.lines().filter_map(|l| l.strip_prefix("pub const ")) {
        let Some((name, number)) = l.trim_end_matches(';').split_once(": u8 = ") else { continue };
        let number: u8 = number.parse().unwrap();
        let want = if number == 0 { "done" } else { &page.iter().find(|c| c.0 == number).unwrap().1 };
        assert_eq!(name.to_lowercase().replace('_', "-"), want, "{number}");
        read += 1;
    }
    assert!(read > 30, "the constants were not read: {read}");
}

#[test]
fn a_code_is_named_when_it_is_done_or_on_the_page() {
    let page = page();
    assert_eq!(page.len(), 77);
    for code in 0..=u8::MAX {
        assert_eq!(wire::code::is_named(code), code == 0 || page.iter().any(|c| c.0 == code), "code {code}");
    }
}
