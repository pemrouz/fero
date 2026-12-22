//! The directory's table (spec/HEAL.md 2.13 and 5.1, "the crate's table"):
//! each row one input or a few, in one state, and what the directory must
//! give. A row returns `Err` naming what it found when the directory gives
//! something else, so a planted mistake can be told by the rows it turns
//! red (tests/plants.rs).
//!
//! Every message goes in as bytes, written by `wire`'s own writers or read
//! from `wire`'s golden files, and every listing is read back by
//! `wire::link_heal::read`; four listings are held byte for byte to the
//! golden files (`heal-link-listing-addresses`, `-machines`, `-none`).

#![allow(dead_code)]

pub mod rows;

use directory::{Directory, Effect, Effects, Input, LinkNo, Named, Why};
use wire::frame::{LISTING, PING};
use wire::link_heal::{self, Link, Machine};

/// The project every row's links name, and another.
pub const P: &str = "shop";
pub const Q: &str = "other";
/// Links.
pub const L1: LinkNo = 1;
pub const L2: LinkNo = 2;
pub const L3: LinkNo = 3;
pub const L4: LinkNo = 4;
pub const L9: LinkNo = 9;
/// Addresses.
pub const A: &str = "10.0.0.7:47101";
pub const B: &str = "10.0.0.8:47101";
pub const C: &str = "10.0.0.9:47101";
/// The id of `orders` in the golden files, and an older id of the name.
pub const ID: [u8; 16] =
    [0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f];
pub const OLD: [u8; 16] = [0x11; 16];

pub type Row = fn() -> Result<(), String>;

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

/// A golden file's bytes: each line's hex, before its comment.
pub fn golden(name: &str) -> Vec<u8> {
    let path = format!("{}/../wire/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('=')) {
        let hex = line.split('#').next().unwrap_or("");
        out.extend(hex.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()));
    }
    out
}

/// A whole message's verb, flags and body, its length checked.
pub fn split(msg: &[u8]) -> Result<(u8, u8, &[u8]), String> {
    hold(msg.len() >= 6, "a message has its six bytes of head")?;
    let len = u32::from_le_bytes([msg[2], msg[3], msg[4], msg[5]]);
    same("the message's length", u64::from(len), wire::num::len64(&msg[6..]))?;
    Ok((msg[0], msg[1], &msg[6..]))
}

/// One of slice 2's link messages, whole, by `wire`'s writer.
pub fn msg(m: &Link<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    link_heal::put(&mut out, m).unwrap();
    out
}

/// A `PING`, by `wire`'s writer.
pub fn ping_msg() -> Vec<u8> {
    let mut out = Vec::new();
    wire::link::put_ping(&mut out, wire::link::Ping { clock: 1_700_000_000_000, draining: false, retiring: false })
        .unwrap();
    out
}

/// A machine as a listing gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mach {
    pub peer: u64,
    pub address: String,
    pub copies: u64,
    pub room: u8,
    pub hashes: Vec<u8>,
}

/// A machine to announce: `peer` at `address`, no hashes.
pub fn mach(peer: u64, address: &str, copies: u64, room: u8) -> Mach {
    Mach { peer, address: address.to_string(), copies, room, hashes: Vec::new() }
}

/// A table, the effects of its last step, and the steps' helpers.
pub struct T {
    pub d: Directory,
    pub fx: Effects,
}

impl T {
    /// An empty table, with `P`'s links `L1` to `L3` up.
    pub fn new() -> T {
        let mut t = T::bare();
        for l in [L1, L2, L3] {
            t.up(l, P);
        }
        t
    }

    /// An empty table, no link up.
    pub fn bare() -> T {
        T { d: Directory::new(7), fx: Effects::new() }
    }

    pub fn step(&mut self, i: Input<'_>) -> Vec<Effect> {
        self.d.step(i, &mut self.fx);
        self.fx.list.clone()
    }

    pub fn up(&mut self, link: LinkNo, project: &str) -> Vec<Effect> {
        self.step(Input::Up { link, project })
    }

    pub fn down(&mut self, link: LinkNo) -> Vec<Effect> {
        self.step(Input::Down { link })
    }

    /// A whole message on `link`.
    pub fn send(&mut self, link: LinkNo, m: &[u8]) -> Vec<Effect> {
        let (verb, flags, body) = split(m).unwrap();
        self.step(Input::Message { link, verb, flags, body })
    }

    /// `n` beats: every effect they gave, in order.
    pub fn tick(&mut self, n: u64) -> Vec<Effect> {
        let mut all = Vec::new();
        for _ in 0..n {
            all.extend(self.step(Input::Tick));
        }
        all
    }

    /// A message that must give nothing.
    pub fn quiet(&mut self, link: LinkNo, m: &[u8], what: &str) -> Result<(), String> {
        let fx = self.send(link, m);
        same(what, fx, Vec::new())
    }

    /// `ANNOUNCE` kind 1 on `link`; it gives nothing.
    pub fn announce(&mut self, link: LinkNo, name: &str, id: [u8; 16], address: &str) -> Result<(), String> {
        self.quiet(link, &msg(&Link::AnnounceResource { name, id, address }), "an announcement's effects")
    }

    /// `ANNOUNCE` kind 2 on `link`; it gives nothing.
    pub fn machine(&mut self, link: LinkNo, m: &Mach) -> Result<(), String> {
        let machine = Machine { peer: m.peer, address: &m.address, copies: m.copies, room: m.room, hashes: &m.hashes };
        self.quiet(link, &msg(&Link::AnnounceMachine(machine)), "a machine's announcement's effects")
    }

    /// `WITHDRAW` kind 1 on `link`; it gives nothing.
    pub fn withdraw(&mut self, link: LinkNo, name: &str) -> Result<(), String> {
        self.quiet(link, &msg(&Link::WithdrawResource(name)), "a withdrawal's effects")
    }

    /// `WITHDRAW` kind 2 on `link`; it gives nothing.
    pub fn withdraw_machine(&mut self, link: LinkNo) -> Result<(), String> {
        self.quiet(link, &msg(&Link::WithdrawMachine), "a machine's withdrawal's effects")
    }

    /// A `PING` on `link`; it gives nothing.
    pub fn ping(&mut self, link: LinkNo) -> Result<(), String> {
        let m = ping_msg();
        hold(m[0] == PING, "a ping's verb")?;
        self.quiet(link, &m, "a ping's effects")
    }

    /// The one message a step sent, on `link`, and nothing else.
    pub fn sent(&self, link: LinkNo) -> Result<Vec<u8>, String> {
        match self.fx.list.as_slice() {
            [Effect::Send { link: l, bytes }] if *l == link => Ok(self.fx.of(*bytes).to_vec()),
            other => Err(format!("want one message sent on link {link}, got {other:?}")),
        }
    }

    /// A `LOOKUP` of `name` on `link`: the listing's bytes, whole.
    pub fn lookup_bytes(&mut self, link: LinkNo, number: u64, name: &str) -> Result<Vec<u8>, String> {
        self.send(link, &msg(&Link::LookupResource { number, name }));
        self.sent(link)
    }

    /// A `LOOKUP` of `name` on `link`: the addresses listed, in order.
    pub fn lookup(&mut self, link: LinkNo, name: &str) -> Result<Vec<String>, String> {
        let bytes = self.lookup_bytes(link, 77, name)?;
        addresses(&bytes, 77)
    }

    /// A `LOOKUP` of the machines on `link`: the machines listed, in order.
    pub fn machines(&mut self, link: LinkNo) -> Result<Vec<Mach>, String> {
        self.send(link, &msg(&Link::LookupMachines { number: 78 }));
        let bytes = self.sent(link)?;
        machines(&bytes, 78)
    }

    /// The machines' peer ids listed on `link`.
    pub fn peers(&mut self, link: LinkNo) -> Result<Vec<u64>, String> {
        Ok(self.machines(link)?.iter().map(|m| m.peer).collect())
    }

    /// The ids the table holds for `name` in `project`, by address, in the
    /// table's order.
    pub fn ids(&self, project: &str, name: &str) -> Vec<(String, [u8; 16])> {
        self.d
            .entries()
            .filter(|v| v.project == project)
            .filter_map(|v| match v.named {
                Named::Resource { name: n, id, address } if n == name => Some((address.to_string(), id)),
                _ => None,
            })
            .collect()
    }
}

/// A `LISTING` of kind 1, read strictly: its addresses, its number held.
pub fn addresses(bytes: &[u8], number: u64) -> Result<Vec<String>, String> {
    let (verb, flags, body) = split(bytes)?;
    same("the answer's verb", verb, LISTING)?;
    match link_heal::read(verb, flags, body).map_err(|e| format!("listing: {e:?}"))? {
        Link::ListingAddresses { number: n, addresses } => {
            same("the listing's number", n, number)?;
            Ok(addresses.texts().map(str::to_string).collect())
        }
        other => Err(format!("want a listing of addresses, got {other:?}")),
    }
}

/// A `LISTING` of kind 2, read strictly: its machines, its number held.
pub fn machines(bytes: &[u8], number: u64) -> Result<Vec<Mach>, String> {
    let (verb, flags, body) = split(bytes)?;
    same("the answer's verb", verb, LISTING)?;
    match link_heal::read(verb, flags, body).map_err(|e| format!("listing: {e:?}"))? {
        Link::ListingMachines { number: n, machines } => {
            same("the listing's number", n, number)?;
            Ok(machines
                .machines()
                .map(|m| Mach {
                    peer: m.peer,
                    address: m.address.to_string(),
                    copies: m.copies,
                    room: m.room,
                    hashes: m.hashes.to_vec(),
                })
                .collect())
        }
        other => Err(format!("want a listing of machines, got {other:?}")),
    }
}

/// The addresses as owned texts.
pub fn list(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_string()).collect()
}

/// An end of `link` for silence.
pub fn silent(link: LinkNo) -> Effect {
    Effect::End { link, why: Why::Silent }
}

/// A small seeded source of numbers for the rows that draw.
pub struct Draw(u64);

impl Draw {
    pub fn new(seed: u64) -> Draw {
        Draw(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
