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
//!   snapshot room, which falls when that group shrinks or closes: at
//!   once by 64 KiB or more, at the next post by less.
//! - A group made while low starts low.
//! - Its pings say full while short or low, and stop once it has room;
//!   a follower's appended rows count as a leader's do.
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
        self.told(free, written, threads, 0);
    }

    /// The same, the disk's snapshot room `room`.
    fn told(&mut self, free: u64, written: u64, threads: u32, room: u64) {
        self.step(NodeIn::Free { free, written, reserve: RESERVE, threads, room });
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

/// A post on a disk of two threads, then a value of 240 KiB applied,
/// which raises the snapshot room by about 256 KiB: the share is reckoned
/// again at the new threshold, a half of the room's rise above the old
/// share, so the next write is taken. Held at the post's threshold, the
/// share would stay where it was, under the new short line.
#[test]
fn n_space_the_share_is_reckoned_again_when_the_threshold_moves() {
    let mut t = leader();
    t.post(AMPLE, 0, 2);
    assert_eq!(t.send(1, &[big(0, 1, 240 << 10)]), []);
    // The row is handed and the post holds it; the value is not applied yet.
    let wrote = t.wrote();
    t.post(LINE - SMALL + 2 * SMALL + 384 * KIB, wrote, 2);
    assert_eq!(codes(&t.commits(0)), [done(0)]);
    assert_eq!(t.send(1, &[w(1, 0, 2).plain()]), [], "the share held at the post's threshold");
    t.done();
}

/// `io` posts a thread again once its share may have drifted 64 KiB from
/// its share of the disk: by the whole fall of free space less its rows,
/// or by a 1/T part of the fall less its rows.
#[test]
fn n_space_a_post_goes_when_the_share_may_have_drifted() {
    use kernel::full::{drifted, DRIFT};
    let was = 1 << 30;
    // Alone on one thread, the disk falls by its rows: never.
    assert!(!drifted(was, was - 10 * DRIFT, 10 * DRIFT, 1));
    // Alone on two: its share falls by half its rows.
    assert!(!drifted(was, was - DRIFT, DRIFT, 2));
    assert!(drifted(was, was - 2 * DRIFT, 2 * DRIFT, 2));
    // Others wrote and it did not: at or below the threshold its share is
    // the whole disk, so a fall of 64 KiB may move it that far.
    assert!(!drifted(was, was - DRIFT + 1, 0, 2));
    assert!(drifted(was, was - DRIFT, 0, 2));
    // Space freed: its share rises, and its rows add to the drift.
    assert!(!drifted(was, was + DRIFT / 2, 0, 1));
    assert!(drifted(was, was + DRIFT / 4, 7 * DRIFT / 8, 4));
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

/// The largest group's row removed while short, on a post 4 KiB short of
/// room again with that row: a fall of 8 KiB, under the 64 KiB step,
/// keeps the bound, so the next write is refused until a post finds the
/// largest again; a fall of 240 KiB finds it at once. Red where every
/// fall walks every group: the 8 KiB fall takes the write with no post.
#[test]
fn n_space_a_fall_under_64_kib_keeps_the_bound_until_a_post() {
    for (value, kept) in [(8 << 10, true), (240 << 10, false)] {
        let mut t = leader();
        t.post(AMPLE, 0, 1);
        assert_eq!(t.send(1, &[big(0, 1, value)]), []);
        assert_eq!(codes(&t.commits(0)), [done(0)]);
        let wrote = t.wrote();
        t.post(0, wrote, 1);
        let free = LINE + BAND + 4 * KIB;
        t.post(free, 0, 1);
        assert_eq!(codes(&t.send(1, &[w(1, 0, 2).plain()])), [refused(1)]);
        assert_eq!(t.send(1, &[W { remove: true, ..w(2, 0, 2).plain() }]), []);
        assert_eq!(codes(&t.commits(0)), [done(2)]);
        let next = w(3, 0, 3).plain();
        if kept {
            assert_eq!(codes(&t.send(1, core::slice::from_ref(&next))), [refused(3)], "the bound stays");
            let wrote = t.wrote();
            t.post(free, wrote, 1);
        }
        assert_eq!(t.send(1, &[next]), [], "a fall of {value} bytes");
        t.done();
    }
}

/// A post that leaves this thread's group 512 KiB past its own short
/// line, on a disk whose largest snapshot room is 4 MiB: the disk's room
/// is kept, so the write is refused (`journal.15`); the same post naming
/// no room takes it. Red where the threshold holds the thread's own room
/// alone: a thread with small groups takes the largest cut's room.
#[test]
fn n_space_a_thread_s_threshold_holds_the_disk_s_largest_snapshot_room() {
    let mut t = leader();
    t.told(LINE + 512 * KIB, 0, 1, 4 << 20);
    assert_eq!(codes(&t.send(1, &[w(0, 0, 1).plain()])), [refused(0)]);
    t.told(LINE + BAND + 512 * KIB, 0, 1, 0);
    assert_eq!(t.send(1, &[w(0, 0, 1).plain()]), []);
    assert_eq!(codes(&t.commits(0)), [done(0)]);
    t.done();
}

/// A Node that holds no group, as the front: its own snapshot room is 0,
/// and its pings say full by the disk's (HEAL 2.11, "Levels"). Red where
/// the post's room is not read: the front says room with the disk short.
#[test]
fn n_space_a_node_with_no_group_says_full_by_the_disk_s_snapshot_room() {
    let mut t = T::new();
    let free = RESERVE + SMALL + 512 * KIB;
    t.told(free, 0, 1, 0);
    t.member(41, OTHER);
    assert_eq!(pings_full(&t, 41), [false]);
    t.told(free, 0, 1, 1 << 20);
    t.member(42, PEER);
    assert_eq!(pings_full(&t, 42), [true]);
    t.done();
}

/// What `io` hears of a thread's snapshot room: its largest group's,
/// rounded up to a whole 64 KiB, so a change goes once each 64 KiB.
#[test]
fn n_space_io_hears_the_snapshot_room_rounded_up_to_64_kib() {
    let mut t = T::new();
    assert_eq!(t.node.snapshot_room(), 0, "no group");
    assert_eq!(t.open(NAME), 1);
    assert_eq!(t.node.snapshot_room(), 64 * KIB, "an empty group's room is whole");
    t.gain(0, 1);
    t.client(1);
    t.post(AMPLE, 0, 1);
    assert_eq!(t.send(1, &[big(0, 1, 8 << 10)]), []);
    assert_eq!(codes(&t.commits(0)), [done(0)]);
    assert_eq!(t.node.snapshot_room(), 128 * KIB, "8 KiB and its twentieth, rounded up");
    t.done();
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

/// A post a byte under the short line leaves the thread short, not low:
/// its ping says full, as it does once low; a post with room says room.
/// Red where pings say full only while low: the short post's says room.
#[test]
fn n_space_its_pings_say_full_while_short() {
    let mut t = T::cluster();
    t.post(LINE - 1, 0, 1);
    t.member(41, OTHER);
    assert_eq!(pings_full(&t, 41), [true], "short");
    t.post(0, 0, 1);
    t.member(42, PEER);
    assert_eq!(pings_full(&t, 42), [true], "low");
    t.step(NodeIn::LinkDown { link: 41 });
    t.post(AMPLE, 0, 1);
    t.member(43, OTHER);
    assert_eq!(pings_full(&t, 43), [false], "room");
    t.done();
}

/// A follower's rows, the entries its leader appends, count against its
/// share as a leader's do: a 12 KiB batch appended on a post 10 KiB past
/// the short line takes the thread short, so its pings say full. Red
/// where a member frame's rows are not spent: it says room.
#[test]
fn n_space_a_follower_s_appended_rows_count_against_its_share() {
    let mut lead = leader();
    lead.post(AMPLE, 0, 1);
    assert_eq!(lead.send(1, &[big(0, 1, 12 << 10)]), []);
    let batch = lead.proposed().remove(0).1;
    let mut t = T::cluster();
    t.peer_leads(0);
    let wrote = t.wrote();
    t.post(LINE + 10 * KIB, wrote, 1);
    t.member(41, OTHER);
    assert_eq!(pings_full(&t, 41), [false], "room before the append");
    t.feed(T::key(0), 1, &[&[], &batch], false);
    assert!(t.handed > 12 * KIB, "{}", t.handed);
    t.step(NodeIn::LinkDown { link: 41 });
    t.member(42, OTHER);
    assert_eq!(pings_full(&t, 42), [true], "short once the batch is handed");
    t.done();
}

#[test]
fn n_space_a_post_is_on_the_tape_as_kind_26() {
    let mut t = T::cluster();
    t.post(5 << 20, 9, 3);
    let read = tape::read(&t.tape.buf).unwrap();
    let posts: Vec<_> = read.iter().filter(|e| matches!(e, tape::Event::Free { .. })).collect();
    assert_eq!(posts, [tape::Event::Free { free: 5 << 20, written: 9, reserve: RESERVE, threads: 3, room: 0 }]);
    t.done();
}
