//! `wire`'s golden files (`crates/wire/golden`): the first line says what
//! the bytes mean, and each line after it holds hex, up to its comment.

use std::fs;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../wire/golden"))
}

/// A golden file's bytes.
pub fn golden(name: &str) -> Vec<u8> {
    golden_said(name).1
}

/// A golden file's meaning line and its bytes.
pub fn golden_said(name: &str) -> (String, Vec<u8>) {
    let text = fs::read_to_string(dir().join(format!("{name}.txt"))).unwrap();
    let mut lines = text.lines();
    let meaning = lines.next().unwrap().to_string();
    let bytes = lines
        .flat_map(|l| l.split('#').next().unwrap().split_whitespace())
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect();
    (meaning, bytes)
}

/// The names of the golden files a prefix starts, sorted.
pub fn golden_names(prefix: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().trim_end_matches(".txt").to_string())
        .filter(|n| n.starts_with(prefix))
        .collect();
    names.sort();
    names
}

/// Hex digits to bytes.
pub fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}
