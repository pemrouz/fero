//! N-space (spec/HEAL.md 2.11, "Node's and `io`'s half, as built"): the
//! free space `io` posts a kernel thread, what each step spends of it, the
//! snapshot room its groups' rows take, and what each level does at the
//! door and in the pings.
//!
//! - A post below the threshold refuses a data write `disk-full` with a
//!   wait of a second and takes a remove; a post with room again takes the
//!   next write, with no other step.
//! - A post is taken as the thread's share: the threshold, and the space
//!   above it split evenly among the disk's threads.
//! - Each row a step hands `io` counts against the share until a post
//!   holds it, and the rows' bytes the largest group holds set the
//!   snapshot room, which falls when that group shrinks or closes.
//! - A group made while low starts low.
//! - Its pings say full while short, and stop once it has room.
//! - The post is on the tape, kind 26.

use super::*;

use kernel::full::{BAND, SMALL};

const KIB: u64 = 1 << 10;

/// The reserve each post names.
const RESERVE: u64 = 64 << 20;

/// The short line of a thread whose group holds no row: the reserve, the
/// snapshot room of an empty group, and the small room.
const LINE: u64 = RESERVE + 64 * KIB + SMALL;

/// Room past every line, for any thread count a row uses.
const AMPLE: u64 = 1 << 40;

impl T {
    /// `io`'s post: `free` bytes on the disk, `written` of this thread's
    /// rows since the last post, the disk's `threads`.
    fn post(&mut self, free: u64, written: u64, threads: u32) {
        self.step(NodeIn::Free { free, written, reserve: RESERVE, threads });
    }

    /// The bytes of the rows the steps handed `io` since the last call:
    /// what `io` wrote of them by its next read.
    fn wrote(&mut self) -> u64 {
        core::mem::take(&mut self.handed)
    }
}

/// Each answer of `sent`: its ask, its code and its retry-after.
fn codes(sent: &[Sent]) -> Vec<(u64, u8, Option<u64>)> {
    sent.iter()
        .filter_map(|s| match s {
            Sent::A(a) => Some((a.ask, a.code, a.retry)),
            Sent::Q(_) => None,
        })
        .collect()
}

/// `disk-full`'s answer to `ask`, with its wait of a second.
fn refused(ask: u64) -> (u64, u8, Option<u64>) {
    (ask, code::DISK_FULL, Some(1_000))
}

fn done(ask: u64) -> (u64, u8, Option<u64>) {
    (ask, DONE, None)
}

/// A copy that leads group 0 of `NAME`, a client on link 1.
fn leader() -> T {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    t
}

/// A write of `n` bytes, ask `ask`, number `number`, with no check.
fn big(ask: u64, number: u64, n: usize) -> W {
    W { bytes: true, pad: n, ..w(ask, 0, number).plain() }
}

#[test]
fn n_space_a_post_below_the_threshold_refuses_a_set_and_takes_a_remove() {
    let mut t = leader();
    t.post(0, 0, 1);
    assert_eq!(codes(&t.send(1, &[w(0, 0, 1)])), [refused(0)]);
    assert_eq!(t.proposed(), [], "a refused write makes no record");
    // A remove is taken at any level, and answered at its commit.
    assert_eq!(t.send(1, &[W { remove: true, ..w(1, 0, 1).plain() }]), []);
    assert_eq!(t.proposed().len(), 1);
    assert_eq!(codes(&t.commits(0)), [done(1)]);
    t.done();
}

#[test]
fn n_space_a_write_is_taken_again_once_a_post_has_room() {
    let mut t = leader();
    t.post(0, 0, 1);
    assert_eq!(codes(&t.send(1, &[w(0, 0, 1).plain()])), [refused(0)]);
    t.post(AMPLE, 0, 1);
    // The same ask again, its number not used: taken, with no other step.
    assert_eq!(t.send(1, &[w(0, 0, 1).plain()]), []);
    assert_eq!(codes(&t.commits(0)), [done(0)]);
    t.done();
}

#[test]
fn n_space_a_post_is_taken_as_the_thread_s_share() {
    // 3 MiB past the threshold: room on a disk of one thread, short on a
    // disk of four, whose share is the threshold and 768 KiB.
    let free = LINE - SMALL + 3 * SMALL;
    let mut t = leader();
    t.post(free, 0, 1);
    assert_eq!(t.send(1, &[w(0, 0, 1).plain()]), []);
    assert_eq!(codes(&t.commits(0)), [done(0)]);
    t.post(free, 0, 4);
    assert_eq!(codes(&t.send(1, &[w(1, 0, 2).plain()])), [refused(1)]);
    t.done();
}

#[test]
fn n_space_rows_handed_count_until_a_post_holds_them() {
    let mut t = leader();
    let wrote = t.wrote();
    t.post(LINE + 10 * KIB, wrote, 1);
    // A write of 12 KiB: its record's row alone takes the thread short,
    // before it commits, so the next write is refused.
    assert_eq!(t.send(1, &[big(0, 1, 12 << 10)]), []);
    assert!(t.handed > 12 * KIB, "{}", t.handed);
    assert_eq!(codes(&t.send(1, &[w(1, 0, 2).plain()])), [refused(1)]);
    // A post past the band that does not hold the row: short still, by
    // what the row took.
    t.post(LINE + BAND + 6 * KIB, 0, 1);
    assert_eq!(codes(&t.send(1, &[w(1, 0, 2).plain()])), [refused(1)]);
    // The same free space, written holding every row: room.
    let wrote = t.wrote();
    t.post(LINE + BAND + 6 * KIB, wrote, 1);
    assert_eq!(t.send(1, &[w(1, 0, 2).plain()]), []);
    t.done();
}

#[test]
fn n_space_the_rows_a_group_holds_raise_the_snapshot_room() {
    let mut t = leader();
    t.post(AMPLE, 0, 1);
    // A value of 8 KiB, applied: its bytes and a twentieth of them raise
    // the snapshot room, past the 4 KiB of room the next post leaves.
    assert_eq!(t.send(1, &[big(0, 1, 8 << 10)]), []);
    assert_eq!(codes(&t.commits(0)), [done(0)]);
    let wrote = t.wrote();
    t.post(LINE + 4 * KIB, wrote, 1);
    assert_eq!(codes(&t.send(1, &[w(1, 0, 2).plain()])), [refused(1)]);
    t.done();
}

/// A row's value cut back from 8 KiB, applied, or its resource closed:
/// the snapshot room falls back, so the post that leaves 4 KiB of room
/// takes the next write.
#[test]
fn n_space_the_snapshot_room_falls_when_the_largest_group_shrinks_or_closes() {
    for close in [false, true] {
        let mut t = leader();
        t.post(AMPLE, 0, 1);
        assert_eq!(t.send(1, &[big(0, 1, 8 << 10)]), []);
        assert_eq!(codes(&t.commits(0)), [done(0)]);
        // The next write: to `totals`, the first of its stream there.
        let next = if close {
            t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
            assert_eq!(t.open("totals"), 2);
            t.elect((resource_id("shop", "totals"), 0), 1);
            W { resource: resource_id("shop", "totals"), ..w(2, 0, 1).plain() }
        } else {
            assert_eq!(t.send(1, &[w(1, 0, 2).plain()]), []);
            assert_eq!(codes(&t.commits(0)), [done(1)]);
            w(2, 0, 3).plain()
        };
        let wrote = t.wrote();
        t.post(LINE + 4 * KIB, wrote, 1);
        assert_eq!(t.send(1, &[next]), [], "closed: {close}");
        t.done();
    }
}

#[test]
fn n_space_a_group_made_while_low_starts_low() {
    let mut t = T::new();
    t.post(0, 0, 1);
    assert_eq!(t.open(NAME), 1);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(codes(&t.send(1, &[w(0, 0, 1).plain()])), [refused(0)]);
    t.done();
}

/// Whether each `PING` the last step sent on `link` says full.
fn pings_full(t: &T, link: u32) -> Vec<bool> {
    let mut out = Vec::new();
    for (_, f) in t.out.frames.iter().filter(|(l, _)| *l == link) {
        let read = frame::read(f, frame::CAP).unwrap();
        for m in read.messages().filter(|m| m.verb == PING) {
            out.push(wire::link::ping(m.flags, m.body).unwrap().full);
        }
    }
    out
}

#[test]
fn n_space_its_pings_say_full_while_short() {
    let mut t = T::cluster();
    t.post(0, 0, 1);
    t.member(41, OTHER);
    assert_eq!(pings_full(&t, 41), [true]);
    t.post(AMPLE, 0, 1);
    t.member(42, PEER);
    assert_eq!(pings_full(&t, 42), [false]);
    t.done();
}

#[test]
fn n_space_a_post_is_on_the_tape_as_kind_26() {
    let mut t = T::cluster();
    t.post(5 << 20, 9, 3);
    let read = tape::read(&t.tape.buf).unwrap();
    let posts: Vec<_> = read.iter().filter(|e| matches!(e, tape::Event::Free { .. })).collect();
    assert_eq!(posts, [tape::Event::Free { free: 5 << 20, written: 9, reserve: RESERVE, threads: 3 }]);
    t.done();
}
