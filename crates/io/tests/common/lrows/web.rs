//! The links table's rows of a page's WebSocket on a real socket
//! (spec/BROWSER.md 6: w2, w3, w6 and w8). The page is written out by hand
//! here, its messages masked; what a message may be is in `tests/ws.rs`.

use super::*;

pub const WEB_ROWS: &[(&str, Row)] = &[
    ("a_page_links_up_and_frames_go_both_ways", a_page_links_up_and_frames_go_both_ways),
    ("an_upgrade_that_comes_a_byte_at_a_time_links_up", an_upgrade_that_comes_a_byte_at_a_time_links_up),
    ("a_refused_upgrade_is_told_so_and_closed", a_refused_upgrade_is_told_so_and_closed),
    ("a_page_that_stops_before_its_hello_is_closed", a_page_that_stops_before_its_hello_is_closed),
    ("a_page_is_a_client_and_nothing_else", a_page_is_a_client_and_nothing_else),
    ("a_message_of_two_frames_closes_the_page", a_message_of_two_frames_closes_the_page),
    ("a_long_frame_to_a_slow_page_goes_whole", a_long_frame_to_a_slow_page_goes_whole),
    ("a_pages_last_words_go_up_before_its_down", a_pages_last_words_go_up_before_its_down),
];

/// A page's request, served from `origin`.
pub fn request(origin: &str) -> String {
    format!(
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nOrigin: {origin}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: fero\r\n\r\n"
    )
}

const HERE: &str = "http://localhost:5173";

/// `f` as a page's message, of `kind`.
pub fn masked(kind: u8, f: &[u8]) -> Vec<u8> {
    let mask = [0x37, 0xfa, 0x21, 0x3d];
    let mut out = vec![kind];
    match u8::try_from(f.len()) {
        Ok(n @ ..=125) => out.push(0x80 | n),
        _ => {
            out.push(0x80 | 126);
            out.extend_from_slice(&u16::try_from(f.len()).unwrap().to_be_bytes());
        }
    }
    out.extend_from_slice(&mask);
    out.extend(f.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
    out
}

/// The answer's head, up to its empty line.
pub fn answer(s: &mut impl Read) -> Result<String, String> {
    let mut got = Vec::new();
    while !got.ends_with(b"\r\n\r\n") {
        let mut b = [0];
        s.read_exact(&mut b).map_err(|e| format!("after {:?}: {e}", String::from_utf8_lossy(&got)))?;
        got.push(b[0]);
    }
    String::from_utf8(got).map_err(|e| e.to_string())
}

/// One message of the server's: its kind and payload.
pub fn message(s: &mut impl Read) -> Result<(u8, Vec<u8>), String> {
    let bad = |e: std::io::Error| format!("no message: {e}");
    let mut head = [0; 2];
    s.read_exact(&mut head).map_err(bad)?;
    let len = match head[1] {
        126 => {
            let mut n = [0; 2];
            s.read_exact(&mut n).map_err(bad)?;
            u64::from(u16::from_be_bytes(n))
        }
        127 => {
            let mut n = [0; 8];
            s.read_exact(&mut n).map_err(bad)?;
            u64::from_be_bytes(n)
        }
        n => u64::from(n),
    };
    let mut f = vec![0; usize::try_from(len).unwrap()];
    s.read_exact(&mut f).map_err(bad)?;
    Ok((head[0], f))
}

/// A page linked to `addr`, its upgrade answered and its `hello` sent, this
/// server's read.
fn page(addr: SocketAddr, hello: Vec<u8>) -> Result<TcpStream, String> {
    let mut s = connect(addr);
    s.write_all(request(HERE).as_bytes()).unwrap();
    let said = answer(&mut s)?;
    check!(said.starts_with("HTTP/1.1 101 ") && said.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "answered {said:?}");
    s.write_all(&masked(0x82, &frame_of(&[hello]))).unwrap();
    let (kind, f) = message(&mut s)?;
    check!(kind == 0x82, "the server's first message is of kind {kind:#x}");
    their_hello(&mut &f[..])?;
    Ok(s)
}

fn a_page_links_up_and_frames_go_both_ways() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, DIALS, 64)?;
    let mut c = page(side.links().local_addr(), client_hello())?;
    let ask = frame_of(&[an_ask(AskKind::Write, 9, 1)]);
    c.write_all(&[masked(0x89, b"still there"), masked(0x82, &ask)].concat()).unwrap();
    check!(side.until(WAIT_MS, |s| s.a.len() >= 2), "came: {:?}", side.a);
    let link = ups(&side.a)[0];
    check!(
        matches!(&side.a[1], Arrived::Frame { link: l, frame, .. } if *l == link && *frame == ask),
        "the ask: {:?}",
        side.a[1]
    );
    check!(message(&mut c)? == (0x8a, b"still there".to_vec()), "the ping was not answered");
    // Its frame's bytes are counted, and no byte of a head.
    let f = frame_of(&[ping(7)]);
    side.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    check!(message(&mut c)? == (0x82, f.clone()), "the page did not read the frame");
    let len = u64::try_from(f.len()).unwrap();
    check!(side.until(WAIT_MS, |s| s.sent.get(&link) == Some(&len)), "sent {:?}, not {len}", side.sent);
    // Quiet for three times a link's silence, it is still there, and a TCP
    // client beside it.
    side.until(600, |_| false);
    let (_tcp, other) = {
        side.a.clear();
        client_up(&mut side)?
    };
    side.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    check!(message(&mut c)?.1 == f && other != link, "the quiet page's link was closed");
    side.send(Out::Close { link, code: 0 });
    check!(ended_within(&mut c, WAIT_MS), "the kernel's close left the page's link open");
    side.stop()
}

fn an_upgrade_that_comes_a_byte_at_a_time_links_up() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut c = connect(side.links().local_addr());
    c.set_nodelay(true).unwrap();
    let hello = masked(0x82, &frame_of(&[client_hello()]));
    for (k, b) in request(HERE).bytes().chain(hello).enumerate() {
        c.write_all(&[b]).unwrap();
        // Some in reads of their own, the rest as they fall.
        if k % 16 == 0 {
            thread::sleep(Duration::from_millis(1));
        }
    }
    check!(answer(&mut c)?.starts_with("HTTP/1.1 101 "), "not taken");
    their_hello(&mut &message(&mut c)?.1[..])?;
    check!(side.until(WAIT_MS, |s| s.a.len() == 1), "no up");
    side.stop()
}

fn a_refused_upgrade_is_told_so_and_closed() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let tab = "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/html\r\n\r\n".to_string();
    let endless = format!("GET /{} HTTP/1.1\r\n", "a".repeat(9000));
    let asks = [(request("http://evil.com"), "403"), (request("null"), "403"), (tab, "400"), (endless, "400")];
    for (k, (ask, code)) in (1..).zip(asks) {
        let mut c = connect(side.links().local_addr());
        c.write_all(ask.as_bytes()).unwrap();
        let said = answer(&mut c)?;
        check!(said.starts_with(&format!("HTTP/1.1 {code} ")), "answered {said:?}, not {code}");
        check!(ended_within(&mut c, WAIT_MS), "{code}: the link stayed open");
        check!(side.until(WAIT_MS, |s| s.links().closes(Close::Shape) == k), "{code}: not closed for its shape");
    }
    // Any other words, at once and with none.
    let mut c = connect(side.links().local_addr());
    c.write_all(b"POST / HTTP/1.1\r\n\r\n").unwrap();
    check!(ended_within(&mut c, WAIT_MS), "a POST left the link open");
    check!(side.a.is_empty() && side.m.is_empty(), "heard: {:?} {:?}", side.a, side.m);
    side.stop()
}

fn a_page_that_stops_before_its_hello_is_closed() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, DIALS, 64)?;
    let ask = request(HERE);
    for (k, n) in (1..).zip([8, 100, ask.len()]) {
        let mut c = connect(side.links().local_addr());
        c.write_all(&ask.as_bytes()[..n]).unwrap();
        check!(ended_within(&mut c, WAIT_MS), "{n} bytes of an upgrade kept the link open");
        check!(side.until(WAIT_MS, |s| s.links().closes(Close::Silent) == k), "{n} bytes: not counted silent");
    }
    check!(side.a.is_empty(), "heard: {:?}", side.a);
    side.stop()
}

/// `ws-listener.2`: the `HELLO` a member's link is taken by, on a page's.
fn a_page_is_a_client_and_nothing_else() -> Result<(), String> {
    let hosts = ports(2);
    let lo = lower_of_two(&hosts);
    let mut side = Side::start(&hosts, 1 - lo, QUIET, 64)?;
    let f = member_hello(&hosts, lo, 1);
    let of = |f: &[u8]| frame::read(f, CAP).unwrap().body.to_vec();
    let member = of(&f);
    for (k, (what, hello)) in (1..).zip([("member", member), ("directory", hello_msg("", Role::Directory, [0; 16]))]) {
        let mut c = page(side.links().local_addr(), hello)?;
        check!(ended_within(&mut c, WAIT_MS), "a {what}'s HELLO on a page's link was taken");
        let closed = side.until(WAIT_MS, |s| s.links().closes(Close::Shape) == k);
        check!(closed, "a {what}'s HELLO: not closed for its shape");
    }
    check!(side.a.is_empty() && side.m.is_empty(), "heard: {:?} {:?}", side.a, side.m);
    side.stop()
}

/// `ws-listener.1`: what it says is in `tests/ws.rs`; here the link ends,
/// and nothing of the second frame goes up.
fn a_message_of_two_frames_closes_the_page() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut c = page(side.links().local_addr(), client_hello())?;
    let f = frame_of(&[ping(3)]);
    c.write_all(&masked(0x82, &[&f[..], &f].concat())).unwrap();
    check!(ended_within(&mut c, WAIT_MS), "the link stayed open");
    check!(side.until(WAIT_MS, |s| s.links().closes(Close::Shape) == 1), "not closed for its shape");
    side.stop()
}

fn a_long_frame_to_a_slow_page_goes_whole() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut c = page(side.links().local_addr(), client_hello())?;
    check!(side.until(WAIT_MS, |s| s.a.len() == 1), "no up");
    let link = ups(&side.a)[0];
    let long = frame_of(&(0..200_000).map(ping).collect::<Vec<_>>());
    let short = frame_of(&[ping(1)]);
    let total = u64::try_from(long.len() + 2 * short.len()).unwrap();
    for f in [&short, &long, &short] {
        side.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    }
    thread::sleep(Duration::from_millis(100));
    for f in [&short, &long, &short] {
        check!(message(&mut c)? == (0x82, f.clone()), "a frame of {} bytes did not come whole", f.len());
    }
    check!(side.until(WAIT_MS, |s| s.sent.get(&link) == Some(&total)), "sent {:?}, not {total}", side.sent);
    side.stop()
}

/// A page that goes says its session's end and closes in one breath: the
/// end goes up, then the down.
fn a_pages_last_words_go_up_before_its_down() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut c = page(side.links().local_addr(), client_hello())?;
    let last = frame_of(&[an_ask(AskKind::Write, 9, 1)]);
    c.write_all(&[masked(0x82, &last), masked(0x88, &[3, 232])].concat()).unwrap();
    check!(ended_within(&mut c, WAIT_MS), "a closed page's link stayed open");
    check!(side.until(WAIT_MS, |s| s.a.len() == 3), "came: {:?}", side.a);
    check!(
        matches!(&side.a[1], Arrived::Frame { frame, .. } if *frame == last)
            && matches!(side.a[2], Arrived::Down { .. }),
        "not the frame and the down: {:?}",
        side.a
    );
    side.stop()
}
