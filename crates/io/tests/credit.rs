//! P2 (spec/SURFACE.md 5.19 picks 2 and 4): a client link's credit, kept
//! by its link thread, and forms 13 and 14.
//!
//! - The rows on the link threads alone, the kernel's side played by the
//!   test (`common/lrows/credit.rs`, which `tests/plants.rs` also runs for
//!   `subscribe.33`'s bite): a frame past W waits, one goes at `out` 0, a
//!   free sends what fits, another sub closes `bad-shape`; the forms to
//!   each thread with a sub, under `one` and under `group`'s routing.
//! - `forms_13_and_14_are_on_each_thread_s_tape_*`, on a whole server
//!   under `one`, `group` and `shared`: a client with a window of 64 KiB
//!   and a sub of each group, written past it, then freeing all it is
//!   sent. Each thread that holds a sub has forms 13 and 14 on its tape,
//!   in turn, the last 14; no other thread has one.
//! - `a_link_with_no_credit_is_cut_at_8_mib`: a reader that sends no
//!   `CREDIT` and reads nothing while 19 MB of `DELTA`s are its due is
//!   cut by `flow`'s cap (`subscribe.31`): the kernel closes it, it reads
//!   an `END` `backpressure`, then the link's end. Its tape holds no form.
//! - `a_credited_watcher_reads_past_its_window`: `load --credit`'s watcher,
//!   which comes to 200 rows of 16 KiB, pictures of 3.3 MB past its
//!   window, and is then sent 24 records of 300 KiB, 7.4 MB of `DELTA`s,
//!   each batch's messages for its two subs past W together, on a ring
//!   that drops nothing, gets every row and every record, so it frees as
//!   it reads; the server held its link, form 13 on thread 0's tape and
//!   each followed by its 14. Red with a window never kept.

mod common;

use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ::io::links::{self, Close};
use ::io::load::{self, watch};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::Threads;
use rule::plants::red;
use wire::frame::{self, CAP};
use wire::tape::{hand, kind};

use common::client::{hello, sealed, write_row, Client, Frames};
use common::grows::threads_events;
use common::server::{halted, leads, load_while_turning, open, opts, ports, turn_all, Halts};
use common::{Scratch, DIALS};

#[test]
fn the_link_threads_rows() {
    let red = red(common::lrows::credit::CREDIT_ROWS.iter().copied());
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}

#[test]
fn forms_13_and_14_are_on_each_thread_s_tape_under_one() {
    forms_on(Threads::One, &[0]).unwrap();
}

#[test]
fn forms_13_and_14_are_on_each_thread_s_tape_under_group() {
    forms_on(Threads::Group, &[1, 2]).unwrap();
}

#[test]
fn forms_13_and_14_are_on_each_thread_s_tape_under_shared() {
    forms_on(Threads::Shared(2), &[1, 2]).unwrap();
}

/// A whole-resource `SUB` of `orders` in state mode, numbered `sub`, of
/// group `g`: the id the store beside `dir` founded (spec/HEAL.md 2.3).
fn sub(m: &mut Vec<u8>, dir: &Scratch, sub: u64, g: u16) {
    let id = common::scratch::founded(dir.path(), "shop", "orders");
    wire::flow::put_sub(m, sub, &id, wire::flow::WHOLE, wire::flow::STATE, g, &[], None).unwrap();
}

/// A `CREDIT` of `bytes`, framed alone.
fn credit(bytes: u64) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_credit(&mut m, 0, bytes).unwrap();
    sealed(&m)
}

/// Each thread's forms 13 and 14 on its tape, in order (13 true).
fn forms(dir: &Scratch) -> Result<Vec<(u64, Vec<bool>)>, String> {
    let of = |e: &(u8, u32, Vec<u8>)| e.0 == kind::HAND && matches!(e.1, 13 | 14);
    let paused = |e: &(u8, u32, Vec<u8>)| e.1 == u32::from(hand::PAUSED);
    Ok(threads_events(dir.path())?
        .into_iter()
        .map(|(t, ev)| (t, ev.iter().filter(|e| of(e)).map(paused).collect()))
        .collect())
}

/// The row under `threads`, `holders` the threads that hold `orders`.
fn forms_on(threads: Threads, holders: &[u64]) -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let s =
        Server::start(Opts { lease: DIALS, threads, ..opts(&dir, &hosts, 0, &halts) }).map_err(|e| e.to_string())?;
    open(&s, "orders");
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 20_000, || leads(&s)), "both groups led");
    let mut c = Client::new(&hosts[0]);
    c.send(&credit(64 << 10));
    let mut m = Vec::new();
    for g in [0u16, 1] {
        sub(&mut m, &dir, 5 + u64::from(g), g);
    }
    c.send(&sealed(&m));
    let snaps = |c: &Client| c.flows().iter().filter(|f| f.verb == frame::SNAP).count() >= 2;
    check!(turn_all(&[&s], &mut room, 10_000, || snaps(&c)), "both pictures");
    // 80 rounds of a write a group, each `DELTA` some 850 bytes: 136 KB,
    // with the pictures' 16 KB, past a window of 64 KiB that is never
    // freed while they go.
    let text = "x".repeat(800);
    let mut n = 0;
    for round in 1..=80u64 {
        let mut m = Vec::new();
        for g in [0u16, 1] {
            n += 1;
            write_row(&mut m, n, (0x500 + u64::from(g), round), (g, &format!("{text}{round}")));
        }
        c.send(&sealed(&m));
        let told = || c.codes(n - 1).len() == 1 && c.codes(n).len() == 1;
        check!(turn_all(&[&s], &mut room, 10_000, told), "round {round}'s writes answered past what waits");
    }
    // The client frees all it is sent, as often as needed, till no more
    // comes.
    let mut seen = u64::MAX;
    for _ in 0..100 {
        let now = c.frames.load(Ordering::Acquire);
        if now == seen {
            break;
        }
        seen = now;
        c.send(&credit(1 << 30));
        let _ = turn_all(&[&s], &mut room, 100, || false);
    }
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let forms = forms(&dir)?;
    for (t, f) in &forms {
        if holders.contains(t) {
            let turns = f.iter().enumerate().all(|(k, &p)| p == (k % 2 == 0));
            check!(!f.is_empty() && turns && f.len() % 2 == 0, "thread {t}'s forms, 13 true: {f:?}");
        } else {
            check!(f.is_empty(), "thread {t}, which holds no sub, has forms {f:?}");
        }
    }
    let had: Vec<u64> = forms.iter().filter(|(_, f)| !f.is_empty()).map(|(t, _)| *t).collect();
    check!(had == holders, "the threads with forms: {had:?}");
    Ok(())
}

#[test]
fn a_link_with_no_credit_is_cut_at_8_mib() {
    no_credit().unwrap();
}

fn no_credit() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    // A close's queue gets 10 s to be read.
    let o = Opts {
        threads: Threads::One,
        links: links::Dials { ping_ms: 1_000, ..links::Dials::default() },
        ..opts(&dir, &hosts, 0, &halts)
    };
    let s = common::server::led(o);
    open(&s, "orders");
    let mut r = TcpStream::connect(&hosts[0]).unwrap();
    let mut m = Vec::new();
    sub(&mut m, &dir, 1, 0);
    sub(&mut m, &dir, 2, 1);
    r.write_all(&[hello(), sealed(&m)].concat()).unwrap();
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x31);
    o.bytes = 16 << 10;
    load_while_turning(&[&s], o, 1_200, 60_000)?;
    let cut = || s.links().is_some_and(|l| l.closes(Close::Kernel) == 1);
    check!(turn_all(&[&s], &mut Room::new(1 << 20), 10_000, cut), "the reader was never cut");
    r.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let reader = thread::spawn(move || {
        let mut inb = Frames::default();
        let mut ends = Vec::new();
        loop {
            while let Some(f) = inb.whole() {
                let read = frame::read(&f, CAP).map_err(|e| format!("{e:?}"))?;
                for m in read.messages().filter(|m| m.verb == frame::END) {
                    ends.push(wire::flow::end(m.flags, m.body).map_err(|e| format!("{e:?}"))?.code);
                }
            }
            match inb.more(&mut r) {
                Ok(true) => {}
                Ok(false) => return Ok::<_, String>(ends),
                Err(e) => return Err(format!("the link did not end: {e}")),
            }
        }
    });
    let _ = turn_all(&[&s], &mut Room::new(1 << 20), 20_000, || reader.is_finished());
    let ends = reader.join().map_err(|_| "the reader panicked")??;
    check!(ends.contains(&wire::flow::BACKPRESSURE), "the ENDs read: {ends:?}");
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let forms = forms(&dir)?;
    check!(forms.iter().all(|(_, f)| f.is_empty()), "forms on a link with no credit: {forms:?}");
    Ok(())
}

#[test]
fn a_credited_watcher_reads_past_its_window() {
    credited_watcher().unwrap();
}

fn credited_watcher() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    // A ring that drops nothing, so every record comes as a `DELTA`.
    let flow = kernel::flow::Dials { ring_cap: 64 << 20, ..kernel::flow::Dials::default() };
    let s = common::server::led(Opts { threads: Threads::One, flow, ..opts(&dir, &hosts, 0, &halts) });
    let mut l = load::Opts::new("shop", &hosts, "orders", 0x41);
    (l.bytes, l.rows) = (16 << 10, 200);
    load_while_turning(&[&s], l.clone(), 200, 30_000)?;
    let o = watch::Opts {
        project: "shop".into(),
        host: hosts[0].clone(),
        resource: "orders".into(),
        links: 1,
        tls: None,
        windows: watch::CREDIT,
        ws: false,
    };
    let (w, _threads) = watch::start(&o)?;
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 10_000, || w.pictured.load(Ordering::Acquire) == 1), "both pictures");
    check!(w.rows.load(Ordering::Acquire) == 200, "pictures of {} rows", w.rows.load(Ordering::Acquire));
    (l.stream, l.bytes) = (0x42, 300 << 10);
    load_while_turning(&[&s], l, 24, 30_000)?;
    let all = || w.delivered.load(Ordering::Acquire) == 24;
    check!(turn_all(&[&s], &mut room, 10_000, all), "delivered {} of 24", w.delivered.load(Ordering::Acquire));
    check!(w.broken.load(Ordering::Acquire) == 0 && w.ended.load(Ordering::Acquire) == 0, "a break or an END");
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let forms = forms(&dir)?;
    let f = forms.iter().find(|(t, _)| *t == 0).map(|(_, f)| f.clone()).unwrap_or_default();
    let turns = f.iter().enumerate().all(|(k, &p)| p == (k % 2 == 0));
    check!(!f.is_empty() && turns && f.len() % 2 == 0, "thread 0's forms, 13 true: {f:?}");
    Ok(())
}
