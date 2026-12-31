//! P2 end to end (spec/SURFACE.md 5.19): a real server, under `one`,
//! `group` and `shared`, and a reader over a socket that sends a window
//! of 2 MiB and frees each frame once its sink, slower than the writer,
//! has had it. 3,000 writes of 8 KiB over 200 rows come in some 0.5 s;
//! the reader takes some 20 ms a frame. Its ring at 1 MiB, the server
//! drops batches the reader is owed while its link is paused.
//!
//! Each row checks: forms 13 and 14 on the tape of each thread that holds
//! a sub, in turn, the last a 14, and on no other; at least one skip, a
//! picture that starts on a sub already live; no `END`; the reader's rows,
//! once it has caught up, the rows of a fresh picture; the most a link
//! thread held for the link, its queue and its waits, at most W plus
//! `flow`'s 8 MiB cap, and the most `flow` held for any link at most its
//! cap (both read through the test feature `peaks`); and no frame of
//! `CREDIT`s alone on any tape (pick 2).

mod common;

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ::io::load;
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Threads;
use wire::flow::{delta, end, put_credit, put_sub, snap, STATE, WHOLE};
use wire::frame::{self, CAP, CREDIT, DELTA, END, HELLO, PING, SNAP};
use wire::record::Body;
use wire::tape::{hand, kind};
use wire::Keys;

use common::client::{hello, sealed, Frames};
use common::grows::threads_events;
use common::server::{halted, load_while_turning, opts, ports, turn_all, Halts};
use common::Scratch;

/// The reader's window, a client's.
const W: u64 = 2 << 20;

/// `flow`'s cap on a link's queue.
const CAP_8: u64 = 8 << 20;

/// Each row by its key's list: its sequence and its value's bytes.
type Rows = BTreeMap<Vec<u8>, (u64, Vec<u8>)>;

/// What a reader has had.
#[derive(Default)]
struct Seen {
    rows: Rows,
    /// Each sub's picture whole.
    live: [bool; 2],
    /// Pictures that began on a sub already live.
    skips: u64,
    frames: u64,
    last_frame: Option<Instant>,
    ended: Vec<u8>,
    err: Option<String>,
}

/// Sub 1's place, and sub 2's.
fn ix(sub: u64) -> Result<usize, String> {
    match sub {
        1 => Ok(0),
        2 => Ok(1),
        n => Err(format!("a message of sub {n}")),
    }
}

/// One frame read into `s`: the bytes of `flow`'s messages in it.
fn fold(s: &mut Seen, f: &[u8], keys: &mut Keys) -> Result<u64, String> {
    let read = frame::read(f, CAP).map_err(|e| format!("a frame: {e:?}"))?;
    let mut flows = 0;
    for m in read.messages() {
        match m.verb {
            HELLO | PING => continue,
            SNAP | DELTA | END => flows += u64::from(frame::MESSAGE_HEAD) + m.body.len() as u64,
            v => return Err(format!("verb {v:#x}")),
        }
        match m.verb {
            SNAP => {
                let p = snap(m.flags, m.body, keys).map_err(|e| format!("a SNAP: {e:?}"))?;
                let i = ix(p.sub)?;
                if p.first && s.live[i] {
                    s.skips += 1;
                }
                for row in p.rows {
                    if row.whole.is_some() || p.cut || p.piece.is_some() {
                        return Err("a cut row".into());
                    }
                    let key = row.key.bytes().to_vec();
                    let seq = row.version.seq();
                    if s.rows.get(&key).is_none_or(|&(held, _)| held <= seq) {
                        s.rows.insert(key, (seq, row.value.to_vec()));
                    }
                }
                if p.last {
                    s.live[i] = true;
                }
            }
            DELTA => {
                let d = delta(m.flags, m.body, keys).map_err(|e| format!("a DELTA: {e:?}"))?;
                if !s.live[ix(d.sub)?] {
                    return Err(format!("a DELTA on sub {} before its picture", d.sub));
                }
                for run in d.runs {
                    for rec in run.records() {
                        let Body::Change { change, .. } = rec.body else { continue };
                        if change.path().left() != 0 {
                            return Err("a field write".into());
                        }
                        let key = change.rows().bytes().to_vec();
                        if s.rows.get(&key).is_some_and(|&(held, _)| held >= rec.seq) {
                            continue;
                        }
                        match change.value() {
                            Some(v) => s.rows.insert(key, (rec.seq, v.to_vec())),
                            None => s.rows.remove(&key),
                        };
                    }
                }
            }
            _ => s.ended.push(end(m.flags, m.body).map_err(|e| format!("an END: {e:?}"))?.code),
        }
    }
    Ok(flows)
}

/// A link's first frame: its window, if any, then a whole `SUB` of each
/// group of `id`, subs 1 and 2.
fn first_frame(id: &[u8; 16], window: Option<u64>) -> Vec<u8> {
    let mut m = Vec::new();
    if let Some(w) = window {
        put_credit(&mut m, 0, w).unwrap();
    }
    for g in 0..2u16 {
        put_sub(&mut m, u64::from(g) + 1, id, WHOLE, STATE, g, &[], None).unwrap();
    }
    [hello(), sealed(&m)].concat()
}

/// The slow reader: each frame read, then its sink's `sink_ms`, then a
/// `CREDIT` of the frame's bytes of `flow`'s, as a client frees.
fn slow_reader(
    host: &str,
    id: &[u8; 16],
    sink_ms: u64,
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    let mut r = TcpStream::connect(host).unwrap();
    r.write_all(&first_frame(id, Some(W))).unwrap();
    r.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    thread::spawn(move || {
        let (mut inb, mut keys) = (Frames::default(), Keys::new());
        while !stop.load(Ordering::Acquire) {
            match inb.more(&mut r) {
                Ok(true) => {}
                Ok(false) => {
                    seen.lock().unwrap().err.get_or_insert("the link ended".into());
                    return;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => {
                    seen.lock().unwrap().err.get_or_insert(format!("read: {e}"));
                    return;
                }
            }
            while let Some(f) = inb.whole() {
                let freed = {
                    let mut s = seen.lock().unwrap();
                    let got = fold(&mut s, &f, &mut keys);
                    s.frames += 1;
                    s.last_frame = Some(Instant::now());
                    match got {
                        Ok(n) => n,
                        Err(e) => {
                            s.err.get_or_insert(e);
                            return;
                        }
                    }
                };
                thread::sleep(Duration::from_millis(sink_ms));
                let mut m = Vec::new();
                put_credit(&mut m, 0, freed).unwrap();
                if freed > 0 && r.write_all(&sealed(&m)).is_err() {
                    return;
                }
            }
        }
    })
}

/// A fast reader's pictures of both groups, with no window: the server's
/// rows now.
fn fresh(s: &Server, host: &str, id: &[u8; 16]) -> Result<Rows, String> {
    let mut r = TcpStream::connect(host).unwrap();
    r.write_all(&first_frame(id, None)).unwrap();
    r.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let s2 = Arc::clone(&seen);
    let t = thread::spawn(move || {
        let (mut inb, mut keys) = (Frames::default(), Keys::new());
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            let _ = inb.more(&mut r);
            while let Some(f) = inb.whole() {
                let mut s = s2.lock().unwrap();
                if let Err(e) = fold(&mut s, &f, &mut keys) {
                    s.err = Some(e);
                    return;
                }
                if s.live == [true; 2] {
                    return;
                }
            }
        }
    });
    let _ = turn_all(&[s], &mut Room::new(1 << 20), 10_000, || t.is_finished());
    t.join().map_err(|_| "the fresh reader panicked")?;
    let s = std::mem::take(&mut *seen.lock().unwrap());
    check!(s.err.is_none(), "the fresh reader: {:?}", s.err);
    check!(s.live == [true; 2], "no fresh pictures");
    Ok(s.rows)
}

/// The row under `threads`, `holders` the threads that hold `orders`.
fn run(threads: Threads, holders: &[u64]) -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let flow = kernel::flow::Dials { ring_cap: 1 << 20, ..kernel::flow::Dials::default() };
    let s = common::server::led(Opts { threads, flow, ..opts(&dir, &hosts, 0, &halts) });
    common::server::open(&s, "orders");
    let id = common::scratch::founded(dir.path(), "shop", "orders");
    let seen = Arc::new(Mutex::new(Seen::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let reader = slow_reader(&hosts[0], &id, 20, Arc::clone(&seen), Arc::clone(&stop));
    let mut room = Room::new(1 << 20);
    let pictured = || seen.lock().unwrap().live == [true; 2];
    check!(turn_all(&[&s], &mut room, 10_000, pictured), "the slow reader's first pictures");
    let mut l = load::Opts::new("shop", &hosts, "orders", 0x51);
    (l.bytes, l.rows) = (8 << 10, 200);
    load_while_turning(&[&s], l, 3_000, 30_000)?;
    let want = fresh(&s, &hosts[0], &id)?;
    // The reader catches up, and frees all: no frame for 300 ms.
    let caught = || {
        let s = seen.lock().unwrap();
        s.err.is_some() || (s.rows == want && s.last_frame.is_some_and(|t| t.elapsed() > Duration::from_millis(300)))
    };
    let up = turn_all(&[&s], &mut room, 20_000, caught);
    stop.store(true, Ordering::Release);
    let _ = reader.join();
    let got = std::mem::take(&mut *seen.lock().unwrap());
    let [io_peak, flow_peak] = [0, 1].map(|k| ::io::links::PEAK[k].load(Ordering::Relaxed));
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let mut forms = Vec::new();
    let mut credits = 0;
    for (t, ev) in threads_events(dir.path())? {
        let of = |e: &&(u8, u32, Vec<u8>)| e.0 == kind::HAND && matches!(e.1, 13 | 14);
        forms.push((t, ev.iter().filter(of).map(|e| e.1 == u32::from(hand::PAUSED)).collect::<Vec<_>>()));
        let alone = |e: &&(u8, u32, Vec<u8>)| {
            e.0 == kind::FRAME && frame::read(&e.2, CAP).is_ok_and(|r| r.messages().all(|m| m.verb == CREDIT))
        };
        credits += ev.iter().filter(alone).count();
    }
    check!(got.err.is_none(), "the reader: {:?}", got.err);
    check!(got.ended.is_empty(), "the reader was ended: {:?}", got.ended);
    check!(up, "the reader's rows are not a fresh picture's: {} rows of {}", got.rows.len(), want.len());
    check!(got.skips > 0, "no skip");
    for (t, f) in &forms {
        let turns = f.iter().enumerate().all(|(k, &p)| p == (k % 2 == 0));
        check!(turns && f.len() % 2 == 0, "thread {t}'s forms, 13 true, not in pairs: {f:?}");
    }
    let had: Vec<u64> = forms.iter().filter(|(_, f)| !f.is_empty()).map(|(t, _)| *t).collect();
    check!(had == holders, "the threads with forms: {had:?}");
    check!(credits == 0, "{credits} frames of CREDITs alone on the tapes");
    check!(io_peak > 0 && flow_peak > 0, "no peak read: {io_peak} and {flow_peak}");
    check!(io_peak <= W + CAP_8, "a link thread held {io_peak} bytes for the link");
    check!(flow_peak <= CAP_8, "flow held {flow_peak} bytes for a link");
    Ok(())
}

#[test]
fn a_slow_credited_reader_under_one() {
    run(Threads::One, &[0]).unwrap();
}

#[test]
fn a_slow_credited_reader_under_group() {
    run(Threads::Group, &[1, 2]).unwrap();
}

#[test]
fn a_slow_credited_reader_under_shared() {
    run(Threads::Shared(2), &[1, 2]).unwrap();
}
