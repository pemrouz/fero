//! The world's soft directory (spec/HEAL.md 5.1, `directory` and
//! `dirhost`; 2.13): the directory host, a service of the machine that
//! binds the world's `rendezvous` address, run by the `directory` crate's
//! own [`Directory`] and [`Takeover`]; each server's link there; the life's
//! `extra`; and clause (3) of the `directory` monitor.
//!
//! A link to the host is a loopback one, so it rides no link of the fake
//! network: the chaos neither loses nor cuts it, and its bytes reach the
//! far end within the step that sends them (5.1's picks). Node numbers it
//! with its `DIRECTORY` bit, below its other links' numbers.
//!
//! As `io`'s host (`dirhost.rs`): each server tries to bind the address at
//! its life's start, and binds when no machine hosts. Each time its link
//! there ends or its dial there fails while no try waits, it tries again
//! after the crate's drawn wait; a link there that comes up starts the
//! waits again. A server dials at its life's start and again 100 ticks
//! after its link ends or its dial fails, as no machine hosts. A crash of
//! the host's machine ends its table and every link to it. The table beats
//! each `ping.ms` while it has a link.
//!
//! (3), read at the seed's end, once calm: the host's table holds, for
//! each resource, one entry for each live machine that holds it, at that
//! machine's address, and no other (`soft-directory.1`, `.3`, `.4`, `.5`).
//! The calm waits for each live server's take-over try and, while a
//! machine hosts, for its link there ([`FullWorld::directory_unsettled`]).

use crate::exec::Out;
use crate::full::{FullWorld, Msg, ADDRESSES, PROJECT};
use crate::full_machines::Changes;
use crate::full_threads::Heard;
use crate::num::{ix, len64};
use crate::rng::{mix, Rng};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use directory::{Directory, Effect, Effects, Input, Named, Takeover};
use kernel::{resource_id, DIRECTORY};
use wire::frame;
use wire::link::{put_hello, Hello, Role};

/// The resource each life of a directory world opens beside its
/// configuration's, which no client asks (5.1).
pub const EXTRA: &str = "extra";

/// How the end's clause (3) starts each red.
const RED: &str = "monitor: directory: (3) at the end";

/// How long after its link ends, or its dial fails, a server dials the
/// host again, in ticks (5.1's pick).
const REDIAL_TICKS: u32 = 100;

/// Where a seed's directory draws come from: `mix(seed ^ DRAWS ^ ...)`, a
/// stream of its own, so no other configuration draws otherwise.
const DRAWS: u64 = 0x6469_7265_6374_6f72;

/// The world's directory: its host, if a machine hosts, and each server's
/// side of it.
#[derive(Debug, Default)]
pub(crate) struct Dirs {
    host: Option<Host>,
    sides: Vec<Side>,
    /// Listings the host sent, each to a server's Node link, to be heard
    /// at the server's next tick or frame.
    owed: Vec<(u32, u32, Vec<u8>)>,
}

/// The host: its machine, its table, and its links.
#[derive(Debug)]
struct Host {
    machine: u32,
    dir: Directory,
    fx: Effects,
    /// Each link, by the host's number: its caller's server and Node link.
    links: BTreeMap<u32, (u32, u32)>,
    next: u32,
    /// The tick of its next beat.
    beat: u32,
}

/// One server life's side: its take-over, its next try and dial, its link
/// there, and when its `extra` closes.
#[derive(Debug, Default)]
struct Side {
    takeover: Option<Takeover>,
    try_at: Option<u32>,
    dial_at: Option<u32>,
    /// Node's number of the link, and the host's.
    link: Option<(u32, u32)>,
    extra: Option<u32>,
}

impl FullWorld {
    /// Whether this configuration runs a directory.
    pub(crate) fn directs(&self) -> bool {
        matches!(self.cfg.changes, Changes::Directory | Changes::DirHost)
    }

    /// A seed's start: no host, and no side yet.
    pub(crate) fn directory_reset(&mut self) {
        self.dirs = Dirs::default();
        self.dirs.sides.resize_with(ix(self.cfg.servers), Side::default);
    }

    /// A server's life starts at `now`: it tries to bind and dials at
    /// once, before its app opens anything, and draws its `extra`'s close.
    pub(crate) fn directory_life(&mut self, server: u32, now: u32) {
        if !self.directs() {
            return;
        }
        let life = u64::from(self.servers[ix(server)].life);
        let mut rng = Rng::new(mix(self.seed ^ DRAWS ^ (u64::from(server) << 32) ^ life));
        let side = &mut self.dirs.sides[ix(server)];
        *side = Side {
            takeover: Some(Takeover::new(rng.next_u64())),
            try_at: Some(now),
            dial_at: Some(now),
            link: None,
            extra: Some(now + 20 + rng.below(100)),
        };
        self.directory_due(server, now);
    }

    /// The machine a planned kill takes: on `dirhost`, the host's while one
    /// hosts (spec/HEAL.md 5.1), else the one planned.
    #[must_use]
    pub fn directory_kill(&self, planned: u32) -> u32 {
        match &self.dirs.host {
            Some(h) if self.cfg.changes == Changes::DirHost => h.machine,
            _ => planned,
        }
    }

    /// The tick at which this life of `server` closes `extra`, in a
    /// directory world.
    #[must_use]
    pub fn extra_close(&self, server: u32) -> Option<u32> {
        self.dirs.sides.get(ix(server)).and_then(|s| s.extra)
    }

    /// At a server's tick: the listings owed it, its try and its dial when
    /// due, and the host's beat on its machine.
    pub(crate) fn directory_tick(&mut self, server: u32, now: u32, out: &mut Out<'_, Msg>) {
        if !self.directs() {
            return;
        }
        self.directory_owed(out);
        self.directory_due(server, now);
        // The beat is `ping.ms`, as `io`'s (spec/HEAL.md 2.13).
        let ping = self.cfg.ping_ms.unwrap_or(kernel::Dials::default().ping_ms);
        let every = u32::try_from(ping).unwrap_or(u32::MAX).max(1);
        let Some(h) = self.dirs.host.as_mut().filter(|h| h.machine == server) else { return };
        if h.links.is_empty() {
            h.beat = now + every;
        } else if h.beat <= now {
            // A late beat is stepped once, not once for each it missed.
            h.beat = if h.beat + every > now { h.beat + every } else { now + every };
            self.host_step(Input::Tick, now);
        }
    }

    /// A server's try and dial, when due.
    fn directory_due(&mut self, server: u32, now: u32) {
        let side = &mut self.dirs.sides[ix(server)];
        if side.try_at.is_some_and(|t| t <= now) {
            side.try_at = None;
            if self.dirs.host.is_none() {
                let seed = mix(self.seed ^ DRAWS ^ u64::from(now));
                let host = Host {
                    machine: server,
                    dir: Directory::new(seed),
                    fx: Effects::new(),
                    links: BTreeMap::new(),
                    next: 1,
                    beat: now,
                };
                self.dirs.host = Some(host);
            }
        }
        if self.dirs.sides[ix(server)].dial_at.is_some_and(|t| t <= now) {
            self.directory_dial(server, now);
        }
    }

    /// A server dials the host: with none, its dial fails; else its link is
    /// up at both ends, the caller's `HELLO` and the directory's crossing.
    fn directory_dial(&mut self, server: u32, now: u32) {
        self.dirs.sides[ix(server)].dial_at = None;
        if self.dirs.host.is_none() {
            return self.directory_failed(server, now);
        }
        let s = &mut self.servers[ix(server)];
        let nl = DIRECTORY | s.next_link;
        s.next_link += 1;
        let mut said = Vec::new();
        s.threads[0].node.hello(nl, &mut said);
        let h = self.dirs.host.as_mut().expect("a machine hosts");
        let hl = h.next;
        h.next += 1;
        h.links.insert(hl, (server, nl));
        let side = &mut self.dirs.sides[ix(server)];
        side.link = Some((nl, hl));
        if let Some(t) = side.takeover.as_mut() {
            t.up();
        }
        let nonce = {
            let a = mix(self.seed ^ DRAWS ^ (u64::from(h.machine) << 32) ^ u64::from(hl));
            let mut n = [0; 16];
            n[..8].copy_from_slice(&a.to_le_bytes());
            n[8..].copy_from_slice(&mix(a).to_le_bytes());
            n
        };
        if !self.host_hello(hl, &said, now) {
            return;
        }
        let mut f = Vec::new();
        frame::begin(&mut f);
        put_hello(&mut f, &Hello::directory(frame::VERSION, nonce)).expect("the directory's HELLO writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("the directory's HELLO seals");
        let (hello, _) = crate::full::split_first(&f).expect("the directory's HELLO reads");
        if self.dirs.sides[ix(server)].link == Some((nl, hl)) {
            self.hear(server, nl, Heard::Up(hello));
        }
    }

    /// A server's link to the host ended, or its dial failed: a try after
    /// the drawn wait unless one waits or it hosts, and a dial 100 ticks on.
    fn directory_failed(&mut self, server: u32, now: u32) {
        let hosts = self.dirs.host.as_ref().is_some_and(|h| h.machine == server);
        let side = &mut self.dirs.sides[ix(server)];
        side.link = None;
        if !hosts && side.try_at.is_none() {
            let wait = side.takeover.as_mut().and_then(Takeover::failed);
            side.try_at = wait.map(|ms| now + u32::try_from(ms).unwrap_or(u32::MAX));
        }
        side.dial_at = Some(now + REDIAL_TICKS);
    }

    /// A frame `thread` sent on a link of no end in the fake network: on
    /// its directory link `nl`, a loopback one (5.1), the host takes it
    /// while the link is up, and `Sent` counts it as any link's.
    pub(crate) fn directory_frame(&mut self, server: u32, thread: u32, nl: u32, f: &[u8], out: &mut Out<'_, Msg>) {
        let side = self.dirs.sides.get(ix(server));
        let Some((_, hl)) = side.and_then(|s| s.link).filter(|l| l.0 == nl) else { return };
        *self.servers[ix(server)].threads[ix(thread)].sent.entry(nl).or_insert(0) += len64(f);
        let now = out.now;
        self.host_frame(hl, f, now);
        self.directory_owed(out);
    }

    /// Node closed its directory link `nl`, `by` its thread: the host
    /// drops it, and the server's other threads hear it down.
    pub(crate) fn directory_closed(&mut self, server: u32, nl: u32, by: Option<u32>) {
        let side = self.dirs.sides.get(ix(server));
        let Some((_, hl)) = side.and_then(|s| s.link).filter(|l| l.0 == nl) else { return };
        let now = self.now;
        if let Some(h) = self.dirs.host.as_mut() {
            h.links.remove(&hl);
        }
        self.host_step(Input::Down { link: hl }, now);
        self.directory_failed(server, now);
        self.link_gone(server, nl, by);
    }

    /// A server crashed: the table goes with its host's machine, and every
    /// link to it ends; its own link to another host ends at once.
    pub(crate) fn directory_crash(&mut self, server: u32) {
        if !self.directs() {
            return;
        }
        let now = self.now;
        if self.dirs.host.as_ref().is_some_and(|h| h.machine == server) {
            let h = self.dirs.host.take().expect("a machine hosts");
            self.counters.host_ends += 1;
            for (caller, nl) in h.links.into_values().filter(|l| l.0 != server) {
                self.directory_down(caller, nl, now);
            }
        } else if let Some((_, hl)) = self.dirs.sides[ix(server)].link {
            if let Some(h) = self.dirs.host.as_mut() {
                h.links.remove(&hl);
            }
            self.host_step(Input::Down { link: hl }, now);
        }
        self.dirs.sides[ix(server)] = Side::default();
        self.dirs.owed.retain(|o| o.0 != server);
    }

    /// The host ended `server`'s link `nl`: its Node hears it down.
    fn directory_down(&mut self, server: u32, nl: u32, now: u32) {
        if self.dirs.sides[ix(server)].link.is_some_and(|l| l.0 == nl) {
            for t in &mut self.servers[ix(server)].threads {
                t.sent.remove(&nl);
            }
            self.hear(server, nl, Heard::Down);
            self.directory_failed(server, now);
        }
    }

    /// The caller's first frame on the host's link `hl`, its `HELLO` of
    /// role 3 naming its project, as `io`'s host reads it: the table takes
    /// the link up. One that does not read ends the link. Gives whether it
    /// is up.
    fn host_hello(&mut self, hl: u32, f: &[u8], now: u32) -> bool {
        let read = frame::read(f, frame::CAP).ok();
        let first = read.as_ref().and_then(|r| r.messages().next()).filter(|m| m.verb == frame::HELLO);
        let caller = first.and_then(|m| wire::link::hello(m.body).ok());
        match caller.filter(|h| h.version == frame::VERSION && h.role == Role::Directory && !h.project.is_empty()) {
            Some(h) => {
                let project = String::from(h.project);
                self.host_step(Input::Up { link: hl, project: &project }, now);
                true
            }
            None => {
                self.host_end(hl, now);
                false
            }
        }
    }

    /// A later frame on the host's link `hl`: each message a step of the
    /// table. A frame that does not read ends the link.
    fn host_frame(&mut self, hl: u32, f: &[u8], now: u32) {
        let Ok(read) = frame::read(f, frame::CAP) else { return self.host_end(hl, now) };
        if read.head.version != frame::VERSION {
            return self.host_end(hl, now);
        }
        for m in read.messages() {
            if !self.dirs.host.as_ref().is_some_and(|h| h.links.contains_key(&hl)) {
                return;
            }
            self.host_step(Input::Message { link: hl, verb: m.verb, flags: m.flags, body: m.body }, now);
        }
    }

    /// The host ends its link `hl`: its table drops it, and the caller's
    /// Node hears it down.
    fn host_end(&mut self, hl: u32, now: u32) {
        let Some(h) = self.dirs.host.as_mut() else { return };
        let Some((server, nl)) = h.links.remove(&hl) else { return };
        self.host_step(Input::Down { link: hl }, now);
        self.directory_down(server, nl, now);
    }

    /// One step of the host's table, and its effects: a listing owed its
    /// caller's Node, an end.
    fn host_step(&mut self, input: Input<'_>, now: u32) {
        let Some(h) = self.dirs.host.as_mut() else { return };
        h.dir.step(input, &mut h.fx);
        let mut ends = Vec::new();
        for e in &h.fx.list {
            match *e {
                Effect::Send { link, bytes } => {
                    if let Some(&(server, nl)) = h.links.get(&link) {
                        let mut f = Vec::new();
                        frame::begin(&mut f);
                        f.extend_from_slice(h.fx.of(bytes));
                        frame::seal(&mut f, frame::VERSION, &[]).expect("a listing seals");
                        self.dirs.owed.push((server, nl, f));
                    }
                }
                Effect::End { link, .. } => ends.push(link),
            }
        }
        for hl in ends {
            if let Some((server, nl)) = self.dirs.host.as_mut().and_then(|h| h.links.remove(&hl)) {
                self.directory_down(server, nl, now);
            }
        }
    }

    /// Each listing owed a Node, heard on its link while it is up.
    fn directory_owed(&mut self, out: &mut Out<'_, Msg>) {
        for (server, nl, f) in core::mem::take(&mut self.dirs.owed) {
            if self.dirs.sides[ix(server)].link.is_some_and(|l| l.0 == nl) {
                self.hear_frame(server, nl, f, out);
            }
        }
    }

    /// What the calm still waits for in a directory world: while no
    /// machine hosts, a live server's take-over try; while one does, each
    /// live server's link there. A try while one hosts finds the address
    /// taken, so the calm does not wait for it.
    #[must_use]
    pub fn directory_unsettled(&self) -> Option<String> {
        if !self.directs() {
            return None;
        }
        let hosted = self.dirs.host.is_some();
        for k in (0..self.cfg.servers).filter(|&k| !self.machines.is_gone(k)) {
            let side = &self.dirs.sides[ix(k)];
            if !hosted && side.try_at.is_some() {
                return Some(format!("server {k}'s take-over try waits, and no machine hosts"));
            }
            if hosted && side.link.is_none() {
                return Some(format!("server {k} has no link to the directory host"));
            }
        }
        None
    }

    /// `directory` (3), at `finish`.
    ///
    /// # Panics
    /// `monitor: directory: ...` when it does not hold.
    pub(crate) fn directory_check(&self) {
        if let Some(red) = self.directory_end() {
            panic!("{red}");
        }
    }

    /// `directory` (3), at the seed's end (spec/HEAL.md 5.1): what is
    /// wrong, in words.
    #[must_use]
    pub fn directory_end(&self) -> Option<String> {
        if !self.directs() {
            return None;
        }
        // A listing's name is right when it is the name its id is made of.
        let named = |id: &[u8; 16]| {
            let mut names = self.cfg.resources.iter().copied().chain([EXTRA, "#sessions", "#groups"]);
            names.find(|n| resource_id(PROJECT, n) == *id).map_or_else(|| format!("{id:02x?}"), String::from)
        };
        let mut want: Vec<([u8; 16], &str, u32)> = Vec::new();
        for k in (0..self.cfg.servers).filter(|&k| !self.machines.is_gone(k)) {
            let address = ADDRESSES[ix(self.machines.name(k))];
            want.extend(self.servers[ix(k)].numbers.values().map(|id| (*id, address, k)));
        }
        let Some(h) = &self.dirs.host else {
            let (id, _, k) = want.first()?;
            let name = named(id);
            return Some(format!("{RED} no machine hosts the directory, and server {k} holds {name}"));
        };
        let mut got: Vec<([u8; 16], String, String)> = Vec::new();
        for v in h.dir.entries() {
            match v.named {
                Named::Resource { name, id, address } if v.project == PROJECT && resource_id(PROJECT, name) == id => {
                    got.push((id, String::from(address), String::from(name)));
                }
                _ => return Some(format!("{RED} the host's table holds {v:?}, which no server announced")),
            }
        }
        got.sort();
        if let Some(w) = got.windows(2).find(|w| w[0] == w[1]) {
            return Some(format!("{RED} the host's table lists {} at {} twice", w[0].2, w[0].1));
        }
        for (id, address, k) in &want {
            if !got.iter().any(|g| g.0 == *id && g.1 == *address) {
                let name = named(id);
                return Some(format!("{RED} the host's table lacks {name} at {address}, which server {k} holds"));
            }
        }
        if let Some(g) = got.iter().find(|g| !want.iter().any(|w| w.0 == g.0 && w.1 == g.1)) {
            return Some(format!("{RED} the host's table lists {} at {}, which no live machine holds", g.2, g.1));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::Exec;
    use crate::full::FullConfig;
    use crate::full_client::{run_full_seed, Driver};
    use wire::link_heal::{self, Link};

    /// One message forged onto the host's link `hl`, in a frame of its own.
    fn forge(w: &mut FullWorld, hl: u32, m: &Link<'_>) {
        let mut f = Vec::new();
        frame::begin(&mut f);
        link_heal::put(&mut f, m).expect("a forged message writes");
        frame::seal(&mut f, frame::VERSION, &[]).expect("a forged frame seals");
        let now = w.now;
        w.host_frame(hl, &f, now);
    }

    /// (3) on a green seed's table forged: red on an entry no live machine
    /// holds, on one a machine holds and the table lacks, and with no
    /// host; green on each put right.
    #[test]
    fn three_is_red_on_a_forged_table_and_green_put_right() {
        let cfg = FullConfig::DIRECTORY;
        let (mut e, mut d) = (Exec::new(FullWorld::new(cfg)), Driver::new(cfg));
        let _ = run_full_seed(&mut e, &mut d, 1);
        let w = e.world_mut();
        assert_eq!(w.directory_end(), None);
        let (&hl, &(k, _)) = w.dirs.host.as_ref().expect("a machine hosts").links.iter().next().expect("a link");
        let address = ADDRESSES[ix(w.machines.name(k))];
        let ghost = Link::AnnounceResource { name: "ghost", id: resource_id(PROJECT, "ghost"), address };
        forge(w, hl, &ghost);
        let red = w.directory_end().unwrap_or_default();
        assert!(red.ends_with(&format!("lists ghost at {address}, which no live machine holds")), "{red}");
        forge(w, hl, &Link::WithdrawResource("ghost"));
        assert_eq!(w.directory_end(), None);
        forge(w, hl, &Link::WithdrawResource("orders"));
        let red = w.directory_end().unwrap_or_default();
        assert!(red.ends_with(&format!("lacks orders at {address}, which server {k} holds")), "{red}");
        let orders = Link::AnnounceResource { name: "orders", id: resource_id(PROJECT, "orders"), address };
        forge(w, hl, &orders);
        assert_eq!(w.directory_end(), None);
        let host = w.dirs.host.take();
        let red = w.directory_end().unwrap_or_default();
        assert!(red.starts_with("monitor: directory: (3) at the end no machine hosts the directory"), "{red}");
        w.dirs.host = host;
        assert_eq!(w.directory_end(), None);
    }
}
