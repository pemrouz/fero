//! `short` (spec/HEAL.md 5.1 and 2.11): disks that run short and free
//! again while the servers run.
//!
//! Each machine's disk has 0 to 2 spans, drawn at each reset from a stream
//! of their own ([`Disks::plan`]), so no other configuration draws or
//! hashes otherwise: each from a tick in 20 to 379 and lasting 20 to 219
//! ticks, its free space 0 or, half the time, the reserve plus 0 to 4 MiB;
//! outside every span it is 1 TiB. The world posts as `io`'s journal does
//! (`FullWorld::post_free`): at each server tick, to each kernel thread of
//! the life that has had no post, whose view of the free space moved by
//! [`MOVED`] or more, or whose count of threads changed. A thread's view is
//! its last post less its rows written since, counted as its steps hand
//! them, since the world writes a step's rows at once. Only `short`
//! posts, so every other configuration's Nodes stay at room.
//!
//! `disk-full` (`journal.15`): (1) an `ANSWER` `disk-full` on a client link
//! answers a write with a change that is not a remove (`data`), read by
//! the `frames` monitor beside the ask's other checks (`full_monitor.rs`);
//! (2) it goes only from a server whose disk was in a span within the last
//! [`AFTER`] ms of world time, so (3) once a disk has been out of its spans
//! that long its server refuses no write `disk-full`
//! (`FullWorld::disk_full`). A server that judged the write sends the
//! refusal: on the client link, or on a member link for an ask forwarded
//! to it. Every configuration reads (2), and those with no span may refuse
//! none.

use crate::full::{FullConfig, FullWorld, In};
use crate::full_machines::Changes;
use crate::full_threads::Setting;
use crate::num::{ix, len32};
use crate::rng::{mix, Rng};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use kernel::NodeIn;
use wire::ask::{Ask, AskKind, Item, Write};
use wire::change::Type;

/// Where the spans' draws come from: `mix(seed ^ SPANS)`.
const SPANS: u64 = 0x7368_6f72_745f_6469;

/// The reserve's size each post gives: the journal's segment, 64 MiB
/// (spec/HEAL.md 2.11, "The reserve's size").
pub const RESERVE: u64 = 64 << 20;

/// A disk's free space outside every span: 1 TiB.
pub const ROOMY: u64 = 1 << 40;

/// How far a thread's view may drift from the disk before it is posted
/// again: 64 KiB, as `io` posts (spec/HEAL.md 2.11, "What is posted").
pub const MOVED: u64 = 64 << 10;

/// How long after a span its server may still refuse a write `disk-full`,
/// in ms: room for a post to reach its thread and a refusal to come back
/// to the front.
pub const AFTER: u32 = 100;

/// A span of a disk run short: from tick `from` up to, not with, `to`, its
/// free space `free` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: u32,
    pub to: u32,
    pub free: u64,
}

/// A kernel thread's last post and its rows' bytes written since.
#[derive(Clone, Copy, Debug, Default)]
struct View {
    /// The free space posted and the count of threads it named.
    posted: Option<(u64, u32)>,
    wrote: u64,
}

/// A seed's disks: each machine's spans, and each kernel thread's view by
/// its server, life and thread.
#[derive(Debug, Default)]
pub struct Disks {
    spans: Vec<Vec<Span>>,
    views: BTreeMap<(u32, u32, u32), View>,
}

/// Tape 26, one post: the free space, the thread's rows written since its
/// last, the reserve's size and the threads that hold groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Post {
    free: u64,
    written: u64,
    threads: u32,
}

impl Post {
    /// The post as Node takes it.
    pub(crate) const fn input(self) -> NodeIn<'static> {
        NodeIn::Free { free: self.free, written: self.written, reserve: RESERVE, threads: self.threads }
    }
}

impl Disks {
    /// The spans of `seed` for `cfg`'s machines: none but on `short`.
    #[must_use]
    pub fn plan(cfg: &FullConfig, seed: u64) -> Disks {
        let mut d = Disks::default();
        if cfg.changes != Changes::Short {
            return d;
        }
        let mut rng = Rng::new(mix(seed ^ SPANS));
        for _ in 0..cfg.servers {
            let mut spans = Vec::new();
            for _ in 0..rng.below(3) {
                let from = 20 + rng.below(360);
                let to = from + 20 + rng.below(200);
                let free = if rng.chance(500) { RESERVE + u64::from(rng.below(4 << 20)) } else { 0 };
                spans.push(Span { from, to, free });
            }
            d.spans.push(spans);
        }
        d
    }

    /// Machine `server`'s spans.
    #[must_use]
    pub fn spans(&self, server: u32) -> &[Span] {
        self.spans.get(ix(server)).map_or(&[], Vec::as_slice)
    }

    /// The free space of machine `server`'s disk at tick `now`: its first
    /// span's there, else [`ROOMY`].
    #[must_use]
    pub fn free(&self, server: u32, now: u32) -> u64 {
        self.spans(server).iter().find(|s| s.from <= now && now < s.to).map_or(ROOMY, |s| s.free)
    }

    /// Whether machine `server`'s disk was in a span within the last
    /// [`AFTER`] ms at tick `now`.
    #[must_use]
    pub fn lately(&self, server: u32, now: u32) -> bool {
        self.spans(server).iter().any(|s| s.from <= now && now < s.to + AFTER)
    }
}

/// Whether ask `a` is a write with a change that is not a remove: data,
/// which a short disk refuses (`journal.15`), read apart from the kernel's
/// door for `disk-full` (1).
pub(crate) fn data(a: &Ask<'_>) -> bool {
    let set = |w: &Write<'_>| w.change.ty() != Type::Remove;
    match a.item {
        Some(Item::Write(w)) if a.kind == AskKind::Write => set(&w) || w.more().any(|m| m.is_ok_and(|m| set(&m))),
        _ => false,
    }
}

impl FullWorld {
    /// At a server's tick, before its marks land: each kernel thread of the
    /// life its post, when one is due. Under `one` the life's thread holds
    /// the groups; under `group` and `shared` each thread but the front.
    pub(crate) fn post_free(&mut self, server: u32) {
        if self.cfg.changes != Changes::Short {
            return;
        }
        let free = self.machines.disks.free(server, self.now);
        let s = &mut self.servers[ix(server)];
        let n = len32(&s.threads);
        let threads = if self.setting == Setting::One { 1 } else { n.saturating_sub(1).max(1) };
        for (thread, t) in (0..n).zip(&mut s.threads) {
            let v = self.machines.disks.views.entry((server, s.life, thread)).or_default();
            let drift =
                |(was, told): (u64, u32)| told != threads || free.abs_diff(was.saturating_sub(v.wrote)) >= MOVED;
            if v.posted.is_some_and(|p| !drift(p)) {
                continue;
            }
            v.posted = Some((free, threads));
            let written = core::mem::take(&mut v.wrote);
            t.queue.push_back(In::Free(Post { free, written, threads }));
        }
    }

    /// The rows a step of `thread` handed the disk, written at once: their
    /// bytes count against the thread's view until its next post.
    pub(crate) fn wrote(&mut self, server: u32, thread: u32, rows: &[kernel::Row]) {
        if self.cfg.changes != Changes::Short || rows.is_empty() {
            return;
        }
        let life = self.servers[ix(server)].life;
        let v = self.machines.disks.views.entry((server, life, thread)).or_default();
        v.wrote += rows.iter().map(kernel::Row::bytes).sum::<u64>();
    }

    /// `disk-full` (2) and (3), after a step of `server` that sent a
    /// refusal `disk-full` it judged.
    pub(crate) fn disk_full(&mut self, server: u32) {
        if core::mem::take(&mut self.monitor.disk_full) == 0 {
            return;
        }
        assert!(
            self.machines.disks.lately(server, self.now),
            "monitor: disk-full: server {server} refused a write disk-full at tick {}, its disk out of every span for {AFTER} ms or more",
            self.now
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire::frame;

    /// Whether an `ASK` whose writes are a set or a remove, by `sets`, is
    /// data, as `disk-full` (1) reads it.
    fn data_of(sets: &[bool]) -> bool {
        let head = wire::ask::AskHead {
            ask: 1,
            kind: AskKind::Write,
            resource: [7; 16],
            check: None,
            stream: 1 << 40,
            number: 1,
            floor: 1,
            copy: 0,
            call_id: 1,
            time_left: 40,
            before: 0,
            stage: 0,
            path: wire::ask::NO_PATH,
            count: crate::num::len64(sets),
        };
        let mut m = Vec::new();
        let at = wire::ask::begin_ask(&mut m, &head);
        let mut v = Vec::new();
        wire::value::put_value(&mut v, &wire::value::Value::Int(1));
        for (part, &set) in ["p0", "p1", "p2"].iter().zip(sets) {
            let row = [wire::change::Step::Text(part)];
            let (ty, value) = if set { (Type::Update, Some(&v[..])) } else { (Type::Remove, None) };
            wire::ask::put_ask_write(&mut m, ty, &row, &[], None, value, wire::ask::Guard::None);
        }
        frame::end_message(&mut m, at, 0).expect("an ASK ends");
        let body = &m[ix(frame::MESSAGE_HEAD)..];
        data(&wire::ask::ask(m[1], body, &mut wire::Keys::default()).expect("the ask reads"))
    }

    #[test]
    fn a_write_is_data_when_any_change_is_not_a_remove() {
        assert!(data_of(&[true]) && data_of(&[false, true]) && data_of(&[true, false, false]));
        assert!(!data_of(&[false]) && !data_of(&[false, false]));
    }

    #[test]
    fn each_span_is_drawn_in_its_windows_and_only_short_has_any() {
        let mut free = [0u32; 3];
        for seed in 1..=200 {
            let d = Disks::plan(&FullConfig::SHORT, seed);
            for server in 0..3 {
                let spans = d.spans(server);
                assert!(spans.len() <= 2, "seed {seed}: {spans:?}");
                for s in spans {
                    assert!((20..380).contains(&s.from) && (s.from + 20..s.from + 220).contains(&s.to), "{s:?}");
                    assert!(s.free == 0 || (RESERVE..RESERVE + (4 << 20)).contains(&s.free), "{s:?}");
                    free[usize::from(s.free > 0)] += 1;
                    assert_eq!(
                        d.free(server, s.from),
                        d.spans(server).iter().find(|t| t.from <= s.from && s.from < t.to).map_or(0, |t| t.free)
                    );
                }
                assert!(spans.iter().all(|s| s.to > 0) && d.free(server, 0) == ROOMY && d.free(server, 1_000) == ROOMY);
            }
            for name in FullConfig::ALL.iter().filter(|&&n| n != "short") {
                let cfg = FullConfig::named(name).expect("a configuration");
                assert!((0..cfg.servers).all(|k| Disks::plan(&cfg, seed).spans(k).is_empty()), "{name} has spans");
            }
        }
        // Both forms of a span are drawn.
        assert!(free[0] > 0 && free[1] > 0, "{free:?}");
    }

    /// A forged run of `cfg`: server 0, whose disk has one span from tick
    /// 50 to 80 on `short`, sends a refusal `disk-full` it judged at tick
    /// `now`.
    fn judged(cfg: FullConfig, now: u32) {
        let mut w = FullWorld::new(cfg);
        if cfg.changes == Changes::Short {
            w.machines.disks.spans = alloc::vec![alloc::vec![Span { from: 50, to: 80, free: 0 }]; 3];
        }
        (w.now, w.monitor.disk_full) = (now, 1);
        w.disk_full(0);
        assert_eq!(w.monitor.disk_full, 0, "each step's count is read once");
    }

    /// `disk-full` (2) and (3): a refusal 100 ms past its disk's span fails
    /// the seed.
    #[test]
    #[should_panic(
        expected = "monitor: disk-full: server 0 refused a write disk-full at tick 180, its disk out of every span"
    )]
    fn disk_full_fails_a_refusal_100_ms_past_its_disk_s_span() {
        judged(FullConfig::SHORT, 180);
    }

    /// The same run put right: the refusal in the span, or less than 100
    /// ms past it.
    #[test]
    fn disk_full_takes_a_refusal_in_its_disk_s_span_or_just_past_it() {
        judged(FullConfig::SHORT, 50);
        judged(FullConfig::SHORT, 179);
    }

    /// A configuration with no span refuses no write `disk-full`.
    #[test]
    #[should_panic(expected = "monitor: disk-full: server 0 refused a write disk-full at tick 60")]
    fn disk_full_fails_any_refusal_where_no_disk_runs_short() {
        judged(FullConfig::CHURN, 60);
    }

    #[test]
    fn a_disk_is_lately_short_until_100_ms_past_its_span() {
        let d = Disks { spans: alloc::vec![alloc::vec![Span { from: 50, to: 80, free: 0 }]], ..Disks::default() };
        assert!(!d.lately(0, 49) && d.lately(0, 50) && d.lately(0, 179) && !d.lately(0, 180));
        assert!(d.free(0, 79) == 0 && d.free(0, 80) == ROOMY && !d.lately(1, 60));
    }
}
