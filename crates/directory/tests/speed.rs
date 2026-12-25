//! The directory's timed reading (spec/HEAL.md 2.13: a lookup
//! and an announcement are hot paths): inputs a second on tables of 1,000,
//! 100,000 and 819,000 resource entries, the last 4,095 a link, so with its
//! machine each link holds its cap. A reading, never a bar: every number it
//! prints is provisional until the quiet machine reads it.
//!
//! Its frame. Each table: 200 links in 50 projects of 4, each link
//! announcing the same `entries / 200` names at its own address, so each
//! name has 4 addresses, and one machine; so `entries` resource entries
//! and 200 machines in all. Every case's inputs are made as bytes before
//! the clock starts. The cases, each run until the table's room stops
//! moving (3 runs in a row take none) and then 5 times, the median printed:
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
//!   announced again;
//! - `past the cap`, on the table whose links hold their cap: a name no one
//!   announced, on each link, passed over (`soft-directory.4`).
//!
//! The yardstick: after each timed run, the same messages are read by
//! `wire` alone (`link_heal::read`, and `link::ping` for a ping), and the
//! time of an input over the time of a read, the median of the 5 pairs, is
//! printed beside it. The box is shared and its speed swings, by up to
//! twice; a swing moves both, so compare the ratios. `fill` is read the
//! same way, over 5 tables. `beat` is held against the pings between its
//! beats.
//!
//! Beside each time, the room the case grew in its 5 timed runs
//! (`Directory::room`), the stand-in for a heap call counted that
//! tests/room.rs explains.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p directory --test speed -- --ignored --nocapture`.

use core::hint::black_box;
use core::time::Duration;
use std::time::Instant;

use directory::{Directory, Effects, Input, LinkNo, MAX_ENTRIES};
use wire::frame::PING;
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
    wire::link::put_ping(&mut out, wire::link::Ping::at(1)).unwrap();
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
        Case {
            name: "past the cap",
            steps: if per + 1 == MAX_ENTRIES { each(&|l, n| vec![announce(l, per + n, l)]) } else { Vec::new() },
        },
    ]
    .into_iter()
    .filter(|c| !c.steps.is_empty())
    .collect()
}

/// Runs `steps`: the time of the timed ones, and how many there were.
pub fn run(d: &mut Directory, fx: &mut Effects, steps: &[(bool, Step)]) -> (Duration, u64) {
    let (mut time, mut timed, mut i) = (Duration::ZERO, 0u64, 0);
    while i < steps.len() {
        if !steps[i].0 {
            d.step(black_box(steps[i].1.input()), fx);
            i += 1;
            continue;
        }
        let start = Instant::now();
        let mut j = i;
        while j < steps.len() && steps[j].0 {
            d.step(black_box(steps[j].1.input()), fx);
            black_box(&*fx);
            j += 1;
        }
        time += start.elapsed();
        timed += u64::try_from(j - i).unwrap();
        i = j;
    }
    (time, timed)
}

/// Reads every message of `steps` with `wire` alone: the time, and how
/// many there were.
fn read(steps: &[(bool, Step)]) -> (Duration, u64) {
    let mut read = 0u64;
    let start = Instant::now();
    for (_, step) in steps {
        let Step::Message(_, verb, flags, body) = step else { continue };
        let (verb, flags, body) = black_box((*verb, *flags, body.as_slice()));
        if verb == PING {
            let _ = black_box(wire::link::ping(flags, body));
        } else {
            let _ = black_box(link_heal::read(verb, flags, body));
        }
        read += 1;
    }
    (start.elapsed(), read)
}

/// The timed runs of a case.
const TIMED: usize = 5;

/// One timed run beside its yardstick.
struct Pair {
    time: Duration,
    inputs: u64,
    /// The time of an input over the time of a read, in hundredths.
    ratio: u128,
    read_time: Duration,
    reads: u64,
}

fn pair(d: &mut Directory, fx: &mut Effects, steps: &[(bool, Step)]) -> Pair {
    let (time, inputs) = run(d, fx, steps);
    let (read_time, reads) = read(steps);
    let ratio = time.as_nanos() * u128::from(reads) * 100 / (read_time.as_nanos().max(1) * u128::from(inputs));
    Pair { time, inputs, ratio, read_time, reads }
}

/// Inputs a second, in thousands.
fn rate(time: Duration, inputs: u64) -> u128 {
    u128::from(inputs) * 1_000_000 / time.as_micros().max(1) / 1_000
}

/// Nanoseconds each, to a tenth.
fn each(time: Duration, inputs: u64) -> String {
    let tenths = time.as_nanos() * 10 / u128::from(inputs);
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The median time and the median ratio of the pairs, as printed.
fn medians(mut pairs: Vec<Pair>) -> String {
    pairs.sort_by_key(|p| p.ratio);
    let ratio = pairs[pairs.len() / 2].ratio;
    pairs.sort_by_key(|p| p.time);
    let p = &pairs[pairs.len() / 2];
    format!(
        "{} inputs, {} thousand a second, {} ns each, {}.{:02} of a read ({} ns)",
        p.inputs,
        rate(p.time, p.inputs),
        each(p.time, p.inputs),
        ratio / 100,
        ratio % 100,
        each(p.read_time, p.reads),
    )
}

/// Runs a case until 3 runs in a row take no room: how many runs that was.
fn warm(d: &mut Directory, fx: &mut Effects, steps: &[(bool, Step)]) -> u32 {
    let (mut runs, mut still) = (0, 0);
    while still < 3 {
        let room = d.room();
        run(d, fx, steps);
        runs += 1;
        still = if d.room() == room { still + 1 } else { 0 };
        assert!(runs < 100, "the table's room never stopped moving");
    }
    runs
}

#[test]
#[ignore = "a timed reading: run it alone"]
#[allow(clippy::print_stdout)]
fn inputs_a_second() {
    for entries in [1_000, 100_000, LINKS * (MAX_ENTRIES - 1)] {
        let (mut d, mut fx) = (Directory::new(9), Effects::new());
        let steps = fill(entries);
        let mut pairs = Vec::new();
        for _ in 0..TIMED {
            (d, fx) = (Directory::new(9), Effects::new());
            pairs.push(pair(&mut d, &mut fx, &steps));
        }
        let c = d.counts();
        assert_eq!((c.resources, c.machines, c.links), (u64::from(entries), u64::from(LINKS), u64::from(LINKS)));
        println!("{entries} entries: fill, {}", medians(pairs));
        for case in cases(entries) {
            let runs = warm(&mut d, &mut fx, &case.steps);
            let room = d.room();
            let pairs = (0..TIMED).map(|_| pair(&mut d, &mut fx, &case.steps)).collect();
            println!(
                "{entries} entries: {}, {}, warm after {runs} runs, room grown {}",
                case.name,
                medians(pairs),
                d.room() - room,
            );
            let c = d.counts();
            assert_eq!((c.resources, c.machines, c.links), (u64::from(entries), u64::from(LINKS), u64::from(LINKS)));
        }
    }
}
