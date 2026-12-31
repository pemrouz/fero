//! The WebSocket layer alone, with no socket (spec/BROWSER.md 6, w1 to w7
//! and w9): the upgrade, which pages are let in, and the messages each way.
//! What it does under a link is in the links table (`common/lrows`).

use std::io::{Error, ErrorKind, IoSlice, Write};

use io::ws::{accept, base64, here, sha1, tell, upgrade, Ends, No, Ws, FIRST, MOST};

/// A small seeded source (xorshift64*).
struct Draw(u64);

impl Draw {
    fn new(seed: u64) -> Draw {
        Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n.max(1)
    }

    fn upto(&mut self, n: usize) -> usize {
        usize::try_from(self.below(u64::try_from(n).unwrap())).unwrap()
    }

    fn byte(&mut self) -> u8 {
        u8::try_from(self.below(256)).unwrap()
    }
}

/// The standard's own key and its answer (RFC 6455, 1.3).
const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// A browser's request, its headers changed by `with`: a name with a value
/// takes that header's place, or is added; with none, it is left out.
fn request(with: &[(&str, Option<&str>)]) -> String {
    let mut all = vec![
        ("Host", "127.0.0.1:3376"),
        ("Connection", "keep-alive, Upgrade"),
        ("Pragma", "no-cache"),
        ("Upgrade", "websocket"),
        ("Origin", "http://localhost:5173"),
        ("Sec-WebSocket-Version", "13"),
        ("Sec-WebSocket-Key", KEY),
        ("Sec-WebSocket-Extensions", "permessage-deflate; client_max_window_bits"),
        ("Sec-WebSocket-Protocol", "fero"),
    ];
    for &(name, value) in with {
        all.retain(|(n, _)| *n != name);
        all.extend(value.map(|v| (name, v)));
    }
    let lines: String = all.iter().map(|(n, v)| format!("{n}: {v}\r\n")).collect();
    format!("GET / HTTP/1.1\r\n{lines}\r\n")
}

fn asked(text: &str) -> Result<bool, No> {
    upgrade(text.as_bytes()).map(|u| u.is_some())
}

/// w1.
#[test]
fn the_accept_key_is_the_standards() {
    assert_eq!(accept(KEY), ACCEPT);
    let hex = |b: [u8; 20]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(hex(sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(hex(sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
    let two = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    assert_eq!(hex(sha1(two)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    assert_eq!(hex(sha1(&[b'a'; 1_000_000])), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
    for (of, is) in
        [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE=")]
    {
        assert_eq!(base64(of.as_bytes()), is);
    }
}

/// w2 and w3, the reader's half: any piece of a request asks for more, and
/// 8 KiB with no end is refused.
#[test]
fn an_upgrade_is_read_once_it_is_whole() {
    let text = request(&[]);
    for n in 0..text.len() {
        assert_eq!(upgrade(&text.as_bytes()[..n]), Ok(None), "{n} bytes");
        assert_eq!(tell(&text.as_bytes()[..n]), (n >= FIRST).then_some(true), "{n} bytes");
    }
    let (used, answer) = upgrade(format!("{text}more").as_bytes()).unwrap().unwrap();
    assert_eq!(used, text.len());
    assert_eq!(
        answer,
        format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {ACCEPT}\r\nSec-WebSocket-Protocol: fero\r\n\r\n")
    );
    let pad = |n: usize| request(&[("Cookie", Some(&"c".repeat(n)))]);
    let most = MOST - pad(0).len();
    assert_eq!(asked(&pad(most)), Ok(true));
    assert_eq!(asked(&pad(most + 1)), Err(No::Bad));
    assert_eq!(upgrade(&pad(MOST).as_bytes()[..MOST - 1]), Ok(None));
    assert_eq!(upgrade(&pad(MOST).as_bytes()[..MOST]), Err(No::Bad));
}

/// A frame is never told an upgrade: the 8th byte of one is 0.
#[test]
fn a_frame_is_told_from_an_upgrade_by_its_length() {
    let mut frame = *b"GET \x00\x00\x40\x00....";
    assert_eq!(tell(&frame), Some(false), "a frame of the most bytes whose sum reads `GET `");
    frame[7] = b'T';
    assert_eq!(tell(&frame), Some(true));
    assert_eq!(tell(b"POST / HTTP/1.1"), Some(false));
}

/// w4.
#[test]
fn a_request_with_a_part_missing_or_wrong_is_refused() {
    for (name, value) in [
        ("Upgrade", None),
        ("Upgrade", Some("h2c")),
        ("Upgrade", Some("websockets")),
        ("Connection", None),
        ("Connection", Some("keep-alive")),
        ("Sec-WebSocket-Version", None),
        ("Sec-WebSocket-Version", Some("8")),
        ("Sec-WebSocket-Version", Some("13, 8")),
        ("Sec-WebSocket-Key", None),
        ("Sec-WebSocket-Key", Some("dGhlIHNhbXBsZSBub25j")),
        ("Sec-WebSocket-Key", Some("dGhlIHNhbXBsZSBub25jZQ=")),
        ("Sec-WebSocket-Key", Some("dGhlIHNhbXBsZSBub25j!Q==")),
        ("Sec-WebSocket-Protocol", None),
        ("Sec-WebSocket-Protocol", Some("mqtt")),
        ("Sec-WebSocket-Protocol", Some("fero2")),
    ] {
        assert_eq!(asked(&request(&[(name, value)])), Err(No::Bad), "{name}: {value:?}");
    }
    let good = request(&[]);
    for (from, to) in [
        ("GET /", "PUT /"),
        ("HTTP/1.1", "HTTP/1.0"),
        ("GET / HTTP", "GET /  HTTP"),
        ("GET / HTTP/1.1", "GET /"),
        ("Pragma: no-cache", "Pragma"),
        ("Pragma: no-cache", "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=="),
        ("Pragma: no-cache", "Sec-WebSocket-Version: 13"),
    ] {
        assert_eq!(asked(&good.replacen(from, to, 1)), Err(No::Bad), "{from} as {to}");
    }
    assert_eq!(upgrade(b"GET / HTTP/1.1\r\nUpgrade: \xff\r\n\r\n"), Err(No::Bad));
    // What a browser or a proxy may write another way.
    for (name, value) in [
        ("Upgrade", "WebSocket"),
        ("Connection", "upgrade"),
        ("Connection", "close,\tUpgrade "),
        ("Sec-WebSocket-Protocol", "other, fero"),
        ("Host", "shop.example.com"),
    ] {
        assert_eq!(asked(&request(&[(name, Some(value))])), Ok(true), "{name}: {value}");
    }
    assert_eq!(asked(&good.replace("Sec-WebSocket-Key", "sec-websocket-key")), Ok(true));
    assert_eq!(asked(&good.replace("GET / ", "GET /fero?x=1 ")), Ok(true));
    assert!(No::Bad.answer().starts_with("HTTP/1.1 400 "));
}

/// w5: only a page served from this computer.
#[test]
fn a_page_of_another_site_is_refused() {
    for host in ["localhost", "127.0.0.1", "[::1]"] {
        for origin in [
            format!("http://{host}"),
            format!("https://{host}"),
            format!("http://{host}:1"),
            format!("http://{host}:65535"),
        ] {
            assert!(here(&origin), "{origin}");
            assert_eq!(asked(&request(&[("Origin", Some(&origin))])), Ok(true));
        }
    }
    for origin in [
        "null",
        "",
        "http://",
        "file://",
        "localhost",
        "ws://localhost",
        "http://evil.com",
        "http://localhost.evil.com",
        "http://localhost.evil.com:3376",
        "http://localhostevil.com",
        "http://127.0.0.1.evil.com",
        "http://127.0.0.10",
        "http://evil.com/localhost",
        "http://evil.com:80/http://localhost",
        "http://localhost@evil.com",
        "http://localhost:80@evil.com",
        "http://localhost:",
        "http://localhost:123456",
        "http://localhost:80/",
        "http://LOCALHOST",
        "http://[::1",
        "http://[::1]evil.com",
        "http://0.0.0.0",
        "http://localhost http://evil.com",
    ] {
        assert!(!here(origin), "{origin}");
        assert_eq!(asked(&request(&[("Origin", Some(origin))])), Err(No::Page), "{origin}");
    }
    assert_eq!(asked(&request(&[("Origin", None)])), Ok(true), "a program, not a page");
    let twice = request(&[]).replace("Pragma: no-cache", "Origin: http://localhost");
    assert_eq!(asked(&twice), Err(No::Page));
    assert!(No::Page.answer().starts_with("HTTP/1.1 403 "));
}

/// A fero frame of `len` bytes in all: its length in its head, the rest
/// drawn from `seed`.
fn frame(len: usize, seed: u64) -> Vec<u8> {
    let mut r = Draw::new(seed);
    let mut out: Vec<u8> = (0..len).map(|_| r.byte()).collect();
    out[4..8].copy_from_slice(&u32::try_from(len - 12).unwrap().to_le_bytes());
    out
}

/// One WebSocket frame as a page sends it: `kind` with its flags, masked.
fn sent(kind: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut out = vec![kind];
    match payload.len() {
        n @ 0..=125 => out.push(0x80 | u8::try_from(n).unwrap()),
        n @ 126..=0xffff => {
            out.push(0x80 | 126);
            out.extend_from_slice(&u16::try_from(n).unwrap().to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend_from_slice(&u64::try_from(n).unwrap().to_be_bytes());
        }
    }
    out.extend_from_slice(&mask);
    out.extend(payload.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
    out
}

/// What a link reads of `bytes`, `each` at a time, and why it ends.
fn read(ws: &mut Ws, bytes: &[u8], each: usize) -> (Vec<u8>, Option<Ends>) {
    let mut out = Vec::new();
    for part in bytes.chunks(each) {
        let mut buf = part.to_vec();
        let n = ws.take(&mut buf);
        out.extend_from_slice(&buf[..n]);
    }
    (out, ws.over())
}

const EDGES: [usize; 8] = [12, 125, 126, 127, 0xffff, 0x1_0000, 0x1_0001, 12 + (4 << 20)];

/// w6, from a page: a frame of each length, read in pieces.
#[test]
fn a_pages_message_is_its_frame() {
    for (len, seed) in EDGES.into_iter().zip(0..) {
        let f = frame(len, seed);
        let bytes = sent(0x82, &f, [0x12, 0, 0xff, 0x9c]);
        for each in [1, 2, 3, 7, 13, 4096, bytes.len()] {
            if bytes.len() / each > 100_000 {
                continue;
            }
            assert!(read(&mut Ws::default(), &bytes, each) == (f.clone(), None), "{len} bytes, {each} a read");
        }
    }
    let two = [frame(40, 1), frame(300, 2)];
    let bytes: Vec<u8> = two.iter().flat_map(|f| sent(0x82, f, [9, 8, 7, 6])).collect();
    for each in 1..bytes.len() {
        assert_eq!(read(&mut Ws::default(), &bytes, each), (two.concat(), None), "{each} a read");
    }
}

/// A socket that takes at most `takes` bytes a write, and now and then none.
struct Slow {
    got: Vec<u8>,
    takes: usize,
    calls: usize,
}

impl Write for Slow {
    fn write(&mut self, b: &[u8]) -> Result<usize, Error> {
        self.write_vectored(&[IoSlice::new(b)])
    }
    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> Result<usize, Error> {
        self.calls += 1;
        if self.takes < usize::MAX && self.calls.is_multiple_of(3) {
            return Err(ErrorKind::WouldBlock.into());
        }
        let mut n = 0;
        for b in bufs {
            let k = b.len().min(self.takes - n);
            self.got.extend_from_slice(&b[..k]);
            n += k;
        }
        Ok(n)
    }
    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

/// A server's messages, taken apart by hand: each one's kind and payload.
fn messages(mut b: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let (head, len) = match b[1] {
            126 => (4, usize::from(u16::from_be_bytes([b[2], b[3]]))),
            127 => (10, usize::try_from(u64::from_be_bytes(b[2..10].try_into().unwrap())).unwrap()),
            n => (2, usize::from(n)),
        };
        out.push((b[0], b[head..head + len].to_vec()));
        b = &b[head + len..];
    }
    out
}

/// Writes `frames`, each in two pieces, as a link's queue does: what is left
/// is given again until all of it went.
fn write(ws: &mut Ws, frames: &[Vec<u8>], to: &mut Slow) {
    let mut done = 0;
    let all: usize = frames.iter().map(Vec::len).sum();
    while done < all || ws.pending() {
        let mut skip = done;
        let mut bufs = Vec::new();
        for f in frames {
            for p in [&f[..12], &f[12..]] {
                let k = skip.min(p.len());
                skip -= k;
                bufs.push(IoSlice::new(&p[k..]));
            }
        }
        match ws.write(&bufs[..bufs.len().min(64)], to) {
            Ok(n) => done += n,
            Err(e) => assert_eq!(e.kind(), ErrorKind::WouldBlock),
        }
    }
}

/// w6, to a page: a message a frame, the upgrade's answer first, over a
/// socket that takes little.
#[test]
fn a_frame_goes_as_one_message() {
    let frames: Vec<Vec<u8>> = EDGES.into_iter().zip(0..).map(|(n, i)| frame(n, i)).collect();
    for takes in [1, 5, 11, 4096, usize::MAX] {
        let few = &frames[..if takes < 12 { 4 } else { 8 }];
        let mut to = Slow { got: Vec::new(), takes, calls: 0 };
        write(&mut Ws::new("answer\r\n".into()), few, &mut to);
        let got = to.got.strip_prefix(b"answer\r\n").unwrap();
        assert!(messages(got) == few.iter().map(|f| (0x82, f.clone())).collect::<Vec<_>>(), "{takes} a write");
    }
    // The answer and the first frame go in one write.
    let mut to = Slow { got: Vec::new(), takes: usize::MAX, calls: 0 };
    write(&mut Ws::new("answer".into()), &frames[..1], &mut to);
    assert_eq!(to.calls, 1);
}

/// w7: what is not one whole frame a message ends the link, and what came
/// whole before it is read.
#[test]
fn a_message_that_is_no_frame_ends_the_link() {
    let (f, m) = (frame(40, 1), [1, 2, 3, 4]);
    let good = sent(0x82, &f, m);
    let mut plain = good.clone();
    plain[1] &= 0x7f;
    let more = |a: u8, b: u8| [sent(a, &f[..9], m), sent(b, &f[9..], m)].concat();
    for (what, bytes) in [
        ("text", sent(0x81, &f, m)),
        ("not masked", plain),
        ("a reserved bit", sent(0xc2, &f, m)),
        ("an unknown kind", sent(0x83, &f, m)),
        ("an unknown control", sent(0x8b, &[], m)),
        ("nothing", sent(0x82, &[], m)),
        ("half a head", sent(0x82, &f[..7], m)),
        ("short of a frame", sent(0x82, &f[..39], m)),
        ("a frame and a byte", sent(0x82, &[&f[..], &[0]].concat(), m)),
        ("two frames", sent(0x82, &[&f[..], &f[..]].concat(), m)),
        ("a second start", more(0x02, 0x82)),
        ("a rest with no start", sent(0x80, &f, m)),
        ("a long ping", sent(0x89, &[0; 126], m)),
        ("a ping in two", sent(0x09, &[], m)),
    ] {
        for each in [1, 5, 1 << 20] {
            let (got, over) = read(&mut Ws::default(), &[&good[..], &bytes].concat(), each);
            assert_eq!(over, Some(Ends::Bad), "{what}");
            assert_eq!(&got[..40], &f[..], "{what}: the frame before it");
            assert!(got.len() <= 80, "{what}: {} bytes, past the one frame a message is", got.len());
        }
    }
    let (got, over) =
        read(&mut Ws::default(), &[good.clone(), sent(0x88, &[3, 232], m), good.clone()].concat(), 1 << 20);
    assert_eq!((got, over), (f.clone(), Some(Ends::Closed)), "a close: nothing after it");
}

/// w7: fragments are joined, and a ping between them is answered between
/// two messages.
#[test]
fn fragments_join_and_a_ping_is_answered() {
    let (f, m) = (frame(400, 3), [0xa0, 7, 0, 1]);
    let bytes = [
        sent(0x02, &f[..5], m),
        sent(0x89, b"ping", m),
        sent(0x00, &[], m),
        sent(0x00, &f[5..300], m),
        sent(0x8a, b"a pong no one asked for", m),
        sent(0x80, &f[300..], m),
    ]
    .concat();
    for each in [1, 3, 64, 1 << 20] {
        let mut ws = Ws::default();
        assert_eq!(read(&mut ws, &bytes, each), (f.clone(), None));
        assert!(ws.pending());
        let mut to = Slow { got: Vec::new(), takes: 3, calls: 0 };
        write(&mut ws, &[], &mut to);
        assert_eq!(messages(&to.got), [(0x8a, b"ping".to_vec())]);
    }
    // A pong waits for the message being written.
    let mut ws = Ws::default();
    let mut to = Slow { got: Vec::new(), takes: 20, calls: 0 };
    let part = ws.write(&[IoSlice::new(&f)], &mut to).unwrap();
    read(&mut ws, &sent(0x89, b"now", m), 64);
    to.takes = usize::MAX;
    assert_eq!(ws.write(&[IoSlice::new(&f[part..]), IoSlice::new(&f)], &mut to).unwrap(), f.len() - part);
    assert_eq!(ws.write(&[IoSlice::new(&f)], &mut to).unwrap(), f.len());
    assert_eq!(messages(&to.got), [(0x82, f.clone()), (0x8a, b"now".to_vec()), (0x82, f)]);
    // One that pings and never reads is ended.
    let mut ws = Ws::default();
    let (_, over) = read(&mut ws, &sent(0x89, &[0; 125], m).repeat(70), 4096);
    assert_eq!(over, Some(Ends::Bad));
}

/// w9: any bytes, in any pieces: no panic, and what is read is whole frames
/// the page sent, in order.
#[test]
fn any_bytes_give_only_whole_messages() {
    for seed in 0..4000 {
        let mut r = Draw::new(seed);
        let mut bytes = Vec::new();
        let mut frames = Vec::new();
        for _ in 0..r.below(6) {
            let f = frame(12 + r.upto(300), r.below(u64::MAX));
            let mask = [0; 4].map(|_: u8| r.byte());
            bytes.extend(sent(0x82, &f, mask));
            frames.extend(f);
        }
        // Half the seeds have a few bytes changed.
        let good = seed % 2 == 0;
        for _ in 0..if good { 0 } else { 1 + r.below(3) } {
            if !bytes.is_empty() {
                let at = r.upto(bytes.len());
                bytes[at] = r.byte();
            }
        }
        let each = 1 + r.upto(90);
        let (got, over) = read(&mut Ws::default(), &bytes, each);
        assert!(!good || (got == frames && over.is_none()), "seed {seed}");
        // An upgrade of any bytes: read or refused.
        let mut text = request(&[]).into_bytes();
        for _ in 0..r.below(4) {
            let at = r.upto(text.len());
            text[at] = r.byte();
        }
        let _ = upgrade(&text);
    }
}
