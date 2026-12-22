//! The table of machines' rows (spec/HEAL.md 2.1 and 2.5, step G4's
//! kernel half): each row a few inputs to `kernel::members::Machines` and
//! what the table must give. A row returns `Err` naming what it found when
//! the table gives something else, so a planted mistake can be told by the
//! rows it turns red (`tests/members_plants.rs`).
//!
//! A members record goes in as bytes, written by `wire`'s own writer and
//! read back by `wire`'s reader of a system record, and a directory's
//! listing the same way; a peer id is worked out here from SHAPES 2's
//! words, not by the kernel's function.

#![allow(dead_code)]

pub mod rows;

use kernel::members::{Change, Fx, Host, Machines, Opts, Who};
use wire::link_heal::{self, Link, List, Machine as Listed};
use wire::system::{put_members, put_record, Body, Member as Listed5, Members};
use wire::Reader;

/// `evict.after`, 10 minutes; a dial's time; `ping.ms`; in milliseconds.
pub const EVICT: u64 = 600_000;
pub const DIAL: u64 = 1_000;
pub const PING: u64 = 100;
/// The steady clock at the first tick of each row's life.
pub const T0: u64 = 7_000_000;

/// This server's address, and two that `hosts` names.
pub const A1: &str = "127.0.0.1:7001";
pub const A2: &str = "127.0.0.1:7002";
pub const A3: &str = "127.0.0.1:7003";

/// A member name: sixteen bytes of `k`. The lower `k`, the lower name.
pub const fn name(k: u8) -> [u8; 16] {
    [k; 16]
}

/// A machine: member name `k` and a disk id of sixteen bytes of `d`.
pub const fn who(k: u8, d: u8) -> Who {
    Who { name: name(k), disk: [d; 16] }
}

/// The machines `hosts` names: this server (1) and 2 and 3.
pub const HOSTS: [Host<'static>; 3] =
    [Host { name: name(1), address: A1 }, Host { name: name(2), address: A2 }, Host { name: name(3), address: A3 }];

/// A peer id as SHAPES 2 draws it: FNV-1a 64 over the member name's 16
/// bytes, then the disk id's 16 bytes.
pub fn peer(w: Who) -> u64 {
    w.name
        .iter()
        .chain(&w.disk)
        .fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The table of machine `me`, with no tick yet.
pub fn unclocked(me: Who) -> (Machines, Fx) {
    let address = if me.name == name(1) { A1 } else { A2 };
    (Machines::new(&Opts { me, address, hosts: &HOSTS, evict_ms: EVICT, dial_ms: DIAL }), Fx::new())
}

/// This server, machine 1 on disk 1, its table at its first tick.
pub fn table() -> (Machines, Fx) {
    let (mut t, mut fx) = unclocked(who(1, 1));
    t.tick(T0, &mut fx);
    (t, fx)
}

/// A link up, its number checked: `Err` naming what came instead.
pub fn up(t: &mut Machines, fx: &mut Fx, link: u32, here: bool, w: Who, now: u64) -> Result<u32, String> {
    t.up(link, here, w, now, fx).map_err(|e| format!("a HELLO of {w:?} on link {link} refused: {e:?}"))
}

/// A members record's bytes, as a home log holds it: each machine with its
/// address and whether it is gone, rising by peer id as the record must;
/// `peer` given apart, so a row can name a wrong one.
pub fn record(members: &[(u64, Who, &str, bool)]) -> Vec<u8> {
    let mut list: Vec<Listed5<'_>> = members
        .iter()
        .map(|&(peer, w, address, gone)| Listed5 { peer, name: w.name, disk: w.disk, address, gone })
        .collect();
    list.sort_by_key(|m| m.peer);
    let mut body = Vec::new();
    put_members(&mut body, &list);
    let mut out = Vec::new();
    put_record(&mut out, &body, &[]);
    out
}

/// The members a record's bytes hold, read by `wire`.
pub fn members(bytes: &[u8]) -> Members<'_> {
    match Reader::new(bytes).system_record().expect("a members record reads").body {
        Body::Members(m) => m,
        other => panic!("a members record, not {other:?}"),
    }
}

/// A listing of machines' message bytes: each peer id, address, copies
/// and room.
pub fn listing(machines: &[(u64, &str, u64, u8)]) -> Vec<u8> {
    let list: Vec<Listed<'_>> = machines
        .iter()
        .map(|&(peer, address, copies, room)| Listed { peer, address, copies, room, hashes: &[] })
        .collect();
    let mut out = Vec::new();
    link_heal::put_listing_machines(&mut out, 4, &list).unwrap();
    out
}

/// The machines a listing's message bytes hold, read by `wire`.
pub fn listed(bytes: &[u8]) -> List<'_> {
    match link_heal::read(bytes[0], bytes[1], &bytes[6..]).expect("a listing reads") {
        Link::ListingMachines { machines, .. } => machines,
        other => panic!("a listing of machines, not {other:?}"),
    }
}

/// A check: `Err(what)` when false.
pub fn hold(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(what.to_string())
    }
}

/// `Err` with both sides when they differ.
pub fn same<X: core::fmt::Debug + PartialEq>(what: &str, got: X, want: X) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what}: got {got:?}, want {want:?}"))
    }
}

/// The changes the table told since `fx` was last cleared, then cleared.
pub fn told(fx: &mut Fx) -> Vec<Change> {
    let c = fx.changes.clone();
    fx.clear();
    c
}

pub type Row = fn() -> Result<(), String>;
