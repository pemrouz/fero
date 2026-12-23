//! The kernel of one group on one copy: the row store, the judge and the
//! apply.
//!
//! A **group** is one Raft group's share of a resource. On each copy the
//! kernel judges the asks that reach the group's leader, writes the taken
//! ones as records into batches, and applies committed batches to the rows.
//! Raft itself is driven from outside: the kernel takes Raft's facts (an
//! index, a term, a commit) as plain numbers and the log's entries as bytes.
//!
//! Built so far (DESIGN 6, steps B1, B2, B4 to B8 and D1 to D3):
//! - `input`, `effect`, `group`: the door. [`Group::step`] is the one way
//!   in that changes a group; it matches the [`Input`] and calls one
//!   function, and gives back [`Effects`] in buffers the caller owns.
//!   Every input's function is built: the judge's, a call's, a hand-in's,
//!   the seal's, the apply's, the four of leadership, the take's and the
//!   listen's;
//! - `view`: the read views, among them the reads as of the last take;
//! - `tally`, with the `tally` feature: the counters the simulator's
//!   coverage minima read;
//! - `chunks`: the resource's list of chunks of places, with row numbers,
//!   and a region's share of them;
//! - `big`: a region's long rows, the bytes that do not fit in a place,
//!   with a free list of buffers;
//! - `place`: one place, a row's fixed spot of sixteen words, with its
//!   facts, its key and its value, and `row-store.1`'s first marker;
//! - `index`: a region's key index, 64 small tables of key hashes to row
//!   numbers or overlay ids;
//! - `fold`: one committed change applied to its row's place by `wire`'s
//!   edits, the version moving even when the value does not, with the
//!   markers of `fold-all.1` and `row-version.1`;
//! - `apply`: each committed entry applied from its own bytes, in order, as
//!   a follower does: the batch read and its head checked, its keys hashed
//!   first, each record found in the key index (`row-store.1`'s second
//!   marker) and folded, a key in the overlay moved to its place, each
//!   record's number noted in its stream, and a notice made for each
//!   record that moved a row's version;
//! - `end`, `overlay`, `streams`, `seq`, `time`: a key's log-end facts, the
//!   keys judged with no place yet, the stream table, the slot sequences
//!   and writer time, each applied and at the log end;
//! - `judge`, `batch`: the judge, each ask warmed then judged at the log
//!   end in `writer-judging.7`'s order, and the open batch it writes its
//!   records into, sealed with its CRC;
//! - `tail`: the records judged here and not yet applied, each batch's
//!   row, and the answers that wait on them; a leader applies its own
//!   batches from these rows;
//! - `lead`: a gain, a loss, a drop and a cut of leadership. A gain builds
//!   the log end again from the log's tail, a loss and a drop put back
//!   what the tail names and answer what waits, with the markers of
//!   `writer-judging.3`, `.5` and `.11`, and `row-store.9`'s site at the
//!   loss;
//! - `window`: the open window between two takes: its notices, with each
//!   changed row's bytes while something listens (`row-store.4`), the
//!   listener's switch for the next take, and a saved copy of each row
//!   the window changed, so that a read sees the rows as of the last take
//!   (`row-store.3`);
//! - `calls`: a call's take, which puts the take record in the open batch
//!   (`stream-numbers.5`'s third site), the calls that run in the term the
//!   copy leads in, what a take hands up, and a running call's `unknown`
//!   at a loss and at a dropped batch. No table holds them for a copy to
//!   be looked up in: a copy of a taken call is a repeat. And a call's
//!   answer at its handler's end, with its value, once every record of
//!   its run has committed (`writer-judging.10`'s second site);
//! - `hand`: a hand-in, what one turn of a call's handler hands down, read
//!   strictly from SHAPES 10.2's bytes: each write judged by the judge's
//!   own code with only the guard it carries (`writer-judging.9`), in the
//!   slot leader's stream (`stream-numbers.12`), and a hand-in whose call
//!   does not run here dropped as late (`stream-numbers.13`). Only a
//!   hand-in's write is judged in that stream: an ask from outside that
//!   names it is left out;
//! - `run_stream`: `retry` behind a live call (`stream-numbers.16`). While
//!   a call runs and its handler has not ended, a later ask of its writer
//!   to its partition, a write or a call, is refused `retry` at once and
//!   changes nothing. Each running call keeps its partition's name for
//!   it. With no call running an ask walks nothing: the check is one
//!   test in the source, and as compiled a plain write pays two, the
//!   hand-in's flag and then the running calls' count;
//! - `node`, `line`, `link`, `tape` (the server's step S3a, with the
//!   recorder's R3): [`Node`], a server's kernel state above its groups.
//!   [`Node::step`] puts each [`NodeIn`] on the [`Tape`] before it runs it
//!   (`input-recorder.1`, `.2`, `.3` and `.6`), then folds the step's
//!   effects into the tape's digest; its links and frames keep `links.1`,
//!   `.2`, `.3` and `.5` and `cluster-version.1`;
//! - `route`, `relay`, and more of `node` and `line` (the server's step
//!   S3b): each resource opened as two groups split at slot 2,048, each
//!   holding its half (`slot-table.1`); each ask routed by its slot to the
//!   group that holds it, judged where this copy leads, forwarded once to
//!   the leader known from a client (`client-sessions.14`), and else
//!   refused at once (`route-forward.1`); the judge's answers sent, a
//!   refusal too (`slot-table.3`); the relays, which keep a `moved`'s
//!   `where` and answer `unknown` at the deadline (`route-forward.2`,
//!   `.3`); the Raft facts into groups, a seal at each step's end, the take
//!   and its items, reads as of the last take, the listen, the open and
//!   the close; and the wake (`main-wake.1`). A read in form 4, or in
//!   form 3 over the whole resource, panics after its record, naming the
//!   step that builds it (since the deriver's R4, form 3 passes over one
//!   partition and form 5 gives a name part's marks); since S3f
//!   a local subscription goes to `flow` on its local link (`live.rs`),
//!   and since S5a call 1 takes a server's own asks (`line.rs`).
//!
//! Every input of the group's door ([`Group::step`]) is built. Node's
//! line does not take everything yet: since S5a its call 1 takes a
//! server's own asks, and a run's hand-ins (SHAPES 10.2) come to it
//! with S7 (`line.rs`). Stage D's
//! record on the kernel's path is run (DESIGN 5.3; 6, D4): it is test
//! code, outside this crate. Bytes come from the `wire` crate. Each
//! rule's code is wrapped in a `rule!` marker with the rule's id.
//!
//! Rules this crate keeps: no `std`, no `unsafe`, no I/O; it depends on
//! `wire` and `rule` only; no hashed containers, no floats, and no `usize`
//! or `isize` in any file: a slice position comes from `wire`'s number
//! bridge, so the kernel names no machine-sized type. No file names the
//! simulator, Raft, a clock, a random source, a build-time setting or a file
//! read while building, and no `#[path]` or `cfg` on the target picks its
//! code: the kernel reads only its inputs, so that a seed replays it byte
//! for byte, native and as WASM. A scan cannot see a `usize` the compiler
//! infers, so this is likely, not certain (DESIGN.md, risk 10).
//! `tests/rules.rs` reads the source and fails if a rule is broken.

#![no_std]

extern crate alloc;

/// Counts one touch of a table in `$t`'s [`tally::Touched`], and the bytes
/// it wrote outside the batch, when the tally is built (CP9). Off, it is
/// nothing, and its bytes are never worked out.
macro_rules! touch {
    ($t:expr, $table:ident, $bytes:expr) => {
        #[cfg(feature = "tally")]
        {
            $t.touched.$table += 1;
            $t.touched.bytes += $bytes;
        }
    };
}

mod apply;
mod batch;
pub mod big;
mod calls;
pub mod chunks;
mod consensus;
pub mod effect;
mod end;
mod expiry;
mod fold;
pub mod found;
mod fresh;
pub mod full;
pub mod group;
mod hand;
mod handoff;
pub mod heal;
pub mod home;
pub mod hub;
pub mod index;
pub mod input;
pub mod judge;
mod lapse;
mod lead;
pub mod line;
mod link;
mod live;
pub mod members;
pub mod node;
mod overlay;
pub mod place;
pub mod quiet;
mod relay;
pub mod repair;
mod route;
mod run_stream;
mod seq;
mod sessions;
mod shape;
pub mod snap;
pub mod stop;
mod streams;
mod tail;
#[cfg(feature = "tally")]
pub mod tally;
pub mod tape;
mod time;
pub mod version;
pub mod view;
pub mod watch;
mod whole;
mod window;

pub use big::Big;
pub use chunks::{Chunks, Share};
#[cfg(feature = "tally")]
pub use consensus::Done;
pub use consensus::{Back, Consensus, CopyView, Dials, Restore, Row, RowBody};
#[cfg(feature = "tally")]
pub use effect::Judged;
pub use effect::{Again, Answer, CallEnd, CallUp, Effects, HandAnswer, Notice, Reply, Span, Verdict};
/// The live link's server half, which Node owns (server/DESIGN.md 2.11):
/// its dials, causes and views, for Node's callers.
pub use flow;
pub use group::Group;
pub use index::Index;
pub use input::{Ask, CallAsk, Entry, GroupOpts, Held, Input, NoneHeld};
pub use line::LineCall;
pub use link::{Asks, BAD_SHAPE, ENDED, VERSION, WRONG_PROJECT};
pub use live::{Feed, FlowFault};
pub use node::{resource_id, HandTo, LogRead, Node, NodeIn, NodeOpts, NodeOut, Threads};
pub use place::{KeyWords, Place};
#[cfg(feature = "tally")]
pub use tally::Tally;
pub use tape::Tape;
pub use view::{EndItem, NumberedVisit, PassVisit, RowVisit, TableItem};

/// True when the kernel is built with its `switch` feature: a test build in
/// which one rule marker can be switched off. A build that ships has it
/// false.
pub const SWITCHED: bool = cfg!(feature = "switch");

/// True when the kernel is built with its `tally` feature: the counters
/// the simulator's minima read. A build that ships, and the bench
/// against best (DESIGN 5.5, CP6), has it false.
pub const TALLIED: bool = cfg!(feature = "tally");
