//! The directory host's rows (spec/HEAL.md 2.13): a server given a
//! `rendezvous` address hosts the box's soft directory there, links and
//! announces to it, withdraws what it closes, and another server takes the
//! host's place when the host stops (`soft-directory.1`, `.3`, `.5`, `.6`).
//! A caller here is a plain socket, or a page's, that speaks role 3 as a
//! client does: its `HELLO`, then `LOOKUP`s.
//!
//! The host's own limits, as 2.13's take-over says: a caller whose `HELLO`
//! has not passed in 20 beats is ended, so is one whose queued listings
//! pass a member link's cap, and two links' `HELLO`s share no nonce bytes.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::io::dirhost::{self, Watch};
use ::io::kthread::Call;
use ::io::load::page::Page;
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Threads;
use wire::frame::{self, HEAD, HELLO, LISTING};
use wire::link::{put_hello, Hello, Role};
use wire::link_heal::{self, Link};

use super::server::{self, open, ports, turn_all, Halts};
use super::{Row, Scratch};
use crate::check;

/// The rows the plants switch markers off on.
pub const DIR_ROWS: &[(&str, Row)] = &[
    (
        "a_server_hosts_the_directory_and_announces_what_it_opens",
        a_server_hosts_the_directory_and_announces_what_it_opens,
    ),
    ("another_server_takes_the_host_s_place", another_server_takes_the_host_s_place),
    ("a_caller_with_no_hello_is_ended_in_20_beats", a_caller_with_no_hello_is_ended_in_20_beats),
    ("a_caller_that_never_reads_is_ended_past_the_cap", a_caller_that_never_reads_is_ended_past_the_cap),
    ("two_links_hellos_share_no_nonce_bytes", two_links_hellos_share_no_nonce_bytes),
    ("a_closed_copy_is_withdrawn_under_one", a_closed_copy_is_withdrawn_under_one),
    ("a_closed_copy_is_withdrawn_under_group", a_closed_copy_is_withdrawn_under_group),
    ("a_closed_copy_is_withdrawn_under_shared", a_closed_copy_is_withdrawn_under_shared),
];

/// Server 0 of `hosts` of `project` on `dir`, its groups under `threads`,
/// with the box's `rendezvous`.
pub fn opts(dir: &Scratch, project: &str, hosts: &[String], rendezvous: SocketAddr, halts: &Halts) -> Opts {
    Opts {
        project: project.into(),
        threads: Threads::One,
        rendezvous: Some(rendezvous),
        ..server::opts(dir, hosts, 0, halts)
    }
}

/// A free loopback address.
pub fn free() -> SocketAddr {
    ports(1)[0].parse().expect("a loopback address")
}

/// A caller of the directory: a plain socket, its `HELLO` sent.
pub struct Caller {
    pub s: Page<TcpStream>,
    /// The directory's `HELLO` nonce on this link.
    pub nonce: [u8; 16],
    number: u64,
}

impl Caller {
    /// Dials `at` with a caller's `HELLO` of `project`; `None` when the
    /// dial fails or the host's `HELLO` is not the directory's.
    pub fn dial(at: SocketAddr, project: &str) -> Option<Caller> {
        Caller::dial_as(at, project, false)
    }

    /// The same as a page does it, over a WebSocket, if `ws`.
    pub fn dial_as(at: SocketAddr, project: &str, ws: bool) -> Option<Caller> {
        let s = TcpStream::connect_timeout(&at, Duration::from_millis(200)).ok()?;
        s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
        let mut s = Page::new(s, ws).ok()?;
        let mut f = Vec::new();
        frame::begin(&mut f);
        put_hello(&mut f, &Hello::caller(project, 1, [0; 16], [0; 16], [7; 16])).ok()?;
        frame::seal(&mut f, 1, &[]).ok()?;
        s.write_all(&f).ok()?;
        let own = read_frame(&mut s)?;
        let read = frame::read(&own, frame::CAP).ok()?;
        let first = read.messages().next()?;
        let h = wire::link::hello(first.body).ok()?;
        let ok = first.verb == HELLO && h.role == Role::Directory && h.project.is_empty();
        ok.then_some(Caller { s, nonce: h.nonce, number: 0 })
    }

    /// One `LOOKUP` of `name`: the addresses its `LISTING` gives, or
    /// `None` when the link ended.
    pub fn lookup(&mut self, name: &str) -> Option<Vec<String>> {
        self.number += 1;
        self.s.write_all(&lookups(self.number, name, 1)).ok()?;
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

/// One frame of `n` `LOOKUP`s of `name`, numbered from `from`.
pub fn lookups(from: u64, name: &str, n: u64) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    for k in 0..n {
        link_heal::put(&mut f, &Link::LookupResource { number: from + k, name }).expect("a lookup within bounds");
    }
    frame::seal(&mut f, 1, &[]).expect("a frame within its cap");
    f
}

/// One whole frame from `s`, or `None` when it ends or is silent.
pub fn read_frame(s: &mut impl Read) -> Option<Vec<u8>> {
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
pub fn listed(servers: &[&Server], at: SocketAddr, project: &str, name: &str, want: &[String], ms: u64) -> Vec<String> {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut last = vec![String::from("(no listing)")];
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

/// Turns `servers` until `s`'s host holds `links` links, at most `ms`.
fn host_links(servers: &[&Server], s: &Server, links: u64, ms: u64) -> bool {
    turn_all(servers, &mut Room::new(64 << 10), ms, || s.hosted().is_some_and(|h| h.links == links))
}

/// Whether `s` reads its end within `ms`: the peer closed it.
fn ended_within(s: &mut TcpStream, ms: u64) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut b = [0; 4096];
    while Instant::now() < end {
        let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
        match s.read(&mut b) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return true,
        }
    }
    false
}

/// `soft-directory.1`: a server with a `rendezvous` hosts the directory
/// there, and a resource it opens once its own link there is up is listed
/// at its member address. Another project's caller sees none of it, and
/// the host takes no `HELLO` but a caller's.
fn a_server_hosts_the_directory_and_announces_what_it_opens() -> Result<(), String> {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(opts(&dir, "shop", &hosts, rendezvous, &halts)).map_err(|e| format!("{e}"))?;
    check!(host_links(&[&s], &s, 1, 5_000), "the server's own link to its host is up: {:?}", s.hosted());
    open(&s, "orders");
    let got = listed(&[&s], rendezvous, "shop", "orders", &hosts, 5_000);
    check!(got == hosts, "orders listed at {got:?}, not {hosts:?}");
    check!(s.hosting(), "the one server hosts");
    let other = Caller::dial(rendezvous, "mall").and_then(|mut c| c.lookup("orders"));
    check!(other == Some(Vec::new()), "another project's caller was given {other:?}");
    let page = Caller::dial_as(rendezvous, "shop", true).and_then(|mut c| c.lookup("orders"));
    check!(page.as_ref() == Some(&hosts), "a page was given {page:?}, not {hosts:?}");
    for role in [Role::Member, Role::Client] {
        let mut t = TcpStream::connect(rendezvous).map_err(|e| format!("{e}"))?;
        let mut f = Vec::new();
        frame::begin(&mut f);
        let h = if role == Role::Client {
            Hello::client("shop", 1, [7; 16])
        } else {
            Hello::member("shop", 1, [9; 16], [9; 16], [7; 16])
        };
        put_hello(&mut f, &h).map_err(|e| format!("{e:?}"))?;
        frame::seal(&mut f, 1, &[]).map_err(|e| format!("{e:?}"))?;
        t.write_all(&f).map_err(|e| format!("{e}"))?;
        check!(ended_within(&mut t, 2_000), "a {role:?}'s HELLO at the rendezvous address was taken");
    }
    check!(s.stop(), "the server stopped with a panic");
    check!(server::halted(&halts).is_empty(), "halts: {:?}", server::halted(&halts));
    Ok(())
}

/// `soft-directory.6` and `.3`: of two servers of a box, the first to bind
/// hosts, and the second announces to it; once the host stops, the second
/// takes its place within the take-over's waits and announces to itself
/// again, so its resource is listed once more.
fn another_server_takes_the_host_s_place() -> Result<(), String> {
    let halts = Halts::default();
    let (a_dir, b_dir) = (Scratch::new(), Scratch::new());
    let (a_hosts, b_hosts, rendezvous) = (ports(1), ports(1), free());
    let a = Server::start(opts(&a_dir, "shop", &a_hosts, rendezvous, &halts)).map_err(|e| format!("{e}"))?;
    open(&a, "orders");
    let got = listed(&[&a], rendezvous, "shop", "orders", &a_hosts, 5_000);
    check!(got == a_hosts, "orders listed at {got:?}");
    let b = Server::start(opts(&b_dir, "mall", &b_hosts, rendezvous, &halts)).map_err(|e| format!("{e}"))?;
    open(&b, "items");
    let got = listed(&[&a, &b], rendezvous, "mall", "items", &b_hosts, 5_000);
    check!(got == b_hosts, "items listed at {got:?}");
    check!(a.hosting() && !b.hosting(), "the first server hosts");
    check!(a.stop(), "the host stopped with a panic");
    let got = listed(&[&b], rendezvous, "mall", "items", &b_hosts, 8_000);
    check!(got == b_hosts, "after the host stopped, items listed at {got:?}");
    check!(b.hosting(), "the second server took the host's place");
    check!(b.stop(), "the second server stopped with a panic");
    check!(server::halted(&halts).is_empty(), "halts: {:?}", server::halted(&halts));
    Ok(())
}

/// A link to the host that sends nothing is ended once 20 beats pass with
/// no caller's `HELLO`, 2 s at `ping.ms` 100.
fn a_caller_with_no_hello_is_ended_in_20_beats() -> Result<(), String> {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(opts(&dir, "shop", &hosts, rendezvous, &halts)).map_err(|e| format!("{e}"))?;
    check!(host_links(&[&s], &s, 1, 5_000), "the server's own link to its host is up");
    let mut t = TcpStream::connect(rendezvous).map_err(|e| format!("{e}"))?;
    let at = Instant::now();
    check!(ended_within(&mut t, 4_000), "a link with no HELLO still up after 4 s");
    let took = at.elapsed();
    check!(took >= Duration::from_millis(1_500), "a link with no HELLO ended after {took:?}, before 20 beats");
    check!(host_links(&[&s], &s, 1, 2_000), "the host still holds the silent link: {:?}", s.hosted());
    check!(s.stop(), "the server stopped with a panic");
    Ok(())
}

/// A caller that sends `LOOKUP`s and never reads is ended once the
/// listings queued for it pass a member link's cap, set at 1 MiB here, and
/// the host holds nothing of it after.
fn a_caller_that_never_reads_is_ended_past_the_cap() -> Result<(), String> {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let mut o = opts(&dir, "shop", &hosts, rendezvous, &halts);
    o.links.member_cap = 1 << 20;
    let s = Server::start(o).map_err(|e| format!("{e}"))?;
    check!(host_links(&[&s], &s, 1, 5_000), "the server's own link to its host is up");
    open(&s, "orders");
    let got = listed(&[&s], rendezvous, "shop", "orders", &hosts, 5_000);
    check!(got == hosts, "orders listed at {got:?}");
    let mut c = Caller::dial(rendezvous, "shop").ok_or("the caller's dial failed")?;
    let _ = c.s.under.set_write_timeout(Some(Duration::from_millis(200)));
    let burst = lookups(1_000, "orders", 20_000);
    let end = Instant::now() + Duration::from_secs(20);
    check!(c.lookup("orders") == Some(hosts.clone()), "the caller's lookup was not answered");
    let (mut sent, mut at) = (0u64, 0);
    let ended = loop {
        if Instant::now() >= end || sent > 256 << 20 {
            break false;
        }
        // A write that takes part of the burst goes on from where it
        // stopped, so the frames stay whole.
        match c.s.write(&burst[at..]) {
            Ok(n) => {
                sent += n as u64;
                at = (at + n) % burst.len();
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                if s.hosted().is_some_and(|h| h.links == 1) {
                    break true;
                }
            }
            Err(_) => break true,
        }
    };
    check!(ended, "the host kept a caller that never reads, {sent} bytes of lookups in: {:?}", s.hosted());
    check!(host_links(&[&s], &s, 1, 2_000), "the host still holds the ended link: {:?}", s.hosted());
    check!(s.stop(), "the server stopped with a panic");
    Ok(())
}

/// The directory's `HELLO` on two links: their nonces share no half, so a
/// caller learns nothing of the life's seed from them.
fn two_links_hellos_share_no_nonce_bytes() -> Result<(), String> {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(opts(&dir, "shop", &hosts, rendezvous, &halts)).map_err(|e| format!("{e}"))?;
    check!(host_links(&[&s], &s, 1, 5_000), "the server's own link to its host is up");
    let a = Caller::dial(rendezvous, "shop").ok_or("the first caller's dial failed")?;
    let b = Caller::dial(rendezvous, "shop").ok_or("the second caller's dial failed")?;
    let (x, y) = (a.nonce, b.nonce);
    check!(x[..8] != y[..8] && x[8..] != y[8..], "two links' nonces share a half: {x:?} and {y:?}");
    check!(x[8..12] != [0; 4] && x[12..] != [0; 4], "a nonce holds zeros where a link number would go: {x:?}");
    check!(s.stop(), "the server stopped with a panic");
    Ok(())
}

/// The row that runs a process out of handles, as the links' has it (SHELL
/// 7.2): every handle but one opened, one caller dials the host with it, so
/// the host's accept fails with `EMFILE`; once the handles are let go, the
/// caller must be answered with no other link to bring an event. Run only
/// in a child process of its own (`tests/dirhost.rs`).
pub fn a_caller_met_out_of_handles_is_taken_after() -> Result<(), String> {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(opts(&dir, "shop", &hosts, rendezvous, &halts)).map_err(|e| format!("{e}"))?;
    check!(host_links(&[&s], &s, 1, 5_000), "the server's own link to its host is up");
    let held = super::lrows::every_handle_but_one()?;
    let mut t = met_out_of_handles(rendezvous)?;
    drop(held);
    let _ = t.set_read_timeout(Some(Duration::from_secs(2)));
    check!(read_frame(&mut t).is_some(), "no HELLO within 2 s of the handles let go: the accept was not tried again");
    check!(s.stop(), "the server stopped with a panic");
    Ok(())
}

/// The same with no link at the host, as for its first caller: no beat
/// wakes the host's thread then, so only the wait it sets itself brings it
/// back to the caller. The host runs alone here, since a server's own link
/// there beats. Run only in a child process of its own
/// (`tests/dirhost.rs`).
pub fn a_first_caller_met_out_of_handles_is_taken_after() -> Result<(), String> {
    let (rendezvous, dials) = (free(), ::io::links::Dials::default());
    let (watch, stop) = (Arc::new(Watch::default()), Arc::new(AtomicBool::new(false)));
    let o = dirhost::Opts { rendezvous, beat_ms: 100, seed: [1; 16], key: [2; 16], dials };
    let host = dirhost::start(o, watch.clone(), stop.clone()).map_err(|e| format!("the host: {e}"))?;
    let end = Instant::now() + Duration::from_secs(2);
    while !watch.hosting() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    check!(watch.hosting(), "the host is up");
    let held = super::lrows::every_handle_but_one()?;
    let mut t = met_out_of_handles(rendezvous)?;
    drop(held);
    let _ = t.set_read_timeout(Some(Duration::from_secs(2)));
    check!(read_frame(&mut t).is_some(), "no HELLO within 2 s of the handles let go: the accept was not tried again");
    stop.store(true, Ordering::Relaxed);
    watch.wake();
    check!(host.join().is_ok(), "the host's thread panicked");
    Ok(())
}

/// A caller that dials `at` with the process's last handle and sends its
/// `HELLO`: not taken while no handle is left for the host.
fn met_out_of_handles(at: SocketAddr) -> Result<TcpStream, String> {
    let mut t = TcpStream::connect(at).map_err(|e| format!("the dial: {e}"))?;
    let mut f = Vec::new();
    frame::begin(&mut f);
    put_hello(&mut f, &Hello::caller("shop", 1, [0; 16], [0; 16], [7; 16])).map_err(|e| format!("{e:?}"))?;
    frame::seal(&mut f, 1, &[]).map_err(|e| format!("{e:?}"))?;
    t.write_all(&f).map_err(|e| format!("{e}"))?;
    let _ = t.set_read_timeout(Some(Duration::from_millis(100)));
    check!(read_frame(&mut t).is_none(), "the caller was taken with no handle left");
    Ok(t)
}

/// `soft-directory.5` under `threads`: a resource opened is listed, and
/// once the server closes it, it is listed no more, though its link to the
/// host stays up.
fn withdrawn_at_close(threads: Threads) -> Result<(), String> {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(Opts { threads, ..opts(&dir, "shop", &hosts, rendezvous, &halts) })
        .map_err(|e| format!("{e}"))?;
    check!(host_links(&[&s], &s, 1, 5_000), "the server's own link to its host is up");
    let orders = open(&s, "orders");
    let got = listed(&[&s], rendezvous, "shop", "orders", &hosts, 5_000);
    check!(got == hosts, "{threads:?}: orders listed at {got:?}");
    let _ = s.call(Call::Close { resource: orders });
    let got = listed(&[&s], rendezvous, "shop", "orders", &[], 3_000);
    check!(got.is_empty(), "{threads:?}: orders still listed at {got:?} after its close");
    check!(host_links(&[&s], &s, 1, 2_000), "{threads:?}: the host holds not just the server's link: {:?}", s.hosted());
    check!(s.stop(), "the server stopped with a panic");
    check!(server::halted(&halts).is_empty(), "halts: {:?}", server::halted(&halts));
    Ok(())
}

fn a_closed_copy_is_withdrawn_under_one() -> Result<(), String> {
    withdrawn_at_close(Threads::One)
}

fn a_closed_copy_is_withdrawn_under_group() -> Result<(), String> {
    withdrawn_at_close(Threads::Group)
}

fn a_closed_copy_is_withdrawn_under_shared() -> Result<(), String> {
    withdrawn_at_close(Threads::Shared(2))
}
