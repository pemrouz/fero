//! A server in this process, for the tests that start one: its options,
//! the ports it listens on, and the test thread as its main thread.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::kthread::Call;
use ::io::line::TAKE_ROOM;
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use wire::line::health;
use wire::num::Reader;

use super::Scratch;

/// What the servers' threads stopped with, if anything.
pub type Halts = Arc<Mutex<Vec<String>>>;

pub fn halted(halts: &Halts) -> Vec<String> {
    halts.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Server `me` of `hosts` on `dir`, the calling thread its main: what
/// ships, but its stops write to `halts` in place of ending the process.
pub fn opts(dir: &Scratch, hosts: &[String], me: usize, halts: &Halts) -> Opts {
    let (h, l) = (Arc::clone(halts), Arc::clone(halts));
    Opts {
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        ..Opts::new("shop".into(), hosts.to_vec(), me, dir.path().to_path_buf())
    }
}

/// A server of one started with `o`, `orders` open and led.
#[track_caller]
pub fn led(o: Opts) -> Server {
    led_within(o, 10_000)
}

/// The same, with `ms` to lead in.
#[track_caller]
pub fn led_within(o: Opts, ms: u64) -> Server {
    let s = Server::start(o).unwrap();
    open(&s, "orders");
    assert!(turn_until(&s, ms, leads), "this server leads both groups");
    s
}

/// Call 8's options for rows in groups, `{ rows: 'grouped' }`: the tests'
/// row keys have two steps.
pub const IN_GROUPS: &[u8] = b"\x08\x01\x04rows\x07\x07grouped";

/// Opens resource `name`, the sessions' rows plain: its number.
pub fn open(s: &Server, name: &str) -> u64 {
    let options = if name == "#sessions" { &[8, 0] } else { IN_GROUPS };
    s.call(Call::Open { name: name.into(), options: options.to_vec() }).line
}

/// A take's items (SHAPES 10.3): each one's kind and body.
pub fn items(buf: &[u8]) -> Vec<(u8, &[u8])> {
    let (mut at, mut out) = (0, Vec::new());
    while at < buf.len() {
        let len = usize::try_from(u32::from_le_bytes(buf[at + 1..at + 5].try_into().unwrap())).unwrap();
        out.push((buf[at], &buf[at + 5..at + 5 + len]));
        at += 5 + len;
    }
    out
}

/// One take into `room`: its items.
pub fn take(s: &Server, room: &mut Room) -> Vec<(u8, Vec<u8>)> {
    let a = s.call(Call::Take(std::mem::take(room)));
    *room = a.room.expect("a take gives its room back");
    items(room.filled(a.line)).into_iter().map(|(kind, body)| (kind, body.to_vec())).collect()
}

/// `n` ports free on loopback now, each given once in this process. They lie
/// below those the system gives a socket that dials (32768 up), so no dial of
/// another test takes one before its server binds it.
pub fn ports(n: usize) -> Vec<String> {
    const FIRST: u32 = 1 << 14;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let start = std::process::id().wrapping_mul(577);
    let free = std::iter::repeat_with(|| {
        let port = FIRST + start.wrapping_add(NEXT.fetch_add(1, Ordering::Relaxed)) % FIRST;
        let l = TcpListener::bind(("127.0.0.1", u16::try_from(port).unwrap())).ok()?;
        Some(l.local_addr().unwrap().to_string())
    });
    free.flatten().take(n).collect()
}

/// Whether this server leads both groups of its resource.
pub fn leads(s: &Server) -> bool {
    let st = s.stats();
    st.leads[0].load(Ordering::Acquire) && st.leads[1].load(Ordering::Acquire)
}

/// Whether `is` holds of group `g` of some resource that server `s` says it
/// has (call 4): its commit and applied indexes, its voters and its learners.
pub fn group_is(s: &Server, g: u16, is: impl Fn(u64, u64, &[u8]) -> bool) -> bool {
    let a = s.call(Call::Health(Room::new(1 << 16)));
    let room = a.room.expect("call 4 lends its room back");
    let mut r = Reader::new(room.filled(a.line));
    while let (Ok(kind), Ok(len)) = (r.u8(), r.varint()) {
        let Ok(body) = r.take(len) else { break };
        if kind != health::GROUP || body.get(16..18) != Some(&g.to_le_bytes()) {
            continue;
        }
        let mut f = Reader::new(&body[19..]);
        let [_term, _leader, commit, applied] = [(); 4].map(|()| f.varint().unwrap());
        if is(commit, applied, &body[body.len() - 2..]) {
            return true;
        }
    }
    false
}

/// Runs a `load` of `o` for `n` writes on a thread of its own while this
/// one turns `servers`, at most `ms`: each write answered, as
/// [`Load::done`] gives them.
///
/// # Errors
/// `load`'s own, and one when the time ran out.
pub fn load_while_turning(servers: &[&Server], o: load::Opts, n: u64, ms: u64) -> Result<Vec<(u64, bool)>, String> {
    let writer = thread::spawn(move || {
        let mut l = Load::new(o);
        l.run(n, &AtomicBool::new(false), true).map(|()| l.done().to_vec())
    });
    if !turn_all(servers, &mut Room::new(TAKE_ROOM), ms, || writer.is_finished()) {
        return Err(format!("{n} writes of load do not end in {ms} ms"));
    }
    writer.join().map_err(|_| "load panicked".to_string())?
}

/// Turns of `s` until `what` holds, at most `ms`: whether it did.
pub fn turn_until(s: &Server, ms: u64, what: impl Fn(&Server) -> bool) -> bool {
    turn_all(&[s], &mut Room::new(TAKE_ROOM), ms, || what(s))
}

/// The main thread of every server in `servers` at once: each server that
/// woke gets a turn, and none without a wake (SHELL 2.2), until `what`
/// holds or `ms` pass. Whether it held.
pub fn turn_all(servers: &[&Server], room: &mut Room, ms: u64, what: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        for s in servers {
            if s.woke() {
                let _ = s.turn(room);
            }
        }
        if what() {
            return true;
        }
        // Any server's wake unparks this thread; each one's count says
        // which.
        thread::park_timeout(Duration::from_millis(5));
    }
    false
}

/// The place in `hosts` of the member with the lower name of the two.
pub fn lower_of_two(hosts: &[String]) -> usize {
    let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let c = ::io::names::Cluster::new("shop", &hosts, 0).unwrap();
    usize::from(c.members[1].name < c.members[0].name)
}
