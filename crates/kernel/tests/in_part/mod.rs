//! A frame taken in part (tape kind 25; SHAPES 10.4, "A frame in part"),
//! from its thread's tape alone.

use super::*;

/// Whether `bytes` hold `part` anywhere.
pub fn has(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

/// Feeds a thread's tape to a fresh Node, each input as the tape holds it,
/// its batches from `rows` by the thread's own numbers. The replay's own
/// tape is the same bytes, so each event is, and each step's effects are:
/// a digest stands after every step ([`T::events`] leaves them out).
pub fn replays(t: &T, thread: u64, rows: &[(u64, Vec<u8>)]) {
    // `T::new` steps the first tick.
    let mut again = T::new(thread);
    let batch = |own: u64| rows.iter().find(|r| r.0 == own).map(|r| r.1.as_slice());
    for e in t.events().into_iter().skip(1) {
        let mut whole = Vec::new();
        let i = match e {
            tape::Event::Tick { steady_ns, wall_ms } => NodeIn::Tick { steady_ns, wall_ms },
            tape::Event::Fsync { durable } => NodeIn::Durable { chain: durable },
            tape::Event::LinkUp { link, hello } => NodeIn::LinkUp { link, hello },
            tape::Event::Hand(h) => NodeIn::Hand(h),
            tape::Event::Frame { link, frame } => NodeIn::Frame { link, bytes: frame },
            tape::Event::Part { link, list, of, part } => NodeIn::Taken { link, list, of, part },
            tape::Event::PartPointed { link, list, of, rows, part, .. } => {
                tape::put_back(part, rows, batch, &mut whole).unwrap();
                NodeIn::Taken { link, list, of, part: &whole }
            }
            e => panic!("no row here makes a {e:?}"),
        };
        again.node.step(i, &mut again.tape, &mut again.out);
        let got = &again.tape.buf[..];
        assert_eq!(t.tape.buf.get(..got.len()), Some(got), "the replay parts from the tape at {e:?}");
    }
    assert_eq!(again.tape.buf.len(), t.tape.buf.len(), "to the tape's end");
}

/// One client frame taken in part by two threads, two writes by each and
/// its `PING` by both, replays on each from that thread's tape alone. Then
/// a frame with a byte of the other thread's message damaged: it does not
/// read, so it is still an input, on the tape whole, and closes the link in
/// the replay as it did. Red with a replay that takes the messages in
/// another order, and with a damaged frame's own messages on the tape as a
/// good one's.
#[test]
fn a_frame_taken_in_part_by_two_threads_replays_from_each_tape() {
    let (mut a, mut b) = two();
    a.gain(ORDERS, 0);
    b.gain(ORDERS, 1);
    a.client(LINK);
    b.client(LINK);
    let (p0, p1) = (part(0), part(1));
    let mut ping = Vec::new();
    wire::link::put_ping(&mut ping, wire::link::Ping::at(5)).unwrap();
    let frame_of = |n: u64| {
        let ask = |k: u64, p: &str, row: &str| write(4 * n + k, ORDERS, &[p, row], 5 + k, n);
        framed(&[ask(0, &p1, "r"), ping.clone(), ask(1, &p0, "r"), ask(2, &p1, "s"), ask(3, &p0, "s")].concat())
    };
    for (t, thread, places, g) in [(&mut a, 1, [1u64, 2, 4], 0u16), (&mut b, 2, [0, 1, 3], 1)] {
        let mut list = Vec::new();
        tape::put_rising(&mut list, &places);
        for n in [1, 2] {
            t.step(NodeIn::Part { link: LINK, list: &list, bytes: &frame_of(n) });
            assert_eq!((t.out.closed.len(), t.proposed(ORDERS, g)), (0, 1), "its own asks alone, in one batch");
            t.commit(ORDERS, g);
        }
        assert_eq!(t.events().iter().filter(|e| matches!(e, tape::Event::Part { of: 5, .. })).count(), 2);
        replays(t, thread, &[]);
        let mut broken = frame_of(3);
        // A byte in the other thread's first ask, or in its last.
        let at = if g == 0 { 30 } else { broken.len() - 1 };
        broken[at] ^= 0xff;
        t.step(NodeIn::Part { link: LINK, list: &list, bytes: &broken });
        assert_eq!(t.out.closed, [(LINK, 5)], "closed bad-shape, though its own messages are as sent");
        assert_eq!(
            t.events().pop(),
            Some(tape::Event::Frame { link: LINK, frame: &broken }),
            "the damaged frame whole"
        );
        replays(t, thread, &[]);
    }
}

/// A frame taken in part with the link thread's parts (`Node::step_part`)
/// is walked by them, and Node reads no frame itself. Lent the good
/// frame's parts beside a frame whose checksum is broken, each thread takes
/// its own listed write and proposes its batch, which only a Node that
/// reads no frame does; the tape keeps the list, the header as it came and
/// the write, and the parts come back as they went. Stepped with no parts,
/// Node reads the broken frame itself and closes the link `bad-shape`.
#[test]
fn kind_25_with_the_link_thread_s_parts_reads_no_frame() {
    use wire::parts::{Limits, Parts};
    let limits =
        Limits { version: frame::VERSION, frame: frame::CAP, batch: 1 << 20, bound: wire::raft::MOST, again: true };
    let (mut a, mut b) = two();
    a.gain(ORDERS, 0);
    b.gain(ORDERS, 1);
    a.client(LINK);
    b.client(LINK);
    let (p0, p1) = (part(0), part(1));
    let mut m = write(1, ORDERS, &[&p1, "r"], 6, 1);
    m.extend_from_slice(&write(2, ORDERS, &[&p0, "r"], 5, 1));
    let f = framed(&m);
    let mut good = Parts::default();
    wire::parts::read(&f, Role::Client, &limits, &mut Keys::new(), &mut Vec::new(), &mut good).unwrap();
    let mut broken = f.clone();
    broken[9] ^= 0xff;
    assert!(frame::read(&broken, frame::CAP).is_err(), "the planted frame does not read");
    for (t, place, g) in [(&mut a, 1u64, 0u16), (&mut b, 0, 1)] {
        let mut list = Vec::new();
        tape::put_rising(&mut list, &[place]);
        let mut parts = good.clone();
        t.node.step_part(LINK, &list, &broken, &mut parts, &mut t.tape, &mut t.out);
        assert_eq!(parts, good, "the parts come back as they went");
        assert_eq!(t.out.closed, [], "the lent parts were walked: no frame read");
        let own = t.out.rows.iter().filter(|r| r.group.group == g);
        let batches = own.filter(|r| matches!(&r.body, RowBody::Entry { batch, .. } if !batch.is_empty())).count();
        assert_eq!(batches, 1, "one batch, of its own group");
        let parts: Vec<_> = t
            .events()
            .into_iter()
            .filter_map(|e| match e {
                tape::Event::Part { link, list, part, .. } => {
                    Some((link, tape::rising(list).collect::<Vec<u64>>(), part.to_vec()))
                }
                _ => None,
            })
            .collect();
        let mut part = Vec::new();
        assert_eq!(tape::part_of(&broken, &list, &mut part), Some(2));
        assert_eq!(parts, [(LINK, vec![place], part)], "kind 25: the list, the header as it came and the write");
        t.done();
    }
    // With no parts, Node reads the frame itself: the broken one closes
    // the link.
    let (mut c, _) = two();
    c.gain(ORDERS, 0);
    c.client(LINK);
    let mut list = Vec::new();
    tape::put_rising(&mut list, &[1]);
    c.step(NodeIn::Part { link: LINK, list: &list, bytes: &broken });
    assert_eq!(c.out.closed, [(LINK, 5)], "read by Node itself, closed bad-shape");
}

/// A frame brings a new entry, then one again whose answer was lost: Raft held that batch, so the step writes a row for
/// the new one alone. The part stays as it came, both batches in it, since a pointer names only
/// rows written (SHAPES 10.4, kind 1; spec/SHELL.md 3.3), and the tape replays. Red with a held batch passed over in
/// the list of rows.
#[test]
fn a_part_with_one_batch_raft_held_stays_as_it_came() {
    let (mut lead, _) = two();
    lead.gain(ORDERS, 0);
    lead.client(LINK);
    let batches = [1u64, 2].map(|n| {
        lead.send(LINK, &write(n, ORDERS, &[&part(0), "r"], 5, n));
        let b = lead.peers.pending(key_of(ORDERS, 0)).next().unwrap().2.clone();
        lead.commit(ORDERS, 0);
        b
    });
    let (mut t, _) = two();
    t.follows(ORDERS, 0, 1);
    let (from, me) = (t.peers.id(1), t.peers.me_id());
    let mut ping = Vec::new();
    wire::link::put_ping(&mut ping, wire::link::Ping::at(5)).unwrap();
    let (link, mut list) = (peers::LINK + 1, Vec::new());
    tape::put_rising(&mut list, &[0, 1]);
    // An `APPEND` of one batch, behind the entry before it, of term 1.
    let append = |b: &[u8], before: (u64, u64)| {
        peers::append(key_of(ORDERS, 0), (from, me, 1), before, 0, Kind::Entries, None, &[(1, Some(b))])
    };
    let old = append(&batches[0], (0, 0));
    let first = framed(&[old.clone(), ping.clone(), ping.clone()].concat());
    let whole = framed(&[append(&batches[1], (1, 1)), old, ping].concat());
    let mut rows = Vec::new();
    for f in [&first, &whole] {
        t.step(NodeIn::Part { link, list: &list, bytes: f });
        assert_eq!(t.out.closed, []);
        rows.extend(t.out.rows.iter().filter_map(|r| match &r.body {
            RowBody::Entry { batch, .. } if !batch.is_empty() => Some((r.chain, batch.to_vec())),
            _ => None,
        }));
    }
    assert_eq!(rows.iter().map(|r| &r.1).collect::<Vec<_>>(), [&batches[0], &batches[1]], "a row each, once");
    let mut part = Vec::new();
    assert_eq!(tape::part_of(&whole, &list, &mut part), Some(3));
    let events = t.events();
    assert!(events.iter().any(|e| matches!(e, tape::Event::PartPointed { count: 1, .. })), "the first by its row");
    assert_eq!(
        events.last(),
        Some(&tape::Event::Part { link, list: &list, of: 3, part: &part }),
        "the second as it came"
    );
    replays(&t, 1, &rows);
}

/// Node reads a frame in part that came with no parts as its link's peer may send it: a client's with a verb only a
/// member sends is refused whole, though that message is another thread's. And what it read stands for that frame
/// alone: a good one on a link that is gone leaves nothing for the next frame, a damaged one, which closes its link.
#[test]
fn what_node_read_ahead_stands_for_one_frame_of_one_link() {
    let mut list = Vec::new();
    tape::put_rising(&mut list, &[0]);
    let ask = write(1, ORDERS, &[&part(0), "r"], 5, 1);
    let good = framed(&[ask.clone(), write(2, ORDERS, &[&part(1), "r"], 6, 1)].concat());

    let (mut t, _) = two();
    t.gain(ORDERS, 0);
    t.client(LINK);
    let (from, me) = (t.peers.id(1), t.peers.me_id());
    let beat = peers::append(key_of(ORDERS, 1), (from, me, 1), (0, 0), 0, Kind::Heartbeat, None, &[]);
    let f = framed(&[ask, beat].concat());
    t.step(NodeIn::Part { link: LINK, list: &list, bytes: &f });
    assert_eq!(t.out.closed, [(LINK, 5)], "a member's verb from a client");
    assert_eq!(t.events().pop(), Some(tape::Event::Frame { link: LINK, frame: &f }));

    t.step(NodeIn::Part { link: LINK, list: &list, bytes: &good });
    assert_eq!(t.out.closed, [], "a frame after its link closed changes nothing");
    t.client(LINK + 1);
    let mut broken = good.clone();
    broken[9] ^= 0xff;
    t.step(NodeIn::Frame { link: LINK + 1, bytes: &broken });
    assert_eq!(t.out.closed, [(LINK + 1, 5)], "read by itself");
    replays(&t, 1, &[]);
}
