//! A table's drop (spec/DROP.md 7, D1) at a thread a group: each line goes
//! from the thread that leads one group to the other's as a home record
//! does (forms 26 and 25), each thread refuses by its own group's line, and
//! the home group's thread alone asks the store, answers the client and
//! tells the main thread.

use kernel::opens::MARK;
use wire::code::DROPPED;
use wire::system::{put_drop, put_system_ask_of, DropStep};

use super::*;

/// The item that says a table was dropped (SHAPES 10.3).
const GONE: u8 = 17;

/// A Raft tick, in milliseconds.
const TICK: u64 = 100;

/// A client's drop of `ORDERS`, ask `ask`.
fn drop_ask(ask: u64) -> Vec<u8> {
    let (mut body, mut out) = (Vec::new(), Vec::new());
    put_drop(&mut body, DropStep::Closed);
    put_system_ask_of(&mut out, ask, &id(ORDERS), 1000, &body).unwrap();
    out
}

#[test]
fn d1_a_drop_goes_from_thread_to_thread_line_by_line() {
    let dials = kernel::Dials { tick_ms: TICK, ..peers::DIALS };
    let mut w = World { ts: vec![T::with(1, dials), T::with(2, dials)], shared: false };
    for (g, t) in (0u16..).zip(&mut w.ts) {
        t.open(ORDERS_NO, g, ORDERS);
        t.gain(ORDERS, g);
        t.client(LINK);
    }
    w.carry();
    let p = part(1);
    let other = [p.as_str(), "r"];
    w.ts[0].send(LINK, &drop_ask(9));
    w.ts[1].send(LINK, &write(1, ORDERS, &other, 5, 1));
    w.ts[1].commit(ORDERS, 1);
    assert_eq!(w.ts[1].said(), [(LINK, 1, DONE)], "the home's line is not applied: group 1 takes writes");
    w.ts[0].commit(ORDERS, 0);
    w.carry();
    assert_eq!(w.ts[1].proposed(ORDERS, 1), 1, "its leader closes it once it hears of the home's line");
    w.ts[1].send(LINK, &write(2, ORDERS, &other, 5, 2));
    assert_eq!(w.ts[1].said(), [(LINK, 2, DROPPED)]);
    w.ts[1].commit(ORDERS, 1);
    w.carry();
    w.ts[0].commit(ORDERS, 0);
    let marks: Vec<u8> = w.ts[0].out.stores.iter().map(|s| s.form).collect();
    assert_eq!(marks, [MARK], "the home hears that group 1 closed, and has the id marked");
    w.ts[0].step(NodeIn::Store { resource: ORDERS_NO, form: MARK, id: id(ORDERS) });
    w.ts[0].commit(ORDERS, 0);
    w.carry();
    assert_eq!(w.ts[0].said(), [(LINK, 9, DONE)]);
    w.ts.iter_mut().for_each(|t| t.tick(1 + 10 * TICK));
    let told: Vec<Vec<u8>> = w.ts.iter_mut().map(|t| kinds(&t.gather().0)).collect();
    assert_eq!(told.iter().map(|k| k.contains(&GONE)).collect::<Vec<_>>(), [true, false]);
    w.done();
}
