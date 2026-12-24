//! The rules the kernel crate keeps, checked by reading its source
//! (DESIGN 1.2). Each file of `walls/` holds one, and its head says every
//! ban and why:
//!
//! - `source`: what no file may name, a clock or a float among them;
//! - `copies`: a change is copied from its ask once;
//! - `hashes`: the leader's apply hashes no key and reads no record;
//! - `ways`: each way to a stream's layers counts what it hands out;
//! - `reads`: which files read a frame or an ask again;
//! - `groups`: a test makes its groups through `common::group`;
//! - `manifest`: what the crate depends on, its features and its lints.
//!
//! Each wall also reads planted bad lines, to show that it sees them.

mod walls;
