//! `load --watch --ws`: a subscriber's link as a page's, a WebSocket over
//! the same socket (spec/BROWSER.md 2 and 5), so the two are timed side by
//! side. Each write is one whole frame and goes as one masked message; the
//! heads of the server's messages are taken out of what is read, and the
//! frames are the same bytes as on a plain link.

use std::io::{Error, ErrorKind, Read, Result, Write};

/// What a page of this computer asks, with the key of RFC 6455's example.
const ASK: &str = "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nOrigin: http://localhost\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: fero\r\n\r\n";

const MASK: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];

/// A link of the load's, under a WebSocket if `over`.
#[derive(Debug)]
pub struct Page<S> {
    /// The socket under it.
    pub under: S,
    over: bool,
    /// The bytes of the message read so far that are still to come.
    left: usize,
    /// The next message's head, as far as it came.
    head: Vec<u8>,
}

impl<S: Read + Write> Page<S> {
    /// `under` as it is, or `over` a WebSocket, whose upgrade is made here.
    ///
    /// # Errors
    /// The socket's own, or an upgrade that was refused, with its answer.
    pub fn new(mut under: S, over: bool) -> Result<Page<S>> {
        if over {
            under.write_all(ASK.as_bytes())?;
            // A byte at a time: what follows the answer is the server's first message.
            let mut answer = Vec::new();
            while !answer.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                under.read_exact(&mut b)?;
                answer.push(b[0]);
            }
            if !answer.starts_with(b"HTTP/1.1 101 ") {
                return Err(Error::new(ErrorKind::ConnectionRefused, String::from_utf8_lossy(&answer).into_owned()));
            }
        }
        Ok(Page { under, over, left: 0, head: Vec::new() })
    }

    /// Takes the heads out of the first `n` bytes of `buf`, in place: how
    /// many are left.
    fn heads(&mut self, buf: &mut [u8], n: usize) -> usize {
        let (mut from, mut to) = (0, 0);
        while from < n {
            if self.left > 0 {
                let run = self.left.min(n - from);
                buf.copy_within(from..from + run, to);
                (from, to, self.left) = (from + run, to + run, self.left - run);
                continue;
            }
            self.head.push(buf[from]);
            from += 1;
            let wide = match self.head.get(1) {
                Some(126) => 2,
                Some(127) => 8,
                _ => 0,
            };
            if self.head.len() == 2 + wide {
                let long = |b: &[u8]| b.iter().fold(0, |n, b| n << 8 | usize::from(*b));
                self.left = if wide == 0 { usize::from(self.head[1]) } else { long(&self.head[2..]) };
                self.head.clear();
            }
        }
        to
    }
}

impl<S: Read + Write> Read for Page<S> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        loop {
            let n = self.under.read(buf)?;
            if !self.over || n == 0 {
                return Ok(n);
            }
            let n = self.heads(buf, n);
            // Heads alone are no end of the link.
            if n > 0 {
                return Ok(n);
            }
        }
    }
}

impl<S: Read + Write> Write for Page<S> {
    /// One whole frame.
    fn write(&mut self, frame: &[u8]) -> Result<usize> {
        if !self.over {
            return self.under.write(frame);
        }
        let mut m = vec![0x82];
        match (u8::try_from(frame.len()), u16::try_from(frame.len())) {
            (Ok(n @ ..=125), _) => m.push(0x80 | n),
            (_, Ok(n)) => {
                m.push(0x80 | 126);
                m.extend_from_slice(&n.to_be_bytes());
            }
            _ => {
                m.push(0x80 | 127);
                m.extend_from_slice(&u64::try_from(frame.len()).unwrap_or(u64::MAX).to_be_bytes());
            }
        }
        m.extend_from_slice(&MASK);
        m.extend(frame.iter().zip(MASK.iter().cycle()).map(|(b, m)| b ^ m));
        self.under.write_all(&m)?;
        Ok(frame.len())
    }

    fn flush(&mut self) -> Result<()> {
        self.under.flush()
    }
}
