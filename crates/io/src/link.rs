//! What a link thread does with the bytes of one link (spec/SHELL.md 2.7),
//! with no socket and no clock, so a table can drive it with byte streams.
//!
//! An [`Inbound`] holds one link's bytes as they come and cuts them into
//! whole frames by their length. A frame's length is read from its header
//! as soon as its 12 bytes are there, and a length past the cap closes the
//! link `too-large` before its body is read (`links.4`). The link's first
//! frame must begin with the peer's `HELLO`, checked before Node hears of
//! the link: the version, the project (`links.2`, `wrong-project`), and a
//! member's name against `hosts` (`wrong-cluster`). The `HELLO`'s body goes
//! up as `LinkUp`, and the frame's other messages go on as one frame sealed
//! again. Every later frame is read into its parts (`wire::parts`, the
//! link thread's half of `links.8`), under the frame cap and the batch cap
//! (`links.4`), the Raft bound (`links.7`), and with an ask that has one
//! meaning in a form that is not the legal one written again (`links.5`);
//! a frame that fails its read closes the link `bad-shape` and none of it
//! goes on (`links.3`). An outside ask, a write or a call, in stream 0, the
//! slot leader's own, is marked `forbidden` (SHELL 2.14); the link thread
//! counts the marks, and Node answers each such ask from its parts (2.2).
//!
//! [`hello`] writes this server's own `HELLO`, the bytes `Node::hello`
//! writes, which the link thread sends first on every link.

use std::io::{self, Read};

use rule::rule;
use wire::ask::AskKind;
use wire::frame::{self, CAP, HEAD, HELLO, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::parts::{self, Limits, Parts};
use wire::slot::fnv1a64;
use wire::{Keys, Refused};

use crate::names::Cluster;

/// The cap on a batch an `APPEND` carries: SHAPES 1's 1 MiB (`links.4`).
pub const BATCH_CAP: u64 = 1 << 20;

/// Why a link thread closes a link, each a name of SHAPES 11.7's. The
/// peer sees only its link end; the name is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// `bad-shape` (5): a frame or a `HELLO` that does not read
    /// (`links.3`).
    Shape,
    /// `too-large` (11): a frame or a batch past its cap (`links.4`).
    TooLarge,
    /// `wrong-project` (123): a peer of another project (`links.2`).
    Project,
    /// `wrong-cluster` (124): a member not on this server's list, this
    /// server itself, a member that should not have dialled, or not the
    /// member dialled.
    Cluster,
}

impl Why {
    /// Its code in SHAPES 11.7.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Why::Shape => 5,
            Why::TooLarge => 11,
            Why::Project => 123,
            Why::Cluster => 124,
        }
    }
}

/// How a link came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came {
    /// Taken by the listener.
    Taken,
    /// Taken by the listener, and a page's WebSocket (spec/BROWSER.md 2).
    Page,
    /// Dialled, to the member with this name.
    Dialled([u8; 16]),
    /// Dialled, to a directory at a `rendezvous` address (spec/HEAL.md
    /// 2.13).
    Directory,
}

/// What one link's bytes gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Got {
    /// The peer's `HELLO` passed: its body, for `LinkUp`, and its kind.
    Up {
        /// The `HELLO`'s body.
        hello: Vec<u8>,
        /// A member or a client.
        role: Role,
    },
    /// A frame, whole, and its parts.
    Frame {
        /// The frame's bytes.
        frame: Vec<u8>,
        /// Its parts; none when `links.3` is off and the frame did not read.
        parts: Parts,
        /// The places in `parts.messages` of the asks refused `forbidden`.
        forbidden: Vec<u32>,
    },
}

/// One link's bytes as they come, and the whole frames cut from them by
/// their length: a member's, a client's or a caller's of the directory
/// host (spec/HEAL.md 2.13).
#[derive(Debug, Default)]
pub struct Frames {
    /// The bytes come and not yet cut, `start` to `end`; the buffer past
    /// `end` is room a read writes into, set once, as it grows.
    buf: Vec<u8>,
    start: usize,
    end: usize,
}

impl Frames {
    /// The bytes held and not yet cut into a frame.
    #[must_use]
    pub fn held(&self) -> usize {
        self.end - self.start
    }

    /// Room for `most` more bytes past `end`. The bytes already cut are
    /// dropped first once they are half of what the buffer holds, so the
    /// rest moves once in a while, not once a frame.
    fn room(&mut self, most: usize) -> &mut [u8] {
        if self.start > 0 && self.start * 2 >= self.end {
            self.buf.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        if self.buf.len() < self.end + most {
            self.buf.resize(self.end + most, 0);
        }
        &mut self.buf[self.end..self.end + most]
    }

    /// One read of at most `most` bytes from `from` into the buffer: what
    /// the read gave.
    ///
    /// # Errors
    /// The read's error; the buffer is as it was.
    pub fn read_from(&mut self, from: &mut impl Read, most: usize) -> io::Result<usize> {
        let n = from.read(self.room(most))?;
        self.end += n;
        Ok(n)
    }

    /// Takes `bytes` as come, as a read would.
    pub fn push(&mut self, bytes: &[u8]) {
        self.room(bytes.len()).copy_from_slice(bytes);
        self.end += bytes.len();
    }

    /// Cuts the next whole frame by its length, the cap read from the
    /// header before the body, once the header's 12 bytes are all there
    /// (SHELL 2.7; 2.2). The frame is lent until the next call.
    ///
    /// # Errors
    /// `too-large` for a length past the cap (`links.4`).
    pub fn cut(&mut self) -> Result<Option<&[u8]>, Why> {
        let have = &self.buf[self.start..self.end];
        let Some(head) = have.get(..wire::num::ix(HEAD)) else { return Ok(None) };
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        // `links.4`: a frame is at most 2^22 bytes of body, read from its
        // length before its body. Off, no cap.
        if len > rule!("links.4", CAP, off = u32::MAX) {
            return Err(Why::TooLarge);
        }
        let whole = wire::num::ix(HEAD) + wire::num::ix64(u64::from(len));
        if have.len() < whole {
            return Ok(None);
        }
        let at = self.start;
        self.start += whole;
        Ok(Some(&self.buf[at..at + whole]))
    }
}

/// One link's bytes as they come, cut into frames.
#[derive(Debug)]
pub struct Inbound {
    came: Came,
    frames: Frames,
    /// The peer's kind, once its `HELLO` passed.
    role: Option<Role>,
    /// This server's root's id, and whether the peer that passed is a
    /// machine, and so sends `PING`s.
    root: [u8; 16],
    pinged: bool,
    /// The rest of the first frame, after its `HELLO`, sealed again and
    /// read.
    rest: Option<Got>,
    keys: Keys,
    room: Vec<u8>,
}

impl Inbound {
    /// A link's reader, the link come as `came` to a server on the root of
    /// id `root`.
    #[must_use]
    pub fn new(came: Came, root: [u8; 16]) -> Inbound {
        let frames = Frames::default();
        Inbound { came, frames, role: None, root, pinged: false, rest: None, keys: Keys::new(), room: Vec::new() }
    }

    /// A link taken has said what it is: a page's, or not.
    pub const fn met(&mut self, page: bool) {
        self.came = if page { Came::Page } else { Came::Taken };
    }

    /// The peer's kind, once its `HELLO` passed.
    #[must_use]
    pub const fn role(&self) -> Option<Role> {
        self.role
    }

    /// Whether the peer is another machine, which sends a `PING` when it has
    /// nothing else to send; another start of this server's root sends none.
    #[must_use]
    pub const fn pinged(&self) -> bool {
        self.pinged
    }

    /// The bytes held and not yet cut into a frame.
    #[must_use]
    pub fn held(&self) -> usize {
        self.frames.held()
    }

    /// One read of at most `most` bytes from `from` into the buffer: what
    /// the read gave.
    ///
    /// # Errors
    /// The read's error; the buffer is as it was.
    pub fn read_from(&mut self, from: &mut impl Read, most: usize) -> io::Result<usize> {
        self.frames.read_from(from, most)
    }

    /// Takes `bytes` as come, as a read would.
    pub fn push(&mut self, bytes: &[u8]) {
        self.frames.push(bytes);
    }

    /// The next thing the bytes give, if a whole frame is there.
    ///
    /// # Errors
    /// [`Why`] the link closes; nothing of the frame goes on.
    pub fn next(&mut self, c: &Cluster) -> Result<Option<Got>, Why> {
        if let Some(rest) = self.rest.take() {
            return Ok(Some(rest));
        }
        let Some(frame) = self.frames.cut()?.map(<[u8]>::to_vec) else { return Ok(None) };
        if self.role.is_none() {
            return self.hello(&frame, c).map(Some);
        }
        self.frame(frame).map(Some)
    }

    /// The first frame: the peer's `HELLO`, checked, then the rest kept to
    /// go on as a frame sealed again. The rest is read here, since a frame
    /// with a message that does not read gives nothing, no up either
    /// (`links.3`).
    fn hello(&mut self, f: &[u8], c: &Cluster) -> Result<Got, Why> {
        let read = frame::read(f, CAP).map_err(|_| Why::Shape)?;
        let mut messages = read.messages();
        let first = messages.next().ok_or(Why::Shape)?;
        if read.head.version != VERSION || first.verb != HELLO {
            return Err(Why::Shape);
        }
        let h = wire::link::hello(first.body).map_err(|_| Why::Shape)?;
        if h.version != VERSION {
            return Err(Why::Shape);
        }
        // `ws-listener.2`: a page's link is a client's alone. Off, it is as
        // any link taken.
        if self.came == Came::Page && rule!("ws-listener.2", h.role != Role::Client, off = false) {
            return Err(Why::Shape);
        }
        // `links.2`: a peer of another project is refused. Off, it is
        // taken. A directory serves every project of its box and names
        // none (V5-83).
        if self.came != Came::Directory && rule!("links.2", h.project != c.project, off = false) {
            return Err(Why::Project);
        }
        let (mine, beside) = (c.mine().name, h.disk == self.root);
        let fits = match (h.role, self.came) {
            // A member port takes no directory link, and a link dialled to
            // a directory takes the directory's own `HELLO` alone (SHAPES
            // 7.3, "A directory link's `HELLO`s").
            (Role::Directory, Came::Directory) if h.project.is_empty() => true,
            (Role::Directory, _) | (_, Came::Directory) => return Err(Why::Shape),
            // Only a member with a lower name dials this server, or another
            // start of its root (spec/DISK.md 2.13).
            (Role::Member, Came::Taken | Came::Page) => {
                beside || c.by_name(&h.member).is_some_and(|(_, m)| m.name < mine)
            }
            (Role::Member, Came::Dialled(want)) => h.member == want,
            (Role::Client, Came::Taken | Came::Page) => true,
            (Role::Client, Came::Dialled(_)) => false,
        };
        if !fits {
            return Err(Why::Cluster);
        }
        let used = wire::num::ix(frame::MESSAGE_HEAD) + first.body.len();
        let rest = &read.body[used..];
        self.role = Some(h.role);
        self.pinged = h.role == Role::Member && !beside;
        if !rest.is_empty() {
            let mut again = Vec::with_capacity(wire::num::ix(HEAD) + rest.len());
            frame::begin(&mut again);
            again.extend_from_slice(rest);
            frame::seal(&mut again, read.head.version, &[]).map_err(|_| Why::Shape)?;
            self.rest = Some(self.frame(again)?);
        }
        Ok(Got::Up { hello: first.body.to_vec(), role: h.role })
    }

    /// A frame after the `HELLO`, read into its parts.
    fn frame(&mut self, frame: Vec<u8>) -> Result<Got, Why> {
        let role = self.role.unwrap_or(Role::Client);
        let limits = Limits {
            version: VERSION,
            // `links.4`, both caps: the frame's, and each batch an `APPEND`
            // carries, read from the batch's own length. Off, no cap.
            frame: rule!("links.4", CAP, off = u32::MAX),
            batch: rule!("links.4", BATCH_CAP, off = u64::MAX),
            // `links.7`: no Raft term or index at or past 2^62. Off, no
            // bound.
            bound: rule!("links.7", wire::raft::MOST, off = u64::MAX),
            // `links.5`: an ask with one meaning in a form that is not the
            // legal one is written again. Off, it is kept as sent, and its
            // read fails.
            again: rule!("links.5", true, off = false),
        };
        let mut p = Parts::default();
        match parts::read(&frame, role, &limits, &mut self.keys, &mut self.room, &mut p) {
            Ok(()) => {}
            Err(Refused::TooBig) => return Err(Why::TooLarge),
            Err(_) => {
                // `links.3`: a frame that does not read closes its link,
                // and none of it goes on. Off, it goes on as it came.
                if rule!("links.3", true, off = false) {
                    return Err(Why::Shape);
                }
                return Ok(Got::Frame { frame, parts: Parts::default(), forbidden: Vec::new() });
            }
        }
        let forbidden = (0u32..)
            .zip(&p.messages)
            .filter(|(_, m)| matches!(m.ask, Some((AskKind::Write | AskKind::Call, 0))))
            .map(|(k, _)| k)
            .collect();
        Ok(Got::Frame { frame, parts: p, forbidden })
    }
}

/// Writes into `out` this server's `HELLO` for `link`, one whole frame:
/// the bytes `Node::hello` writes for the same project, member name, disk
/// id, life's seed and link.
pub fn hello(c: &Cluster, disk: [u8; 16], seed: &[u8; 16], link: u32, out: &mut Vec<u8>) {
    frame::begin(out);
    let (name, n) = (c.mine().name, nonce(seed, link));
    // On a link to a directory, its caller's `HELLO` (SHAPES 7.3).
    let h = if link & kernel::DIRECTORY == 0 {
        Hello::member(&c.project, VERSION, name, disk, n)
    } else {
        Hello::caller(&c.project, VERSION, name, disk, n)
    };
    // A project's name past 4 GiB is no project `hosts` names.
    let _ = put_hello(out, &h);
    let _ = frame::seal(out, VERSION, &[]);
}

/// The nonce of `link`: FNV-1a 64 over the seed, the link's number and the
/// byte 0, then the same with the byte 1, each hash low byte first. Fresh
/// for each link of a life, since a life never numbers two links alike;
/// the directory host's `HELLO`s take theirs so too (spec/HEAL.md 2.13).
pub(crate) fn nonce(seed: &[u8; 16], link: u32) -> [u8; 16] {
    let mut input = [0; 21];
    input[..16].copy_from_slice(seed);
    input[16..20].copy_from_slice(&link.to_le_bytes());
    let mut n = [0; 16];
    for (half, i) in n.chunks_exact_mut(8).zip([0u8, 1]) {
        input[20] = i;
        half.copy_from_slice(&fnv1a64(&input).to_le_bytes());
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::{Node, NodeOpts};

    const HOSTS: [&str; 3] = ["127.0.0.1:7001", "127.0.0.1:7002", "127.0.0.1:7003"];

    #[test]
    fn our_hello_is_nodes() {
        let (seed, disk) = ([9; 16], [0x0d; 16]);
        for me in 0..3 {
            let c = Cluster::new("shop", &HOSTS, me).unwrap();
            let members = c.for_node(&disk, &[]);
            let node = Node::new(&NodeOpts {
                project: "shop",
                member: c.mine().name,
                disk,
                seed,
                index_key: kernel::index::Key::FIXED,
                members: &members,
                disks: &[],
                dials: kernel::flow::Dials::default(),
                fresh_ms: 20,
                session_ms: 1_500,
                election_ms: 10,
                consensus: kernel::Dials::default(),
                threads: kernel::Threads::One,
                ids: &[],
                one_box: true,
            });
            for link in [1, 2, 77, 5 | kernel::DIRECTORY, (1 << 31) - 1] {
                let (mut a, mut b) = (Vec::new(), Vec::new());
                hello(&c, disk, &seed, link, &mut a);
                node.hello(link, &mut b);
                assert_eq!(a, b, "server {me}, link {link}");
            }
        }
    }

    #[test]
    fn a_read_takes_what_it_is_given() {
        let c = Cluster::new("shop", &HOSTS, 0).unwrap();
        let mut f = Vec::new();
        hello(&c, [0; 16], &[1; 16], 3, &mut f);
        let mut i = Inbound::new(Came::Taken, [0; 16]);
        let mut from = &f[..5];
        assert_eq!(i.read_from(&mut from, 64).unwrap(), 5);
        assert_eq!(i.held(), 5);
        let mut from = &f[5..];
        assert_eq!(i.read_from(&mut from, 3).unwrap(), 3);
        assert_eq!(i.held(), 8);
    }
}
