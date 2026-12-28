//! The world's own parts, driven by hand on a small world: a client's events, links,
//! a first frame, a local reader, a peers' cut, the log feed, each life's tape and
//! its trap row, and the cut below every copy.

use super::*;
use crate::exec::Exec;
use crate::full_client::{finish, heal, Driver};
use kernel::flow::Dials;

/// A client's events in the WASM export's form: its first is the up of
/// the link it dialed, then the server's `HELLO` frame on it; the
/// world's own form gives the same.
#[test]
fn a_client_s_events_come_out_in_the_export_s_form() {
    let cfg = FullConfig::SOLO;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(1, cfg.chaos);
    d.reset(1);
    let client = loop {
        match e.step() {
            crate::exec::Outside::Deliver { client } => break client,
            crate::exec::Outside::End => panic!("no delivery"),
            o => d.on(&mut e, o),
        }
    };
    let mut b = Vec::new();
    assert!(e.world_mut().client_next_bytes(client, &mut b));
    assert_eq!(b[0], 1, "up");
    let link = u32::from_le_bytes([b[1], b[2], b[3], b[4]]);
    assert_eq!(b.len(), 5);
    assert!(e.world_mut().client_next_bytes(client, &mut b));
    assert_eq!((b[0], u32::from_le_bytes([b[1], b[2], b[3], b[4]])), (3, link), "its first frame");
    let f = frame::read(&b[5..], frame::CAP).expect("a frame");
    assert_eq!(f.messages().next().map(|m| m.verb), Some(frame::HELLO));
    assert!(!e.world_mut().client_next_bytes(client, &mut b) && b.is_empty(), "none left");
}

/// A link takes its frames and its end in the order they were sent,
/// whatever order the network brings them in: each waits for the ones
/// before it.
#[test]
fn a_link_takes_its_items_in_the_order_sent() {
    let cfg = FullConfig::SOLO;
    let mut e = Exec::new(FullWorld::new(cfg));
    e.begin(1, cfg.chaos);
    let c = cfg.servers;
    e.act(|w, out| {
        let ends = [EndAt::Client { client: c, link: 90 }, EndAt::Client { client: c, link: 91 }];
        let wl = w.new_link(ends, false);
        w.clients[0].inbox.clear();
        w.arrive(wl, c, 2, Item::Fin, out);
        w.arrive(wl, c, 1, Item::Frame(vec![2]), out);
        assert!(w.clients[0].inbox.is_empty(), "nothing is taken before place 0");
        w.arrive(wl, c, 0, Item::Frame(vec![1]), out);
    });
    let got: Vec<ClientEvent> = e.world().clients[0].inbox.iter().cloned().collect();
    let want = [
        ClientEvent::Up { link: 91 },
        ClientEvent::Frame { link: 91, bytes: vec![1] },
        ClientEvent::Frame { link: 91, bytes: vec![2] },
        ClientEvent::Down { link: 91 },
    ];
    assert_eq!(got, want);
}

/// A client's end that outruns its dial waits behind the dial, place 0
/// of the client's direction, and then closes the server's end the
/// dial made: no link is left (server/DESIGN.md 2.1, the links).
#[test]
fn a_close_that_outruns_its_dial_closes_the_end_the_dial_makes() {
    let cfg = FullConfig::SOLO;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(1, Chaos { ticks: 40, ..Chaos::CALM });
    d.reset(1);
    // The scripted client makes no write and no link of its own.
    d.heal();
    while e.world().counters.node_steps == 0 {
        match e.step() {
            crate::exec::Outside::End => panic!("no Node step"),
            o => d.on(&mut e, o),
        }
    }
    let c = cfg.servers;
    // The dial takes three ticks and its end one, so the end lands first.
    e.set_chaos(Chaos { ticks: 40, delay_min: 3, ..Chaos::CALM });
    e.act(|w, out| w.client_dial(c, 500, b"s0", out));
    e.set_chaos(Chaos { ticks: 40, ..Chaos::CALM });
    e.act(|w, out| w.client_close(c, 500, out));
    d.run_to_end(&mut e);
    let w = e.world();
    assert!(w.links.is_empty() && w.servers[0].ends.is_empty(), "{}", w.describe());
    assert_eq!(w.counters.links_made, 1, "the dial made its link");
}

/// A client's first frame of a `HELLO` and a `PING` reaches Node as
/// `LinkUp` with the `HELLO`, then the `PING` alone in one frame sealed
/// again, as a socket's reader would cut the `HELLO` off
/// (server/DESIGN.md 2.1, the links).
#[test]
fn a_first_frame_s_messages_after_the_hello_reach_node_as_one_frame() {
    let cfg = FullConfig::SOLO;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(1, Chaos { ticks: 40, ..Chaos::CALM });
    d.reset(1);
    d.heal();
    let c = cfg.servers;
    let mut wl = None;
    loop {
        match e.step() {
            crate::exec::Outside::End => panic!("the link never opened"),
            o => d.on(&mut e, o),
        }
        let w = e.world();
        if wl.is_none() && w.counters.node_steps > 0 {
            wl = Some(w.next_link);
            e.act(|w, out| w.client_dial(c, 500, b"s0", out));
        } else if wl.is_some_and(|l| w.links.get(&l).is_some_and(|l| l.opened[0])) {
            break;
        }
    }
    let wl = wl.expect("dialed");
    let EndAt::Server { link: Some(nl), .. } = e.world().links[&wl].ends[1] else { panic!("no server end") };
    let mut f = Vec::new();
    frame::begin(&mut f);
    let h = wire::link::Hello::client(PROJECT, 1, [5; 16]);
    wire::link::put_hello(&mut f, &h).expect("a HELLO writes");
    let ping = wire::link::Ping::at(START_MS);
    wire::link::put_ping(&mut f, ping).expect("a PING writes");
    frame::seal(&mut f, frame::VERSION, &[]).expect("a frame seals");
    e.act(|w, out| w.client_send(c, 500, &f, out));
    d.run_to_end(&mut e);
    let mut keys = wire::Keys::new();
    let mut r = wire::num::Reader::new(e.world().tape(0, 1, 0));
    let _ = r.tape_header().expect("a header");
    let mut seen = Vec::new();
    while !r.is_done() {
        match r.tape_event_in(&mut keys).expect("an event") {
            Event::LinkUp { link, .. } if link == nl => seen.push(String::from("up")),
            Event::Frame { link, frame: bytes } if link == nl => {
                let f = frame::read(bytes, frame::CAP).expect("a frame Node took reads");
                let verbs: Vec<u8> = f.messages().map(|m| m.verb).collect();
                seen.push(format!("{verbs:?} v{}", f.head.version));
            }
            _ => {}
        }
    }
    assert_eq!(seen, ["up", "[3] v1"], "the HELLO went up alone, the PING after it in one frame");
}

/// A local reader's end, a take's kind 11 item, ends its watch: a log
/// reader of a resource the server has not opened ends `retry` at once,
/// and the world drops the reader and counts the end. No seed reaches
/// it: a seed's readers read `orders`, which every life opens first.
#[test]
fn a_local_reader_s_end_ends_its_watch() {
    let cfg = FullConfig::SOLO;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(1, Chaos { ticks: 40, ..Chaos::CALM });
    d.reset(1);
    while e.world().servers[0].numbers.is_empty() {
        match e.step() {
            crate::exec::Outside::End => panic!("server 0 never opened its resources"),
            o => d.on(&mut e, o),
        }
    }
    // An id no store holds: no copy is open with it.
    let id = [0x99; 16];
    let zero = wire::Version::new(0, 0).expect("version 0");
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, 9, &id, wire::flow::WHOLE, wire::flow::LOG, 0, &[(0, zero)], None)
        .expect("a SUB writes");
    let call = |e: &mut Exec<FullWorld>, ev: &Event<'_>| {
        let mut bytes = Vec::new();
        wire::tape::put_event(&mut bytes, ev);
        let mut buf = Vec::new();
        e.act(|w, out| w.line(0, &bytes, &mut buf, out)).expect("the line takes the call")
    };
    let _ = call(&mut e, &Event::Sub { link: 0, message: &m });
    assert!(e.world().readers.contains_key(&(0, 9)), "the SUB starts a watch");
    while call(&mut e, &Event::Take { room: 1 << 16 }) > 0 {}
    assert!(!e.world().readers.contains_key(&(0, 9)), "the reader's end ends its watch");
    assert_eq!(e.world().counters.local_ends, 1);
}

/// A cut of a server's peers ends its member links at once and keeps
/// its client links; no member link opens while it lasts, and when it
/// ends the lower server of each pair dials again. The chaos draws only
/// plain cuts.
#[test]
fn a_peers_cut_ends_member_links_and_keeps_client_links() {
    let cfg = FullConfig::BASE;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(1, Chaos { ticks: 200, ..Chaos::CALM });
    d.reset(1);
    // Server 0's links up, as member links and as client links.
    let up = |w: &FullWorld, member: bool| {
        let s = &w.servers[0];
        s.upped
            .iter()
            .filter(|nl| s.ends.get(nl).and_then(|wl| w.links.get(wl)).is_some_and(|l| l.member == member))
            .count()
    };
    while up(e.world(), true) < 2 || up(e.world(), false) == 0 {
        match e.step() {
            crate::exec::Outside::End => panic!("server 0 never had both member links and a client link up"),
            o => d.on(&mut e, o),
        }
    }
    let clients = up(e.world(), false);
    let until = e.now() + 6;
    e.cut_peers_now(0, until);
    assert_eq!(up(e.world(), true), 0, "the member links ended at once");
    assert_eq!(up(e.world(), false), clients, "the client links stayed");
    let member_link = |w: &FullWorld| w.links.values().any(|l| l.member && l.ends.iter().any(|x| x.endpoint() == 0));
    while e.now() < until {
        match e.step() {
            crate::exec::Outside::End => panic!("the run ended in the cut"),
            o => d.on(&mut e, o),
        }
        assert!(!member_link(e.world()), "no member link of server 0 while its peers are cut");
    }
    while up(e.world(), true) < 2 {
        match e.step() {
            crate::exec::Outside::End => panic!("server 0's member links never came back"),
            o => d.on(&mut e, o),
        }
    }
}

/// The log feed gives way to inputs waiting once `past_cap` bytes of
/// `Past` have gone in a row, and `world` holds it: a reader from 0
/// below a ring of one byte, made when the log holds batches, with
/// inputs waiting behind its call.
#[test]
fn the_log_feed_gives_way_to_inputs_waiting_past_past_cap() {
    let cfg = FullConfig::SOLO;
    let mut w = FullWorld::new(cfg);
    w.set_dials(Dials { past_cap: 1, ring_cap: 1, ..Dials::default() });
    let mut e = Exec::new(w);
    let mut d = Driver::new(cfg);
    e.begin(1, cfg.chaos);
    d.reset(1);
    // The batches applied on server 0: the feed reads up to its
    // copy's applied index.
    let batches = |w: &FullWorld| {
        let id = w.id("orders");
        let applied = w.copies_of(0).iter().find(|c| c.0 == (id, 0)).map_or(0, |c| c.1);
        let held = |i: u64| w.entry_data(0, id, 0, i).is_some_and(|e| !e.is_empty());
        (1..=applied).filter(|i| held(*i)).count()
    };
    while !(e.world().servers[0].up && batches(e.world()) >= 4) {
        match e.step() {
            crate::exec::Outside::End => panic!("the log of `orders` never held 4 batches"),
            o => d.on(&mut e, o),
        }
    }
    let slot = ["p0", "p1", "p2", "p3", "p4", "p5"]
        .iter()
        .map(|p| wire::slot::slot_of(p.as_bytes(), wire::slot::SLOT_MASK))
        .find(|s| wire::slot::slot_group(*s) == 0)
        .expect("a partition in group 0");
    let (zero, id) = (wire::Version::new(0, 0).expect("version 0"), e.world().id("orders"));
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, 7, &id, wire::flow::WHOLE, wire::flow::LOG, 0, &[(slot, zero)], None)
        .expect("a SUB writes");
    let before = e.world().counters;
    e.act(|w, out| {
        w.node_step(0, 0, NodeIn::Line(LineCall::Sub { link: 0, message: &m }), 256, out);
        w.watch(0, &m);
        for _ in 0..3 {
            w.servers[0].threads[0].queue.push_back(In::LinkDown { link: 1 << 20 });
        }
        w.pump(0, out);
    });
    let c = e.world().counters;
    assert!(c.feeds - before.feeds >= 4 && c.paced - before.paced >= 2, "{before:?} {c:?}");
}

/// Each life's tape reads whole, its header naming the life and the
/// server, and the trap table names the last life's tape, whole, with an
/// empty room, since no step is under way (before, the row kept the
/// last step's room, so a trap read that step's record without its
/// digest). Every server crashes before the heal, so each has a second
/// life whatever the seed's chaos drew.
#[test]
fn each_life_s_tape_reads_whole_and_the_trap_table_names_the_last() {
    let cfg = FullConfig::BASE;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(3, cfg.chaos);
    d.reset(3);
    d.run_to_end(&mut e);
    let now = e.now();
    for s in 0..cfg.servers {
        let _ = e.crash_now(s, now);
    }
    heal(&mut e, &mut d);
    let _ = finish(&mut e, &d);
    let w = e.world();
    let mut keys = wire::Keys::new();
    for s in 0..cfg.servers {
        assert!(w.life(s) > 1, "server {s} restarted at the heal");
        for life in 1..=w.life(s) {
            let t = w.tape(s, life, 0);
            let start = wire::num::Reader::new(t);
            let mut r = start;
            let h = r.tape_header().expect("a tape's header reads");
            assert_eq!((h.epoch, h.member), (u64::from(life), member_id(s)));
            let mut n = 0;
            while !r.is_done() {
                r.tape_event_in(&mut keys).expect("each event of a tape reads");
                n += 1;
            }
            assert!(n > 0, "server {s} life {life}: a tape with no event");
        }
        let t = w.tape(s, w.life(s), 0);
        let trap = &w.trap_table()[ix(trap_row(s, 0))..ix(trap_row(s, 0) + 3)];
        assert_eq!(trap[0], crate::num::addr(t.as_ptr()));
        assert_eq!(trap[1..], [len64(t), len64(t)], "server {s}: the whole tape, with an empty room");
    }
}

/// A crash leaves its server's row of the trap table on the last
/// life's tape, whole, with an empty room; a restart points the row at
/// the new life's tape at once, with an empty room, before the life's
/// first step (the recorder page 2.5).
#[test]
fn a_restart_points_its_trap_row_at_the_new_life_s_tape() {
    let cfg = FullConfig::SOLO;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(1, cfg.chaos);
    d.reset(1);
    while !(e.world().servers[0].up && e.world().counters.node_steps > 20) {
        match e.step() {
            crate::exec::Outside::End => panic!("server 0 never made 20 steps"),
            o => d.on(&mut e, o),
        }
    }
    let now = e.now();
    let w = e.world();
    let whole = len64(w.tape(0, w.life(0), 0));
    assert_eq!(w.trap_table()[1..3], [whole, whole], "the last step done, before the crash: an empty room");
    assert!(e.crash_now(0, now));
    let w = e.world();
    let t = w.tape(0, w.life(0), 0);
    let whole = len64(t);
    assert_eq!(w.trap_table()[..3], [crate::num::addr(t.as_ptr()), whole, whole], "at the crash");
    assert!(e.restart_now(0));
    let w = e.world();
    let t = w.tape(0, w.life(0), 0);
    let header = len64(t);
    assert_eq!(w.trap_table()[..3], [crate::num::addr(t.as_ptr()), header, header]);
}

/// A cut sits at or below every copy up, its positions are the last
/// sequences of the committed entries up to it, a second cut never
/// moves it down, and the committed read gives the entries the cut
/// covers.
#[test]
fn a_cut_sits_below_every_copy_up_and_never_moves_down() {
    let cfg = FullConfig::BASE;
    let mut e = Exec::new(FullWorld::new(cfg));
    let mut d = Driver::new(cfg);
    e.begin(3, cfg.chaos);
    d.reset(3);
    d.run_to_end(&mut e);
    heal(&mut e, &mut d);
    let id = e.world().id("orders");
    let cuts = e.world_mut().cut_log("orders").expect("a cut of orders");
    assert_eq!(cuts.iter().map(|c| c.group).collect::<Vec<_>>(), [0, 1], "a cut of each group");
    for c in &cuts {
        assert!(c.index > 0, "group {}: the seed committed entries", c.group);
        for k in 0..cfg.servers {
            for (_, applied, _) in e.world().copies_of(k).into_iter().filter(|x| x.0 == (id, c.group)) {
                assert!(applied >= c.index, "group {}: a copy up below the cut", c.group);
            }
        }
        let mut out = Vec::new();
        let commit = e.world().committed("orders", c.group, 1, &mut out).expect("its committed entries");
        assert!(commit >= c.index);
        // Healed, every copy has applied the commit: the cut is at it, and
        // its positions are those of every committed record.
        assert_eq!(commit, c.index, "group {}: healed, the cut is at the commit", c.group);
        let mut at = BTreeMap::new();
        let (mut keys, mut rest) = (wire::value::Keys::default(), &out[..]);
        while !rest.is_empty() {
            let len = usize::try_from(u32::from_le_bytes(rest[..4].try_into().expect("4 bytes"))).expect("a length");
            let b = wire::batch::read(&rest[..len], &mut keys).expect("a batch reads");
            for r in b.records() {
                if let Some(slot) = record_slot(&r) {
                    at.insert(slot, r.seq);
                }
            }
            rest = &rest[len..];
        }
        assert!(!c.at.is_empty(), "group {}: its cut names positions", c.group);
        assert_eq!(c.at, at.into_iter().collect::<Vec<_>>(), "group {}: the cut's positions", c.group);
    }
    assert_eq!(e.world_mut().cut_log("orders").expect("again"), cuts, "a second cut of a world that has not moved");
    let low = cuts[0].index;
    e.world_mut().cuts.insert((id, 0), LogCut { group: 0, index: low + 1_000, at: vec![(7, 9)] });
    let again = e.world_mut().cut_log("orders").expect("again");
    assert_eq!(again[0], LogCut { group: 0, index: low + 1_000, at: vec![(7, 9)] }, "a cut never moves down");
}
