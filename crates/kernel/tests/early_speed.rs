//! The front's answer to a resource check of a name not open here
//! (spec/HEAL.md 2.13, "An open that comes too early"). A reading, never a
//! bar.
//!
//! A Node with no resource open takes one frame of 64 hints from a client
//! link, each with the check of one name, and answers each. The cases:
//! - `held`: a name the journal held at boot, so each hint is answered
//!   `retry`;
//! - `other`: a name it did not hold, so each is answered `wrong-cluster`.
//!
//! The yardstick of each is the other, so the line shows what the look in
//! the held ids adds. Printed in nanoseconds a hint. With the `tally`
//! feature it prints how much Node's room grew in the five rounds: the look
//! makes no heap call, and the answer's frame is one for the 64, in both.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test early_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

use kernel::{name_hash, Dials, Node, NodeIn, NodeOpts, NodeOut, Tape};
use wire::answer::Member;
use wire::ask::{begin_ask, AskHead, AskKind, Check, NO_PATH};
use wire::frame::{self, end_message};
use wire::link::{put_hello, Hello};

#[path = "common/timing.rs"]
mod timing;
use timing::{places, shown, time, timed, WARM};

const PROJECT: &str = "shop";
const ME: [u8; 16] = [1; 16];
const ONE: [Member<'static>; 1] = [Member { peer: 1, id: ME, address: "a:1" }];
const CLIENT: u32 = 7;
const HINTS: u32 = 64;
/// The frames a run steps.
const FRAMES: u32 = 2_000;

/// One frame of [`HINTS`] hints, each with the check of `name`.
fn frame_of(name: &str) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    for ask in 0..u64::from(HINTS) {
        let head = AskHead {
            ask,
            kind: AskKind::Hint,
            resource: [0; 16],
            check: Some(Check { name, version: 1, incarnation: 0 }),
            stream: 1,
            number: 0,
            floor: 0,
            copy: 0,
            call_id: 0,
            time_left: 0,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 0,
        };
        let at = begin_ask(&mut f, &head);
        end_message(&mut f, at, 0).unwrap();
    }
    frame::seal(&mut f, 1, &[]).unwrap();
    f
}

/// A Node and what it steps with.
struct World {
    node: Node,
    tape: Tape,
    out: NodeOut,
}

impl World {
    /// [`FRAMES`] steps of `f`: tenths of a nanosecond a hint.
    fn run(&mut self, f: &[u8]) -> u128 {
        timed(FRAMES, |_| {
            self.node.step(NodeIn::Frame { link: CLIENT, bytes: f }, &mut self.tape, &mut self.out);
            assert_eq!(self.out.frames.len(), 1);
        }) / u128::from(HINTS)
    }

    #[cfg(feature = "tally")]
    fn room(&self) -> u64 {
        let (a, b, c) = self.node.room();
        a + b + c
    }

    #[cfg(not(feature = "tally"))]
    fn room(&self) -> u64 {
        0
    }
}

#[test]
#[ignore = "a timed reading: run it alone"]
fn early_speed() {
    let held = [kernel::Known::kept("later", name_hash(PROJECT, "later"))];
    let o = NodeOpts {
        project: PROJECT,
        member: ME,
        disk: ME,
        seed: [2; 16],
        index_key: kernel::index::Key::FIXED,
        members: &ONE,
        disks: &[],
        dials: flow::Dials::default(),
        fresh_ms: 20,
        session_ms: 1_500,
        election_ms: 10,
        consensus: Dials::default(),
        threads: kernel::Threads::One,
        ids: &held,
        one_box: true,
    };
    let mut w = World { node: Node::new(&o), tape: Tape::off(), out: NodeOut::default() };
    let mut hello = Vec::new();
    put_hello(&mut hello, &Hello { lowest: 1, ..Hello::client(PROJECT, 1, [5; 16]) }).unwrap();
    w.node.step(NodeIn::LinkUp { link: CLIENT, hello: &hello[6..] }, &mut w.tape, &mut w.out);
    let later = frame_of("later");
    let other = frame_of("other");
    let r = time(&mut w, WARM, World::room, |w| w.run(&later), |w| w.run(&other));
    println!(
        "early held: {} ns a hint, other {} ns, ratio {}, room grew {}, warmed {}",
        shown(r.case),
        shown(r.yard),
        places(r.ratio),
        r.grew,
        r.warmed
    );
}
