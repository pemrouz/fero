//! Node: a server's kernel state above its groups (server/DESIGN.md 2.5,
//! as built at S3a).
//!
//! [`Node::step`] is the one way in. It puts the input on the tape whole
//! first (`input-recorder.1`), then runs Node's code, then folds the
//! step's effects into the tape's digest (spec/RECORDER.md 2.1). Node's
//! code at S3a is the links and the frames (`link.rs`); the routing of
//! asks, the relays, the wake, the calls into groups and the Raft facts
//! into groups come at S3b, and `flow` at S3f. An input whose code is not
//! built yet panics after its record, naming the step that builds it, as
//! the door does.

use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::tape::{Event, Group};

use crate::input::Entry;
use crate::line::{self, LineCall};
use crate::link::{self, Asks, Links};
use crate::tape::Tape;

/// What Node is, given once when it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeOpts<'a> {
    /// The project's name, which a peer's `HELLO` must name.
    pub project: &'a str,
    /// This server's member id.
    pub member: [u8; 16],
    /// 16 bytes for this life's `HELLO` nonces: under a world the life's
    /// seed, in 1b bytes the shell reads from a random source once a life.
    pub seed: [u8; 16],
}

/// One input to Node, through [`Node::step`]. Each is one tape event
/// (SHAPES 10.4).
#[derive(Debug, PartialEq, Eq)]
pub enum NodeIn<'a> {
    /// Tape 9: a link up, with the peer's `HELLO` body.
    LinkUp {
        /// The link's number. A life never numbers two links alike.
        link: u32,
        /// The peer's `HELLO` body, as it came.
        hello: &'a [u8],
    },
    /// Tape 10: a link down.
    LinkDown {
        /// The link's number.
        link: u32,
    },
    /// Tape 1: a frame received, whole: one frame by its length field.
    Frame {
        /// The link's number.
        link: u32,
        /// The frame's bytes.
        bytes: &'a [u8],
    },
    /// Tape 20: bytes a link sent.
    Sent {
        /// The link's number.
        link: u32,
        /// How many bytes the network took.
        count: u64,
    },
    /// Tape 3: a tick, both clocks; in 1a both are world time.
    Tick {
        /// The steady clock, in nanoseconds.
        steady_ns: u64,
        /// The wall clock, in milliseconds since 1970.
        wall_ms: u64,
    },
    /// Tape 18: a Raft fact about one group, 1a's stand-in for Raft in Node.
    Raft {
        /// The group's resource id.
        resource: [u8; 16],
        /// The group's number in its resource.
        group: u16,
        /// The fact.
        fact: Fact<'a>,
    },
    /// Tape 8, 11 to 15 and 19: a call over the line.
    Line(LineCall<'a>),
}

/// A Raft fact (SHAPES 10.4's kind 18). An entry whose bytes are not empty
/// holds a batch; an empty one is Raft's own entry at a new term. `first`
/// is the stand-in journal's chain number of the fact's first batch: its
/// batches are the rows from `first` on, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact<'a> {
    /// Entries appended to this copy's log, up to this index and term.
    Appended {
        /// The last index appended.
        index: u64,
        /// Its term.
        term: u64,
    },
    /// The commit index moved.
    Committed {
        /// The new commit index.
        index: u64,
    },
    /// The next committed entry, to apply.
    Apply {
        /// The entry.
        entry: Entry<'a>,
        /// Its batch's chain number; any number when it holds none.
        first: u64,
    },
    /// This copy leads in `term`, with the log past the applied index.
    Gained {
        /// The term.
        term: u64,
        /// The tail.
        tail: &'a [Entry<'a>],
        /// The chain number of the tail's first batch.
        first: u64,
    },
    /// This copy no longer leads.
    Lost,
    /// Raft dropped the batch just sealed; the tail that remains.
    Dropped {
        /// The server a leader transfer goes to, if Raft names one.
        target: Option<u32>,
        /// The tail.
        tail: &'a [Entry<'a>],
        /// The chain number of the tail's first batch.
        first: u64,
    },
    /// The log from index `from` on is cut.
    Cut {
        /// The first index cut.
        from: u64,
    },
}

/// What a step hands out, in buffers the caller owns and Node clears.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NodeOut {
    /// Whole frames to send, by link.
    pub frames: Vec<(u32, Vec<u8>)>,
    /// Links to close, each with its code (SHAPES 11.7).
    pub closed: Vec<(u32, u8)>,
    /// Batches to propose to a group's Raft: its resource id, its number
    /// and the batch.
    pub proposals: Vec<([u8; 16], u16, Vec<u8>)>,
    /// For a line call, the bytes it filled in its buffer.
    pub line: u64,
    /// Whether the main thread is given a turn.
    pub wake: bool,
}

impl NodeOut {
    /// Empties every buffer and keeps its room.
    pub fn clear(&mut self) {
        self.frames.clear();
        self.closed.clear();
        self.proposals.clear();
        self.line = 0;
        self.wake = false;
    }
}

/// A server's kernel state above its groups.
#[derive(Debug)]
pub struct Node {
    project: String,
    member: [u8; 16],
    seed: [u8; 16],
    links: Links,
}

impl Node {
    /// A new Node, with no link up.
    #[must_use]
    pub fn new(o: &NodeOpts<'_>) -> Node {
        Node { project: String::from(o.project), member: o.member, seed: o.seed, links: Links::default() }
    }

    /// Steps on one input: records it, runs it, folds its effects.
    ///
    /// # Panics
    /// On a `Frame` whose bytes are not one frame by their length field,
    /// before its record: the tape could not read it. On a `LinkUp` for a
    /// link that is up, after its record: the caller's fault. On an input
    /// whose code is not built yet, after its record, naming its step.
    pub fn step(&mut self, input: NodeIn<'_>, tape: &mut Tape, out: &mut NodeOut) {
        out.clear();
        let mut input = input;
        if let NodeIn::Frame { bytes, .. } = &input {
            assert!(
                one_frame(bytes),
                "kernel: a Frame that is not one frame by its length field (SHAPES 7.1 field 4) is the caller's \
                 fault (server/DESIGN.md 2.5)"
            );
        }
        // `input-recorder.1`: the input is recorded before Node steps on
        // it. Off, it is recorded after, and not at all if the step panics.
        let early = rule!(
            "input-recorder.1",
            {
                record(&input, tape);
                true
            },
            off = false
        );
        self.run(&mut input, out);
        if !early {
            record(&input, tape);
        }
        let filled = match &input {
            NodeIn::Line(call) => call.filled(out.line),
            _ => &[],
        };
        tape.seen(out, filled);
    }

    /// Node's code for one input.
    fn run(&mut self, input: &mut NodeIn<'_>, out: &mut NodeOut) {
        self.links.clear();
        match input {
            NodeIn::LinkUp { link, hello } => self.links.up(*link, hello, &self.project, out),
            NodeIn::LinkDown { link } => self.links.down(*link),
            NodeIn::Frame { link, bytes } => self.links.frame(*link, bytes, out),
            // `flow` takes `Sent` at S3f; the relays read the time at S3b.
            NodeIn::Sent { .. } | NodeIn::Tick { .. } => {}
            NodeIn::Raft { .. } => {
                panic!("kernel: NodeIn::Raft is not built yet; step S3b builds it (server/DESIGN.md 6)")
            }
            NodeIn::Line(call) => line::take(call, out),
        }
    }

    /// Writes into `out` Node's `HELLO` for `link`: one whole frame, which
    /// the link layer sends once, first, when the link opens, before it
    /// hands Node the `LinkUp` (server/DESIGN.md 2.11). A view: it changes
    /// nothing and is not on the tape.
    pub fn hello(&self, link: u32, out: &mut Vec<u8>) {
        link::hello(&self.project, self.member, &self.seed, link, out);
    }

    /// The last step's asks, each its link, its flags and its body in its
    /// legal form (`links.5`), in the order they came. A view.
    #[must_use]
    pub fn asks(&self) -> Asks<'_> {
        self.links.asks()
    }
}

/// Puts an input on the tape whole.
fn record(input: &NodeIn<'_>, tape: &mut Tape) {
    match input {
        NodeIn::LinkUp { link, hello } => tape.put(&Event::LinkUp { link: *link, hello }),
        NodeIn::LinkDown { link } => tape.put(&Event::LinkDown { link: *link }),
        NodeIn::Frame { link, bytes } => tape.frame(*link, bytes),
        NodeIn::Sent { link, count } => tape.put(&Event::Sent { link: *link, count: *count }),
        NodeIn::Tick { steady_ns, wall_ms } => tape.put(&Event::Tick { steady_ns: *steady_ns, wall_ms: *wall_ms }),
        NodeIn::Raft { resource, group, fact } => tape.fact(Group { resource: *resource, group: *group }, fact),
        // `input-recorder.6`: a call over the line is recorded like a
        // frame. Off, it is not recorded.
        NodeIn::Line(call) => rule!("input-recorder.6", {
            tape.put(&call.event());
        }),
    }
}

/// Whether `bytes` are one frame by SHAPES 7.1's length field, the form a
/// tape's frame event takes: 12 header bytes, then as many as field 4 says.
fn one_frame(bytes: &[u8]) -> bool {
    match bytes.get(4..8) {
        Some(&[a, b, c, d]) => {
            u64::from(u32::from_le_bytes([a, b, c, d])) + u64::from(wire::frame::HEAD) == wire::num::len64(bytes)
        }
        _ => false,
    }
}
