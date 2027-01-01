//! What a world holds back on its way to a client (spec/WORLD.md 9): each
//! lane keeps its order, whatever comes, and two lanes come in either.

use solo::shuffle::Shuffle;
use wire::flow::{put_sub, STATE, WHOLE};
use wire::frame::{self, DELTA, END, SNAP, VERSION};
use wire::num::{put_varint, Reader};

/// Link, subscription, and the message's place among all.
type Told = (u32, u64, u64);

/// Two links, on each two subscriptions to group 0 and one to group 1.
const SUBS: [(u64, u16); 3] = [(1, 0), (2, 0), (3, 1)];
const LINKS: [u32; 2] = [1, 2];

fn frame_of(put: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    put(&mut f);
    frame::seal(&mut f, VERSION, &[]).unwrap();
    f
}

fn shuffle(seed: u64) -> Shuffle {
    let mut s = Shuffle::default();
    s.on(seed);
    for link in LINKS {
        for (sub, group) in SUBS {
            s.asked(link, &frame_of(|f| put_sub(f, sub, &[7; 16], WHOLE, STATE, group, &[], None).unwrap()));
        }
    }
    s
}

/// A frame of messages, each its verb, its subscription and its place.
fn told(messages: &[(u8, u64, u64)]) -> Vec<u8> {
    frame_of(|f| {
        for &(verb, sub, at) in messages {
            let m = frame::begin_message(f, verb, 0);
            put_varint(f, sub);
            put_varint(f, at);
            frame::end_message(f, m, 0).unwrap();
        }
    })
}

fn read(link: u32, bytes: &[u8], into: &mut Vec<Told>) {
    if bytes.is_empty() {
        return;
    }
    for m in frame::messages(bytes) {
        let mut r = Reader::new(m.body);
        into.push((link, r.varint().unwrap(), r.varint().unwrap()));
    }
}

/// 300 seeds of 60 frames, of changes, pictures, ends and messages of no
/// lane, with a lane let go now and then: each message comes once, each
/// lane's in the order they were sent, and one of no lane at once.
#[test]
fn a_lane_keeps_its_order_and_loses_nothing() {
    for seed in 0..300 {
        let mut s = shuffle(seed);
        let mut n = seed;
        let mut draw = |of: u64| {
            n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (n >> 33) % of
        };
        let (mut sent, mut came, mut at) = (Vec::new(), Vec::new(), 0);
        for _ in 0..60 {
            let link = LINKS[usize::try_from(draw(2)).unwrap()];
            let mut messages = Vec::new();
            for _ in 0..=draw(3) {
                at += 1;
                // Subscription 9 was never asked for: it has no lane.
                let sub = [1, 2, 3, 9][usize::try_from(draw(4)).unwrap()];
                messages.push(([DELTA, DELTA, DELTA, SNAP, END][usize::try_from(draw(5)).unwrap()], sub, at));
                sent.push((link, sub, at));
            }
            let before = came.len();
            read(link, &s.part(link, told(&messages)), &mut came);
            for &(_, _, at) in messages.iter().filter(|m| m.1 == 9) {
                assert!(came[before..].contains(&(link, 9, at)), "seed {seed}: a message of no lane waits");
            }
            if draw(4) == 0 {
                if let Some((link, bytes)) = s.loosen() {
                    read(link, &bytes, &mut came);
                }
            }
        }
        while let Some((link, bytes)) = s.loosen() {
            read(link, &bytes, &mut came);
        }
        let group = |sub: u64| SUBS.iter().find(|x| x.0 == sub).map(|x| x.1);
        for link in LINKS {
            for lane in [Some(0), Some(1), None] {
                let of = |all: &[Told]| {
                    all.iter().filter(|t| t.0 == link && group(t.1) == lane).copied().collect::<Vec<_>>()
                };
                assert_eq!(of(&came), of(&sent), "seed {seed}: link {link}, group {lane:?}");
            }
        }
    }
}

/// A change of one group and then one of the other come the other way round
/// in three seeds of eight, whichever group is first: the first held and the
/// second not, or both held and the second let go first.
#[test]
fn two_lanes_come_in_either_order() {
    for (first, second) in [(1, 3), (3, 1)] {
        let mut turned = 0;
        for seed in 0..1_000 {
            let mut s = shuffle(seed);
            let mut came = Vec::new();
            for (at, sub) in [first, second].into_iter().enumerate() {
                read(1, &s.part(1, told(&[(DELTA, sub, u64::try_from(at).unwrap())])), &mut came);
            }
            while let Some((link, bytes)) = s.loosen() {
                read(link, &bytes, &mut came);
            }
            turned += u32::from(came[0].1 == second);
        }
        assert!((320..=430).contains(&turned), "{first} then {second}: {turned} of 1,000 the other way round");
    }
}
