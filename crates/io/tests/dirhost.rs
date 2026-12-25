//! The directory host (spec/HEAL.md 2.13): a server given a `rendezvous`
//! address hosts the box's soft directory there, links and announces to
//! it, and another server takes the host's place when the host stops
//! (`soft-directory.1`, `.3`, `.6`). A caller here is a plain socket that
//! speaks role 3 as a client does: its `HELLO`, then `LOOKUP`s.
//!
//! `a_lookup_round_trip_through_the_host` is a timed reading, ignored in
//! the suite: run it alone, under the box's timing lock, with
//! `cargo test --release -p io --test dirhost -- --ignored --nocapture`.

mod common;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use ::io::room::Room;
use ::io::server::{Opts, Server};
use common::open::say;
use common::scratch::Scratch;
use common::server::{self, open, ports, turn_all, Halts};
use wire::frame::{self, HEAD, HELLO, LISTING};
use wire::link::{put_hello, Hello, Role};
use wire::link_heal::{self, Link};

/// Server `me` of `hosts` of `project` on `dir`, its groups on one kernel
/// thread, with the box's `rendezvous`.
fn opts(dir: &Scratch, project: &str, hosts: &[String], rendezvous: SocketAddr, halts: &Halts) -> Opts {
    Opts {
        project: project.into(),
        threads: ::io::tape::Threads::One,
        rendezvous: Some(rendezvous),
        ..server::opts(dir, hosts, 0, halts)
    }
}

/// A free loopback address.
fn free() -> SocketAddr {
    ports(1)[0].parse().unwrap()
}

/// A caller of the directory: a plain socket, its `HELLO` sent.
struct Caller {
    s: TcpStream,
    number: u64,
}

impl Caller {
    /// Dials `at` with a caller's `HELLO` of `project`; `None` when the
    /// dial fails.
    fn dial(at: SocketAddr, project: &str) -> Option<Caller> {
        let mut s = TcpStream::connect_timeout(&at, Duration::from_millis(200)).ok()?;
        s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
        let mut f = Vec::new();
        frame::begin(&mut f);
        put_hello(&mut f, &Hello::caller(project, 1, [0; 16], [0; 16], [7; 16])).ok()?;
        frame::seal(&mut f, 1, &[]).ok()?;
        s.write_all(&f).ok()?;
        let own = read_frame(&mut s)?;
        let read = frame::read(&own, frame::CAP).ok()?;
        let first = read.messages().next()?;
        let h = wire::link::hello(first.body).ok()?;
        (first.verb == HELLO && h.role == Role::Directory && h.project.is_empty()).then_some(Caller { s, number: 0 })
    }

    /// One `LOOKUP` of `name`: the addresses its `LISTING` gives, or
    /// `None` when the link ended.
    fn lookup(&mut self, name: &str) -> Option<Vec<String>> {
        self.number += 1;
        let mut f = Vec::new();
        frame::begin(&mut f);
        link_heal::put(&mut f, &Link::LookupResource { number: self.number, name }).ok()?;
        frame::seal(&mut f, 1, &[]).ok()?;
        self.s.write_all(&f).ok()?;
        let got = read_frame(&mut self.s)?;
        let read = frame::read(&got, frame::CAP).ok()?;
        let m = read.messages().next().filter(|m| m.verb == LISTING)?;
        match link_heal::read(m.verb, m.flags, m.body).ok()? {
            Link::ListingAddresses { number, addresses } if number == self.number => {
                Some(addresses.texts().map(String::from).collect())
            }
            _ => None,
        }
    }
}

/// One whole frame from `s`, or `None` when it ends or is silent.
fn read_frame(s: &mut TcpStream) -> Option<Vec<u8>> {
    let mut head = vec![0; usize::try_from(HEAD).ok()?];
    s.read_exact(&mut head).ok()?;
    let len = u32::from_le_bytes(head[4..8].try_into().ok()?);
    let mut body = vec![0; usize::try_from(len).ok()?];
    s.read_exact(&mut body).ok()?;
    head.extend_from_slice(&body);
    Some(head)
}

/// Turns `servers` until a caller of `project` at `at` is given `want` for
/// `name`, at most `ms`: what it was last given.
fn listed(servers: &[&Server], at: SocketAddr, project: &str, name: &str, want: &[String], ms: u64) -> Vec<String> {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut last = Vec::new();
    let mut room = Room::new(64 << 10);
    while Instant::now() < end {
        if let Some(mut c) = Caller::dial(at, project) {
            while Instant::now() < end {
                let Some(got) = c.lookup(name) else { break };
                last = got;
                if last == want {
                    return last;
                }
                turn_all(servers, &mut room, 20, || false);
            }
        }
        turn_all(servers, &mut room, 20, || false);
    }
    last
}

/// `soft-directory.1`: a server with a `rendezvous` hosts the directory
/// there, and a resource it opens is listed at its member address. The
/// host takes no `HELLO` but a caller's.
#[test]
fn a_server_hosts_the_directory_and_announces_what_it_opens() {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(opts(&dir, "shop", &hosts, rendezvous, &halts)).unwrap();
    open(&s, "orders");
    assert_eq!(listed(&[&s], rendezvous, "shop", "orders", &hosts, 5_000), hosts);
    assert!(s.hosting(), "the one server hosts");
    // Another project's caller sees none of it (SHAPES 7.3).
    assert_eq!(Caller::dial(rendezvous, "mall").and_then(|mut c| c.lookup("orders")), Some(Vec::new()));
    // A member's or a client's `HELLO` ends the link at once.
    for role in [Role::Member, Role::Client] {
        let mut t = TcpStream::connect(rendezvous).unwrap();
        t.set_read_timeout(Some(Duration::from_millis(2_000))).unwrap();
        let mut f = Vec::new();
        frame::begin(&mut f);
        let h = Hello { role, ..Hello::member("shop", 1, [9; 16], [9; 16], [7; 16]) };
        let h = if role == Role::Client { Hello::client("shop", 1, [7; 16]) } else { h };
        put_hello(&mut f, &h).unwrap();
        frame::seal(&mut f, 1, &[]).unwrap();
        t.write_all(&f).unwrap();
        let mut b = [0; 1];
        assert_eq!(t.read(&mut b).ok(), Some(0), "a {role:?}'s HELLO at the rendezvous address");
    }
    assert!(s.stop());
    assert_eq!(server::halted(&halts), Vec::<String>::new());
}

/// `soft-directory.6` and `.3`: of two servers of a box, the first to bind
/// hosts, and the second announces to it; once the host stops, the second
/// takes its place within the take-over's waits and announces to itself
/// again, so its resource is listed once more.
#[test]
fn another_server_takes_the_host_s_place() {
    let halts = Halts::default();
    let (a_dir, b_dir) = (Scratch::new(), Scratch::new());
    let (a_hosts, b_hosts, rendezvous) = (ports(1), ports(1), free());
    let a = Server::start(opts(&a_dir, "shop", &a_hosts, rendezvous, &halts)).unwrap();
    open(&a, "orders");
    assert_eq!(listed(&[&a], rendezvous, "shop", "orders", &a_hosts, 5_000), a_hosts);
    let b = Server::start(opts(&b_dir, "mall", &b_hosts, rendezvous, &halts)).unwrap();
    open(&b, "items");
    assert_eq!(listed(&[&a, &b], rendezvous, "mall", "items", &b_hosts, 5_000), b_hosts);
    assert!(a.hosting() && !b.hosting(), "the first server hosts");
    let stopped = Instant::now();
    assert!(a.stop());
    assert_eq!(listed(&[&b], rendezvous, "mall", "items", &b_hosts, 8_000), b_hosts, "after the host stopped");
    assert!(b.hosting(), "the second server took the host's place");
    say(&format!("the second server listed again {} ms after the host stopped", stopped.elapsed().as_millis()));
    assert!(b.stop());
    assert_eq!(server::halted(&halts), Vec::<String>::new());
}

/// A reading: the time of a `LOOKUP`'s round trip through the host on
/// loopback, the median and the 99th of 20,000, after 2,000 to warm.
#[test]
#[ignore = "a timed reading: run it alone"]
fn a_lookup_round_trip_through_the_host() {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(opts(&dir, "shop", &hosts, rendezvous, &halts)).unwrap();
    open(&s, "orders");
    assert_eq!(listed(&[&s], rendezvous, "shop", "orders", &hosts, 5_000), hosts);
    let mut c = Caller::dial(rendezvous, "shop").unwrap();
    let mut times = Vec::new();
    for k in 0..22_000 {
        let at = Instant::now();
        assert_eq!(c.lookup("orders").as_deref(), Some(&hosts[..]));
        if k >= 2_000 {
            times.push(at.elapsed());
        }
    }
    times.sort();
    say(&format!("lookup round trip: median {:?}, 99th {:?}", times[times.len() / 2], times[times.len() * 99 / 100]));
    assert!(s.stop());
}
