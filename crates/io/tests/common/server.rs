//! A server in this process, for the tests that start one: its options,
//! the ports it listens on, and the test thread as its main thread.

use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::kthread::Call;
use ::io::line::TAKE_ROOM;
use ::io::room::Room;
use ::io::server::{Opts, Server};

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

/// Opens resource `name` with no options: its number.
pub fn open(s: &Server, name: &str) -> u64 {
    s.call(Call::Open { name: name.into(), options: vec![8, 0] }).line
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

/// `n` ports free on loopback now.
pub fn ports(n: usize) -> Vec<String> {
    let held: Vec<TcpListener> = (0..n).map(|_| TcpListener::bind("127.0.0.1:0").unwrap()).collect();
    held.iter().map(|l| l.local_addr().unwrap().to_string()).collect()
}

/// Whether this server leads both groups of its resource.
pub fn leads(s: &Server) -> bool {
    let st = s.stats();
    st.leads[0].load(Ordering::Acquire) && st.leads[1].load(Ordering::Acquire)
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
