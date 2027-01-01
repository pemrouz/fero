//! N-held: a picture built across steps (client/DESIGN.md 2.10, "A picture
//! across steps"; server/DESIGN.md 2.11, "Pictures").

use super::subs::{self, end_msg, sub_msg, whole};
use super::*;
use wire::change::put_steps;

/// A step's walks of pictures visit at most this many places and write at
/// most this many bytes of rows, and the row or piece that reaches it (the
/// client page's 2.10, "A picture across steps").
const WALK_PLACES: u32 = 4096;

const WALK_BYTES: u64 = 64 << 10;

/// Rows by key: each one's version's sequence and value's bytes.
type Rows = alloc::collections::BTreeMap<Vec<u8>, (u64, Vec<u8>)>;

/// What a watcher made of its link's frames: the picture's rows and
/// place, then the rows with each `DELTA` after it folded in; each
/// `DELTA` record's slot and sequence, in order; the `END`s; and each
/// step's picture rows and their bytes.
#[derive(Default)]
struct Watcher {
    rows: Rows,
    place: Option<Vec<(u16, u64)>>,
    state: Rows,
    seqs: Vec<(u16, u64)>,
    ends: Vec<u8>,
    steps: Vec<(u64, u64)>,
}

impl Watcher {
    /// Whether the picture's last part came.
    fn done(&self) -> bool {
        self.place.is_some()
    }

    /// One frame, read strictly as a client reads it; a picture's rows
    /// here are whole, and a `DELTA` comes only after the last part.
    fn read(&mut self, f: &[u8], step: &mut (u64, u64)) {
        let mut keys = Keys::new();
        let read = frame::read(f, frame::CAP).unwrap();
        for m in read.messages() {
            match m.verb {
                SNAP => {
                    assert!(!self.done(), "a part after the last");
                    let s = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                    assert!(s.piece.is_none() && !s.cut, "no row is cut here");
                    for r in s.rows {
                        let key = r.key.bytes().to_vec();
                        step.0 += 1;
                        step.1 += u64::try_from(key.len() + r.value.len()).unwrap() + 2;
                        self.rows.insert(key, (r.version.seq(), r.value.to_vec()));
                    }
                    if let Some(place) = s.place {
                        self.place = Some(place.map(|(slot, v)| (slot, v.seq())).collect());
                        self.state = self.rows.clone();
                    }
                }
                DELTA => {
                    assert!(self.done(), "a DELTA before the picture's last part");
                    let d = wire::flow::delta(m.flags, m.body, &mut keys).unwrap();
                    for run in d.runs {
                        for rec in run.records() {
                            let wire::record::Body::Change { change, .. } = rec.body else { continue };
                            self.seqs.push((change.slot(4095), rec.seq));
                            assert_eq!(change.path().left(), 0, "whole-row sets alone here");
                            let key = change.rows().bytes().to_vec();
                            match change.value() {
                                Some(v) => self.state.insert(key, (rec.seq, v.to_vec())),
                                None => self.state.remove(&key),
                            };
                        }
                    }
                }
                END => self.ends.push(wire::flow::end(m.flags, m.body).unwrap().code),
                v => panic!("verb {v:#x} on a watched link"),
            }
        }
    }
}

/// Row names `r<k>` for `k` in `range`.
fn names(range: core::ops::Range<u64>) -> Vec<&'static str> {
    range.map(|k| &*Box::leak(format!("r{k}").into_boxed_str())).collect()
}

impl T {
    /// Group 0's rows as they stand.
    fn rows0(&self) -> Rows {
        let (g, c) = self.node.group(1, 0).unwrap();
        let mut rows = Rows::new();
        g.rows(c, &mut |key, v, value| {
            rows.insert(key.to_vec(), (v.seq(), value.to_vec()));
        });
        rows
    }

    /// A whole-row set of each of `rows` of partition `p` in group 0, a
    /// value of `pad` bytes, in frames of 500 on client link `link`, each
    /// committed and applied; `n`, the stream's last number, counts them.
    fn fill(&mut self, link: u32, p: &str, rows: &[&'static str], pad: usize, n: &mut u64) {
        for chunk in rows.chunks(500) {
            let asks: Vec<W> = chunk
                .iter()
                .map(|&row| {
                    *n += 1;
                    W { part: p.into(), row, bytes: true, pad, ..w(*n, 0, *n).plain() }
                })
                .collect();
            self.send(link, &asks);
            self.ack(T::key(0));
        }
    }

    /// One frame of a whole-row set of each of `rows` of partition `p` in
    /// group 0, a value of `pad` bytes, on client link `link`, committed
    /// and applied as one batch: the links its apply closed.
    fn fill_once(&mut self, link: u32, p: &str, rows: &[&'static str], pad: usize, n: &mut u64) -> Vec<(u32, u8)> {
        let asks: Vec<W> = rows
            .iter()
            .map(|&row| {
                *n += 1;
                W { part: p.into(), row, bytes: true, pad, ..w(*n, 0, *n).plain() }
            })
            .collect();
        self.send(link, &asks);
        self.ack_closing(T::key(0))
    }

    /// Link `link` a client's, its frames kept, and its whole resource's
    /// `SUB` of group 0 sent on it.
    fn watch(&mut self, link: u32) {
        self.watch_at(link, &whole(1, 0));
    }

    /// As `watch`, of what `sub` names.
    fn watch_at(&mut self, link: u32, sub: &[u8]) {
        self.client(link);
        self.watched = Some((link, Vec::new()));
        assert_eq!(self.frame(link, &framed(sub, 1)), []);
    }

    /// Rounds until the watched link's picture has gone and nothing more
    /// comes: each round reads the frames the link was handed, calls
    /// `mid`, then the network takes those frames (`Sent`, a step). It
    /// gives the rounds.
    fn drive(&mut self, w: &mut Watcher, mid: &mut dyn FnMut(&mut T, u64)) -> u64 {
        let link = self.watched.as_ref().unwrap().0;
        for round in 1..=10_000 {
            let frames = core::mem::take(&mut self.watched.as_mut().unwrap().1);
            let mut step = (0, 0);
            for f in &frames {
                w.read(f, &mut step);
            }
            w.steps.push(step);
            if (w.done() || !w.ends.is_empty()) && frames.is_empty() && round > 8 {
                return round;
            }
            mid(self, round);
            let count = frames.iter().map(|f| u64::try_from(f.len()).unwrap()).sum();
            self.step(NodeIn::Sent { link, count });
        }
        panic!("the picture never went");
    }
}

/// A whole resource's picture larger than its link's queue cap is served
/// whole across steps: no `END`, the queue never past its cap, and the
/// rows the group's.
#[test]
fn n_held_a_picture_past_the_queue_cap_is_served_whole() {
    let cap = 16 << 10;
    let mut t = T::dialed(Dials { queue_cap: cap, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    let mut w = Watcher::default();
    t.drive(&mut w, &mut |_, _| {});
    assert_eq!(w.ends, [], "no END");
    assert!(w.done(), "the last part came");
    assert!(w.steps.iter().filter(|s| s.0 > 0).count() > 2, "the picture went across steps: {:?}", w.steps);
    assert_eq!(w.state, t.rows0(), "the picture holds the group's rows");
    let c = t.node.flow().counts();
    assert!(c.peak <= cap, "peak {} past the cap {cap}", c.peak);
    assert_eq!(c.waited, 1, "one picture waited for room");
    t.done();
}

/// Writes that land while a picture is part sent, a leader change among
/// them, reach the subscriber once each: none in the picture, which holds
/// the rows as they stood at its start, each as a `DELTA` record after
/// its last part, and the rows the client folds are the group's.
#[test]
fn n_held_writes_while_a_picture_is_part_sent_reach_it_once() {
    let mut t = T::dialed(Dials { queue_cap: 12 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    let start = t.rows0();
    t.watch(4);
    let mut w = Watcher::default();
    let mut after = 0;
    t.drive(&mut w, &mut |t, round| {
        let rows = match round {
            2 => names(0..10),
            3 => names(290..300),
            4 => {
                t.lose(0);
                t.gain(0, 3);
                names(140..150)
            }
            5 => names(295..305),
            _ => return,
        };
        assert!(t.node.pictures().0 == 1, "round {round}: the picture is part sent");
        after += rows.len();
        t.fill(3, &p, &rows, 50 + usize::try_from(round).unwrap(), &mut n);
    });
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.rows, start, "the picture holds the rows as they stood at its start");
    let place = w.place.clone().unwrap();
    let at = place.iter().find(|s| s.0 == slot(&p)).unwrap().1;
    assert!(w.seqs.iter().all(|&(s, q)| s == slot(&p) && q > at), "no DELTA record is in the picture");
    let mut seqs = w.seqs.clone();
    seqs.dedup();
    assert_eq!((seqs.len(), w.seqs.len()), (after, after), "each write once");
    assert_eq!(w.state, t.rows0(), "the client's rows are the group's");
    assert_eq!(t.node.pictures(), (0, 0), "the hold and its copies went");
    t.done();
}

/// A room's picture walks the room's rows alone (spec/GROUPED.md part 3).
/// Part sent, it saves a row of its own before a write changes it, and
/// none of another room's, and holds its rows as they stood at its start;
/// one made since comes as a `DELTA` after it.
#[test]
fn n_held_a_room_s_picture_is_of_its_own_rows() {
    let mut t = T::dialed(Dials { queue_cap: 12 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, q) = subs::parts0();
    // A stream's numbers are a slot's, so each room counts its own.
    let (mut n, mut m) = (0, 0);
    for k in 0..6 {
        t.fill(3, &p, &names(50 * k..50 * (k + 1)), 100, &mut n);
        t.fill(3, &q, &names(50 * k..50 * (k + 1)), 100, &mut m);
    }
    let of = |p: &str, mut rows: Rows| {
        let room = [&[2, 1, 1], p.as_bytes()].concat();
        rows.retain(|key, _| key.starts_with(&room));
        rows
    };
    let start = of(&p, t.rows0());
    assert_eq!(start.len(), 300);
    t.watch_at(4, &sub_msg(1, id(), wire::flow::PARTITION, wire::flow::STATE, 0, &[], Some(&p)));
    let mut w = Watcher::default();
    t.drive(&mut w, &mut |t, round| match round {
        2 => {
            t.fill(3, &q, &names(0..300), 60, &mut m);
            assert_eq!(t.node.pictures(), (1, 0), "no row of another room is saved");
        }
        3 => {
            t.fill(3, &p, &names(290..310), 70, &mut n);
            assert_eq!(t.node.pictures(), (1, 10), "the room's rows not yet walked are");
        }
        _ => {}
    });
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.rows, start, "the picture holds the room's rows as they stood at its start");
    assert_eq!(w.state, of(&p, t.rows0()), "the client's rows are the room's");
    assert_eq!(t.node.pictures(), (0, 0), "the hold and its copies went");
    t.done();
}

/// A link closed while its picture is part sent lets its hold go, and a
/// later picture on a new link is whole; a resource closed while its
/// picture is part sent lets its hold go too.
#[test]
fn n_held_a_link_or_a_resource_closed_mid_picture_lets_its_hold_go() {
    let mut t = T::dialed(Dials { queue_cap: 16 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    t.fill(3, &p, &names(290..300), 60, &mut n);
    assert!(t.node.pictures().1 > 0, "rows not yet walked were saved");
    t.step(NodeIn::LinkDown { link: 4 });
    assert_eq!(t.node.pictures(), (0, 0), "the hold went with its link");
    t.fill(3, &p, &names(0..10), 70, &mut n);
    t.watch(5);
    let mut w = Watcher::default();
    t.drive(&mut w, &mut |_, _| {});
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.state, t.rows0(), "a new link's picture is whole");
    t.client(6);
    t.frame(6, &framed(&whole(1, 0), 1));
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.node.pictures(), (0, 0), "the hold went with its resource");
    t.done();
}

/// No step's walk passes the bound: at most 4,096 places and 64 KiB of
/// rows a step, and the row that reaches it, with the queue's cap far
/// off: on a picture of large rows, on one of many small ones, and on one
/// of places whose rows were removed, which the walk visits and writes
/// nothing of. A step frames the parts its walk wrote and the part the
/// step before left open.
#[test]
fn n_held_no_step_s_walk_passes_the_bound() {
    let part_cap = 2 << 10;
    let one = part_cap + 1100;
    for (rows, pad, removed) in [(200, 1000, 0), (6000, 1, 0), (6000, 1, 5700)] {
        let mut t = T::dialed(Dials { part_cap, ..DIALS });
        t.gain(0, 1);
        t.client(3);
        let (p, mut n) = (part(0), 0);
        t.fill(3, &p, &names(0..rows), pad, &mut n);
        for chunk in names(0..removed).chunks(500) {
            let asks: Vec<W> = chunk
                .iter()
                .map(|&row| {
                    n += 1;
                    W { part: p.clone(), row, remove: true, ..w(n, 0, n).plain() }
                })
                .collect();
            t.send(3, &asks);
            t.ack(T::key(0));
        }
        t.watch(4);
        let mut walks = Vec::new();
        let mut w = Watcher::default();
        t.drive(&mut w, &mut |t, _| walks.push(t.node.walked()));
        walks.push(t.node.walked());
        assert_eq!(w.ends, [], "no END");
        assert_eq!(w.state, t.rows0(), "the picture is whole");
        assert_eq!(u64::try_from(w.rows.len()).unwrap(), rows - removed);
        for &(places, bytes) in &w.steps {
            assert!(places <= u64::from(WALK_PLACES) + one / 10, "{places} rows in a step: {:?}", w.steps);
            assert!(bytes <= WALK_BYTES + 2 * one, "{bytes} bytes of rows in a step: {:?}", w.steps);
        }
        for &(places, bytes) in &walks {
            assert!(places <= WALK_PLACES && bytes <= WALK_BYTES + 1100, "a walk of {places} places, {bytes} bytes");
        }
        assert!(walks.iter().filter(|w| w.0 > 0).count() > 1, "the walk went across steps: {walks:?}");
        t.done();
    }
}

/// A write at the held place itself, while a picture is walked across
/// steps, reaches the subscriber once: one batch writes every row again
/// while the walk is in the middle, so the row at the place the walk holds
/// is among them. Its copy is saved before the apply, so the picture holds
/// the row as it stood at the start and the write comes once, as a `DELTA`
/// after the last part. The copies go as the walk passes their places: at
/// each round, the rows saved are at most the rows the subscriber has not
/// yet had.
#[test]
fn n_held_a_write_at_the_held_place_reaches_it_once() {
    let mut t = T::dialed(Dials { part_cap: 2 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n, rows) = (part(0), 0, 6000);
    t.fill(3, &p, &names(0..rows), 100, &mut n);
    let start = t.rows0();
    t.watch(4);
    let mut w = Watcher::default();
    let mut saved = Vec::new();
    t.drive(&mut w, &mut |t, round| {
        if round == 2 {
            assert_eq!(t.node.pictures().0, 1, "the picture walks across steps");
            assert_eq!(t.fill_once(3, &p, &names(0..rows), 52, &mut n), [], "no link closes");
        }
        if t.node.pictures().0 == 1 {
            saved.push((round, t.node.pictures().1));
        }
    });
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.rows, start, "the picture holds the rows as they stood at its start");
    let place = w.place.clone().unwrap();
    let at = place.iter().find(|s| s.0 == slot(&p)).unwrap().1;
    assert!(w.seqs.iter().all(|&(s, q)| s == slot(&p) && q > at), "no DELTA record is in the picture");
    let mut seqs = w.seqs.clone();
    seqs.dedup();
    let all = usize::try_from(rows).unwrap();
    assert_eq!((seqs.len(), w.seqs.len()), (all, all), "each write once");
    assert_eq!(w.state, t.rows0(), "the client's rows are the group's");
    assert!(
        saved.iter().find(|s| s.0 == 2).is_some_and(|s| s.1 > 0),
        "the writes saved the rows not yet walked: {saved:?}"
    );
    let mut had = 0;
    for (round, step) in (1..).zip(&w.steps) {
        had += step.0;
        for &(r, s) in saved.iter().filter(|s| s.0 == round) {
            assert!(u64::from(s) <= rows - had, "round {r}: {s} rows saved, {had} of {rows} had: {saved:?}");
        }
    }
    assert!(saved.iter().filter(|s| s.0 > 2).count() > 1, "the walk went on after the writes: {saved:?}");
    assert_eq!(t.node.pictures(), (0, 0), "the hold and its copies went");
    t.done();
}

/// A row made since a picture's start has a place at or past the places
/// given then: the walk never reads it, so no copy of it is saved when it
/// is written again. Its writes reach the subscriber once each, as
/// `DELTA`s after the last part.
#[test]
fn n_held_rows_made_since_the_start_are_not_copied() {
    let mut t = T::dialed(Dials { queue_cap: 12 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    let start = t.rows0();
    t.watch(4);
    let mut w = Watcher::default();
    t.drive(&mut w, &mut |t, round| {
        if round == 2 || round == 3 {
            assert_eq!(t.node.pictures().0, 1, "round {round}: the picture is part sent");
            t.fill(3, &p, &names(300..320), 50 + usize::try_from(round).unwrap(), &mut n);
            assert_eq!(t.node.pictures(), (1, 0), "round {round}: no row made since the start is saved");
        }
    });
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.rows, start, "the picture holds the rows as they stood at its start");
    let mut seqs = w.seqs.clone();
    seqs.dedup();
    assert_eq!((seqs.len(), w.seqs.len()), (40, 40), "each write once");
    assert_eq!(w.state, t.rows0(), "the client's rows are the group's");
    t.done();
}

/// A hold `flow` no longer waits for goes at the step's end even when the
/// step's bound is spent: one frame ends a picture part sent and starts a
/// new one, whose walk at once spends the bound; the ended picture's hold
/// and its copies go in that step.
#[test]
fn n_held_an_ended_picture_s_hold_goes_though_the_bound_is_spent() {
    let mut t = T::dialed(DIALS);
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..600), 1000, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture walks across steps");
    t.fill(3, &p, &names(550..600), 900, &mut n);
    assert!(t.node.pictures().1 > 0, "rows not yet walked were saved");
    let mut m = end_msg(1);
    m.extend(whole(2, 0));
    assert_eq!(t.frame(4, &framed(&m, 1)), []);
    assert!(t.node.walked().1 >= WALK_BYTES, "the new picture's walk spent the bound: {:?}", t.node.walked());
    assert_eq!(t.node.pictures(), (1, 0), "the ended picture's hold and its copies went");
    t.done();
}

/// `batch-checksum.1`: an entry Node reads to save a held picture's
/// copies is checked once. A leader applies its own entries from its tail
/// rows, so `flow` checks each one itself; while a picture is held, Node
/// checks it first and gives its mark to the apply and to `flow`, which
/// then checks none.
#[test]
fn n_held_an_entry_read_for_copies_is_checked_once() {
    let mut t = T::dialed(Dials { queue_cap: 12 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    let reads = t.node.flow().counts().reads;
    t.fill(3, &p, &names(0..300), 100, &mut n);
    let before = t.node.flow().counts().reads;
    assert!(before > reads, "flow checks a leader's entries itself while no picture is held");
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    t.fill(3, &p, &names(290..300), 60, &mut n);
    assert_eq!(t.node.pictures().0, 1, "the picture waits still");
    assert_eq!(t.node.flow().counts().reads, before, "flow checked none of the entries the copies read");
    t.done();
}

/// Held pictures take turns at the step's bound: a step's walks start
/// after the picture walked last, so two pictures each far larger than
/// the bound, on links with room, both go on, neither waiting for the
/// other's end.
#[test]
fn n_held_pictures_take_turns_at_the_bound() {
    let mut t = T::dialed(Dials { part_cap: 2 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..600), 1000, &mut n);
    for link in [4, 5] {
        t.client(link);
        assert_eq!(t.frame(link, &framed(&whole(1, 0), 1)), []);
    }
    assert_eq!(t.node.pictures().0, 2, "both pictures walk across steps");
    let snaps = |t: &T, link: u32| {
        t.out
            .frames
            .iter()
            .filter(|(l, _)| *l == link)
            .any(|(_, f)| frame::read(f, frame::CAP).unwrap().messages().any(|m| m.verb == SNAP))
    };
    let mut turns = Vec::new();
    for ms in 1..=4 {
        t.step(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
        turns.push((snaps(&t, 4), snaps(&t, 5)));
    }
    let (four, five) = (turns.iter().filter(|s| s.0).count(), turns.iter().filter(|s| s.1).count());
    assert!(four >= 2 && five >= 2, "each picture went on in two of four steps: {turns:?}");
    assert_eq!(t.node.pictures().0, 2, "both still walk");
    t.done();
}

/// The copies' bound (the client page's 2.10, "A picture across steps",
/// pick 2): a hold's copies count in its link's held bytes against the
/// queue cap. A storm of writes under a picture whose link the network
/// never takes from ends that link `backpressure`, as any slow link, and
/// the hold and its copies go with it.
#[test]
fn n_held_a_write_storm_on_a_stalled_link_ends_backpressure() {
    let cap = 16 << 10;
    let mut t = T::dialed(Dials { queue_cap: cap, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    let four = LinkId { no: 4, local: false };
    let before = t.node.flow().waiting(four);
    t.fill(3, &p, &names(290..300), 60, &mut n);
    assert_eq!(t.node.pictures(), (1, 10), "ten rows not yet walked are saved");
    let held = t.node.flow().waiting(four);
    assert!(held >= before + 10 * 128, "the copies count in the link's held bytes: {before} then {held}");
    let closed = t.fill_once(3, &p, &names(0..300), 70, &mut n);
    assert_eq!(closed, [(4, code::BACKPRESSURE)], "the copies took the link past its cap");
    let mut w = Watcher::default();
    for f in &core::mem::take(&mut t.watched.as_mut().unwrap().1) {
        w.read(f, &mut (0, 0));
    }
    assert_eq!(w.ends, [code::BACKPRESSURE], "the link ends backpressure");
    assert!(!w.done(), "the picture never finished");
    assert_eq!(t.node.pictures(), (0, 0), "the hold and its copies went");
    assert_eq!(t.node.flow().waiting(four), 0, "the link is gone");
    let peak = t.node.flow().counts().peak;
    assert!(peak <= cap, "peak {peak} past the cap {cap}");
    t.done();
}

/// A walk stopped at the step's bound asks for a step at once (the client
/// page's 2.10, "A picture across steps", pick 7): `walk_owed` holds after
/// each step whose walk reached the bound while a picture is still held,
/// and the shell then steps a `Tick`. Here nothing else comes: the network
/// takes no byte, so each step is a `Tick`, and the picture, under the
/// queue cap, is whole once the view lets go. A picture that waits for room
/// asks for no step.
#[test]
fn n_held_a_walk_stopped_at_the_bound_asks_for_a_step() {
    let mut t = T::dialed(DIALS);
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..1000), 1000, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture is held");
    assert!(t.node.walk_owed(), "the walk stopped at the bound: {:?}", t.node.walked());
    let mut ticks = 0;
    while t.node.walk_owed() {
        ticks += 1;
        assert!(ticks < 100, "the walk never ended");
        t.step(NodeIn::Tick { steady_ns: ticks * 1_000_000, wall_ms: 1_700_000_000_000 + ticks });
    }
    assert!(ticks > 1, "the picture went across steps: {ticks}");
    assert_eq!(t.node.pictures().0, 0, "the walk is done");
    let mut w = Watcher::default();
    for f in &core::mem::take(&mut t.watched.as_mut().unwrap().1) {
        w.read(f, &mut (0, 0));
    }
    assert_eq!(w.ends, [], "no END");
    assert!(w.done(), "the last part came");
    assert_eq!(w.state, t.rows0(), "the picture holds the group's rows");
    t.done();

    let mut t = T::dialed(Dials { queue_cap: 16 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    assert!(!t.node.walk_owed(), "a walk that waits for room asks for no step");
    t.step(NodeIn::Tick { steady_ns: 1_000_000, wall_ms: 1_700_000_000_001 });
    assert!(!t.node.walk_owed(), "nor after a tick");
    t.done();
}

/// A picture of one row finds it by its key: a one-time read and a
/// partition's link in a resource of one level walk one place whatever the
/// group holds, a row removed is one place with nothing to write, and a
/// key never written is none.
#[test]
fn n_held_a_picture_of_one_row_walks_one_place() {
    let mut t = T::dialed_as(DIALS, &[8, 0]);
    t.gain(0, 1);
    t.client(3);
    let parts: Vec<String> = (0..).map(|k| format!("p{k}")).filter(|p| slot(p) < 2048).take(1201).collect();
    let (gone, parts) = parts.split_last().unwrap();
    let mut n = 0;
    let mut one = |p: &str, remove: bool| {
        n += 1;
        W { part: p.into(), row: "", remove, value: 7, stream: 1000 + n, ..w(n, 0, 1).plain() }
    };
    let asks: Vec<W> = parts.iter().map(|p| one(p, false)).collect();
    for chunk in asks.chunks(400) {
        t.send(3, chunk);
        t.ack(T::key(0));
    }
    let dead = &parts[700];
    t.send(3, &[one(dead, true)]);
    t.ack(T::key(0));
    t.client(4);
    let mut sub = 0;
    let mut read = |t: &mut T, p: &str| {
        let mut got = Vec::new();
        for selector in [wire::flow::ONE_READ, wire::flow::PARTITION] {
            sub += 1;
            let ask = sub_msg(sub, id(), selector, wire::flow::STATE, 0, &[], Some(p));
            t.watched = Some((4, Vec::new()));
            assert_eq!(t.frame(4, &framed(&ask, 1)), []);
            let mut keys = Keys::new();
            let mut rows = Vec::new();
            for f in t.watched.take().unwrap().1 {
                for m in frame::read(&f, frame::CAP).unwrap().messages().filter(|m| m.verb == SNAP) {
                    let s = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                    rows.extend(s.rows.map(|r| r.key.bytes().to_vec()));
                }
            }
            got.push((rows, t.node.walked().0));
        }
        assert_eq!(got[0], got[1], "a one-time read and a partition's link");
        got.swap_remove(0)
    };
    let key = |steps: &[&str]| {
        let mut b = Vec::new();
        put_steps(&mut b, &steps.iter().map(|s| Step::Text(s)).collect::<Vec<_>>());
        b
    };
    for p in [&parts[0], &parts[1199]] {
        assert_eq!(read(&mut t, p), (vec![key(&[p])], 1), "{p}");
    }
    assert_eq!(read(&mut t, dead), (vec![], 1), "a row removed");
    assert_eq!(read(&mut t, gone), (vec![], 0), "a key never written");
    t.done();
}
