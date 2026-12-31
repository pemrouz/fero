//! P2's rows on the link threads alone (spec/SURFACE.md 5.19 picks 2 and
//! 4), the kernel's side played by the test: a client link's window and
//! count, and forms 13 and 14. `tests/credit.rs` runs them with P2's rows
//! on whole servers; `tests/plants.rs` with the other links rows.
//!
//! - `a_frame_past_the_window_waits_and_one_goes_at_out_0`: under `one`,
//!   W of 100. A frame that fits goes; the next goes but for the message
//!   that does not fit, cut at its end, and the rest waits, form 13 to
//!   thread 0 with it; a frame of Node's own passes it; a free sends what
//!   then fits, and form 14 goes. At `out` 0 a message past W goes alone.
//!   `Sent` sums to what was handed. Red with `subscribe.33` off: the
//!   frame sent past W whole.
//! - `a_sub_credit_is_no_links`: a log reader's own `CREDIT` (spec/LOG.md
//!   pick 8) keeps the link open and makes no window: the link's after it
//!   is. Red with it read as the link's.
//! - `a_sub_s_credit_goes_on_and_a_link_s_stops`: past the link's window,
//!   a frame of the link's `CREDIT`s alone stops at the link thread, and
//!   one of a log reader's own goes up to its thread (pick 8). Red with
//!   the sub's stopped.
//! - `forms_go_to_each_thread_with_a_sub`: under `group`, a sub on thread
//!   1: form 13 to it alone; a sub on thread 2 while a frame waits: form
//!   13 to thread 2 before its `SUB`; form 14 to both. Thread 0 takes no
//!   form.
//! - `a_window_after_the_sub_reaches_its_thread`: under `group`, the
//!   `CREDIT` after the link's first `SUB`: form 13 to the sub's thread,
//!   none to thread 0. Red with a thread noted only once the link has a
//!   credit.
//! - `a_frame_behind_a_held_one_waits`: a frame that would fit waits
//!   behind one held, and both go in order. Red with it let past.
//! - `the_close_sends_only_the_ends_that_wait`: at the kernel's close, of
//!   the frames that wait and of one made after it, the `END`s alone go,
//!   each a frame of its own, then the link's end. Red with the waits left
//!   at the close, and with all they hold sent.
//! - `a_thread_whose_last_sub_ended_takes_no_form`: under `group`, a thread
//!   whose last sub ended takes no form; one whose last sub ends while the
//!   link is paused takes its form 14. Red with a thread kept past its
//!   last `END`, and with one let go at an `END` while paused.
//! - `a_released_frame_waits_no_more`: with the wait before a frame of
//!   deliveries on (client DESIGN 2.10), what a free releases goes at
//!   once: it waited for the credit already. Red with the link not made
//!   prompt.
//!
//! A frame of `CREDIT`s alone goes up to no thread (pick 2): each row
//! knows the link thread has read one by a `PING` framed after it. Red
//! with the frame handed on.

use std::sync::mpsc::Receiver;

use ::io::links::Ctl;
use wire::flow::{BACKPRESSURE, RETRY};
use wire::frame::{CREDIT, DELTA, END, PING, SUB};
use wire::tape::{read_hand, Hand};

use super::*;

/// The rows, on real sockets.
pub const CREDIT_ROWS: &[(&str, Row)] = &[
    ("a_frame_past_the_window_waits_and_one_goes_at_out_0", a_frame_past_the_window_waits_and_one_goes_at_out_0),
    ("a_sub_credit_is_no_links", a_sub_credit_is_no_links),
    ("a_sub_s_credit_goes_on_and_a_link_s_stops", a_sub_s_credit_goes_on_and_a_link_s_stops),
    ("forms_go_to_each_thread_with_a_sub", forms_go_to_each_thread_with_a_sub),
    ("a_window_after_the_sub_reaches_its_thread", a_window_after_the_sub_reaches_its_thread),
    ("a_frame_behind_a_held_one_waits", a_frame_behind_a_held_one_waits),
    ("the_close_sends_only_the_ends_that_wait", the_close_sends_only_the_ends_that_wait),
    ("a_thread_whose_last_sub_ended_takes_no_form", a_thread_whose_last_sub_ended_takes_no_form),
    ("a_released_frame_waits_no_more", a_released_frame_waits_no_more),
];

/// The resource the routed row opens.
const ID: [u8; 16] = [7; 16];

/// A `CREDIT` of `bytes` on sub `sub`, framed alone.
fn credit(sub: u64, bytes: u64) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_credit(&mut m, sub, bytes).unwrap();
    frame_of(&[m])
}

/// A `DELTA` message of `bytes` bytes, verb to end, each body byte `k`.
fn delta(k: u8, bytes: usize) -> Vec<u8> {
    msg(DELTA, 0, &vec![k; bytes - 6])
}

/// An `END` message of sub `sub` with `code`.
fn end(sub: u64, code: u8) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_end(&mut m, sub, code, None, None).unwrap();
    m
}

/// Whether `x` is a frame, or a part of one, that holds a message of
/// `verb`.
fn holds(x: &Arrived, verb: u8) -> bool {
    let parts = match x {
        Arrived::Frame { parts, .. } | Arrived::Part { parts, .. } => parts,
        _ => return false,
    };
    parts.messages.iter().any(|p| p.verb == verb)
}

/// Under `one`: writes `bytes`, then a frame of one `PING`, and waits
/// for the `PING` on thread 0, so the link thread has read all before it.
fn told(side: &mut Side, c: &mut TcpStream, bytes: &[u8]) -> Result<(), String> {
    let pings = |s: &Side| s.a.iter().filter(|x| holds(x, PING)).count();
    let before = pings(side);
    c.write_all(&[bytes, &frame_of(&[ping(1)])].concat()).unwrap();
    check!(side.until(WAIT_MS, |s| pings(s) > before), "the PING after them did not go up");
    Ok(())
}

/// Whether the client reads nothing for `ms`.
fn quiet(c: &mut TcpStream, ms: u64) -> bool {
    c.set_read_timeout(Some(Duration::from_millis(ms))).unwrap();
    let got = c.read(&mut [0u8; 1]);
    c.set_read_timeout(Some(Duration::from_millis(WAIT_MS))).unwrap();
    matches!(got, Err(ref e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut))
}

/// The forms of `items` (13 true, 14 false), each for `link`.
fn forms(items: &[Arrived], link: u32) -> Vec<bool> {
    let mut keys = wire::Keys::new();
    items
        .iter()
        .filter_map(|x| match x {
            Arrived::Hand(b) => match read_hand(b, &mut keys).ok()? {
                Hand::Paused { link: l } if l == link => Some(true),
                Hand::Go { link: l } if l == link => Some(false),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn a_frame_past_the_window_waits_and_one_goes_at_out_0() -> Result<(), String> {
    let mut side = Side::start(&ports(1), 0, QUIET, 64)?;
    let (mut c, link) = client_up(&mut side)?;
    told(&mut side, &mut c, &credit(0, 100))?;
    let read = |c: &mut TcpStream| read_frame(c).map_err(|e| format!("no frame: {e}"));
    let mut handed = 0;
    let mut send = |side: &mut Side, f: Vec<u8>| {
        handed += u64::try_from(f.len()).unwrap();
        side.send(Out::Frame { link, frame: Outgoing::whole(f) });
    };
    // 60 of 100: it goes.
    send(&mut side, frame_of(&[delta(1, 60)]));
    check!(read(&mut c)? == frame_of(&[delta(1, 60)]), "a frame that fits did not go");
    // 60 more: 30 fit and go, cut at the message's end; 30 wait.
    send(&mut side, frame_of(&[delta(2, 30), delta(3, 30)]));
    check!(read(&mut c)? == frame_of(&[delta(2, 30)]), "not the message that fits alone");
    check!(quiet(&mut c, 100), "a message past W went");
    check!(side.until(WAIT_MS, |s| forms(&s.a, link) == [true]), "no form 13: {:?}", forms(&side.a, link));
    // A frame of Node's own passes what waits.
    send(&mut side, frame_of(&[ping(9)]));
    check!(read(&mut c)? == frame_of(&[ping(9)]), "Node's frame waited");
    // A free of 60: the 30 that waited go, and form 14.
    c.write_all(&credit(0, 60)).unwrap();
    check!(read(&mut c)? == frame_of(&[delta(3, 30)]), "a free sent nothing");
    check!(side.until(WAIT_MS, |s| forms(&s.a, link) == [true, false]), "no form 14: {:?}", forms(&side.a, link));
    // A free past `out` sets it to 0, and at 0 a message past W goes alone.
    told(&mut side, &mut c, &credit(0, 1000))?;
    send(&mut side, frame_of(&[delta(4, 200), delta(5, 10)]));
    check!(read(&mut c)? == frame_of(&[delta(4, 200)]), "at out 0 the message past W did not go");
    check!(quiet(&mut c, 100), "a message went past W at 200 out");
    c.write_all(&credit(0, 200)).unwrap();
    check!(read(&mut c)? == frame_of(&[delta(5, 10)]), "the last message did not go");
    check!(side.until(WAIT_MS, |s| forms(&s.a, link).len() == 4), "forms: {:?}", forms(&side.a, link));
    check!(forms(&side.a, link) == [true, false, true, false], "forms: {:?}", forms(&side.a, link));
    check!(side.until(WAIT_MS, |s| s.sent.get(&link) == Some(&handed)), "Sent {:?} of {handed}", side.sent.get(&link));
    told(&mut side, &mut c, &[])?;
    check!(!side.a.iter().any(|x| holds(x, CREDIT)), "a frame of CREDITs alone went up");
    side.stop()
}

fn a_frame_behind_a_held_one_waits() -> Result<(), String> {
    let mut side = Side::start(&ports(1), 0, QUIET, 64)?;
    let (mut c, link) = client_up(&mut side)?;
    told(&mut side, &mut c, &credit(0, 100))?;
    let read = |c: &mut TcpStream| read_frame(c).map_err(|e| format!("no frame: {e}"));
    side.send(Out::Frame { link, frame: Outgoing::whole(frame_of(&[delta(1, 60), delta(2, 60)])) });
    check!(read(&mut c)? == frame_of(&[delta(1, 60)]), "not the message that fits");
    // 30 more would fit 60 out of 100, but a frame waits.
    side.send(Out::Frame { link, frame: Outgoing::whole(frame_of(&[delta(3, 30)])) });
    check!(quiet(&mut c, 100), "a frame went past one held");
    c.write_all(&credit(0, 60)).unwrap();
    check!(read(&mut c)? == frame_of(&[delta(2, 60)]), "the held message did not go first");
    check!(read(&mut c)? == frame_of(&[delta(3, 30)]), "the frame behind it did not go");
    side.stop()
}

fn the_close_sends_only_the_ends_that_wait() -> Result<(), String> {
    let mut side = Side::start(&ports(1), 0, QUIET, 64)?;
    let (mut c, link) = client_up(&mut side)?;
    told(&mut side, &mut c, &credit(0, 100))?;
    let read = |c: &mut TcpStream| read_frame(c).map_err(|e| format!("no frame: {e}"));
    let send = |side: &mut Side, m: &[Vec<u8>]| side.send(Out::Frame { link, frame: Outgoing::whole(frame_of(m)) });
    send(&mut side, &[delta(1, 60), delta(2, 60), end(1, RETRY)]);
    send(&mut side, &[delta(3, 30), end(2, BACKPRESSURE)]);
    // Node's own frames, 9 MB, which the client does not read yet: the
    // link's queue holds past the close, so a frame Node makes after it
    // finds the link still writing.
    let pings = frame_of(&(0..40_000).map(ping).collect::<Vec<_>>());
    for _ in 0..16 {
        side.send(Out::Frame { link, frame: Outgoing::whole(pings.clone()) });
    }
    side.send(Out::Close { link, code: 102 });
    send(&mut side, &[delta(4, 30), end(3, BACKPRESSURE)]);
    thread::sleep(Duration::from_millis(50));
    check!(read(&mut c)? == frame_of(&[delta(1, 60)]), "not the message that fits");
    for k in 0..16 {
        check!(read(&mut c)? == pings, "Node's frame {k} did not go whole");
    }
    for (sub, code) in [(1, RETRY), (2, BACKPRESSURE), (3, BACKPRESSURE)] {
        check!(read(&mut c)? == frame_of(&[end(sub, code)]), "not sub {sub}'s END alone");
    }
    check!(ended_within(&mut c, WAIT_MS), "the link stayed open");
    side.stop()
}

fn a_released_frame_waits_no_more() -> Result<(), String> {
    const W: u64 = 500;
    let mut side = Side::start(&ports(1), 0, Dials { wait_ns: W * 1_000_000, ..QUIET }, 64)?;
    let (mut c, link) = client_up(&mut side)?;
    told(&mut side, &mut c, &credit(0, 100))?;
    side.send(Out::Frame { link, frame: Outgoing::whole(frame_of(&[delta(1, 60), delta(2, 60)])) });
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(1, 60)])), "the message that fits did not go");
    // The link wrote just now, so a frame of deliveries would wait W.
    let freed = Instant::now();
    c.write_all(&credit(0, 60)).unwrap();
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(2, 60)])), "a free sent nothing");
    check!(freed.elapsed() < Duration::from_millis(W / 2), "the released frame waited {:?}", freed.elapsed());
    side.stop()
}

fn a_sub_credit_is_no_links() -> Result<(), String> {
    let mut side = Side::start(&ports(1), 0, QUIET, 64)?;
    let (mut c, link) = client_up(&mut side)?;
    c.write_all(&credit(1, 1000)).unwrap();
    told(&mut side, &mut c, &credit(0, 100))?;
    side.send(Out::Frame { link, frame: Outgoing::whole(frame_of(&[delta(1, 60), delta(2, 60)])) });
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(1, 60)])), "not the message that fits the link's window");
    check!(side.links().closes(Close::Shape) == 0, "closed bad-shape");
    side.stop()
}

fn a_sub_s_credit_goes_on_and_a_link_s_stops() -> Result<(), String> {
    let mut side = Side::start(&ports(1), 0, QUIET, 64)?;
    let (mut c, _) = client_up(&mut side)?;
    let credits = |s: &Side| s.a.iter().filter(|x| holds(x, CREDIT)).count();
    told(&mut side, &mut c, &credit(0, 100))?;
    told(&mut side, &mut c, &credit(0, 50))?;
    check!(credits(&side) == 0, "a frame of the link's CREDITs went up");
    told(&mut side, &mut c, &credit(3, 1000))?;
    check!(credits(&side) == 1, "the log reader's CREDIT did not go up");
    side.stop()
}

/// Links that route by a table of [`ID`], groups 0 and 1 on kernel threads
/// 1 and 2, and each thread's ask inbox.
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

/// A frame of one `SUB`, numbered `sub`, of group `group`.
fn a_sub(sub: u64, group: u16) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, sub, &ID, wire::flow::WHOLE, wire::flow::STATE, group, &[], None).unwrap();
    frame_of(&[m])
}

/// What threads 1 and 2 take, gathered into `got` until `done` holds or
/// [`WAIT_MS`] pass: whether it held.
fn gather(
    threads: &[Receiver<Arrived>; 2],
    got: &mut [Vec<Arrived>; 2],
    done: impl Fn(&[Vec<Arrived>; 2]) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_millis(WAIT_MS);
    while !done(got) && Instant::now() < end {
        for (k, t) in threads.iter().enumerate() {
            got[k].extend(t.try_iter());
        }
        thread::yield_now();
    }
    done(got)
}

fn a_window_after_the_sub_reaches_its_thread() -> Result<(), String> {
    let (mut side, threads) = routed()?;
    let (mut c, link) = client_up(&mut side)?;
    let mut got: [Vec<Arrived>; 2] = Default::default();
    c.write_all(&a_sub(5, 0)).unwrap();
    check!(gather(&threads, &mut got, |g| g[0].iter().any(|x| holds(x, SUB))), "thread 1 took no SUB");
    // The window, then a `PING`, which goes to every thread.
    c.write_all(&[credit(0, 100), frame_of(&[ping(1)])].concat()).unwrap();
    check!(gather(&threads, &mut got, |g| g[0].iter().any(|x| holds(x, PING))), "no PING after the window");
    side.send(Out::Sealed { thread: 1, link, frame: Outgoing::whole(frame_of(&[delta(1, 60), delta(2, 60)])) });
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(1, 60)])), "the message that fits did not go");
    check!(gather(&threads, &mut got, |g| forms(&g[0], link) == [true]), "no form 13 on thread 1");
    side.take();
    check!(forms(&side.a, link).is_empty(), "thread 0 took forms {:?}", forms(&side.a, link));
    side.stop()
}

fn a_thread_whose_last_sub_ended_takes_no_form() -> Result<(), String> {
    let (mut side, threads) = routed()?;
    let (mut c, link) = client_up(&mut side)?;
    let mut got: [Vec<Arrived>; 2] = Default::default();
    let unsub = |sub: u64| frame_of(&[end(sub, wire::code::END)]);
    // Thread 2's one sub ends before any frame waits.
    c.write_all(&[credit(0, 100), a_sub(5, 0), a_sub(6, 1), unsub(6)].concat()).unwrap();
    // Each thread's queue is looked at in turn, so thread 1's `SUB` may be
    // seen a look after thread 2's `END`.
    let both = |g: &[Vec<Arrived>; 2]| g[0].iter().any(|x| holds(x, SUB)) && g[1].iter().any(|x| holds(x, END));
    check!(gather(&threads, &mut got, both), "thread 1 took no SUB, or thread 2 no END");
    side.send(Out::Sealed { thread: 1, link, frame: Outgoing::whole(frame_of(&[delta(1, 60), delta(2, 60)])) });
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(1, 60)])), "the message that fits did not go");
    check!(gather(&threads, &mut got, |g| forms(&g[0], link) == [true]), "no form 13 on thread 1");
    // Thread 1's one sub ends while the link is paused: its form 14 comes.
    c.write_all(&unsub(5)).unwrap();
    check!(gather(&threads, &mut got, |g| g[0].iter().any(|x| holds(x, END))), "thread 1 took no END");
    c.write_all(&credit(0, 60)).unwrap();
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(2, 60)])), "a free sent nothing");
    let done = |g: &[Vec<Arrived>; 2]| forms(&g[0], link) == [true, false];
    check!(gather(&threads, &mut got, done), "thread 1's forms: {:?}", forms(&got[0], link));
    check!(forms(&got[1], link).is_empty(), "thread 2, with no sub, took forms {:?}", forms(&got[1], link));
    side.stop()
}

fn forms_go_to_each_thread_with_a_sub() -> Result<(), String> {
    let (mut side, threads) = routed()?;
    let (mut c, link) = client_up(&mut side)?;
    let mut got: [Vec<Arrived>; 2] = [Vec::new(), Vec::new()];
    let until = |got: &mut [Vec<Arrived>; 2], done: &dyn Fn(&[Vec<Arrived>; 2]) -> bool| {
        let end = Instant::now() + Duration::from_millis(WAIT_MS);
        while !done(got) && Instant::now() < end {
            for (k, t) in threads.iter().enumerate() {
                got[k].extend(t.try_iter());
            }
            thread::yield_now();
        }
        done(got)
    };
    let a_frame = |x: &Arrived| matches!(x, Arrived::Frame { .. } | Arrived::Part { .. });
    c.write_all(&[credit(0, 100), a_sub(5, 0)].concat()).unwrap();
    check!(until(&mut got, &|g| g[0].iter().any(a_frame)), "thread 1 took no SUB");
    side.send(Out::Sealed { thread: 1, link, frame: Outgoing::whole(frame_of(&[delta(1, 60), delta(2, 60)])) });
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(1, 60)])), "the message that fits did not go");
    check!(until(&mut got, &|g| forms(&g[0], link) == [true]), "no form 13 on thread 1");
    // A sub on thread 2 while a frame waits: form 13 first.
    c.write_all(&a_sub(6, 1)).unwrap();
    check!(until(&mut got, &|g| g[1].iter().any(a_frame)), "thread 2 took no SUB");
    let hand = got[1].iter().position(|x| matches!(x, Arrived::Hand(_)));
    check!(hand.is_some_and(|h| h < got[1].iter().position(a_frame).unwrap()), "form 13 not before thread 2's SUB");
    c.write_all(&credit(0, 60)).unwrap();
    check!(read_frame(&mut c).ok() == Some(frame_of(&[delta(2, 60)])), "a free sent nothing");
    let both = |g: &[Vec<Arrived>; 2]| g.iter().all(|t| forms(t, link) == [true, false]);
    check!(until(&mut got, &both), "forms on threads 1 and 2: {:?}", got.each_ref().map(|t| forms(t, link)));
    side.take();
    check!(forms(&side.a, link).is_empty(), "thread 0 took a form");
    side.stop()
}
