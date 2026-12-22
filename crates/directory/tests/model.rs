//! The table against a plain model: seeded runs of every input, many links
//! and names, each step's effects held to what a model of lists and maps,
//! written as plainly as the rules read, gives. The indexes, the chains,
//! the freed slots used again and the wheel of beats are all walked here,
//! at a size the table's rows do not reach.

extern crate alloc;

mod common;

use alloc::collections::{BTreeMap, BTreeSet};

use common::{msg, split, Draw, Mach};
use directory::{Directory, Effect, Effects, Input, LinkNo, Why};
use wire::frame::LISTING;
use wire::link_heal::{self, Link, Machine};

/// The model: entries in the order made, each with its announcer.
#[derive(Default)]
struct Model {
    beat: u64,
    /// Each link up: its project and the beat it was last heard on.
    links: BTreeMap<LinkNo, (String, u64)>,
    /// (project, name, address, id, announcer)
    resources: Vec<(String, String, String, [u8; 16], LinkNo)>,
    /// (project, machine, announcer)
    machines: Vec<(String, Mach, LinkNo)>,
}

/// What a step gave, compared: listings read back, ends in order of link.
#[derive(Debug, PartialEq, Eq)]
enum Got {
    Addresses(LinkNo, u64, Vec<String>),
    Machines(LinkNo, u64, Vec<Mach>),
    End(LinkNo, Why),
}

impl Model {
    fn close(&mut self, l: LinkNo) {
        self.links.remove(&l);
        self.resources.retain(|r| r.4 != l);
        self.machines.retain(|m| m.2 != l);
    }

    /// The names held, each with its project.
    fn names(&self) -> usize {
        self.resources.iter().map(|r| (&r.0, &r.1)).collect::<BTreeSet<_>>().len()
    }

    /// The projects a link, a resource or a machine names.
    fn projects(&self) -> usize {
        let links = self.links.values().map(|l| &l.0);
        let entries = self.resources.iter().map(|r| &r.0).chain(self.machines.iter().map(|m| &m.0));
        links.chain(entries).collect::<BTreeSet<_>>().len()
    }

    fn project(&self, l: LinkNo) -> String {
        self.links[&l].0.clone()
    }

    fn step(&mut self, i: &Op) -> Vec<Got> {
        match i {
            Op::Up(l, p) => {
                self.close(*l);
                self.links.insert(*l, (p.clone(), self.beat));
                vec![]
            }
            Op::Down(l) => {
                self.close(*l);
                vec![]
            }
            Op::Tick => {
                self.beat += 1;
                let due: Vec<LinkNo> =
                    self.links.iter().filter(|(_, (_, h))| self.beat - h >= 20).map(|(l, _)| *l).collect();
                due.into_iter()
                    .map(|l| {
                        self.close(l);
                        Got::End(l, Why::Silent)
                    })
                    .collect()
            }
            Op::Msg(l, m) => {
                let Some(link) = self.links.get_mut(l) else { return vec![] };
                link.1 = self.beat;
                let p = self.project(*l);
                match m {
                    M::Announce(name, id, address) => {
                        match self.resources.iter_mut().find(|r| r.0 == p && r.1 == *name && r.2 == *address) {
                            Some(r) => {
                                r.3 = *id;
                                r.4 = *l;
                            }
                            None => self.resources.push((p, name.clone(), address.clone(), *id, *l)),
                        }
                        vec![]
                    }
                    M::Machine(mach) => {
                        // The link's earlier machine, if another, goes.
                        let had = self.machines.iter().position(|x| x.2 == *l && x.0 == p && x.1.peer != mach.peer);
                        match self.machines.iter_mut().find(|x| x.0 == p && x.1.peer == mach.peer) {
                            Some(x) => {
                                x.1 = mach.clone();
                                x.2 = *l;
                            }
                            None => self.machines.push((p, mach.clone(), *l)),
                        }
                        if let Some(i) = had {
                            self.machines.remove(i);
                        }
                        vec![]
                    }
                    M::Withdraw(name) => {
                        self.resources.retain(|r| !(r.0 == p && r.1 == *name && r.4 == *l));
                        vec![]
                    }
                    M::WithdrawMachine => {
                        self.machines.retain(|x| x.2 != *l);
                        vec![]
                    }
                    M::Lookup(n, name) => {
                        let found = self.resources.iter().filter(|r| r.0 == p && r.1 == *name);
                        vec![Got::Addresses(*l, *n, found.map(|r| r.2.clone()).collect())]
                    }
                    M::LookupMachines(n) => {
                        let found = self.machines.iter().filter(|x| x.0 == p);
                        vec![Got::Machines(*l, *n, found.map(|x| x.1.clone()).collect())]
                    }
                    M::Listing => {
                        self.close(*l);
                        vec![Got::End(*l, Why::Verb(LISTING))]
                    }
                }
            }
        }
    }
}

enum M {
    Announce(String, [u8; 16], String),
    Machine(Mach),
    Withdraw(String),
    WithdrawMachine,
    Lookup(u64, String),
    LookupMachines(u64),
    Listing,
}

enum Op {
    Up(LinkNo, String),
    Down(LinkNo),
    Tick,
    Msg(LinkNo, M),
}

/// The sizes of one run.
struct Size {
    links: u64,
    projects: u64,
    names: u64,
    addresses: u64,
    peers: u64,
    /// One beat in this many steps.
    beat: u64,
    steps: u64,
}

fn draw(d: &mut Draw, s: &Size, step: u64) -> Op {
    let link = LinkNo::try_from(d.below(s.links)).unwrap();
    let name = format!("n{}", d.below(s.names));
    let address = format!("10.0.{}.{}:47101", d.below(3), d.below(s.addresses));
    if d.below(s.beat) == 0 {
        return Op::Tick;
    }
    match d.below(100) {
        0..=2 => Op::Up(link, format!("p{}", d.below(s.projects))),
        3 => Op::Down(link),
        4..=39 => Op::Msg(link, M::Announce(name, [u8::try_from(d.below(4)).unwrap(); 16], address)),
        40..=47 => Op::Msg(link, M::Withdraw(name)),
        48..=53 => {
            let hashes = vec![u8::try_from(d.below(256)).unwrap(); 16 * usize::try_from(d.below(3)).unwrap()];
            let m = Mach { peer: d.below(s.peers), address, copies: d.below(50), room: 9, hashes };
            Op::Msg(link, M::Machine(m))
        }
        54..=55 => Op::Msg(link, M::WithdrawMachine),
        56..=60 => Op::Msg(link, M::LookupMachines(step)),
        61 => Op::Msg(link, M::Listing),
        _ => Op::Msg(link, M::Lookup(step, name)),
    }
}

/// The bytes of a message op.
fn bytes(m: &M) -> Vec<u8> {
    match m {
        M::Announce(name, id, address) => msg(&Link::AnnounceResource { name, id: *id, address }),
        M::Machine(x) => msg(&Link::AnnounceMachine(Machine {
            peer: x.peer,
            address: &x.address,
            copies: x.copies,
            room: x.room,
            hashes: &x.hashes,
        })),
        M::Withdraw(name) => msg(&Link::WithdrawResource(name)),
        M::WithdrawMachine => msg(&Link::WithdrawMachine),
        M::Lookup(number, name) => msg(&Link::LookupResource { number: *number, name }),
        M::LookupMachines(number) => msg(&Link::LookupMachines { number: *number }),
        M::Listing => {
            let mut out = Vec::new();
            link_heal::put_listing_addresses(&mut out, 1, &["x"]).unwrap();
            out
        }
    }
}

/// The table's effects, read back.
fn got(fx: &Effects) -> Vec<Got> {
    let mut out = Vec::new();
    for e in &fx.list {
        match *e {
            Effect::Send { link, bytes } => {
                let b = fx.of(bytes);
                let (verb, flags, body) = split(b).unwrap();
                match link_heal::read(verb, flags, body).unwrap() {
                    Link::ListingAddresses { number, addresses } => {
                        out.push(Got::Addresses(link, number, addresses.texts().map(str::to_string).collect()));
                    }
                    Link::ListingMachines { number, machines } => out.push(Got::Machines(
                        link,
                        number,
                        machines
                            .machines()
                            .map(|m| Mach {
                                peer: m.peer,
                                address: m.address.to_string(),
                                copies: m.copies,
                                room: m.room,
                                hashes: m.hashes.to_vec(),
                            })
                            .collect(),
                    )),
                    other => panic!("sent {other:?}"),
                }
            }
            Effect::End { link, why } => out.push(Got::End(link, why)),
        }
    }
    out
}

/// The table's counts, held to the model's.
fn counts(d: &Directory, model: &Model, seed: u64, step: u64) {
    let c = d.counts();
    let have = [c.links, c.projects, c.names, c.resources, c.machines];
    let want = [model.links.len(), model.projects(), model.names(), model.resources.len(), model.machines.len()];
    assert_eq!(
        have,
        want.map(|n| u64::try_from(n).unwrap()),
        "links, projects, names, resources, machines: seed {seed}, step {step}"
    );
}

/// Runs a seed; the longest listing of addresses and of machines it gave.
fn run(seed: u64, s: &Size) -> (usize, usize) {
    let mut d = Directory::new(seed);
    let mut fx = Effects::new();
    let mut model = Model::default();
    let mut draw_ = Draw::new(seed);
    let mut sent = 0u64;
    let mut longest = (0, 0);
    for step in 0..s.steps {
        let op = draw(&mut draw_, s, step);
        let want = model.step(&op);
        let m;
        let input = match &op {
            Op::Up(link, project) => Input::Up { link: *link, project },
            Op::Down(link) => Input::Down { link: *link },
            Op::Tick => Input::Tick,
            Op::Msg(link, x) => {
                m = bytes(x);
                let (verb, flags, body) = split(&m).unwrap();
                Input::Message { link: *link, verb, flags, body }
            }
        };
        d.step(input, &mut fx);
        let mut have = got(&fx);
        let mut want = want;
        // Ends in one beat come in the order the links were heard; the
        // model gives them by link.
        if matches!(op, Op::Tick) {
            have.sort_by_key(|g| if let Got::End(l, _) = g { *l } else { 0 });
            want.sort_by_key(|g| if let Got::End(l, _) = g { *l } else { 0 });
        }
        assert_eq!(have, want, "seed {seed}, step {step}");
        sent += u64::try_from(have.len()).unwrap();
        for g in &have {
            match g {
                Got::Addresses(_, _, a) => longest.0 = longest.0.max(a.len()),
                Got::Machines(_, _, m) => longest.1 = longest.1.max(m.len()),
                Got::End(..) => {}
            }
        }
        if step % 997 == 0 {
            counts(&d, &model, seed, step);
        }
    }
    // Every link leaves. A project lives while anything names it, and the
    // links keep each one named through the run, so a use never given back
    // shows here.
    for link in 0..LinkNo::try_from(s.links).unwrap() {
        model.step(&Op::Down(link));
        d.step(Input::Down { link }, &mut fx);
    }
    assert_eq!((model.links.len(), model.resources.len(), model.machines.len()), (0, 0, 0));
    counts(&d, &model, seed, s.steps);
    assert!(sent > s.steps / 8, "seed {seed}: the run gave too little to compare");
    longest
}

#[test]
fn a_small_table_is_the_model() {
    let s = Size { links: 12, projects: 3, names: 12, addresses: 6, peers: 8, beat: 25, steps: 60_000 };
    for seed in 1..=4 {
        let longest = run(seed, &s);
        assert!(longest.0 > 8, "seed {seed}: the longest listing of addresses: {}", longest.0);
    }
}

#[test]
fn a_wide_table_is_the_model() {
    let s = Size { links: 300, projects: 4, names: 3_000, addresses: 40, peers: 200, beat: 2_000, steps: 150_000 };
    for seed in 11..=12 {
        let _ = run(seed, &s);
    }
}

/// Few names and many links, so a listing runs past each of the lists a
/// lookup gathers in on the stack (8 and 64 places) into one of its own.
#[test]
fn a_deep_name_is_the_model() {
    let s = Size { links: 250, projects: 1, names: 2, addresses: 70, peers: 500, beat: 1_000, steps: 80_000 };
    let mut longest = (0, 0);
    for seed in 21..=22 {
        let l = run(seed, &s);
        longest = (longest.0.max(l.0), longest.1.max(l.1));
    }
    assert!(longest.0 > 64 && longest.1 > 64, "the longest listings: {longest:?}");
}
