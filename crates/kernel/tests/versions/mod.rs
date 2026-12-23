//! The versions' rows (spec/HEAL.md 2.14, step G10's kernel half): each
//! row a few records into the home table and a group's own, what each
//! machine said, and a build, and what the gate, the raises, the take-up
//! and the checks at a join and an open must give. A row returns `Err`
//! naming what it found when something else comes out, so a planted
//! mistake can be told by the rows it turns red
//! (`tests/version_plants.rs`).
//!
//! Apart from the rows, [`world`] runs copies drawn at random, each with
//! a build that says what it can run, through raises asked at any time,
//! alters of the gate and copies down and back on old code, and holds the
//! page's properties on every run, read from the world's own truth.

#![allow(dead_code)]

pub mod rows;
pub mod world;

use kernel::heal::Codes;
use kernel::version::{Build, Pair};
use wire::system::{put_fold, put_settings, put_settings_taken, put_version, put_version_taken, Gate, Settings};

pub use crate::heals::{hold, same, Row};
use crate::heals::{peer, record, Built, HASH};

/// The new build's code hash, beside the allowed [`HASH`].
pub const NEW: [u8; 16] = [0x6b; 16];

/// A version record (SHAPES 8, code 3).
#[must_use]
pub fn version(v: u8) -> Vec<u8> {
    let mut body = Vec::new();
    put_version(&mut body, v);
    record(&body)
}

/// A take-up of a resource version (code 6).
#[must_use]
pub fn version_taken(v: u8) -> Vec<u8> {
    let mut body = Vec::new();
    put_version_taken(&mut body, v);
    record(&body)
}

/// A take-up of a settings version (code 129).
#[must_use]
pub fn settings_taken(v: u64) -> Vec<u8> {
    let mut body = Vec::new();
    put_settings_taken(&mut body, v);
    record(&body)
}

/// A fold record (code 4).
#[must_use]
pub fn fold(pair: Pair) -> Vec<u8> {
    let mut body = Vec::new();
    put_fold(&mut body, pair.0, pair.1);
    record(&body)
}

/// The options every row's settings hold: an empty object.
pub const OPTIONS: [u8; 2] = [wire::value::OBJECT, 0];

/// A settings record (code 128): `version`, the empty object's options,
/// `hashes`, the gate read-only with `why` when given.
#[must_use]
pub fn settings(version: u64, hashes: &[u8], why: Option<&str>) -> Vec<u8> {
    let gate = why.map_or(Gate::Open, Gate::ReadOnly);
    let mut body = Vec::new();
    put_settings(&mut body, &Settings { version, options: &OPTIONS, hashes, gate });
    record(&body)
}

/// The settings record as the home table holds it, from its bytes.
#[must_use]
pub fn held_settings(version: u64, hashes: &[u8], why: Option<&str>) -> kernel::home::Settings {
    let mut home = kernel::home::Home::new();
    home.apply(1, &settings(version, hashes, why)).expect("a settings record");
    home.settings().expect("the settings").clone()
}

/// A build of versions `lowest` to `highest` and the fold `(1, 1)`.
#[must_use]
pub fn build(lowest: u8, highest: u8) -> Build {
    Build::new(lowest, highest, &[(1, 1)])
}

/// The world's machine `l`'s server number.
#[must_use]
pub fn row_of(b: &Built, l: u8) -> u32 {
    b.machines.server(peer(l)).expect("a row")
}

/// Every machine of `b`'s world, this server's row 0 among them, says it
/// speaks versions 1 to `highest` and runs `folds`.
pub fn all_say(b: &mut Built, letters: &[u8], highest: u8, folds: &[Pair]) {
    for &l in letters {
        let n = if l == crate::heals::A { 0 } else { row_of(b, l) };
        b.codes.spoke(n, 1, highest, folds);
    }
}

/// A fresh table that knows no machine's words.
#[must_use]
pub fn no_words() -> Codes {
    Codes::new()
}

/// The new hash and the allowed one, back to back.
#[must_use]
pub fn both() -> Vec<u8> {
    let mut h = HASH.to_vec();
    h.extend_from_slice(&NEW);
    h
}
