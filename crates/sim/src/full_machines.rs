//! The full-stack world's machines as a set that changes (spec/HEAL.md 5.1):
//! the changes a configuration's seeds make to it, the name each machine
//! runs under, and the `new-peer` monitor.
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
//! verb, in the sender's step ([`Machines::sent`]); and after each step no
//! Node's table names a member link's far machine by another machine's
//! peer id, so a wiped dir back under its old name is red at the step that
//! takes its `HELLO`, before any Raft message names it.
//!
//! The world gives a Node its hosts in one of two forms ([`Form`]): its
//! own, each founder's peer id and disk id, as the world makes every dir;
//! or `io`'s, which knows only this server's own and each other host's
//! that the dir keeps from the first `HELLO` it took of that host
//! (`io/src/hosts.rs`, spec/HEAL.md 2.1). A replay makes the world's form
//! alone.
//!
//! `voters` reads each copy's config, its peers' machines named here
//! ([`Machines::machine_of`]); it is `full_voters.rs`'s.

use crate::exec::Change;
use crate::full::{member_id, shared_id, FullConfig, FullWorld, Link, ADDRESSES};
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
    /// `shared-root`: each machine is a server of one computer, all on one
    /// root ([`crate::full_root`]).
    Shared,
    /// `root-gone`: as `shared-root`, `data/` or a table deleted.
    SharedGone,
    /// `far`: in half the seeds as `grow`; each machine saves its groups and
    /// sends them to a copy far behind ([`crate::full_far`]).
    Far,
}

impl Changes {
    /// Whether the servers share one root.
    #[must_use]
    pub const fn shared(self) -> bool {
        matches!(self, Changes::Shared | Changes::SharedGone)
    }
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
            Changes::Directory | Changes::DirHost | Changes::Shared | Changes::SharedGone | Changes::Far => {
                self.servers
            }
        }
    }
}

/// A seed's machines: the name each runs under, the changes planned,
/// which have started and which are killed for good, and their disks.
#[derive(Debug, Default)]
pub struct Machines {
    /// How a Node is given its hosts; a seed's reset keeps it.
    pub form: Form,
    /// Whether every server runs on machine 0's root.
    shared: bool,
    /// Under `io`'s form, each machine's dir's disk id of each host, by
    /// name.
    kept: Vec<Vec<Option<[u8; 16]>>>,
    names: Vec<u32>,
    pub(crate) changes: Vec<Change>,
    pub disks: Disks,
    started: Vec<bool>,
    gone: Vec<bool>,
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
        self.shared = cfg.changes.shared();
        self.gone = vec![false; ix(n)];
        self.peers.clear();
        self.asked.clear();
        self.disks = Disks::plan(cfg, seed);
        self.kept = vec![vec![None; ix(cfg.names())]; ix(n)];
        let mut rng = Rng::new(mix(seed ^ PLAN));
        match cfg.changes {
            Changes::None | Changes::Short | Changes::Directory | Changes::Shared | Changes::SharedGone => {}
            Changes::DirHost => self.changes.push(Change::Kill { server: 0, at: 100 + rng.below(200) }),
            Changes::Far if rng.chance(500) => {}
            Changes::Grow | Changes::Far => {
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
    /// and neither the name nor the disk is its own. Another host kept with
    /// that disk is none again (spec/DISK.md 2.2).
    pub(crate) fn keep(&mut self, machine: u32, name: [u8; 16], disk: [u8; 16]) {
        let own = self.name(machine);
        let kept = &mut self.kept[ix(machine)];
        let host = (0..len32(kept)).find(|&k| member_id(k) == name && k != own);
        if let Some(k) = host.filter(|&k| kept[ix(k)].is_none() && disk != disk_id(machine)) {
            kept.iter_mut().filter(|d| **d == Some(disk)).for_each(|d| *d = None);
            kept[ix(k)] = Some(disk);
        }
    }

    /// A Node of `machine` made: its machine has started.
    pub(crate) fn made(&mut self, machine: u32) {
        self.started[ix(machine)] = true;
    }

    /// Whether a machine has started.
    #[must_use]
    pub fn started(&self, machine: u32) -> bool {
        self.started[ix(machine)]
    }

    /// A machine's peer id as its Node is given it: its name's number from
    /// 1 under the world's form ([`crate::full::members`]), its disk id's
    /// under `io`'s (spec/DISK.md 2.9).
    #[must_use]
    pub fn peer_id(&self, machine: u32) -> u64 {
        let name = self.name(machine);
        if self.shared {
            return kernel::members::peer_id(&self.disk(machine));
        }
        match self.form {
            Form::World => u64::from(name) + 1,
            Form::Io => kernel::members::peer_id(&disk_id(machine)),
        }
    }

    /// The disk id of the root a machine's Node runs on: its dir's own, or
    /// the one root's.
    #[must_use]
    pub fn disk(&self, machine: u32) -> [u8; 16] {
        disk_id(self.root(machine))
    }

    /// The machine whose root server `server` runs on: its own, or the
    /// first, whose root every server shares.
    const fn root(&self, server: u32) -> u32 {
        if self.shared {
            0
        } else {
            server
        }
    }

    /// The member id machine `machine`'s server goes by.
    #[must_use]
    pub fn member(&self, machine: u32) -> [u8; 16] {
        if self.shared {
            shared_id(machine)
        } else {
            member_id(self.name(machine))
        }
    }

    /// The machine whose peer id is `peer`, started or not.
    #[must_use]
    pub fn machine_of(&self, peer: u64) -> Option<u32> {
        (0..len32(&self.names)).find(|&k| self.peer_id(k) == peer)
    }

    /// Whether `peer` is the peer of a machine that has started.
    #[must_use]
    pub fn started_peer(&self, peer: u64) -> bool {
        self.machine_of(peer).is_some_and(|k| self.started[ix(k)])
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
        let (server, far) = (self.root(server), far.map(|f| self.root(f)));
        if !(asks && self.asked.contains(&(server, from))) {
            self.peer(from, server, &|| format!("machine {server} sent a Raft message under it"));
        }
        let Some(far) = far else { return };
        self.peer(to, far, &|| format!("machine {server} sent a Raft message to it on a link to machine {far}"));
        if asks && !self.asked.contains(&(far, from)) {
            self.asked.push((far, from));
        }
    }
}

impl Link {
    /// The endpoint at its other end from `endpoint`.
    fn far(&self, endpoint: u32) -> u32 {
        self.ends.iter().map(|e| e.endpoint()).find(|&p| p != endpoint).unwrap_or(endpoint)
    }
}

impl FullWorld {
    /// `new-peer` after a step of machine `server`: the peer id each of
    /// its Nodes' tables gives the machine at a member link's other end,
    /// then the Raft messages the step sent, as `frames` read them.
    pub(crate) fn new_peers(&mut self, server: u32) {
        let s = &self.servers[ix(server)];
        for (&link, wl) in &s.ends {
            let Some(far) = self.links.get(wl).map(|l| l.far(server)).filter(|&f| f != server) else { continue };
            for peer in s.threads.iter().filter_map(|t| t.node.link_peer(link)) {
                let how = || format!("machine {server}'s table names it for its link to machine {far}");
                self.machines.peer(peer, far, &how);
            }
        }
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
    fn a_root_is_kept_for_the_last_host_it_is_heard_at_and_never_this_servers_own() {
        let mut m = seeded(&FullConfig::BASE, 1);
        m.form = Form::Io;
        let (one, two) = (disk_id(1), disk_id(2));
        m.keep(0, member_id(1), disk_id(0));
        assert_eq!(m.kept(0).unwrap(), [None; 3], "its own root");
        m.keep(0, member_id(1), one);
        m.keep(0, member_id(1), two);
        assert_eq!(m.kept(0).unwrap(), [None, Some(one), None], "the first one kept stands");
        m.keep(0, member_id(2), one);
        assert_eq!(m.kept(0).unwrap(), [None, None, Some(one)], "a root at a second host");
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
