//! The rows on a link that waits for a sub's drop under `group`, that the
//! kernel closes while its peer still sends, or that a member's newer link
//! replaces (spec/SHELL.md 2.7, 2.15).

use std::sync::atomic::{AtomicU64, Ordering};

use ::io::links::Ctl;

use super::*;

/// The rows, on real sockets.
pub const TURN_ROWS: &[(&str, Row)] = &[
    ("a_link_that_waits_again_and_again_is_not_read_ahead", a_link_that_waits_again_and_again_is_not_read_ahead),
    ("frames_behind_a_wait_go_up_though_the_peer_has_left", frames_behind_a_wait_go_up_though_the_peer_has_left),
    ("a_kernel_close_reaches_a_slow_client_that_still_sends", a_kernel_close_reaches_a_slow_client_that_still_sends),
    ("a_members_newer_link_wins_on_any_link_thread", a_members_newer_link_wins_on_any_link_thread),
    ("two_links_taken_at_once_are_numbered_as_they_came", two_links_taken_at_once_are_numbered_as_they_came),
    ("links_dropped_at_any_step_leave_nothing_behind", links_dropped_at_any_step_leave_nothing_behind),
];

/// The resource the routed rows open.
const ID: [u8; 16] = [7; 16];

/// Routed links that know kernel threads 1 and 2, which hold groups 0 and 1
/// of [`ID`], and the two threads' ask inboxes.
fn routed() -> Result<(Side, [Receiver<Arrived>; 2]), String> {
    let side = Side::start_with(&ports(1), 0, QUIET, 1024, None, true)?;
    let inbox = |thread: u64| {
        let (members, _) = sync_channel(1024);
        let (asks, rx) = sync_channel(1024);
        let ups = Ups { members, asks, returns: channel().0, kernel: None };
        side.links().tell(|| Ctl::Thread { thread, ups: ups.clone() }).ok_or("a link thread stopped")?;
        Ok::<_, String>(rx)
    };
    let threads = [inbox(1)?, inbox(2)?];
    let open = || Ctl::Open { number: 1, id: ID, name: "orders".into(), threads: [1, 2] };
    side.links().tell(open).ok_or("a link thread stopped")?;
    Ok((side, threads))
}

/// A frame of one `SUB`, numbered 5, on `group`.
fn a_sub(group: u16) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, 5, &ID, wire::flow::WHOLE, wire::flow::STATE, group, &[], None).unwrap();
    frame_of(&[m])
}

/// A link that waits is not read (SHELL 2.15, "Order"), so TCP holds its
/// peer back. A client that moves one sub number between two threads, a
/// frame each, makes the link wait at every frame: after 1,000 waits it has
/// had 40 KB of frames taken, and its 64 MiB stall before 32 MiB.
fn a_link_that_waits_again_and_again_is_not_read_ahead() -> Result<(), String> {
    const ALL: u64 = 64 << 20;
    let (mut side, threads) = routed()?;
    let (c, link) = client_up(&mut side)?;
    let mut out = c.try_clone().unwrap();
    out.set_write_timeout(Some(Duration::from_millis(500))).unwrap();
    let wrote = Arc::new(AtomicU64::new(0));
    let w = Arc::clone(&wrote);
    let writer = thread::spawn(move || {
        let some = [a_sub(0), a_sub(1)].concat().repeat(1000);
        let mut at = 0;
        while w.load(Ordering::Relaxed) < ALL {
            match out.write(&some[at..]) {
                Ok(n) if n > 0 => {
                    w.fetch_add(u64::try_from(n).unwrap(), Ordering::Relaxed);
                    at = (at + n) % some.len();
                }
                _ => return,
            }
        }
    });
    let end = Instant::now() + Duration::from_millis(WAIT_MS);
    let mut waits = 0;
    while waits < 1000 && Instant::now() < end {
        for t in &threads {
            while let Ok(x) = t.try_recv() {
                if matches!(x, Arrived::Hand(_)) {
                    waits += 1;
                    side.send(Out::Dropped { link, sub: 5 });
                }
            }
        }
        thread::yield_now();
    }
    let took = wrote.load(Ordering::Relaxed);
    let _ = c.shutdown(std::net::Shutdown::Both);
    let _ = writer.join();
    side.stop()?;
    check!(waits >= 1000, "{waits} waits");
    check!(took < ALL / 2, "the client wrote {took} bytes to a link that waited at each of 1000 frames");
    Ok(())
}

/// Frames that came whole before the peer left go up before the link's
/// down, though the link waited at a `SUB` in front of them.
fn frames_behind_a_wait_go_up_though_the_peer_has_left() -> Result<(), String> {
    let (mut side, [one, _two]) = routed()?;
    let (mut c, link) = client_up(&mut side)?;
    let last = frame_of(&[ping(9)]);
    c.write_all(&[a_sub(0), a_sub(1), last.clone()].concat()).unwrap();
    c.shutdown(std::net::Shutdown::Write).unwrap();
    let mut got = Vec::new();
    let mut until = |done: fn(&Arrived) -> bool| {
        let end = Instant::now() + Duration::from_millis(WAIT_MS);
        while !got.last().is_some_and(done) && Instant::now() < end {
            got.extend(one.try_recv());
        }
        got.last().is_some_and(done).then(|| got.clone())
    };
    check!(until(|x| matches!(x, Arrived::Hand(_))).is_some(), "the link did not wait");
    // The peer's end reaches the socket before the link goes on.
    thread::sleep(Duration::from_millis(50));
    side.send(Out::Dropped { link, sub: 5 });
    let got = until(|x| matches!(x, Arrived::Down { .. })).ok_or("no down")?;
    check!(
        got.iter().any(|x| matches!(x, Arrived::Frame { frame, .. } if *frame == last)),
        "the last frame never went up: {got:?}"
    );
    side.stop()
}

/// A close from the kernel writes what is queued first (SHELL 2.7), so a
/// slow client reads its last frame, an `END backpressure` say
/// (`subscribe.31`), whole. The client here sends on while it reads
/// nothing, before the close and after it.
fn a_kernel_close_reaches_a_slow_client_that_still_sends() -> Result<(), String> {
    let mut side = Side::start(&ports(1), 0, Dials { ping_ms: 500, ..DIALS }, 64)?;
    let (mut c, link) = client_up(&mut side)?;
    let big = frame_of(&(0..80_000).map(ping).collect::<Vec<_>>());
    side.send(Out::Frame { link, frame: Outgoing::whole(big.clone()) });
    side.send(Out::Close { link, code: 13 });
    for k in 0..20 {
        // The link may be gone already; what it wrote must still be read.
        let _ = c.write_all(&frame_of(&[ping(k)]));
        thread::sleep(Duration::from_millis(5));
    }
    let got = read_frame(&mut c);
    check!(got.as_ref().ok() == Some(&big), "the last frame was lost: {:?}", got.err());
    check!(matches!(c.read(&mut [0; 1]), Ok(0)), "no clean end after the last frame");
    side.stop()
}

/// `links.1`: a member's newer link replaces its older one, whichever link
/// threads hold them. Client links that came and went leave one thread
/// ahead of the other, and a real Node keeps the higher number.
fn a_members_newer_link_wins_on_any_link_thread() -> Result<(), String> {
    let hosts = ports(2);
    let lo = lower_of_two(&hosts);
    let mut side = Side::start(&hosts, 1 - lo, QUIET, 64)?;
    let addr = side.links().local_addr();
    let (mut node, mut tape, mut out) = real_node(&hosts, 1 - lo);
    // One client stays on thread 0, and one comes to thread 1 and leaves.
    let mut stays = connect(addr);
    stays.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut stays)?;
    let mut leaves = connect(addr);
    leaves.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut leaves)?;
    drop(leaves);
    check!(side.until(WAIT_MS, |s| s.links().held() == [1, 0]), "held {:?}", side.links().held());
    let mut links = Vec::new();
    for k in 0..2 {
        let mut s = connect(addr);
        s.write_all(&member_hello(&hosts, lo, 1)).unwrap();
        their_hello(&mut s)?;
        check!(side.until(WAIT_MS, |s| s.m.len() > k), "link {k} did not come up");
        links.push(s);
        let Arrived::Up { link, hello } = &side.m[k] else { return Err(format!("no up: {:?}", side.m[k])) };
        node.step(NodeIn::LinkUp { link: *link, hello }, &mut tape, &mut out);
        for (link, code) in std::mem::take(&mut out.closed) {
            side.send(Out::Close { link, code });
        }
    }
    let ups = ups(&side.m);
    check!(!ended_within(&mut links[1], 300), "the newer link was closed, the older kept: links {ups:?}");
    check!(ended_within(&mut links[0], WAIT_MS), "the older link stayed open: links {ups:?}");
    side.stop()
}

/// 400 client links, each dropped at a step a seed picks: before a byte,
/// within its `HELLO`, after it, within a frame, after a frame, or by the
/// kernel's close. Each link that came up has its frames and one down
/// after them, or no down when the kernel closed it; no thread holds a link
/// at the end, and no file stays open.
fn links_dropped_at_any_step_leave_nothing_behind() -> Result<(), String> {
    let mut side = Side::start(&ports(1), 0, QUIET, 8)?;
    let addr = side.links().local_addr();
    let files = || std::fs::read_dir("/proc/self/fd").map_or(0, Iterator::count);
    let before = files();
    let (hello, frame) = (frame_of(&[client_hello()]), frame_of(&[ping(1), ping(2)]));
    // What each link that comes up brings: its frames, and whether a down.
    let mut want = Vec::new();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    for n in 0..400 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let cut = |f: &[u8]| 1 + usize::try_from(seed >> 32).unwrap() % (f.len() - 1);
        let mut c = connect(addr);
        let kernels = seed % 6 == 5;
        let bytes = match seed % 6 {
            0 => Vec::new(),
            1 => hello[..cut(&hello)].to_vec(),
            2 | 5 => hello.clone(),
            3 => [&hello, &frame[..cut(&frame)]].concat(),
            _ => [&hello[..], &frame].concat(),
        };
        c.write_all(&bytes).map_err(|e| format!("link {n}: {e}"))?;
        if bytes.len() >= hello.len() {
            want.push((usize::from(seed % 6 == 4), !kernels));
        }
        if kernels {
            check!(side.until(WAIT_MS, |s| ups(&s.a).len() == want.len()), "link {n} did not come up");
            let link = ups(&side.a)[want.len() - 1];
            side.send(Out::Close { link, code: 102 });
            check!(ended_within(&mut c, WAIT_MS), "link {n} stayed open");
        }
        // Half of them end with a reset: this server's `HELLO` unread. It
        // sends none before the first 8 bytes.
        if seed & (1 << 20) != 0 && !kernels && bytes.len() >= 8 {
            their_hello(&mut c).map_err(|e| format!("link {n}: {e}"))?;
        }
        // The links come up in order, so that `want` tells which is which.
        check!(side.until(WAIT_MS, |s| ups(&s.a).len() >= want.len()), "link {n} did not come up");
    }
    check!(side.until(WAIT_MS, |s| s.links().held() == [0, 0]), "held {:?}", side.links().held());
    side.take();
    for (link, (frames, down)) in ups(&side.a).into_iter().zip(want) {
        let of: Vec<_> = (side.a.iter())
            .filter_map(|x| match x {
                Arrived::Frame { link: l, .. } if *l == link => Some('f'),
                Arrived::Down { link: l } if *l == link => Some('d'),
                _ => None,
            })
            .collect();
        let whole: String = "f".repeat(frames) + if down { "d" } else { "" };
        check!(of.iter().collect::<String>() == whole, "link {link}: {of:?}, not {whole}");
    }
    check!(files() <= before, "{} files open, {before} before", files());
    side.stop()
}

/// `links.1`: two links of a member that wait at the listener together, as
/// after a pause of this server past the member's silence: the first is
/// dead, the second its new dial. Thread 0 hands the first to thread 1 and
/// keeps the second, and the second still has the higher number.
fn two_links_taken_at_once_are_numbered_as_they_came() -> Result<(), String> {
    const ROUNDS: usize = 100;
    let hosts = ports(2);
    let lo = lower_of_two(&hosts);
    let mut side = Side::start(&hosts, 1 - lo, QUIET, 64)?;
    let addr = side.links().local_addr();
    // One client stays on thread 0, so the next link goes to thread 1.
    let mut stays = connect(addr);
    stays.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut stays)?;
    let mut wrong = 0;
    for _ in 0..ROUNDS {
        check!(side.until(WAIT_MS, |s| s.links().held() == [1, 0]), "held {:?}", side.links().held());
        side.m.clear();
        let hellos = [member_hello(&hosts, lo, 1), member_hello(&hosts, lo, 2)];
        let mut two = [connect(addr), connect(addr)];
        for (s, h) in two.iter_mut().zip(&hellos) {
            s.write_all(h).unwrap();
        }
        check!(side.until(WAIT_MS, |s| ups(&s.m).len() == 2), "the two links did not come up: {:?}", side.m);
        let number = |h: &[u8]| {
            side.m.iter().find_map(|x| match x {
                Arrived::Up { link, hello } if h.ends_with(hello) => Some(*link),
                _ => None,
            })
        };
        wrong += usize::from(number(&hellos[0]) > number(&hellos[1]));
    }
    check!(wrong == 0, "in {wrong} of {ROUNDS} rounds the older link had the higher number");
    side.stop()
}
