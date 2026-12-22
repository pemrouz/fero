//! The table's room, counted: a lookup takes none, and a table that keeps
//! the same size through announcements, withdrawals, takeovers, leaves,
//! returns and beats stops taking room once warm. A slot freed is used
//! again, with the room its texts had, so the table warms until each slot
//! has held the largest texts it will hold, and each list of the wheel of
//! beats the most links it will hold.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! the kernel's `tests/alloc.rs` says). `Directory::room` stands in: it
//! sums what the table's lists and texts hold, and `Effects` keeps its
//! room from step to step, so a heap call that grows one shows as more
//! room.

mod common;

use common::{msg, ping_msg, split};
use directory::{Directory, Effects, Input, LinkNo};
use wire::link_heal::{Link, Machine};

fn send(d: &mut Directory, fx: &mut Effects, link: LinkNo, m: &[u8]) {
    let (verb, flags, body) = split(m).unwrap();
    d.step(Input::Message { link, verb, flags, body }, fx);
}

fn announce(d: &mut Directory, fx: &mut Effects, link: LinkNo, name: &str, address: &str) {
    send(d, fx, link, &msg(&Link::AnnounceResource { name, id: [1; 16], address }));
}

fn machine(d: &mut Directory, fx: &mut Effects, link: LinkNo, peer: u64, address: &str) {
    let m = Machine { peer, address, copies: 3, room: 9, hashes: &[7; 32] };
    send(d, fx, link, &msg(&Link::AnnounceMachine(m)));
}

/// `links` links in two projects, each announcing `per` names at its own
/// address and one machine.
fn warm(links: u32, per: u32) -> (Directory, Effects) {
    let mut d = Directory::new(3);
    let mut fx = Effects::new();
    for l in 0..links {
        d.step(Input::Up { link: l, project: if l % 2 == 0 { "a" } else { "b" } }, &mut fx);
        let address = format!("10.1.{}.{}:47101", l / 256, l % 256);
        for n in 0..per {
            announce(&mut d, &mut fx, l, &format!("name-{n}"), &address);
        }
        machine(&mut d, &mut fx, l, u64::from(l), &address);
    }
    (d, fx)
}

#[test]
fn a_lookup_takes_no_room() {
    let (mut d, mut fx) = warm(40, 50);
    assert_eq!(d.counts().resources, 2_000);
    let asks: Vec<Vec<u8>> = (0..60)
        .map(|n| msg(&Link::LookupResource { number: n, name: &format!("name-{n}") }))
        .chain([msg(&Link::LookupMachines { number: 9 })])
        .collect();
    // One round to warm the effects' room, then none may grow.
    for m in &asks {
        send(&mut d, &mut fx, 0, m);
    }
    let room = d.room();
    let (list, bytes) = (fx.list.capacity(), fx.bytes.capacity());
    for _ in 0..50 {
        for m in &asks {
            send(&mut d, &mut fx, 0, m);
            assert!(fx.list.len() == 1, "a lookup is answered");
        }
    }
    assert_eq!(d.room(), room, "the table's room after lookups");
    assert_eq!((fx.list.capacity(), fx.bytes.capacity()), (list, bytes), "the effects' room after lookups");
}

#[test]
fn a_steady_table_stops_taking_room() {
    let links: u32 = 30;
    let (mut d, mut fx) = warm(links, 20);
    let ping = ping_msg();
    let mut room = Vec::new();
    for round in 0..200u32 {
        for l in 0..links {
            let address = format!("10.1.{}.{}:47101", l / 256, l % 256);
            let other = (l + 2) % links;
            match (round + l) % 6 {
                // A name goes and comes back.
                0 => {
                    send(&mut d, &mut fx, l, &msg(&Link::WithdrawResource("name-3")));
                    announce(&mut d, &mut fx, l, "name-3", &address);
                }
                // Another link of the project takes an entry over, and gives it back.
                1 => {
                    let theirs = format!("10.1.{}.{}:47101", other / 256, other % 256);
                    announce(&mut d, &mut fx, l, "name-4", &theirs);
                    announce(&mut d, &mut fx, other, "name-4", &theirs);
                }
                // The link's machine goes and comes back.
                2 => {
                    send(&mut d, &mut fx, l, &msg(&Link::WithdrawMachine));
                    machine(&mut d, &mut fx, l, u64::from(l), &address);
                }
                // The link leaves and comes back with its names.
                3 => {
                    d.step(Input::Down { link: l }, &mut fx);
                    d.step(Input::Up { link: l, project: if l % 2 == 0 { "a" } else { "b" } }, &mut fx);
                    for n in 0..20 {
                        announce(&mut d, &mut fx, l, &format!("name-{n}"), &address);
                    }
                    machine(&mut d, &mut fx, l, u64::from(l), &address);
                }
                _ => send(&mut d, &mut fx, l, &ping),
            }
        }
        d.step(Input::Tick, &mut fx);
        assert_eq!(d.counts().links, u64::from(links), "no link fell silent");
        room.push(d.room());
    }
    let warm = room[room.len() / 2];
    assert!(room[room.len() / 2..].iter().all(|r| *r == warm), "the table's room once warm: {room:?}");
}

/// A link that leaves and comes back again and again within one beat takes
/// no room: its slot, used again, goes on the beat's list of links heard
/// once. (As first built, each return put it on the list again, so the
/// list grew with every return until its beat came round.)
#[test]
fn a_link_that_returns_in_one_beat_takes_no_room() {
    let (mut d, mut fx) = warm(8, 3);
    let mut room = Vec::new();
    for round in 0..2_000u32 {
        let l = round % 8;
        d.step(Input::Down { link: l }, &mut fx);
        d.step(Input::Up { link: l, project: if l % 2 == 0 { "a" } else { "b" } }, &mut fx);
        if round % 100 == 99 {
            room.push(d.room());
        }
    }
    assert!(room.iter().all(|r| *r == room[0]), "the table's room while links return: {room:?}");
}
