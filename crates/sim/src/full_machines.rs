//! The full-stack world's machines as a set that changes (spec/HEAL.md 5.1):
//! the changes a configuration's seeds make to it, the name each machine
//! runs under, and the `voters` monitor.
//!
//! A machine is one endpoint of the fake network with one dir. Its name is
//! the member it runs as: the number whose id ([`crate::full::member_id`])
//! and address ([`crate::full::ADDRESSES`]) its Node is made with. Its dir
//! is made with machine k's disk id ([`disk_id`]) whatever its name. In the
//! configurations of slice 1 machine k runs under name k from tick 0 on,
//! and nothing here draws from the seed. A configuration with changes draws
//! them at each reset from a stream of its own, so the executive's draws
//! stay as they are; the executive applies them ([`Change`]).
//!
//! `new-peer` (spec/HEAL.md 5.1; raft-config.15, disk-incarnation.2): each
//! peer id is one machine's. No machine sends a Raft message under a peer
//! id (field 2) that is another machine's, but a read index's ask it was
//! sent under that id, which a follower forwards to its leader as it came;
//! and none is sent one to a peer id (field 3) that is another machine's:
//! the machine at the member link's other end. Read as `frames` reads the
//! verb, in the sender's step, so a wiped dir back under its old name is
//! red before it takes the message ([`Machines::sent`]).
//!
//! The world gives a Node its hosts in one of two forms ([`Form`]): its
//! own, each founder's peer id and disk id, as the world makes every dir;
//! or `io`'s, which knows only this server's own and each other host's
//! that the dir keeps from the first `HELLO` it took of that host
//! (`io/src/hosts.rs`, spec/HEAL.md 2.1). A replay makes the world's form
//! alone.
//!
//! `voters` (spec/HEAL.md 5.1; growth.1, .2, .5 and healing-self.2, .5,
//! .7, .9, .15), read from the members a Node is made with, which every
//! copy of that Node holds as its config's voters:
//! 1. each voter of a copy's config is a name a machine has started under.
//!    Nothing changes a life's members, and a name once started stays so,
//!    so this is read at each Node's first step: the same as after every
//!    step ([`Machines::voters_started`]);
//! 2. at a seed's end, after every other monitor: three voters, or every
//!    live machine while fewer than three live, none the name of a machine
//!    killed for good ([`Machines::end`]).

use crate::exec::Change;
use crate::full::{member_id, FullConfig, FullWorld, Link, ADDRESSES};
use crate::full_disk::Disks;
use crate::num::{ix, len32};
use crate::rng::{mix, Rng};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// The disk id of machine `machine`'s dir (spec/HEAL.md 5.1): its member
/// id's bytes, so a machine under its own name is on the disk its name was
/// founded on, and a wiped dir under another's name is not.
#[must_use]
pub fn disk_id(machine: u32) -> [u8; 16] {
    member_id(machine)
}

/// The disk ids the members of `members(servers)` were founded on, in
/// their order (`NodeOpts::disks`): member k's is machine k's.
#[must_use]
pub fn disks(servers: u32) -> Vec<Option<[u8; 16]>> {
    (0..servers).map(|k| Some(disk_id(k))).collect()
}

/// How the world gives a Node its hosts (`NodeOpts.members`, `.disks`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    /// Each founder's peer id and disk id: the world makes every dir.
    #[default]
    World,
    /// As `io` gives them: this server's own peer id, and another host's
    /// once its dir keeps that host's disk id; 0 and none before.
    Io,
}

impl Form {
    /// The form a word names: `world` or `io`.
    #[must_use]
    pub fn named(word: &str) -> Option<Form> {
        match word {
            "world" => Some(Form::World),
            "io" => Some(Form::Io),
            _ => None,
        }
    }
}

/// The changes a configuration's seeds make to its machines (spec/HEAL.md
/// 5.1). Each tick is drawn per seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
    /// Each machine runs from tick 0 under its own name.
    None,
    /// `grow`: machine 1 first starts at a tick in 20 to 119, machine 2 at
    /// one in 140 to 239.
    Grow,
    /// `heal`: one machine is killed for good at a tick in 100 to 299.
    Heal,
    /// `wipe`: as `heal` among all machines but the last, which first
    /// starts under the killed machine's name a crash's length later, as
    /// the chaos draws one: the dir wiped, the same name and address.
    Wipe,
    /// `short`: each machine runs from tick 0 under its own name, and its
    /// disk runs short and frees again ([`crate::full_disk::Disks`]).
    Short,
    /// `directory`: each machine runs from tick 0 under its own name, and
    /// the world runs the soft directory ([`crate::full_directory`]).
    Directory,
    /// `dirhost`: as `directory`, and the host's machine is killed for good
    /// at a tick in 100 to 299: the kill planned for machine 0 takes the
    /// machine that hosts at its tick
    /// ([`crate::full::FullWorld::directory_kill`]).
    DirHost,
}

/// Where the plan's draws come from: `mix(seed ^ PLAN)`.
const PLAN: u64 = 0x6d61_6368_696e_6573;

impl FullConfig {
    /// `grow` (spec/HEAL.md 5.1): `base`'s world and chaos with no scripted
    /// frames, its machines starting one by one.
    pub const GROW: FullConfig =
        FullConfig { name: "grow", scripted: false, changes: Changes::Grow, ..FullConfig::BASE };

    /// `heal`: four machines from tick 0, one killed for good.
    pub const HEAL: FullConfig =
        FullConfig { name: "heal", servers: 4, scripted: false, changes: Changes::Heal, ..FullConfig::BASE };

    /// `wipe`: three names on four machines; one killed for good, its name
    /// and address back on the fourth with an empty dir.
    pub const WIPE: FullConfig =
        FullConfig { name: "wipe", servers: 4, scripted: false, changes: Changes::Wipe, ..FullConfig::BASE };

    /// `short` (spec/HEAL.md 5.1): `churn`'s world with no scripted frames,
    /// on machines whose disks run short and free again.
    pub const SHORT: FullConfig =
        FullConfig { name: "short", scripted: false, changes: Changes::Short, ..FullConfig::CHURN };

    /// `quiet` (spec/HEAL.md 5.1): `base`'s world, its Nodes pinging every
    /// 2 ms, so two `PING`s fit an election and Node runs quiet copies.
    pub const QUIET: FullConfig = FullConfig { name: "quiet", ping_ms: Some(2), ..FullConfig::BASE };

    /// `directory` (spec/HEAL.md 5.1): `base`'s world with the world's
    /// directory host.
    pub const DIRECTORY: FullConfig = FullConfig { name: "directory", changes: Changes::Directory, ..FullConfig::BASE };

    /// `dirhost`: `directory`, its host's machine killed for good.
    pub const DIRHOST: FullConfig = FullConfig { name: "dirhost", changes: Changes::DirHost, ..FullConfig::BASE };

    /// How many names its machines run under: the members of each Node.
    #[must_use]
    pub const fn names(&self) -> u32 {
        match self.changes {
            Changes::Wipe => self.servers - 1,
            Changes::None | Changes::Grow | Changes::Heal | Changes::Short => self.servers,
            Changes::Directory | Changes::DirHost => self.servers,
        }
    }
}

/// A seed's machines: the name each runs under, the changes planned,
/// which have started and which are killed for good, and their disks.
#[derive(Debug, Default)]
pub struct Machines {
    /// How a Node is given its hosts; a seed's reset keeps it.
    pub form: Form,
    /// Under `io`'s form, each machine's dir's disk id of each host, by
    /// name.
    kept: Vec<Vec<Option<[u8; 16]>>>,
    names: Vec<u32>,
    pub(crate) changes: Vec<Change>,
    pub disks: Disks,
    started: Vec<bool>,
    gone: Vec<bool>,
    /// `voters` (1): each Node made and not yet stepped: its machine and
    /// how many names it was made with.
    made: Vec<(u32, u32)>,
    /// `new-peer`: each peer id a Raft message named so far, and its
    /// machine.
    peers: Vec<(u64, u32)>,
    /// `new-peer`: each machine sent a read index's ask, and the asker's
    /// peer id in it.
    asked: Vec<(u32, u64)>,
}

impl Machines {
    /// The plan of `seed` for `cfg`'s machines.
    pub(crate) fn reset(&mut self, cfg: &FullConfig, seed: u64) {
        let n = cfg.servers;
        self.names = (0..n).collect();
        self.changes.clear();
        self.gone = vec![false; ix(n)];
        self.made.clear();
        self.peers.clear();
        self.asked.clear();
        self.disks = Disks::plan(cfg, seed);
        self.kept = vec![vec![None; ix(cfg.names())]; ix(n)];
        let mut rng = Rng::new(mix(seed ^ PLAN));
        match cfg.changes {
            Changes::None | Changes::Short | Changes::Directory => {}
            Changes::DirHost => self.changes.push(Change::Kill { server: 0, at: 100 + rng.below(200) }),
            Changes::Grow => {
                self.changes.push(Change::Start { server: 1, at: 20 + rng.below(100) });
                self.changes.push(Change::Start { server: 2, at: 140 + rng.below(100) });
            }
            Changes::Heal | Changes::Wipe => {
                let wipe = cfg.changes == Changes::Wipe;
                let server = rng.below(if wipe { n - 1 } else { n });
                let at = 100 + rng.below(200);
                self.changes.push(Change::Kill { server, at });
                if wipe {
                    self.names[ix(n - 1)] = server;
                    let back = at + cfg.chaos.crash_min + rng.below(cfg.chaos.crash_span);
                    self.changes.push(Change::Start { server: n - 1, at: back });
                }
            }
        }
        // The machines that start at tick 0 start together, before any Node.
        self.started = (0..n).map(|k| self.starts_at_once(k)).collect();
    }

    /// The name a machine runs under.
    #[must_use]
    pub fn name(&self, machine: u32) -> u32 {
        self.names[ix(machine)]
    }

    /// The changes this seed plans.
    #[must_use]
    pub fn changes_planned(&self) -> &[Change] {
        &self.changes
    }

    /// Whether a machine starts at tick 0: no later start is planned.
    pub(crate) fn starts_at_once(&self, machine: u32) -> bool {
        !self.changes.iter().any(|c| matches!(*c, Change::Start { server, .. } if server == machine))
    }

    /// Whether a machine is killed for good.
    #[must_use]
    pub fn is_gone(&self, machine: u32) -> bool {
        self.gone[ix(machine)]
    }

    pub(crate) fn kill(&mut self, machine: u32) {
        self.gone[ix(machine)] = true;
    }

    /// The machine a client's dial of `address` reaches: the first not
    /// killed for good whose name has that address.
    pub(crate) fn at(&self, address: &[u8]) -> Option<u32> {
        let n = len32(&self.names);
        (0..n).find(|&k| !self.gone[ix(k)] && ADDRESSES[ix(self.names[ix(k)])].as_bytes() == address)
    }

    /// Under `io`'s form, the disk id `machine`'s dir keeps of each host,
    /// by name, none for its own; none under the world's.
    pub(crate) fn kept(&self, machine: u32) -> Option<Vec<Option<[u8; 16]>>> {
        (self.form == Form::Io).then(|| self.kept[ix(machine)].clone())
    }

    /// A member's `HELLO` of name `name` on disk `disk`, before a Node of
    /// `machine` takes it: kept, if its dir keeps no disk id of that host
    /// and the name is not its own.
    pub(crate) fn keep(&mut self, machine: u32, name: [u8; 16], disk: [u8; 16]) {
        let own = self.name(machine);
        let kept = &mut self.kept[ix(machine)];
        if let Some(k) = (0..len32(kept)).find(|&k| member_id(k) == name && k != own) {
            kept[ix(k)].get_or_insert(disk);
        }
    }

    /// A Node of `machine` made with `members` names, the voters of each
    /// of its copies' configs: its machine has started.
    pub(crate) fn made(&mut self, machine: u32, members: u32) {
        self.started[ix(machine)] = true;
        self.made.push((machine, members));
    }

    /// `voters` (1), before any Node's step: the Nodes made since are read.
    ///
    /// # Panics
    /// `monitor: voters: ...` at a voter no machine has started under.
    pub(crate) fn voters_started(&mut self) {
        if self.made.is_empty() {
            return;
        }
        let n = len32(&self.names);
        let started = |v: u32| (0..n).any(|k| self.started[ix(k)] && self.name(k) == v);
        for &(machine, members) in &self.made {
            if let Some(v) = (0..members).find(|&v| !started(v)) {
                panic!(
                    "monitor: voters: machine {machine}'s copies hold voter {}, the peer of no machine started",
                    u64::from(v) + 1
                );
            }
        }
        self.made.clear();
    }

    /// `new-peer`: peer id `peer` is machine `machine`'s; `how` says how
    /// it was named, for the red text.
    ///
    /// # Panics
    /// `monitor: new-peer: ...` when it is another machine's.
    fn peer(&mut self, peer: u64, machine: u32, how: &dyn Fn() -> String) {
        match self.peers.iter().find(|p| p.0 == peer) {
            Some(&(_, first)) => {
                assert!(first == machine, "monitor: new-peer: peer {peer} is machine {first}'s, and {}", how());
            }
            None => self.peers.push((peer, machine)),
        }
    }

    /// `new-peer` on one Raft message machine `server` sent on a link to
    /// `far`: field 2 `from`, field 3 `to`, and whether it is a read
    /// index's ask, which a follower forwards to its leader as it came.
    ///
    /// # Panics
    /// `monitor: new-peer: ...` when a field names another machine's peer.
    pub(crate) fn sent(&mut self, server: u32, far: Option<u32>, (from, to, asks): (u64, u64, bool)) {
        if !(asks && self.asked.contains(&(server, from))) {
            self.peer(from, server, &|| format!("machine {server} sent a Raft message under it"));
        }
        let Some(far) = far else { return };
        self.peer(to, far, &|| format!("machine {server} sent a Raft message to it on a link to machine {far}"));
        if asks && !self.asked.contains(&(far, from)) {
            self.asked.push((far, from));
        }
    }

    /// `voters` (2), at a seed's end: each live machine's copies hold
    /// `members` names as their voters. Gives what is wrong, in words.
    #[must_use]
    pub fn end(&self, members: u32) -> Option<String> {
        let n = len32(&self.names);
        let live: Vec<u32> = (0..n).filter(|&k| !self.gone[ix(k)] && self.started[ix(k)]).collect();
        let first = *live.first()?;
        let killed = |v: u32| (0..n).find(|&k| self.gone[ix(k)] && self.name(k) == v);
        if let Some((v, k)) = (0..members).find_map(|v| killed(v).map(|k| (v, k))) {
            return Some(format!(
                "monitor: voters: at the end machine {first}'s copies hold voter {}, the peer of machine {k}, killed \
                 for good",
                u64::from(v) + 1
            ));
        }
        let want = len32(&live).min(3);
        if members != want {
            return Some(format!(
                "monitor: voters: at the end machine {first}'s copies hold {members} voters, with {} machines live: want {want}",
                live.len()
            ));
        }
        if let Some(k) = live.iter().find(|&&k| self.name(k) >= members).filter(|_| want < 3) {
            return Some(format!(
                "monitor: voters: at the end live machine {k} is not a voter, with fewer than three live"
            ));
        }
        None
    }
}

impl Link {
    /// The endpoint at its other end from `endpoint`.
    fn far(&self, endpoint: u32) -> u32 {
        self.ends.iter().map(|e| e.endpoint()).find(|&p| p != endpoint).unwrap_or(endpoint)
    }
}

impl FullWorld {
    /// `new-peer` on the Raft messages machine `server`'s step sent, as
    /// `frames` read them.
    pub(crate) fn new_peers(&mut self, server: u32) {
        if self.monitor.raft_heads.is_empty() {
            return;
        }
        let mut heads = core::mem::take(&mut self.monitor.raft_heads);
        // A head the same as the one before it reads the same (spec/HEAL.md 5.1, `new-peer`).
        heads.dedup();
        for &(link, from, to, asks) in &heads {
            let wl = self.servers[ix(server)].ends.get(&link);
            let far = wl.and_then(|wl| self.links.get(wl)).map(|l| l.far(server));
            self.machines.sent(server, far, (from, to, asks));
        }
        heads.clear();
        self.monitor.raft_heads = heads;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded(cfg: &FullConfig, seed: u64) -> Machines {
        let mut m = Machines::default();
        m.reset(cfg, seed);
        m
    }

    #[test]
    fn slice_one_configurations_plan_nothing() {
        for cfg in FullConfig::ALL {
            if cfg.changes != Changes::None {
                continue;
            }
            let m = seeded(&cfg, 7);
            assert!(m.changes.is_empty());
            assert!((0..cfg.servers).all(|k| m.name(k) == k && m.starts_at_once(k)));
            assert_eq!(cfg.names(), cfg.servers);
        }
    }

    #[test]
    fn each_plan_is_drawn_in_its_windows() {
        for seed in 1..=200 {
            let g = seeded(&FullConfig::GROW, seed);
            let [Change::Start { server: 1, at: a }, Change::Start { server: 2, at: b }] = g.changes[..] else {
                panic!("grow plans two late starts: {:?}", g.changes)
            };
            assert!((20..120).contains(&a) && (140..240).contains(&b));
            let h = seeded(&FullConfig::HEAL, seed);
            let [Change::Kill { server, at }] = h.changes[..] else { panic!("heal plans one kill") };
            assert!(server < 4 && (100..300).contains(&at));
            let w = seeded(&FullConfig::WIPE, seed);
            let [Change::Kill { server, at }, Change::Start { server: 3, at: back }] = w.changes[..] else {
                panic!("wipe plans a kill and a start")
            };
            assert!(server < 3 && (100..300).contains(&at) && (at + 3..=at + 12).contains(&back));
            assert_eq!((w.name(3), FullConfig::WIPE.names()), (server, 3));
        }
    }

    #[test]
    fn a_dial_reaches_the_machine_its_name_is_on() {
        let mut w = seeded(&FullConfig::WIPE, 1);
        let victim = w.name(3);
        let at = ADDRESSES[ix(victim)].as_bytes();
        assert_eq!(w.at(at), Some(victim), "before the kill, the first machine of the name");
        w.kill(victim);
        assert_eq!(w.at(at), Some(3));
        assert_eq!(w.at(b"s3"), None, "no machine runs under a fourth name");
    }

    #[test]
    #[should_panic(expected = "monitor: voters: machine 0's copies hold voter 2, the peer of no machine started")]
    fn a_voter_not_started_is_red() {
        let mut g = seeded(&FullConfig::GROW, 1);
        g.made(0, 3);
        g.voters_started();
    }

    #[test]
    fn voters_all_started_are_green() {
        let mut g = seeded(&FullConfig::GROW, 1);
        for (machine, members) in [(0, 1), (1, 2), (0, 2), (2, 3), (1, 3)] {
            g.made(machine, members);
            g.voters_started();
        }
        // Nodes made together are read together: machine 0's first step
        // comes once machine 1 has started too.
        let mut h = seeded(&FullConfig::GROW, 1);
        h.made(1, 2);
        h.made(0, 2);
        h.voters_started();
    }

    #[test]
    fn the_end_wants_three_voters_none_killed() {
        let mut b = seeded(&FullConfig::BASE, 1);
        (0..3).for_each(|k| b.made(k, 3));
        assert_eq!(b.end(3), None);
        let mut s = seeded(&FullConfig::SOLO, 1);
        s.made(0, 1);
        assert_eq!(s.end(1), None, "one live machine, one voter");
        let mut h = seeded(&FullConfig::HEAL, 1);
        (0..4).for_each(|k| h.made(k, 4));
        assert!(h.end(4).is_some_and(|t| t.contains("4 voters, with 4 machines live: want 3")), "{:?}", h.end(4));
        h.kill(2);
        let red = h.end(4).expect("a killed machine's peer is a voter");
        assert!(red.contains("hold voter 3, the peer of machine 2, killed for good"), "{red}");
        assert_eq!(h.end(3).map(|t| t.contains("voter 3")), Some(true));
        // Put right: three voters, none killed (the names of machines 0, 1, 3).
        let mut put = seeded(&FullConfig::HEAL, 1);
        (0..4).for_each(|k| put.made(k, 3));
        put.kill(3);
        assert_eq!(put.end(3), None);
    }

    #[test]
    #[should_panic(expected = "monitor: new-peer: peer 2 is machine 1's, and machine 0 sent a Raft message to it on \
                               a link to machine 3")]
    fn new_peer_fails_a_peer_id_on_a_second_machine() {
        // Field 3: machine 0 sends to peer 2 on its link to machine 1, then
        // on its link to machine 3.
        let mut w = seeded(&FullConfig::WIPE, 1);
        w.sent(0, Some(1), (1, 2, false));
        w.sent(0, Some(3), (1, 2, false));
    }

    #[test]
    #[should_panic(expected = "monitor: new-peer: peer 1 is machine 0's, and machine 2 sent a Raft message under it")]
    fn new_peer_fails_a_read_index_ask_under_another_peer_id_never_sent() {
        let mut w = seeded(&FullConfig::BASE, 1);
        w.sent(0, Some(1), (1, 2, false));
        w.sent(2, Some(1), (1, 2, true));
    }

    #[test]
    fn new_peer_lets_a_forwarded_read_index_ask_through() {
        // Machine 0 asks machine 2, which forwards the ask to its leader.
        let mut w = seeded(&FullConfig::BASE, 1);
        w.sent(0, Some(2), (1, 3, true));
        w.sent(2, Some(1), (1, 2, true));
        w.sent(1, Some(0), (2, 1, false));
        assert_eq!(w.asked, [(2, 1), (1, 1)]);
        assert_eq!(w.peers, [(1, 0), (3, 2), (2, 1)]);
    }

    #[test]
    #[should_panic(expected = "monitor: new-peer: peer 1 is machine 0's, and machine 2 sent a Raft message under it")]
    fn new_peer_fails_any_other_message_under_the_askers_peer_id() {
        let mut w = seeded(&FullConfig::BASE, 1);
        w.sent(0, Some(2), (1, 3, true));
        w.sent(2, Some(1), (1, 2, false));
    }

    #[test]
    fn new_peer_lets_a_new_machine_take_a_new_peer_id() {
        let mut w = seeded(&FullConfig::WIPE, 1);
        for (peer, machine) in [(1, 0), (2, 1), (2, 1), (4, 3), (1, 0)] {
            w.peer(peer, machine, &String::new);
        }
        assert_eq!(w.peers, [(1, 0), (2, 1), (4, 3)]);
    }

    #[test]
    fn the_end_wants_every_live_machine_while_fewer_than_three() {
        let mut two = seeded(&FullConfig { servers: 2, ..FullConfig::BASE }, 1);
        (0..2).for_each(|k| two.made(k, 2));
        assert_eq!(two.end(2), None);
        assert!(two.end(1).is_some_and(|r| r.contains("1 voters, with 2 machines live: want 2")));
        two.kill(1);
        assert!(two.end(2).is_some_and(|r| r.contains("voter 2, the peer of machine 1")));
        assert_eq!(two.end(1), None);
    }

    /// Member links 5 and 6 up on server 0, from member id 1 on disks
    /// `disks`, as the `frames` monitor reads them (`full_monitor.rs`).
    fn two_member_links(disks: [[u8; 16]; 2]) {
        use crate::full_monitor::{Monitor, Role, Seen};
        let w = FullWorld::new(FullConfig::SOLO);
        let mut m = Monitor::default();
        for (link, disk) in [5, 6].into_iter().zip(disks) {
            let mut h = Vec::new();
            let hello = wire::link::Hello::member(crate::full::PROJECT, 1, [1; 16], disk, [5; 16]);
            wire::link::put_hello(&mut h, &hello).expect("a HELLO writes");
            // `LinkUp` carries the message's body, past its head.
            let up = Seen::LinkUp { link, hello: &h[ix(wire::frame::MESSAGE_HEAD)..] };
            let node = w.node(0, 0).expect("a server up");
            m.step((0, 0), &up, false, &kernel::NodeOut::default(), node, &|_| Some(Role::Member));
        }
    }

    /// `frames`: two member links up to one peer, one member id on one
    /// disk, fail the seed.
    #[test]
    #[should_panic(expected = "monitor: frames: server 0 holds two member links up to one peer")]
    fn frames_fails_two_member_links_up_to_one_peer() {
        two_member_links([[2; 16], [2; 16]]);
    }

    /// `frames`: a wiped dir back under an old member id is another peer
    /// (spec/HEAL.md 2.1), so its link beside the old one's, which a peer
    /// holds half open after a kill, is not two links up to one peer.
    #[test]
    fn frames_takes_a_wiped_dir_under_an_old_name_as_another_peer() {
        two_member_links([[2; 16], [3; 16]]);
    }
}
