//! A WebSocket under a link (spec/BROWSER.md 2): the upgrade a page asks
//! for, and one whole frame a binary message each way.
//!
//! It is a layer of [`crate::sock::Sock`], where TLS is, so the links above
//! it read and write a frame's own bytes and know of none of this. It holds
//! no socket: it is given the bytes that came, and says which go out.
//!
//! - [`tell`] says from a link's first 8 bytes whether it is an upgrade. A
//!   frame's length is at bytes 4 to 8 and at most 4 MiB, so its 8th byte is
//!   0; in `GET / HT` it is a letter.
//! - [`upgrade`] reads the request, and gives the answer. Which pages are let
//!   in is [`here`]'s: those served from this computer, by the `Origin`
//!   header, which a page can't set or leave out.
//! - [`Ws::take`] takes the heads out of the bytes that came and unmasks the
//!   rest, in place.
//! - [`Ws::write`] puts a head of 2, 4 or 10 bytes ahead of each frame, in
//!   the same vectored write, made from the length the frame has already.

use std::io::{self, IoSlice, Write};

use rule::rule;
use wire::frame::HEAD;
use wire::num::ix;

/// The bytes that tell an upgrade from a frame.
pub const FIRST: usize = 8;
/// The most bytes of an upgrade.
pub const MOST: usize = 8 << 10;
/// The protocol a page asks for.
pub const PROTOCOL: &str = "fero";

const TEXT_400: &str = "This is a fero server. An app opens it with fero(name).\n";
const TEXT_403: &str = "fero: only a page served from this computer may link to this server.\n";

/// Whether a link's first bytes are an upgrade's; none while fewer than
/// [`FIRST`] have come.
#[must_use]
pub fn tell(first: &[u8]) -> Option<bool> {
    let first = first.get(..FIRST)?;
    Some(first.starts_with(b"GET ") && first[7] != 0)
}

/// Why an upgrade is refused: the answer's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// No upgrade of fero's.
    Bad,
    /// A page not served from this computer.
    Page,
}

impl No {
    /// The answer, whole.
    #[must_use]
    pub fn answer(self) -> String {
        let (code, text) = match self {
            No::Bad => ("400 Bad Request", TEXT_400),
            No::Page => ("403 Forbidden", TEXT_403),
        };
        let len = text.len();
        format!(
            "HTTP/1.1 {code}\r\nContent-Type: text/plain\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{text}"
        )
    }
}

/// An upgrade's request, once its empty line is in `came`: how many bytes it
/// is and the answer that takes it. None while more must come.
///
/// # Errors
/// [`No`], why it is refused.
pub fn upgrade(came: &[u8]) -> Result<Option<(usize, String)>, No> {
    let Some(end) = came.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if came.len() < MOST { Ok(None) } else { Err(No::Bad) };
    };
    if end + 4 > MOST {
        return Err(No::Bad);
    }
    let text = std::str::from_utf8(&came[..end]).map_err(|_| No::Bad)?;
    let mut lines = text.split("\r\n");
    let mut ask = lines.next().unwrap_or("").split(' ');
    if (ask.next(), ask.next().is_some(), ask.next(), ask.next()) != (Some("GET"), true, Some("HTTP/1.1"), None) {
        return Err(No::Bad);
    }
    let (mut up, mut joined, mut spoken) = (false, false, false);
    let (mut versions, mut keys, mut origins) = (Vec::new(), Vec::new(), Vec::new());
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(No::Bad)?;
        let value = value.trim_matches([' ', '\t']);
        let has = |word: &str| value.split(',').any(|v| v.trim_matches([' ', '\t']).eq_ignore_ascii_case(word));
        match name.to_ascii_lowercase().as_str() {
            "upgrade" => up |= has("websocket"),
            "connection" => joined |= has("upgrade"),
            "sec-websocket-protocol" => spoken |= value.split(',').any(|v| v.trim_matches([' ', '\t']) == PROTOCOL),
            "sec-websocket-version" => versions.push(value),
            "sec-websocket-key" => keys.push(value),
            "origin" => origins.push(value),
            _ => {}
        }
    }
    let [key] = keys[..] else { return Err(No::Bad) };
    let let_in = match origins[..] {
        [] => true,
        [one] => here(one),
        _ => false,
    };
    let no = if !(up && joined && spoken && versions == ["13"] && sixteen(key)) {
        Some(No::Bad)
    } else if let_in {
        None
    } else {
        Some(No::Page)
    };
    // `ws-listener.3`: only an upgrade for fero, by a page let in. Off, any
    // with a key.
    if let Some(no) = rule!("ws-listener.3", no, off = None) {
        return Err(no);
    }
    let accept = accept(key);
    Ok(Some((
        end + 4,
        format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: {PROTOCOL}\r\n\r\n"
        ),
    )))
}

/// Whether a page's origin is this computer: `http` or `https`, `localhost`,
/// `127.0.0.1` or `[::1]`, any port. A browser writes it in small letters.
#[must_use]
pub fn here(origin: &str) -> bool {
    let Some(host) = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) else { return false };
    ["localhost", "127.0.0.1", "[::1]"].iter().filter_map(|h| host.strip_prefix(h)).any(|rest| {
        rest.is_empty()
            || rest
                .strip_prefix(':')
                .is_some_and(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Whether `key` is 16 bytes in base 64: 22 digits and two `=`.
fn sixteen(key: &str) -> bool {
    key.len() == 24 && key.ends_with("==") && key.bytes().take(22).all(|b| DIGITS.contains(&b))
}

/// The accept key of `key` (RFC 6455, 4.2.2).
#[must_use]
pub fn accept(key: &str) -> String {
    base64(&sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in base 64.
#[must_use]
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - three.len()));
        for k in 0..4 {
            let digit = DIGITS[ix(n >> (18 - 6 * k) & 63)];
            out.push(if k <= three.len() { char::from(digit) } else { '=' });
        }
    }
    out
}

/// SHA-1 of `bytes`: what the standard's accept key is made with, and used
/// for nothing else.
#[must_use]
pub fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut h = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    let mut all = bytes.to_vec();
    all.push(0x80);
    all.resize((bytes.len() + 9).next_multiple_of(64) - 8, 0);
    all.extend_from_slice(&(wide(bytes.len()) * 8).to_be_bytes());
    for block in all.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (to, from) in w.iter_mut().zip(block.chunks_exact(4)) {
            *to = u32::from_be_bytes([from[0], from[1], from[2], from[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & c | !b & d, 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => (b & c | b & d | c & d, 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (a, b, c, d, e) = (t, a, b.rotate_left(30), c, d);
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(v);
        }
    }
    let mut out = [0; 20];
    for (to, h) in out.chunks_exact_mut(4).zip(h) {
        to.copy_from_slice(&h.to_be_bytes());
    }
    out
}

/// The kinds of a WebSocket frame: its first byte's low 4 bits.
const MORE: u8 = 0;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;
/// The first byte's bit of a message's last frame, and the second's of a
/// masked one.
const LAST: u8 = 0x80;
const MASKED: u8 = 0x80;
/// The most payload of a control frame.
const SMALL: u64 = 125;
/// The most pieces of one write: a link's 64, and what is its own.
const PIECES: usize = 65;
/// What a page sent that ends its link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    /// Its close.
    Closed,
    /// Bytes that are no binary message of one whole frame.
    Bad,
}

/// One link's WebSocket, after its upgrade.
#[derive(Debug, Default)]
pub struct Ws {
    /// The bytes of the next head that came.
    head: [u8; 14],
    held: usize,
    /// The frame being read: its first byte, its mask from its next byte on,
    /// and its payload still to come.
    first: u8,
    mask: [u8; 4],
    left: u64,
    /// A message is open: its last frame has not come.
    open: bool,
    /// The open message's bytes so far, and its first 8.
    size: u64,
    start: [u8; FIRST],
    /// A control frame's payload.
    control: Vec<u8>,
    /// Why the link ends, once it does: nothing after it is read.
    over: Option<Ends>,
    /// What goes ahead of the payload: the message's head, and what was in
    /// `later` when it started. `wrote` of it are written.
    ready: Vec<u8>,
    wrote: usize,
    /// What waits for the next message's start: the upgrade's answer, pongs.
    later: Vec<u8>,
    /// The payload of the message being written still to go.
    due: u64,
}

impl Ws {
    /// A link's, whose upgrade `answer` takes: it goes ahead of the first
    /// message.
    #[must_use]
    pub fn new(answer: String) -> Ws {
        Ws { later: answer.into_bytes(), ..Ws::default() }
    }

    /// Why the link ends, once what [`Ws::take`] gave is read.
    #[must_use]
    pub const fn over(&self) -> Option<Ends> {
        self.over
    }

    /// Takes the bytes that came, and leaves the frames' own at the start of
    /// `buf`: gives how many.
    pub fn take(&mut self, buf: &mut [u8]) -> usize {
        let (mut at, mut kept) = (0, 0);
        while at < buf.len() && self.over.is_none() {
            if self.left == 0 {
                at += self.begin(&buf[at..]);
                continue;
            }
            let n = usize::try_from(self.left).unwrap_or(usize::MAX).min(buf.len() - at);
            unmask(&mut buf[at..at + n], &mut self.mask);
            self.left -= wide(n);
            if self.first & 0x0f >= CLOSE {
                self.control.extend_from_slice(&buf[at..at + n]);
            } else if self.fits(&buf[at..at + n]) {
                buf.copy_within(at..at + n, kept);
                kept += n;
            }
            at += n;
            if self.left == 0 {
                self.end();
            }
        }
        kept
    }

    /// Reads a head's bytes from `came`, and once it is whole begins its
    /// frame. Gives how many bytes it took.
    fn begin(&mut self, came: &[u8]) -> usize {
        // 2 bytes say how long the head is: a mask of 4 after a length of 0,
        // 2 or 8 more.
        let want = match (self.held, self.head[1] & 0x7f) {
            (..2, _) => 2,
            (_, 126) => 8,
            (_, 127) => 14,
            _ => 6,
        };
        let n = (want - self.held).min(came.len());
        self.head[self.held..self.held + n].copy_from_slice(&came[..n]);
        self.held += n;
        if self.held < want || want == 2 {
            return n;
        }
        self.held = 0;
        let h = self.head;
        self.first = h[0];
        self.mask = [h[want - 4], h[want - 3], h[want - 2], h[want - 1]];
        self.left = match h[1] & 0x7f {
            126 => u64::from(u16::from_be_bytes([h[2], h[3]])),
            127 => u64::from_be_bytes([h[2], h[3], h[4], h[5], h[6], h[7], h[8], h[9]]),
            n => u64::from(n),
        };
        let known = match h[0] & 0x7f {
            BINARY => !self.open,
            MORE => self.open,
            CLOSE | PING | PONG => h[0] & LAST != 0 && self.left <= SMALL,
            _ => false,
        };
        if !known || h[1] & MASKED == 0 {
            self.over = Some(Ends::Bad);
        } else if self.left == 0 {
            self.end();
        }
        n
    }

    /// Counts some bytes of a message. Whether they fit the one frame it is,
    /// by the frame's own length.
    fn fits(&mut self, bytes: &[u8]) -> bool {
        if let Some(room) = usize::try_from(self.size).ok().and_then(|n| self.start.get_mut(n..)) {
            let n = room.len().min(bytes.len());
            room[..n].copy_from_slice(&bytes[..n]);
        }
        self.size += wide(bytes.len());
        self.is_frame(self.size < wide(FIRST) || self.size <= whole(self.start))
    }

    /// `ws-listener.1`: a message is one whole frame. Off, its bytes go on
    /// as they are.
    fn is_frame(&mut self, so: bool) -> bool {
        if rule!("ws-listener.1", !so, off = false) {
            self.over = Some(Ends::Bad);
        }
        self.over.is_none()
    }

    /// The end of the WebSocket frame being read.
    fn end(&mut self) {
        match self.first & 0x0f {
            CLOSE => self.over = Some(Ends::Closed),
            PING => {
                self.later.extend_from_slice(&[LAST | PONG, u8::try_from(self.control.len()).unwrap_or(0)]);
                self.later.append(&mut self.control);
                // It pings and does not read: no page does.
                if self.later.len() > MOST {
                    self.over = Some(Ends::Bad);
                }
            }
            PONG => self.control.clear(),
            _ => {
                self.open = self.first & LAST == 0;
                if !self.open {
                    self.is_frame(self.size >= wide(FIRST) && self.size == whole(self.start));
                    self.size = 0;
                }
            }
        }
    }

    /// Whether bytes of its own wait that no frame of the link's brings
    /// along.
    #[must_use]
    pub fn pending(&self) -> bool {
        self.wrote < self.ready.len() || !self.later.is_empty()
    }

    /// Writes `bufs` to `to`, frames one after another, the first perhaps
    /// the rest of one: at most the rest of one message a call. Gives the
    /// bytes of `bufs` that went, as `to` would. With none, what is its own
    /// goes alone.
    ///
    /// # Errors
    /// `to`'s, `WouldBlock` among them.
    pub fn write(&mut self, bufs: &[IoSlice<'_>], to: &mut impl Write) -> io::Result<usize> {
        loop {
            if self.due == 0 && self.wrote == self.ready.len() {
                self.wrote = 0;
                self.ready.clear();
                self.ready.append(&mut self.later);
                if let Some(start) = start_of(bufs) {
                    self.due = whole(start);
                    put_head(self.due, &mut self.ready);
                }
            }
            let mut out = [IoSlice::new(&[]); PIECES];
            out[0] = IoSlice::new(&self.ready[self.wrote..]);
            let (mut k, mut room) = (1, usize::try_from(self.due).unwrap_or(usize::MAX));
            for b in bufs.iter().take(PIECES - 1) {
                let n = b.len().min(room);
                out[k] = IoSlice::new(&b[..n]);
                (k, room) = (k + 1, room - n);
            }
            if out[..k].iter().all(|p| p.is_empty()) {
                return Ok(0);
            }
            let n = to.write_vectored(&out[..k])?;
            let own = n.min(self.ready.len() - self.wrote);
            self.wrote += own;
            self.due -= wide(n - own);
            if n == 0 || n > own {
                return Ok(n - own);
            }
        }
    }
}

fn wide(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// The length of the whole frame that starts with `start`.
fn whole(start: [u8; FIRST]) -> u64 {
    u64::from(HEAD) + u64::from(u32::from_le_bytes([start[4], start[5], start[6], start[7]]))
}

/// The first 8 bytes of `bufs`; none when they hold fewer.
fn start_of(bufs: &[IoSlice<'_>]) -> Option<[u8; FIRST]> {
    let mut out = [0; FIRST];
    let mut n = 0;
    for b in bufs {
        let k = b.len().min(FIRST - n);
        out[n..n + k].copy_from_slice(&b[..k]);
        n += k;
        if n == FIRST {
            return Some(out);
        }
    }
    None
}

/// Puts the head of a server's binary message of `len` bytes.
fn put_head(len: u64, out: &mut Vec<u8>) {
    out.push(LAST | BINARY);
    match (u8::try_from(len), u16::try_from(len)) {
        (Ok(n @ ..=125), _) => out.push(n),
        (_, Ok(n)) => {
            out.push(126);
            out.extend_from_slice(&n.to_be_bytes());
        }
        _ => {
            out.push(127);
            out.extend_from_slice(&len.to_be_bytes());
        }
    }
}

/// Takes the mask off `bytes`, 8 at a time, and turns it to where the next
/// bytes go on.
fn unmask(bytes: &mut [u8], mask: &mut [u8; 4]) {
    let m = *mask;
    let eight = u64::from_ne_bytes([m[0], m[1], m[2], m[3], m[0], m[1], m[2], m[3]]);
    let mut words = bytes.chunks_exact_mut(8);
    for w in &mut words {
        let v = u64::from_ne_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]]) ^ eight;
        w.copy_from_slice(&v.to_ne_bytes());
    }
    let rest = words.into_remainder();
    for (b, m) in rest.iter_mut().zip(m.iter().cycle()) {
        *b ^= m;
    }
    mask.rotate_left(rest.len() % 4);
}
