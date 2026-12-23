//! System records' bytes, as a log holds them (SHAPES 8), written by
//! `wire`'s own writers. A test's folder loads this file by its path; the
//! records each world fills in its own way are in its folder.

#![allow(dead_code)]

use wire::system::{put_placement, put_record, put_settings_taken, put_version, put_version_taken};

/// A system record's bytes around `body`.
pub fn record(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_record(&mut out, body, &[]);
    out
}

/// A group's placement record.
pub fn placement(peers: &[u64]) -> Vec<u8> {
    let mut body = Vec::new();
    put_placement(&mut body, peers);
    record(&body)
}

/// The version record.
pub fn version(v: u8) -> Vec<u8> {
    let mut body = Vec::new();
    put_version(&mut body, v);
    record(&body)
}

/// A resource version taken up.
pub fn version_taken(v: u8) -> Vec<u8> {
    let mut body = Vec::new();
    put_version_taken(&mut body, v);
    record(&body)
}

/// A settings version taken up.
pub fn settings_taken(v: u64) -> Vec<u8> {
    let mut body = Vec::new();
    put_settings_taken(&mut body, v);
    record(&body)
}
