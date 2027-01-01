//! `load --watch`, PERF-11's subscribers (spec/SHELL.md 5.5), against
//! three `bare` processes on loopback with both leaders on server 1, the
//! follower, server 2, serving them.
//!
//! `a_follower_serves_every_write_to_every_subscriber_once`: rows written
//! before the links are made come in each link's pictures, each row once;
//! every write after them comes to every link once, as one record of a
//! `DELTA`, and no `END` comes; so too on two links that send a window and
//! free what they read (`load --credit`), and on two such links of a page
//! (`--ws`, spec/BROWSER.md 5). Then the binary's own lines, which the
//! pins' runner reads: `pictured`, a line a second from the first delivery
//! with the server's CPU ticks, and the last line's counts; and server 2's
//! `flow` line, at most one part a batch.
//!
//! `a_credited_link_sends_its_window_first_then_a_quarter_of_w_or_once_quiet`:
//! a credited link's first frame holds its window before its `SUB`s, and
//! it sends what it frees as a client does (spec/SURFACE.md 5.19 pick 6).
//!
//! `an_end_before_the_picture_ends_the_watcher`: a stand-in server that
//! answers the first frame with an `END` (`backpressure`) and closes. The
//! watcher must say `cut` and end, status 1, not wait for the picture for
//! ever (5.5, "The rows on the addon", the pictures).

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::load::{self, watch, Load};
use common::bare::{cluster_up, until, Proc, NAME, PROJECT};
use common::Scratch;

const LOAD: &str = env!("CARGO_BIN_EXE_load");

/// A writer of `rows` rows, each in a partition of its own, so both
/// groups take writes.
fn writer(hosts: &[String], stream: u64, rows: u64, rate: u64) -> Load {
    let mut o = load::Opts::new(PROJECT, hosts, NAME, stream);
    o.first = 1;
    o.window = 32;
    o.rows = rows;
    o.spread = true;
    o.rate = rate;
    Load::new(o)
}

/// Whether server 2 has applied all that server 1 has committed, and both
/// say the same. A server says its `at` line at most every 100 ms, so this
/// first waits 300 ms: server 1's last line is then its last word.
fn caught_up(procs: &[Proc]) -> bool {
    thread::sleep(Duration::from_millis(300));
    until(|| {
        let (a, b) = (procs[1].at(), procs[2].at());
        a[1] > 0 && a[3] > 0 && a[0] == a[1] && a[2] == a[3] && a == b
    })
}

#[test]
fn a_follower_serves_every_write_to_every_subscriber_once() {
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let paths: Vec<&std::path::Path> = dirs.iter().map(Scratch::path).collect();
    let (hosts, procs) = cluster_up(&paths, |_| vec![("FERO_BARE_LEAD", "1")]);
    assert!(until(|| procs[1].leads(0) && procs[1].leads(1)), "server 1 leads both groups");

    // Forty rows before any link: each link's two pictures hold them.
    let mut fill = writer(&hosts, 0x7701, 40, 0);
    fill.run(40, &AtomicBool::new(false), true).unwrap();
    assert!(caught_up(&procs), "server 2 has applied the fill");
    let o = watch::Opts {
        project: PROJECT.into(),
        host: hosts[2].clone(),
        resource: NAME.into(),
        links: 4,
        tls: None,
        windows: [0; 3],
        ws: false,
    };
    let (w, _threads) = watch::start(&o).unwrap();
    assert!(until(|| w.pictured.load(Ordering::Acquire) == 4), "every link has both pictures");
    assert_eq!(w.rows.load(Ordering::Acquire), 4 * 40, "each row once in each link's pictures");
    assert_eq!(w.delivered.load(Ordering::Acquire), 0);
    // Two links more that send a window and free what they read
    // (`--credit`), then two that do so as a page (`--ws`): the same. Then
    // two that read the log (`--log`): the same records, and no picture.
    let more =
        [(false, watch::CREDIT, 80), (true, watch::CREDIT, 80), (false, watch::LOG, 0)].map(|(ws, windows, rows)| {
            let (w, _) = watch::start(&watch::Opts { links: 2, windows, ws, ..o.clone() }).unwrap();
            assert!(
                until(|| w.pictured.load(Ordering::Acquire) == 2),
                "every such link has begun, ws {ws}, {windows:?}"
            );
            assert_eq!(
                w.rows.load(Ordering::Acquire),
                rows,
                "each row once in each one's pictures, ws {ws}, {windows:?}"
            );
            w
        });

    // 300 writes after: each comes to each link once.
    let mut l = writer(&hosts, 0x7702, 100, 0);
    l.run(300, &AtomicBool::new(false), true).unwrap();
    assert_eq!(l.done().len(), 300);
    assert!(until(|| w.delivered.load(Ordering::Acquire) >= 4 * 300), "every write to every link");
    assert!(caught_up(&procs), "server 2 has applied every write");
    assert_eq!(w.delivered.load(Ordering::Acquire), 4 * 300, "and none twice");
    assert_eq!((w.ended.load(Ordering::Acquire), w.broken.load(Ordering::Acquire)), (0, 0), "no END, no break");
    for w in &more {
        assert!(until(|| w.delivered.load(Ordering::Acquire) >= 2 * 300), "every write to every credited link");
        assert_eq!(w.delivered.load(Ordering::Acquire), 2 * 300, "and none twice");
        let ends = (w.ended.load(Ordering::Acquire), w.broken.load(Ordering::Acquire));
        assert_eq!(ends, (0, 0), "no END on a credited link");
    }
    assert!(w.first.load(Ordering::Acquire) > 0, "the first delivery's time");

    // The binary, as the runner reads it: two links for 3 s from the first
    // delivery, a writer at 1,000 a second until it ends.
    let pid = procs[2].child.id();
    let mut c = Command::new(LOAD);
    c.args([hosts[2].as_str(), "3", "--watch", "2", "--every", "--cpu", &pid.to_string()]);
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l2 = Arc::clone(&lines);
    let out = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            l2.lock().unwrap_or_else(PoisonError::into_inner).push(line);
        }
    });
    let seen = |what: &str| lines.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|l| l == what);
    assert!(until(|| seen("pictured")), "the binary says pictured");
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let h2 = hosts.clone();
    let writing = thread::spawn(move || writer(&h2, 0x7703, 100, 1_000).run(u64::MAX, &st, true));
    assert!(child.wait().unwrap().success(), "the watcher ends well");
    stop.store(true, Ordering::Release);
    writing.join().unwrap().unwrap();
    reader.join().unwrap();
    let lines = lines.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!(lines[0], "pictured");
    let mut before = (0, 0);
    for (s, line) in (1u64..).zip(&lines[1..4]) {
        let f: Vec<&str> = line.split(' ').collect();
        assert_eq!(
            (f[0], f[1], f[2], f[4], f[5], f[6]),
            ("at", &*s.to_string(), "delivered", "ended", "0", "cpu"),
            "{line}"
        );
        let (n, t): (u64, u64) = (f[3].parse().unwrap(), f[7].parse().unwrap());
        assert!(n >= before.0 && t >= before.1, "counts only grow: {line}");
        before = (n, t);
    }
    assert!(before.0 > 0, "deliveries counted");
    // How old the deliveries were, from server 0, before the last line.
    let age: Vec<&str> = lines[4].split(' ').collect();
    assert_eq!((age[0], age[1], age[2], age[3]), ("age", "from", "0:", "p50"), "{}", lines[4]);
    assert_eq!(age.last(), Some(&"deliveries"), "{}", lines[4]);
    let pictures: Vec<&str> = lines[5].split(' ').collect();
    assert_eq!((pictures[0], pictures[2]), ("pictures:", "bytes"), "{}", lines[5]);
    assert!(pictures[1].parse::<u64>().unwrap() > 200, "both links' pictures have bytes: {}", lines[5]);
    let last: Vec<&str> = lines[6].split(' ').collect();
    assert_eq!((last[0], last[2], last[3], last[4]), ("delivered", "ended", "0", "rows"), "{}", lines[6]);
    assert!(last[1].parse::<u64>().unwrap() >= before.0);
    assert_eq!(last[5], "200", "both links' pictures: the hundred rows each");
    assert_eq!(lines.len(), 7);
    let out2 = Arc::clone(&procs[2].lines);
    for p in procs {
        p.stop();
    }
    // Server 2's `flow` line, before its `stopped` line: each batch's
    // records made into one part, shared by every link.
    let out2 = out2.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let at = |head: &str| out2.iter().position(|l| l.starts_with(head));
    let f = at("flow ").expect("server 2 prints its flow line");
    assert!(at("stopped ") > Some(f), "the flow line before the stop");
    let n: Vec<u64> = out2[f].split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
    assert_eq!(n.len(), 3, "{}", out2[f]);
    assert!(n[1] > 0 && n[1] <= n[0], "parts no more than batches: {}", out2[f]);
}

#[test]
fn a_credited_link_sends_its_window_first_then_a_quarter_of_w_or_once_quiet() {
    use wire::frame::{self, CAP, CREDIT, HELLO, SUB};
    let f = watch::first_frame("shop", &[0x5a; 16], [3; 16], watch::CREDIT);
    let read = frame::read(&f, CAP).unwrap();
    let m: Vec<_> = read.messages().collect();
    assert_eq!(m.iter().map(|m| m.verb).collect::<Vec<_>>(), [HELLO, CREDIT, SUB, SUB], "the window before the SUBs");
    assert_eq!(wire::flow::credit(m[1].body).unwrap(), watch::WINDOW);
    // Log readers': the link's window first, each reader's after its
    // `SUB`, since a server passes by a window of a sub it does not have.
    let f = watch::first_frame("shop", &[0x5a; 16], [3; 16], watch::LOG);
    let read = frame::read(&f, CAP).unwrap();
    let m: Vec<_> = read.messages().collect();
    let verbs: Vec<_> = m.iter().map(|m| m.verb).collect();
    assert_eq!(verbs, [HELLO, CREDIT, SUB, CREDIT, SUB, CREDIT], "each reader's window after its SUB");
    for (sub, m) in (0..).zip([m[1], m[3], m[5]]) {
        assert_eq!(wire::flow::sub_credit(m.body).unwrap(), (sub, if sub == 0 { 2 << 20 } else { 1 << 20 }));
    }
    for (sub, m) in (1..).zip([m[2], m[4]]) {
        let s = wire::flow::sub(m.flags, m.body).unwrap();
        assert!(s.sub == sub && s.log.is_some(), "a log reader");
    }
    let (w, owes) = (watch::WINDOW, watch::owes);
    assert_eq!((owes(0, w, true), owes(w / 4 - 1, w, false)), (false, false), "none of nothing, none below a quarter");
    assert_eq!((owes(w / 4, w, false), owes(1, w, true)), (true, true), "a quarter at once, the rest once quiet");
    assert!(!owes(w, 0, true), "none with no window");
}

#[test]
fn an_end_before_the_picture_ends_the_watcher() {
    let l = TcpListener::bind("127.0.0.1:0").expect("a port");
    let addr = l.local_addr().expect("its address").to_string();
    let server = thread::spawn(move || {
        // The watcher's first link asks for the resource's id, by its
        // check: answered `done`, with an id (SHAPES 7.5 field 12).
        let (mut s, _) = l.accept().expect("the watcher's id link");
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
        let mut check = Vec::new();
        let layout = [wire::answer::Run { first: 0, len: 4096, group: 0 }];
        let groups = [wire::answer::Group { number: 0, incarnation: 0, members: &[], leader: 255 }];
        wire::answer::put_check_answer(
            &mut check,
            &[0x5a; 16],
            (wire::frame::VERSION, 0),
            &layout,
            &groups,
            wire::answer::Shape::Rows,
        );
        let check = wire::Reader::new(&check).check_answer().expect("a check answer reads");
        let done = wire::answer::Answer { check: Some(check), ..wire::answer::Answer::of(1, wire::answer::DONE) };
        let mut f = Vec::new();
        wire::frame::begin(&mut f);
        wire::answer::put_answer(&mut f, &done).expect("an ANSWER");
        wire::frame::seal(&mut f, wire::frame::VERSION, &[]).expect("sealed");
        s.write_all(&f).expect("written");
        let (mut s, _) = l.accept().expect("the watcher's link");
        // Its `HELLO` and two `SUB`s, in one frame.
        let _ = s.read(&mut buf);
        let mut f = Vec::new();
        wire::frame::begin(&mut f);
        wire::flow::put_end(&mut f, 1, wire::flow::BACKPRESSURE, None, None).expect("an END");
        wire::frame::seal(&mut f, wire::frame::VERSION, &[]).expect("sealed");
        s.write_all(&f).expect("written");
    });
    let mut child = Command::new(LOAD)
        .args([addr.as_str(), "1", "--watch", "1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("load runs");
    let end = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(st) = child.try_wait().expect("its status") {
            break Some(st);
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        thread::sleep(Duration::from_millis(10));
    };
    server.join().expect("the stand-in server");
    let mut out = String::new();
    let _ = child.stdout.take().expect("its output").read_to_string(&mut out);
    let mut err = String::new();
    let _ = child.stderr.take().expect("its errors").read_to_string(&mut err);
    let status =
        status.unwrap_or_else(|| panic!("the watcher still waits 10 s after the END; out {out:?}, err {err:?}"));
    assert_eq!(status.code(), Some(1), "out {out:?}, err {err:?}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, ["cut", "age from 0: none", "pictures: 0 bytes", "delivered 0 ended 1 rows 0"], "err {err:?}");
    assert!(err.contains("END of sub 1 code 72"), "err {err:?}");
}
