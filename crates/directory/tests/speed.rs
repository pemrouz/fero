//! The directory's timed reading (spec/HEAL.md 2.13; step G7: a lookup
//! and an announcement are hot paths): inputs a second on tables of 1,000
//! and 100,000 resource entries. A reading, never a bar: every number it
//! prints is provisional until the quiet machine reads it.
//!
//! Its frame. Each table: 200 links in 50 projects of 4, each link
//! announcing the same `entries / 200` names at its own address, so each
//! name has 4 addresses, and one machine; so `entries` resource entries
//! and 200 machines in all. Every case's inputs are made as bytes before
//! the clock starts. The cases, each run once to warm and then 3 times,
//! the median printed:
//! - `fill`: the table made from empty (the links up, every announcement);
//! - `announce again`: each entry announced again on its own link;
//! - `take over`: each entry announced by the next link of its project at
//!   its address, then by its own link again, each a take-over;
//! - `withdraw, announce`: each entry withdrawn and announced again;
//! - `lookup, 4 found` and `lookup, none`: a name of the project, and a
//!   name no one announced;
//! - `lookup machines, 4`: the project's machines;
//! - `ping`: a `PING` on each link;
//! - `beat`: a beat that looks at the 200 links heard 20 beats before,
//!   each link pinged between beats off the clock;
//! - `leave, return`: each link down, up again and its names and machine
//!   announced again.
//!
//! Beside each time, the room the case grew in its 3 timed runs
//! (`Directory::room`), the stand-in for a heap call counted that
//! tests/room.rs explains.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p directory --test speed -- --ignored --nocapture`.

use core::time::Duration;
use std::time::Instant;

use directory::{Directory, Effects, Input, LinkNo};
use wire::link_heal::{self, Link, Machine};

/// The links, and the links of a project.
pub const LINKS: u32 = 200;
pub const PER_PROJECT: u32 = 4;
/// A case's inputs, about: a short round is run again until it has this
/// many.
pub const ROUND: u64 = 100_000;

/// One input, made before the clock starts; a message split into its verb,
/// flags and body.
#[derive(Debug)]
pub enum Step {
    Up(LinkNo, String),
    Down(LinkNo),
    Tick,
    Message(LinkNo, u8, u8, Vec<u8>),
}

impl Step {
    fn input(&self) -> Input<'_> {
        match self {
            Step::Up(link, project) => Input::Up { link: *link, project },
            Step::Down(link) => Input::Down { link: *link },
            Step::Tick => Input::Tick,
            Step::Message(link, verb, flags, body) => Input::Message { link: *link, verb: *verb, flags: *flags, body },
        }
    }
}

/// Steps, each timed or not.
pub type Steps = Vec<(bool, Step)>;

/// A case: its steps.
#[derive(Debug)]
pub struct Case {
    pub name: &'static str,
    pub steps: Steps,
}

fn message(link: LinkNo, m: &Link<'_>) -> Step {
    let mut out = Vec::new();
    link_heal::put(&mut out, m).unwrap();
    Step::Message(link, out[0], out[1], out[6..].to_vec())
}

fn ping(link: LinkNo) -> Step {
    let mut out = Vec::new();
    wire::link::put_ping(&mut out, wire::link::Ping { clock: 1, draining: false, retiring: false }).unwrap();
    Step::Message(link, out[0], out[1], out[6..].to_vec())
}

fn project(l: LinkNo) -> String {
    format!("project-{}", l / PER_PROJECT)
}

fn address(l: LinkNo) -> String {
    format!("10.2.{}.{}:47101", l / 256, l % 256)
}

fn name(n: u32) -> String {
    format!("resource-{n}")
}

/// The next link of `l`'s project.
fn next(l: LinkNo) -> LinkNo {
    l / PER_PROJECT * PER_PROJECT + (l + 1) % PER_PROJECT
}

fn announce(l: LinkNo, n: u32, at: LinkNo) -> Step {
    message(l, &Link::AnnounceResource { name: &name(n), id: [7; 16], address: &address(at) })
}

fn machine(l: LinkNo) -> Step {
    let m = Machine { peer: u64::from(l), address: &address(l), copies: 40, room: 9, hashes: &[5; 32] };
    message(l, &Link::AnnounceMachine(m))
}

/// The steps that make a table of `entries` resource entries from empty.
pub fn fill(entries: u32) -> Steps {
    let mut steps = Vec::new();
    for l in 0..LINKS {
        steps.push((true, Step::Up(l, project(l))));
    }
    for l in 0..LINKS {
        for n in 0..entries / LINKS {
            steps.push((true, announce(l, n, l)));
        }
        steps.push((true, machine(l)));
    }
    steps
}

/// A round run again until the case has about [`ROUND`] inputs.
fn rounds(round: &dyn Fn(&mut Steps)) -> Steps {
    let mut steps = Vec::new();
    while u64::try_from(steps.len()).unwrap() < ROUND {
        round(&mut steps);
    }
    steps
}

/// The cases on a filled table of `entries` resource entries. None leaves
/// the table other than it found it, but in the order of its lists.
pub fn cases(entries: u32) -> Vec<Case> {
    let per = entries / LINKS;
    let each = |f: &dyn Fn(LinkNo, u32) -> Vec<Step>| {
        rounds(&|steps| {
            for l in 0..LINKS {
                for n in 0..per {
                    steps.extend(f(l, n).into_iter().map(|s| (true, s)));
                }
            }
        })
    };
    vec![
        Case { name: "announce again", steps: each(&|l, n| vec![announce(l, n, l)]) },
        Case { name: "take over", steps: each(&|l, n| vec![announce(next(l), n, l), announce(l, n, l)]) },
        Case {
            name: "withdraw, announce",
            steps: each(&|l, n| vec![message(l, &Link::WithdrawResource(&name(n))), announce(l, n, l)]),
        },
        Case {
            name: "lookup, 4 found",
            steps: each(&|l, n| vec![message(l, &Link::LookupResource { number: u64::from(n), name: &name(n) })]),
        },
        Case {
            name: "lookup, none",
            steps: each(&|l, n| vec![message(l, &Link::LookupResource { number: 1, name: &format!("gone-{n}") })]),
        },
        Case {
            name: "lookup machines, 4",
            steps: rounds(&|steps| {
                steps.extend((0..LINKS).map(|l| (true, message(l, &Link::LookupMachines { number: 2 }))));
            }),
        },
        Case { name: "ping", steps: rounds(&|steps| steps.extend((0..LINKS).map(|l| (true, ping(l))))) },
        Case {
            name: "beat",
            steps: (0..1_000).flat_map(|_| (0..LINKS).map(|l| (false, ping(l))).chain([(true, Step::Tick)])).collect(),
        },
        Case {
            name: "leave, return",
            steps: rounds(&|steps| {
                for l in 0..LINKS {
                    steps.push((true, Step::Down(l)));
                    steps.push((true, Step::Up(l, project(l))));
                    steps.extend((0..per).map(|n| (true, announce(l, n, l))));
                    steps.push((true, machine(l)));
                }
            }),
        },
    ]
}

/// Runs `steps`: the time of the timed ones, and how many there were.
pub fn run(d: &mut Directory, fx: &mut Effects, steps: &[(bool, Step)]) -> (Duration, u64) {
    let (mut time, mut timed, mut i) = (Duration::ZERO, 0u64, 0);
    while i < steps.len() {
        if !steps[i].0 {
            d.step(steps[i].1.input(), fx);
            i += 1;
            continue;
        }
        let start = Instant::now();
        let mut j = i;
        while j < steps.len() && steps[j].0 {
            d.step(steps[j].1.input(), fx);
            j += 1;
        }
        time += start.elapsed();
        timed += u64::try_from(j - i).unwrap();
        i = j;
    }
    (time, timed)
}

/// Inputs a second, in thousands.
fn rate(time: Duration, inputs: u64) -> u128 {
    u128::from(inputs) * 1_000_000 / time.as_micros().max(1) / 1_000
}

#[test]
#[ignore = "a timed reading: run it alone"]
#[allow(clippy::print_stdout)]
fn inputs_a_second() {
    for entries in [1_000, 100_000] {
        let (mut d, mut fx) = (Directory::new(9), Effects::new());
        let steps = fill(entries);
        let (time, inputs) = run(&mut d, &mut fx, &steps);
        let c = d.counts();
        assert_eq!((c.resources, c.machines, c.links), (u64::from(entries), u64::from(LINKS), u64::from(LINKS)));
        println!("{entries} entries: fill, {inputs} inputs, {} thousand a second", rate(time, inputs));
        for case in cases(entries) {
            run(&mut d, &mut fx, &case.steps);
            let room = d.room();
            let mut times = Vec::new();
            let mut inputs = 0;
            for _ in 0..3 {
                let (time, n) = run(&mut d, &mut fx, &case.steps);
                times.push(time);
                inputs = n;
            }
            times.sort();
            let ns = times[1].as_nanos() / u128::from(inputs);
            println!(
                "{entries} entries: {}, {inputs} inputs, {} thousand a second ({ns} ns each; runs {:?}), room grown {}",
                case.name,
                rate(times[1], inputs),
                times.iter().map(|t| rate(*t, inputs)).collect::<Vec<_>>(),
                d.room() - room,
            );
            let c = d.counts();
            assert_eq!((c.resources, c.machines, c.links), (u64::from(entries), u64::from(LINKS), u64::from(LINKS)));
        }
    }
}
