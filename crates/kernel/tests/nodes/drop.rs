//! Removing a table through Node (spec/DROP.md 7, D1 to D4; D5 is in
//! `homes/rows.rs` and the last row here).
//!
//! - By hand, one server that leads both groups, each batch committed by
//!   the harness: each line is written only once the one before it stands
//!   (`resource-drop.2`), and a group refuses each ask from its line on,
//!   at its log end (`resource-drop.1`): a write, a batch, a call, a
//!   handler's question and a subscription. One whose line is cut takes
//!   asks again, and one that wins over a line not yet committed takes
//!   none.
//! - Three servers linked: a drop asked at any of them, or at two at once,
//!   is answered at each once its own copy has the last line; a home leader
//!   cut off at each line, and the next one goes on; a server that was away
//!   asks the store.

use kernel::opens::{FREE, LEAVE, LOOK, MARK};
use wire::ask::Check;
use wire::code::DROPPED;
use wire::system::{put_drop, put_drop_by_name, put_system_ask_of, Body, DropStep, System};
use wire::Reader;

use super::call::call;
use super::give::Pair;
use super::lost::{ends, lost};
use super::opener::{answer, follower_of};
use super::quiet::{C, CLIENT};
use super::subs::{end_msg, whole};
use super::*;

/// The item that says a table was dropped (SHAPES 10.3).
const GONE: u8 = 17;

/// The client's drop of [`NAME`], ask `ask`.
fn drop_ask(ask: u64) -> Vec<u8> {
    drop_of(ask, &id())
}

/// The same of the table `id`.
fn drop_of(ask: u64, id: &[u8; 16]) -> Vec<u8> {
    let (mut body, mut out) = (Vec::new(), Vec::new());
    put_drop(&mut body, DropStep::Closed);
    put_system_ask_of(&mut out, ask, id, 1000, &body).unwrap();
    out
}

/// The ask which table of the name [`NAME`] a drop is of.
fn drop_name(ask: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_drop_by_name(&mut out, ask, &Check { name: NAME, version: 1, incarnation: 0 }, 1000).unwrap();
    out
}

/// Each step of a drop that `batch` holds.
fn steps(batch: &[u8]) -> Vec<DropStep> {
    let b = wire::batch::read(batch, &mut Keys::new()).unwrap();
    let step = |r: wire::record::Record<'_>| match Reader::new(r.bytes).system_record() {
        Ok(System { body: Body::Drop(step), .. }) => Some(step),
        _ => None,
    };
    b.records().filter_map(step).collect()
}

/// The lines of a drop the last step of `t` proposed, each with its group.
fn lines(t: &T) -> Vec<(u16, DropStep)> {
    t.proposed().iter().flat_map(|(g, batch)| steps(batch).into_iter().map(|s| (*g, s))).collect()
}

/// The last step's asks of the store.
fn stores(t: &T) -> Vec<u8> {
    t.out.stores.iter().map(|s| s.form).collect()
}

/// What the servers of [`C`] gave of a drop, each thing once, in the order
/// it first came, and the store they share.
#[derive(Default)]
pub(super) struct Seen {
    /// Each line of the drop as a journal took it first, and the mark.
    pub(super) order: Vec<String>,
    /// Whether the table's id is marked.
    marked: bool,
    /// How often each server asked for the files to be freed, and looked
    /// for the mark.
    pub(super) freed: [usize; 3],
    pub(super) looks: [usize; 3],
    /// Each answer on a client's link: its server, ask and code.
    pub(super) said: Vec<(usize, u64, u8)>,
}

impl Seen {
    /// Server `n`'s effects `out`: the store's answers, each a resource,
    /// a form and an id.
    pub(super) fn saw(&mut self, n: usize, out: &NodeOut) -> Vec<(u64, u8, [u8; 16])> {
        for r in &out.rows {
            let RowBody::Entry { batch, .. } = &r.body else { continue };
            if batch.is_empty() || r.group.resource != id() {
                continue;
            }
            for s in steps(batch) {
                let line = format!("{} {s:?}", r.group.group);
                if !self.order.contains(&line) {
                    self.order.push(line);
                }
            }
        }
        for (_, f) in out.frames.iter().filter(|(l, _)| *l == CLIENT) {
            for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                self.said.push((n, a.ask, a.code));
            }
        }
        let mut back = Vec::new();
        for s in &out.stores {
            match s.form {
                MARK => {
                    self.marked = true;
                    self.order.push("mark".into());
                    back.push((s.resource, MARK, s.id));
                }
                LOOK => {
                    self.looks[n] += 1;
                    back.push((s.resource, LOOK, if self.marked { s.id } else { [0; 16] }));
                }
                FREE => self.freed[n] += 1,
                _ => {}
            }
        }
        back
    }
}

/// A Raft tick, in milliseconds: an election timeout is ten, and the wait
/// before a step is asked for again twenty.
const TICK: u64 = 100;

/// The leader hints while this server leads both groups.
const ME: [u8; 2] = [2, 2];

/// A server with [`NAME`] open.
fn one() -> T {
    let mut t = T::made(&NodeOpts { consensus: kernel::Dials { tick_ms: TICK, ..peers::DIALS }, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    t
}

/// A server that leads both groups, a client on link 1.
fn leads() -> T {
    let mut t = one();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    t
}

/// The same with a drop asked as ask 0, its first `n` lines committed.
fn dropping(n: usize) -> T {
    let mut t = leads();
    assert_eq!(t.messages(1, &drop_ask(0)), []);
    for g in [0, 1, 0, 0].into_iter().take(n) {
        t.commits(g);
        if stores(&t) == [MARK] {
            answer(&mut t, 1, MARK, id());
        }
    }
    t
}

#[test]
fn n_drop_each_line_waits_for_the_one_before_it() {
    let mut t = leads();
    assert_eq!(t.messages(1, &drop_ask(0)), [], "the ask waits for the last line");
    assert_eq!(lines(&t), [(0, DropStep::Closed)]);
    assert_eq!(t.commits(0), []);
    assert_eq!(lines(&t), [(1, DropStep::Closed)], "group 1 closes once the home's line is applied");
    assert_eq!(t.commits(1), []);
    assert_eq!(lines(&t), [(0, DropStep::Told(1))], "the home hears of it once it is applied");
    assert_eq!(stores(&t), [0u8; 0]);
    assert_eq!(t.commits(0), []);
    assert_eq!((lines(&t), stores(&t)), (vec![], vec![MARK]), "every door is closed: the id is marked");
    answer(&mut t, 1, MARK, id());
    assert_eq!(lines(&t), [(0, DropStep::Gone)], "the last line comes after the mark");
    assert_eq!(t.sent(), [], "and the ask is answered once it is applied");
    assert_eq!(t.commits(0), [a(1, 0, DONE).sent()]);
    // The main thread hears of it once, when the other copies have had
    // an election timeout to hear of the line.
    let said = |t: &mut T| items(&t.take(1 << 16)).into_iter().filter(|i| i.0 == GONE).collect::<Vec<_>>();
    assert_eq!(said(&mut t), []);
    t.tick(10 * TICK);
    assert_eq!(said(&mut t), [(GONE, vec![1])]);
    t.tick(20 * TICK);
    assert_eq!(said(&mut t), [], "once");
    // An ask of it is refused while it is open, and after its close.
    assert_eq!(t.send(1, &[w(1, 0, 1).plain()]), [a(1, 1, DROPPED).sent()]);
    t.step(NodeIn::Line(LineCall::Dropped { resource: 1 }));
    assert_eq!(stores(&t), [LEAVE, FREE], "the close done, its files go");
    assert_eq!(t.send(1, &[w(2, 1, 1).plain()]), []);
    assert_eq!(t.store_says(true, T::sent), [a(1, 2, DROPPED).sent()]);
    assert_eq!(t.messages(1, &drop_ask(3)), []);
    assert_eq!(t.store_says(true, T::sent), [a(1, 3, DONE).sent()], "a drop of it again has nothing to do");
    t.done();
}

/// What an ask is told at a door whose line is not committed yet.
fn soon(ask: u64) -> A {
    A { retry: Some(10), ..a(1, ask, RETRY) }
}

/// D2: a closed door takes no ask of any kind from its line on. The home's
/// line may still be lost until it is committed, so none is told `dropped`
/// before.
#[test]
fn n_drop_a_group_takes_no_ask_from_its_line_on() {
    for g in 0..2 {
        let mut t = dropping(usize::from(g));
        // The line is at the log end and not yet committed.
        assert_eq!(lines(&t), [(g, DropStep::Closed)], "group {g}");
        let no = if g == 0 { soon(1) } else { a(1, 1, DROPPED) };
        assert_eq!(t.send(1, &[w(1, g, 1).plain()]), [no.sent()], "a write");
        // A call that checks the table by its name alone is a new open's:
        // once the home's line is applied it waits for the name to be free.
        let want = if g == 0 { soon(2).hints(ME) } else { A { retry: Some(100), ..a(1, 2, RETRY) } };
        assert_eq!(t.messages(1, &call(2, g, 2)), [want.sent()], "a call");
        assert_eq!(t.proposed(), [], "nothing is logged");
        // The other half takes asks until its own line.
        if g == 0 {
            assert_eq!(t.send(1, &[w(3, 1, 1).plain()]), [], "group 1 has not closed");
            t.commits(0);
            assert_eq!(t.commits(1), [a(1, 3, DONE).version(1).sent()]);
            assert_eq!(t.send(1, &[w(4, 0, 1).plain()]), [a(1, 4, DROPPED).sent()], "committed, it is so");
        }
        t.done();
    }
}

/// A handler's step that comes after the line is late: nothing of it
/// stands, and its caller hears `unknown`.
#[test]
fn n_drop_a_call_that_runs_ends_unknown() {
    let mut t = leads();
    t.messages(1, &call(1, 0, 1));
    t.commits(0);
    t.messages(1, &drop_ask(2));
    assert_eq!(t.commits(0), [a(1, 1, UNKNOWN).hints(ME).sent()]);
    t.done();
}

/// The app's own drop, by call 1, waits and is answered as a client's is.
#[test]
fn n_drop_the_line_s_own_ask_is_answered_at_the_last_line() {
    let mut t = leads();
    t.step(NodeIn::Line(LineCall::HandIn(&[&0u32.to_le_bytes()[..], &drop_ask(3)].concat())));
    for g in [0, 1, 0] {
        t.commits(g);
        assert_eq!(t.own(), []);
    }
    answer(&mut t, 1, MARK, id());
    t.commits(0);
    assert_eq!(t.own(), [a(0, 3, DONE).sent()]);
    t.done();
}

/// The app of a server that follows the table drops it: the ask goes to the
/// start of this root that holds it (spec/DISK.md 2.13), again until its
/// line is read here, and is answered once the last one is.
#[test]
fn n_drop_the_app_of_a_server_that_follows_the_table_asks_its_holder() {
    let mut p = Pair::new();
    let read = p.h.peers.journal.len();
    p.f.t.step(NodeIn::Line(LineCall::HandIn(&[&0u32.to_le_bytes()[..], &drop_of(3, &p.x)].concat())));
    let [(9, ask)] = &p.f.t.out.frames.clone()[..] else { panic!("one frame, to the holder") };
    assert_eq!(p.h.frame(9, ask), []);
    for _ in 0..8 {
        p.h.durable();
        if stores(&p.h) == [MARK] {
            answer(&mut p.h, 1, MARK, p.x);
        }
    }
    let rows: Vec<Row> = p.h.peers.journal.values().skip(read).cloned().collect();
    p.f.piece(&rows[..rows.len() - 1], Ends::Now);
    assert_eq!(p.f.t.own(), []);
    p.f.piece(&rows[rows.len() - 1..], Ends::Now);
    let took: Vec<u8> = items(&p.f.t.take(1 << 16)).iter().map(|i| i.0).collect();
    assert_eq!(took, [wire::line::item::ANSWERS, GONE], "the app's answer, and that the table closes here too");
}

/// A table of fero's own is not dropped, one that is not open is asked for
/// again, and a client whose table another server holds is sent there.
#[test]
fn n_drop_an_ask_this_server_cannot_take_is_told_why() {
    let mut t = leads();
    t.open("#sessions");
    let own = name_hash("shop", "#sessions");
    assert_eq!(t.messages(1, &drop_of(0, &own)), [a(1, 0, code::BAD_NAME).sent()]);
    assert_eq!(t.messages(1, &drop_of(1, &name_hash("shop", "none"))), []);
    assert_eq!(t.store_says(false, T::sent), [a(1, 1, RETRY).sent()]);
    let (mut t, _) = lost("peer:2");
    let there = A { retry: Some(kernel::EARLY_MS), ..a(1, 2, MOVED) }.to("peer:2");
    assert_eq!(t.messages(1, &drop_ask(2)), [there.sent()]);
    assert_eq!(lines(&t), []);
}

/// A reader hears `dropped` as soon as the home's line is applied, of both
/// groups, and one that comes later at once.
#[test]
fn n_drop_a_reader_hears_that_the_table_was_dropped() {
    let mut t = leads();
    t.frame(1, &framed(&[whole(1, 0), whole(2, 1), drop_ask(0)].concat(), 1));
    assert_eq!(ends(&t, 1), []);
    t.ack(T::key(0));
    assert_eq!(ends(&t, 1), [(1, DROPPED, None), (2, DROPPED, None)]);
    assert_eq!(t.frame(1, &framed(&whole(3, 1), 1)), []);
    assert_eq!(ends(&t, 1), [(3, DROPPED, None)]);
}

/// Who names a table that is not open here hears by the store's mark whether
/// it was dropped, looked for once for all of a step, and once more for all
/// that come before the word: the check of an open or of a link, a write, a
/// drop asked again and a reader.
#[test]
fn n_drop_who_comes_late_hears_it_by_the_stores_mark() {
    let mut t = T::made(&NodeOpts { ids: &[], ..OPTS });
    t.client(1);
    let check = |ask| W { resource: id(), ..hint(ask) }.bytes();
    for (n, dropped) in [(0, true), (10, false)] {
        let (code, drop, end) = if dropped { (DROPPED, DONE, DROPPED) } else { (WRONG_CLUSTER, RETRY, RETRY) };
        let word = if dropped { id() } else { [0; 16] };
        assert_eq!(t.messages(1, &[check(n), w(n + 1, 0, 1).plain().bytes(), drop_ask(n + 2)].concat()), []);
        assert_eq!(stores(&t), [LOOK], "one look for all");
        // One more comes before the word, and one whose link then goes.
        assert_eq!(t.messages(1, &check(n + 3)), []);
        t.client(2);
        assert_eq!(t.messages(2, &check(0)), []);
        assert_eq!(stores(&t), []);
        t.step(NodeIn::LinkDown { link: 2 });
        answer(&mut t, 0, LOOK, word);
        let want = [(0, code), (1, code), (2, drop)].map(|(ask, c)| a(1, n + ask, c).sent());
        assert_eq!(t.sent(), want);
        assert_eq!(t.store_says(dropped, T::sent), [a(1, n + 3, code).sent()]);
        // Two readers, one of them gone before the word.
        t.frame(1, &framed(&[whole(n + 1, 0), whole(n + 2, 1), end_msg(n + 1)].concat(), 1));
        assert_eq!(stores(&t), [LOOK]);
        answer(&mut t, 0, LOOK, word);
        assert_eq!(ends(&t, 1), [(n + 2, end, None)]);
    }
    t.done();
}

/// A drop by name is told the table open here only once the store says that
/// it was not dropped before; one that was closes here, and the drop asks
/// again. Two that come after the store was asked wait for its next word. By
/// then a drop may be under way: the table is still the one of that name.
#[test]
fn n_drop_by_name_is_told_no_table_dropped_before() {
    let mut t = dropping(0);
    t.client(2);
    let named = |ask| a(1, ask, DONE).hints(ME);
    assert_eq!(t.messages(1, &drop_name(3)), []);
    assert_eq!(stores(&t), [LOOK]);
    assert_eq!(t.messages(1, &drop_name(4)), []);
    assert_eq!(t.messages(2, &drop_name(0)), []);
    assert_eq!(stores(&t), [], "the next word is for both");
    answer(&mut t, 0, LOOK, [0; 16]);
    assert_eq!(t.sent(), [named(3).sent()]);
    assert_eq!(t.store_says(true, T::sent), [a(1, 4, RETRY).sent(), a(1, 0, DONE).sent(), a(2, 0, RETRY).sent()]);
    t.tick(20 * TICK);
    assert!(items(&t.take(1 << 16)).iter().any(|i| i.0 == GONE), "it closes here");
    let mut t = T::made(&NodeOpts { ids: &[], ..OPTS });
    t.client(1);
    assert_eq!(t.messages(1, &drop_name(0)), [a(1, 0, WRONG_CLUSTER).sent()], "none is open here");
}

/// A copy that may not stand for election never misses its leader by one.
/// Two election timeouts without a word of it, and it knows of none: so a
/// home copy whose table the others dropped asks the store, twenty ticks on
/// and every twenty after.
#[test]
fn n_drop_a_copy_that_may_not_stand_misses_its_leader_too() {
    let x = name_hash("shop", NAME);
    let mut t = follower_of(x, b"");
    t.heartbeat((x, 0), 1, 1);
    let leader = |t: &T| t.node.copy(1, 0).unwrap().leader;
    for ms in 1..20 {
        t.tick(ms);
        assert_eq!(leader(&t), Some(1), "{ms} ms");
    }
    t.tick(20);
    assert_eq!(leader(&t), None);
    let looks: Vec<u64> = (21..90).filter(|ms| (t.tick(*ms), stores(&t) == [LOOK]).1).collect();
    assert_eq!(looks, [40, 60, 80]);
}

/// A line a new leader cut is as if it never was: the door opens, nobody
/// was told `dropped`, and the drop is asked again.
#[test]
fn n_drop_a_line_that_is_cut_opens_the_door_again() {
    let mut t = dropping(0);
    assert_eq!(t.send(1, &[w(1, 0, 1).plain()]), [soon(1).sent()]);
    t.unseat(T::key(0));
    t.supplant(T::key(0));
    t.gain(0, 3);
    assert_eq!(t.send(1, &[w(2, 0, 1).plain()]), [], "the door is open");
    t.commits(0);
    t.tick(20 * TICK);
    assert_eq!(lines(&t), [(0, DropStep::Closed)], "the ask still waits, so the line is asked for again");
}

/// D2's last half: a server that wins over a line it holds and has not
/// applied takes no ask from its first on.
#[test]
fn n_drop_a_new_leader_takes_no_ask_past_a_line_not_yet_committed() {
    // The batch another leader wrote, in term 3.
    let mut other = one();
    other.client(1);
    other.gain(0, 1);
    other.unseat(T::key(0));
    other.gain(0, 3);
    other.messages(1, &drop_ask(0));
    let batch = other.proposed().remove(0).1;
    let mut t = one();
    t.client(1);
    t.gain(0, 1);
    t.unseat(T::key(0));
    t.heartbeat(T::key(0), 3, 1);
    t.feed(T::key(0), 1, &[&batch], false);
    t.stand(T::key(0), 4);
    assert_eq!(t.send(1, &[w(1, 0, 1).plain()]), [soon(1).sent()]);
    t.commits(0);
    assert_eq!(t.send(1, &[w(2, 0, 1).plain()]), [a(1, 2, DROPPED).sent()]);
}

#[cfg(feature = "switch")]
#[test]
fn resource_drop_1_off_bites() {
    bites("resource-drop.1", "nodes::drop::n_drop_a_group_takes_no_ask_from_its_line_on");
}

#[cfg(feature = "switch")]
#[test]
fn resource_drop_2_off_bites() {
    bites("resource-drop.2", "nodes::drop::n_drop_each_line_waits_for_the_one_before_it");
}

// Three servers.

/// Three servers, each with a client, both groups led.
fn three() -> C {
    let mut c = C::new(2);
    let h = hello(Role::Client, [0; 16]);
    for n in 0..3 {
        c.step(n, NodeIn::LinkUp { link: CLIENT, hello: &h });
    }
    assert!(c.until(500, |c| (0..2).all(|g| c.leader(g).is_some())), "no leader in 500 ms");
    c
}

impl C {
    /// A client asks server `n` to drop the table, as ask `ask`.
    fn drop(&mut self, n: usize, ask: u64) {
        self.step(n, NodeIn::Frame { link: CLIENT, bytes: &framed(&drop_ask(ask), 1) });
        self.carry();
    }

    /// Whether server `n`'s main thread hears that the table is gone; it
    /// closes the table then.
    fn hears(&mut self, n: usize) -> bool {
        let number = self.res;
        let gone = self.take(n).contains(&(GONE, vec![u8::try_from(number).unwrap()]));
        if gone {
            self.step(n, NodeIn::Line(LineCall::Dropped { resource: number }));
            self.carry();
        }
        gone
    }

    /// Runs until each server of `of` closed the table, at most `ms`.
    fn all_close(&mut self, of: &[usize], ms: u64) {
        let mut left = of.to_vec();
        for _ in 0..ms {
            left.retain(|&n| !self.hears(n));
            if left.is_empty() {
                return;
            }
            self.run(1);
        }
        panic!("servers {left:?} never heard that the table is gone: {:?}", self.drops.order);
    }
}

/// The lines in their one order, the mark before the last.
const ORDER: [&str; 5] = ["0 Closed", "1 Closed", "0 Told(1)", "mark", "0 Gone"];

/// D1, D4: a drop asked at any server is answered there, and every
/// server closes the table, its files freed once at each.
#[test]
fn n_drop_any_server_takes_the_ask_and_every_server_closes() {
    for asked in [&[0][..], &[1], &[2], &[0, 1], &[2, 0, 1]] {
        let mut c = three();
        for &n in asked {
            c.drop(n, 7);
        }
        c.all_close(&[0, 1, 2], 3_000);
        assert_eq!(c.drops.order, ORDER, "asked at {asked:?}");
        let mut said = c.drops.said.clone();
        said.sort_unstable();
        let mut want: Vec<_> = asked.iter().map(|&n| (n, 7, DONE)).collect();
        want.sort_unstable();
        assert_eq!(said, want);
        assert_eq!((c.drops.freed, c.drops.looks), ([1; 3], [0; 3]), "asked at {asked:?}");
    }
}

/// D3: the home's leader is cut off as soon as each line stands in a
/// journal, and the two left go on. Back again, it ends too: from the
/// log, or by a look at the store when the others closed the group.
#[test]
fn n_drop_a_home_leader_lost_at_each_line_and_the_next_goes_on() {
    for at in ORDER {
        let mut c = three();
        let home = c.leader(0).unwrap();
        let left: Vec<usize> = (0..3).filter(|&n| n != home).collect();
        c.drop(left[0], 7);
        assert!(c.until(3_000, |c| c.drops.order.iter().any(|l| l == at)), "never at {at}");
        c.cut[home] = true;
        c.all_close(&left, 6_000);
        let order: Vec<&String> = c.drops.order.iter().filter(|l| *l != "mark").collect();
        assert_eq!(order, ["0 Closed", "1 Closed", "0 Told(1)", "0 Gone"], "cut at {at}");
        assert!(c.drops.said.contains(&(left[0], 7, DONE)), "cut at {at}");
        c.cut[home] = false;
        c.all_close(&[home], 15_000);
        assert_eq!(c.drops.freed, [1; 3], "cut at {at}");
    }
}
