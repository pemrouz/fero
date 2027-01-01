//! The kernel: one group's rows, judge and apply on one copy, and Node, a
//! server's kernel state above its groups.
//!
//! A **group** is one Raft group's share of a resource. [`Group::step`] is
//! the one way in that changes a group: it takes one [`Input`] and gives
//! [`Effects`] in buffers the caller owns. On the group's leader the kernel
//! judges each ask and writes the taken ones as records into batches; on
//! every copy it applies committed batches to the rows. A group knows Raft
//! only as plain numbers (an index, a term, a commit) and the log's entries
//! as bytes.
//!
//! [`Node::step`] is a server's way in. It puts each [`NodeIn`] on the
//! [`Tape`] before it runs it, routes asks to groups, drives their Raft
//! (`consensus`), and serves the calls of the main thread's JavaScript.
//!
//! `README.md` says what each file holds, and which ones nothing calls yet.
//! Bytes come from the `wire` crate. Each rule's code is wrapped in a
//! `rule!` marker with the rule's id.
//!
//! Rules this crate keeps: no `std`, no `unsafe`, no I/O; it depends on
//! `wire`, `rule`, `flow` and `raft` only; no hashed containers, no floats,
//! and no `usize` or `isize` in any file: a slice position comes from
//! `wire`'s number bridge, so the kernel names no machine-sized type. No
//! file names the simulator, a clock, a random source, a build-time setting
//! or a file read while building, and no `#[path]` or `cfg` on the target
//! picks its code: the kernel reads only its inputs, so that a seed replays
//! it byte for byte, native and as WASM. A scan cannot see a `usize` the
//! compiler infers, so this is likely, not certain (DESIGN.md, risk 10).
//! `tests/rules.rs` reads the source and fails if a rule is broken.

#![no_std]

extern crate alloc;

/// A version of epoch 0 at sequence `seq`: the in-crate tests' shorthand.
#[cfg(test)]
fn v(seq: u64) -> wire::Version {
    wire::Version::new(0, seq).unwrap()
}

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

mod announce;
mod apply;
mod batch;
pub mod big;
mod calls;
mod check;
mod checks;
pub mod chunks;
mod consensus;
mod drops;
pub mod effect;
mod end;
mod end_value;
mod expiry;
mod fences;
mod fold;
pub mod found;
mod fresh;
pub mod full;
mod give;
pub mod group;
mod grow;
mod handoff;
pub mod heal;
pub mod home;
pub mod hub;
mod hush;
pub mod index;
pub mod input;
pub mod judge;
mod lapse;
mod lead;
pub mod line;
mod link;
mod live;
mod lost;
mod machines;
pub mod members;
pub mod node;
pub mod opens;
mod overlay;
pub mod place;
pub mod quiet;
mod reckon;
pub mod recover;
mod relay;
pub mod repair;
mod resource;
mod retell;
mod rooms;
mod route;
mod rowless;
mod run_stream;
pub mod saves;
mod seq;
mod sessions;
mod shape;
mod side;
pub mod snap;
mod space;
mod step;
pub mod stop;
mod streams;
mod tail;
#[cfg(feature = "tally")]
pub mod tally;
pub mod tape;
mod ties;
mod time;
pub mod version;
pub mod view;
mod warm;
pub mod watch;
mod whole;
mod window;

pub use big::Big;
pub use check::Stamp;
pub use chunks::{Chunks, Share};
#[cfg(feature = "tally")]
pub use consensus::Done;
pub use consensus::{grant::grant_line, Back, Config, CopyView, Dials, Restore, Row, RowBody};
#[cfg(feature = "tally")]
pub use effect::Judged;
pub use effect::{Again, Answer, CallEnd, CallUp, Effects, Notice, Reply, Retold, Span, Verdict};
/// The live link's server half, which Node owns (server/DESIGN.md 2.11):
/// its dials, causes and views, for Node's callers.
pub use flow;
pub use found::{name_hash, Known};
pub use group::Group;
pub use index::Index;
pub use input::{Ask, CallAsk, Entry, GroupOpts, Held, Input, NoneHeld};
pub use line::LineCall;
pub use link::{Asks, BAD_SHAPE, DIRECTORY, ENDED, VERSION, WRONG_PROJECT};
pub use live::{Feed, FlowFault};
pub use node::{HandTo, LogRead, Node, NodeIn, NodeOpts, NodeOut, Threads};
pub use place::{KeyWords, Place};
pub use retell::RETELL_LINK;
pub use route::{COMING_MS, EARLY_MS};
#[cfg(feature = "tally")]
pub use tally::Tally;
pub use tape::Tape;
pub use view::{EndItem, NumberedVisit, PassVisit, RowVisit, TableItem};

/// True when the kernel is built with its `switch` feature: a test build in
/// which one rule marker can be switched off. A build that ships has it
/// false.
pub const SWITCHED: bool = cfg!(feature = "switch");

/// True when the kernel is built with its `tally` feature: the counters
/// the simulator's runs read. A build that ships, and the bench
/// against best (DESIGN 5.5, CP6), has it false.
pub const TALLIED: bool = cfg!(feature = "tally");
