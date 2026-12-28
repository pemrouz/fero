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
