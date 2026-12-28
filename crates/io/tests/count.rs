//! What a frame costs a link thread (spec/SURFACE.md 5.19, "The lines"), a
//! count read by hand under callgrind: a link with no credit must cost
//! what it did before pacing.
//!
//! Ignored in the suite. Run it alone, built as tested, under callgrind
//! with a file a thread, `IO_COUNT` one case:
//!
//! ```text
//! IO_COUNT="out 4000" valgrind --tool=callgrind --separate-threads=yes \
//!   <the count test binary> --ignored --exact a_frames_count
//! ```
//!
//! The one link thread's file (the one whose functions are `io::links`'s)
//! holds its whole life's instructions; less the same with a count of 0,
//! over the count, they are a frame's.
//!
//! - `out <n>`: `n` frames of the kernel's, each one `DELTA` of 1 KiB, to a
//!   client link that takes each before the next is sent;
//! - `in <n>`: `n` frames from the client, each one `PING`, each taken off
//!   the ask inbox before the next is written;
//! - `credit <n>`: `out`'s frames on a link whose window is 2 MiB, each
//!   frame's bytes freed once it is read.
//!
//! The wait before a frame of deliveries is off (`wait_ns` 0), so the
//! count holds no timer's pass.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, sync_channel};
use std::time::Duration;

use ::io::links::{Arrived, Dials, Links, Opts, Out, Outgoing, Ups};
use ::io::names::Cluster;
use wire::frame::{begin, seal, DELTA, VERSION};
use wire::link::{put_hello, put_ping, Hello, Ping, Role};
use wire::num::put_u32;

/// One frame of these messages.
fn frame_of(messages: &[Vec<u8>]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    for m in messages {
        f.extend_from_slice(m);
    }
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// A message's bytes.
fn msg(verb: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![verb, 0];
    put_u32(&mut m, u32::try_from(body.len()).unwrap());
    m.extend_from_slice(body);
    m
}

fn read_frame(s: &mut impl Read) -> Vec<u8> {
    let mut f = vec![0; 12];
    s.read_exact(&mut f).unwrap();
    let len = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
    f.resize(12 + usize::try_from(len).unwrap(), 0);
    s.read_exact(&mut f[12..]).unwrap();
    f
}

#[test]
#[ignore = "a count, run alone under callgrind"]
fn a_frames_count() {
    let case = std::env::var("IO_COUNT").expect("IO_COUNT names the case");
    let words: Vec<&str> = case.split(' ').collect();
    let n: usize = words[1].parse().unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let cluster = Cluster::new("shop", &[port.as_str()], 0).unwrap();
    let (mtx, _members) = sync_channel(64);
    let (atx, asks) = sync_channel(64);
    let (rtx, _returns) = channel();
    let ups = Ups { members: mtx, asks: atx, returns: rtx, kernel: None };
    let dials = Dials { threads: 1, ping_ms: 60_000, wait_ns: 0, ..Dials::default() };
    let opts = Opts {
        cluster,
        open: false,
        seed: [3; 16],
        disk: [0x0d; 16],
        dials,
        asks: None,
        keys: None,
        rendezvous: Vec::new(),
        watch: None,
    };
    let (links, mut to) = Links::start(opts, ups).unwrap();
    let mut c = TcpStream::connect(links.local_addr()).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let _ = read_frame(&mut c);
    let mut hello = Vec::new();
    put_hello(&mut hello, &Hello { role: Role::Client, ..Hello::client("shop", VERSION, [5; 16]) }).unwrap();
    let credit = words[0] == "credit";
    let mut first = vec![hello];
    if credit {
        let mut m = Vec::new();
        wire::flow::put_credit(&mut m, 0, 2 << 20).unwrap();
        first.push(m);
    }
    c.write_all(&frame_of(&first)).unwrap();
    let Ok(Arrived::Up { link, .. }) = asks.recv_timeout(Duration::from_secs(60)) else { panic!("no up") };
    if credit {
        assert!(matches!(asks.recv_timeout(Duration::from_secs(60)), Ok(Arrived::Frame { .. })), "the credit's frame");
    }
    let delta = frame_of(&[msg(DELTA, &[7; 1024])]);
    match words[0] {
        "out" | "credit" => {
            for _ in 0..n {
                to.try_send(Out::Frame { link, frame: Outgoing::whole(delta.clone()) }).unwrap();
                let got = read_frame(&mut c);
                assert_eq!(got.len(), delta.len());
                if credit {
                    let mut m = Vec::new();
                    wire::flow::put_credit(&mut m, 0, u64::try_from(got.len() - 12).unwrap()).unwrap();
                    c.write_all(&frame_of(&[m])).unwrap();
                    assert!(matches!(asks.recv_timeout(Duration::from_secs(60)), Ok(Arrived::Frame { .. })));
                }
            }
        }
        "in" => {
            let mut ping = Vec::new();
            put_ping(&mut ping, Ping::at(9)).unwrap();
            let f = frame_of(&[ping]);
            for _ in 0..n {
                c.write_all(&f).unwrap();
                assert!(matches!(asks.recv_timeout(Duration::from_secs(60)), Ok(Arrived::Frame { .. })));
            }
        }
        other => panic!("no case {other}"),
    }
    assert!(links.stop(), "a link thread panicked");
}
