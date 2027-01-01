//! The rows of the line's calls and the lapse's two phases on real
//! queues (spec/SHELL.md 2.15): servers in this process with a kernel
//! thread a group, or the groups placed on a few shared ones beside other
//! resources' (`tests/shared.rs`), this thread their main, clients on
//! loopback sockets. A row holds a thread between its line read and its
//! inbox take by the test's gap (`Stats::gap`), so a word it owes comes as
//! late as the row wants. Each row's number is the item's.
//!
//! - (8) `an_answer_names_both_groups_leaders_after_one_changes`: a
//!   write to each group of a server, each answer naming both groups'
//!   leaders; the leader of both stops, and once others lead each answer
//!   names the new ones (form 1, group to group).
//! - (8) `a_closed_open_s_word_does_nothing_after_the_reopen`: a form 1
//!   that carries a closed open's number, on both threads' queues behind
//!   the reopen's form 10, changes no answer.
//! - (9) `a_lapse_waits_until_every_thread_holds_it`: a lease removed
//!   while a thread of `orders` holds, so the lapse stays between its
//!   phases: an attempt of the session at `orders`' other thread waits,
//!   and one at a resource opened meanwhile; the thread let go, both are
//!   told `lapsed`. Shared, one at the thread that waits to apply it is
//!   `done` at once (spec/SHELL.md 2.15), here and in the two next.
//! - (9) `a_close_of_the_sessions_lets_the_held_attempts_go`: the same,
//!   and `#sessions` closed between the phases: the attempt is judged as
//!   any other.
//! - (9) `a_word_before_the_close_of_the_sessions_applies`: the last word
//!   on the waiting thread's queue before the close: the lapse applies.
//! - (10) `a_resource_opens_once_and_no_call_comes_before_it`: `orders`
//!   opened again with group 0's thread held, so group 1's half (form 5)
//!   waits there: group 1 leads and runs a write and a call, and neither
//!   kind 10 nor the call comes up; then kind 10 once, and the call.
//! - (11) `a_fresh_point_waits_for_both_halves`: a point asked with one
//!   of the two threads held gives no kind 12 until it goes on; each way
//!   round.
//! - (12) `a_take_of_two_threads_is_one_list_in_any_room`: both groups'
//!   notices and own answers in one take, in pick 16's order, the two
//!   groups' notices side by side; the same through small takes. Each
//!   group's asks are one batch, applied and answered in one step, so its
//!   thread's take made ahead holds them all.
//! - (13) `a_start_reads_the_journal_once_for_both_groups`: a second
//!   life's open: its two threads' restores take the rows its take read,
//!   and each group has its own rows, told by a write guarded as new; and
//!   a reopen in the life reads the table's lines once for both.
//! - (19) `no_wake_after_a_stop`: a thread held through a stop; the stop
//!   returns only once it has ended, and no thread holds the wake after.
//! - `a_call_that_faults_a_group_s_thread_is_on_the_front_s_tape`: a
//!   hand-in group 0's thread faults on, the front held meanwhile: at the
//!   halt the front's tape holds the call's record.
//! - `a_call_of_no_open_resource_faults_the_front`: a read, a listen, a
//!   close and a fresh point of a resource not open, a server each: the
//!   front faults, the call last on its tape behind its record.
//! - `a_fault_in_the_hub_stops_with_every_tape_written`: a take too small
//!   for its item panics on this thread: the halt is a kernel fault with
//!   the panic's text, and every kernel thread's tape is written, the
//!   front's to that take's record, before the halt, a thread late by half
//!   a second among them.
//! - `a_hand_in_that_waits_on_the_front_wakes_it`: root calls ended one by
//!   one on a server whose tick is 50 ms: a hand-in waits for the front's
//!   step of its record and not for its tick.
//! - `health_lends_sixteen_rooms_and_its_mark_moves`: health of 17 threads
//!   leaves 16 rooms at home (of fewer, shared, a room each), and its
//!   journal row's mark is higher after a write.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::kthread::{Call, Stats};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use wire::answer::{DONE, LAPSED};
use wire::ask::{AskKind, Check, Guard, NO_PATH};
use wire::tape::{kind, put_hand, Group, Hand};
use wire::value::Value;
use wire::Reader;

use super::client::{call, head, part, root_call, sealed, write, write_row, write_under, Client};
use super::grows::{beside, holders, one_server, opts, root_end, tape_bytes, threads_events, told, Seen};
use super::server::{halted, leads, open, ports, take, turn_all, Halts};
use super::{Row, Scratch};
use crate::check;

/// The line's rows.
pub const CALL_ROWS: &[(&str, Row)] = &[
    ("an_answer_names_both_groups_leaders_after_one_changes", an_answer_names_both_groups_leaders_after_one_changes),
    ("a_closed_open_s_word_does_nothing_after_the_reopen", a_closed_open_s_word_does_nothing_after_the_reopen),
    ("a_lapse_waits_until_every_thread_holds_it", a_lapse_waits_until_every_thread_holds_it),
    ("a_close_of_the_sessions_lets_the_held_attempts_go", a_close_of_the_sessions_lets_the_held_attempts_go),
    ("a_word_before_the_close_of_the_sessions_applies", a_word_before_the_close_of_the_sessions_applies),
    ("a_resource_opens_once_and_no_call_comes_before_it", a_resource_opens_once_and_no_call_comes_before_it),
    ("a_fresh_point_waits_for_both_halves", a_fresh_point_waits_for_both_halves),
    ("a_take_of_two_threads_is_one_list_in_any_room", a_take_of_two_threads_is_one_list_in_any_room),
    ("a_start_reads_the_journal_once_for_both_groups", a_start_reads_the_journal_once_for_both_groups),
    ("no_wake_after_a_stop", no_wake_after_a_stop),
    (
        "a_call_that_faults_a_group_s_thread_is_on_the_front_s_tape",
        a_call_that_faults_a_group_s_thread_is_on_the_front_s_tape,
    ),
    ("a_call_of_no_open_resource_faults_the_front", a_call_of_no_open_resource_faults_the_front),
    ("a_fault_in_the_hub_stops_with_every_tape_written", a_fault_in_the_hub_stops_with_every_tape_written),
    ("a_hand_in_that_waits_on_the_front_wakes_it", a_hand_in_that_waits_on_the_front_wakes_it),
    ("health_lends_sixteen_rooms_and_its_mark_moves", health_lends_sixteen_rooms_and_its_mark_moves),
];

/// The number of the `k`-th open after `orders` and those beside it.
fn nth(k: u64) -> u64 {
    1 + beside().len() as u64 + k
}

/// The thread of each of an open resource's groups, once it is placed: at
/// the take after its id is named (spec/HEAL.md 2.3, "The wait").
fn seats(s: &Server, number: u64) -> Result<[usize; 2], String> {
    let mut room = Room::new(1 << 20);
    let end = Instant::now() + Duration::from_secs(10);
    let at = loop {
        if let Some(at) = s.seats(number) {
            break at;
        }
        check!(Instant::now() < end, "no open {number}");
        if s.woke() {
            let _ = s.turn(&mut room);
        }
        thread::sleep(Duration::from_millis(2));
    };
    Ok(at.map(|t| usize::try_from(t).unwrap()))
}

/// A group of open `number` whose thread is not `held`: a partition of it,
/// and whether its thread is `waits`, the one with a lapse of its own to
/// apply, which holds no attempt back until then (spec/SHELL.md 2.15).
fn free(s: &Server, number: u64, held: usize, waits: usize) -> Result<(String, bool), String> {
    let at = seats(s, number)?;
    let g = usize::from(at[0] == held || (at[0] == waits && at[1] != held));
    Ok((part(u16::try_from(g).unwrap()), at[g] == waits))
}

/// What an attempt of a session whose lapse is between its phases is told
/// meanwhile: `done` on the thread that waits, its `own`, and nothing on
/// another.
fn between(own: bool) -> Vec<u8> {
    if own {
        vec![DONE]
    } else {
        vec![]
    }
}

/// Of the held attempt and the late one, the ones tried: the late one only
/// when its resource is `up`.
fn tried<T>(up: bool, list: [T; 2]) -> Vec<T> {
    list.into_iter().take(1 + usize::from(up)).collect()
}

/// Holds the thread of `stats` between its line read and its inbox take
/// until it is let go ([`let_go`]), at most 10 s.
fn hold(stats: &Stats) -> Result<(), String> {
    stats.gap.store(1, Ordering::Release);
    held(stats, 2)
}

/// The thread of `stats` holds, its switch at `at`.
fn held(stats: &Stats, at: u64) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(10);
    while stats.gap.load(Ordering::Acquire) != at {
        check!(Instant::now() < end, "a thread never held");
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Lets a held thread go: an error when its hold ran out before.
fn let_go(stats: &Stats) -> Result<(), String> {
    let was = stats.gap.swap(0, Ordering::AcqRel);
    check!(was == 2, "the hold ran out before the row let it go");
    Ok(())
}

/// Takes for `ms`, or until `what` holds of the items so far.
pub fn takes(s: &Server, room: &mut Room, ms: u64, what: impl Fn(&[(u8, Vec<u8>)]) -> bool) -> Vec<(u8, Vec<u8>)> {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut got = Vec::new();
    while !what(&got) && Instant::now() < end {
        got.append(&mut take(s, room));
        thread::sleep(Duration::from_millis(2));
    }
    got
}

fn kinds(items: &[(u8, Vec<u8>)], of: &[u8]) -> Vec<u8> {
    items.iter().map(|i| i.0).filter(|k| of.contains(k)).collect()
}

/// An `ASK` message, ask `n`: write `number` of `stream` to `[key]` of
/// resource `name`, a value or, with none, a remove, to the resource's
/// `id`, or with a check of the resource when it is not given.
fn write_to(
    n: u64,
    name: &str,
    key: &[&str],
    (stream, number): (u64, u64),
    value: Option<i32>,
    id: Option<[u8; 16]>,
) -> Vec<u8> {
    let mut m = Vec::new();
    let mut h = head(n, AskKind::Write, stream, number, NO_PATH, 1);
    h.resource = id.unwrap_or([0; 16]);
    h.check = id.is_none().then_some(Check { name, version: 1, incarnation: 0 });
    write_under(&mut m, &h, key, value.map(Value::Int).as_ref(), Guard::None);
    m
}

/// The id the store beside `dir` founded for `name` (spec/HEAL.md 2.3).
fn id(dir: &Scratch, name: &str) -> Option<[u8; 16]> {
    Some(super::scratch::founded(dir.path(), "shop", name))
}

/// Each server's place among the members as an answer names them, in
/// rising peer id: made from its root's id.
fn places(servers: &[Server]) -> Vec<u8> {
    let peers: Vec<u64> = servers.iter().map(|s| kernel::members::peer_id(&s.member())).collect();
    let rank = |p: u64| peers.iter().filter(|&&q| q < p).count();
    peers.iter().map(|&p| u8::try_from(rank(p)).unwrap()).collect()
}

/// The stats of each kernel thread, by number.
fn stats(s: &Server) -> Vec<Arc<Stats>> {
    s.views().into_iter().map(|v| v.stats).collect()
}

/// Waits until each thread has stepped two more ticks: what it published
/// then is no older than this call, and what it had in hand is posted.
fn two_ticks(s: &Server) -> Result<(), String> {
    let ticks = |st: &Arc<Stats>| st.ticks.load(Ordering::Acquire);
    let from: Vec<u64> = stats(s).iter().map(ticks).collect();
    let end = Instant::now() + Duration::from_secs(10);
    while stats(s).iter().zip(&from).any(|(st, from)| ticks(st) < from + 2) {
        check!(Instant::now() < end, "a thread steps no tick");
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

fn an_answer_names_both_groups_leaders_after_one_changes() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = Scratch::cluster(3);
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        let mut o = opts(dir, &hosts, me, &halts);
        o.raft.transfer = Some((kernel::Dials::EVERY_GROUP, 0));
        started.push(Server::start(o).map_err(|e| e.to_string())?);
    }
    let place = places(&started);
    let mut room = Room::new(1 << 20);
    for s in &started {
        open(s, "orders");
    }
    let mut c = Client::new(&hosts[1]);
    let mut n = 0;
    // Asks to both groups of server 1 until each is told `done`: the
    // leaders each of those answers names.
    let mut named = |servers: &[&Server], room: &mut Room, round: u64| -> Result<Vec<Vec<u8>>, String> {
        let mut out = Vec::new();
        for g in 0..2u16 {
            let (p, row) = (part(g), format!("r{round}"));
            let mut done = false;
            for _ in 0..400 {
                n += 1;
                c.send(&sealed(&write_to(n, "orders", &[&p, &row], (100 * round + u64::from(g), 1), Some(1), None)));
                check!(turn_all(servers, room, 10_000, || !c.codes(n).is_empty()), "ask {n} is answered");
                done = c.codes(n) == [DONE];
                if done {
                    break;
                }
                let _ = turn_all(servers, room, 25, || false);
            }
            check!(done, "round {round}: a write to group {g} told {:?}", c.codes(n));
            out.append(&mut c.leaders(n));
        }
        Ok(out)
    };
    let lead = |s: &Server| leads(s);
    {
        let servers: Vec<&Server> = started.iter().collect();
        check!(turn_all(&servers, &mut room, 20_000, || lead(servers[0])), "server 0 leads both groups");
        // The word between the threads is one step old at most.
        let _ = turn_all(&servers, &mut room, 200, || false);
        let before = named(&servers, &mut room, 1)?;
        let l = place[0];
        check!(before == [[l, l], [l, l]], "each group's answer names {before:?}, the leader of both {l}");
    }
    // Both groups' leader stops, and the two others elect.
    check!(started.remove(0).stop(), "a clean stop");
    let servers: Vec<&Server> = started.iter().collect();
    let led = |g: usize| servers.iter().position(|s| s.stats().leads[g].load(Ordering::Acquire));
    check!(turn_all(&servers, &mut room, 20_000, || led(0).is_some() && led(1).is_some()), "both groups led again");
    let _ = turn_all(&servers, &mut room, 200, || false);
    let after = named(&servers, &mut room, 2)?;
    let want: Vec<u8> = (0..2).map(|g| led(g).map_or(254, |s| place[s + 1])).collect();
    check!(after == [want.clone(), want.clone()], "after the leader's stop each names {after:?}, not {want:?}");
    for s in started {
        check!(s.stop(), "a clean stop");
    }
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_closed_open_s_word_does_nothing_after_the_reopen() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let mut n = 0;
    // A word that names a leader no one has, of the open `resource`.
    let word = |resource: u64, at: [usize; 2]| {
        for g in 0..2u16 {
            let group = Group { resource: super::scratch::founded(dir.path(), "shop", "orders"), group: g };
            let mut body = Vec::new();
            put_hand(&mut body, &Hand::Leader { resource, group, term: 1 << 40, leader: 9 });
            s.hand(at[1 - usize::from(g)] as u64, body);
        }
    };
    let mut named = |room: &mut Room, stream: u64| -> Result<Vec<Vec<u8>>, String> {
        let mut out = Vec::new();
        for g in 0..2u16 {
            let p = part(g);
            let code = told(&s, &mut c, room, &mut n, |a| {
                write_to(a, "orders", &[&p, "r"], (stream + u64::from(g), 1), Some(1), None)
            })?;
            check!(code == DONE, "a write to group {g} told {code}");
            out.append(&mut c.leaders(n));
        }
        Ok(out)
    };
    let _ = named(&mut room, 0x10)?;
    let _ = s.call(Call::Close { resource: 1 });
    let again = open(&s, "orders");
    check!(again == nth(1), "the reopen's number is {again}");
    let at = seats(&s, again)?;
    // Each half leads again and has told the other, then the closed open's.
    let _ = named(&mut room, 0x18)?;
    let _ = turn_all(&[&s], &mut room, 100, || false);
    word(1, at);
    let _ = turn_all(&[&s], &mut room, 300, || false);
    let after = named(&mut room, 0x20)?;
    // The row bites: the same word with the reopen's number is taken.
    word(again, at);
    let _ = turn_all(&[&s], &mut room, 100, || false);
    let taken = named(&mut room, 0x30)?;
    check!(s.stop(), "a clean stop");
    check!(after == [[0, 0], [0, 0]], "after the closed open's word the answers name {after:?}");
    check!(taken != after, "the word of the open's own number changed no answer: the row sees nothing");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

/// A session whose lease row is in `#sessions`' group 0.
const SESSION: u64 = 0x1234_5678;

/// A lone server with `orders` and `#sessions` open and led, `SESSION`'s
/// lease written, and then removed with a thread of `orders` held: a
/// lapse between its two phases.
struct Between {
    s: Server,
    /// The client that wrote the lease and removed it.
    c: Client,
    room: Room,
    /// The number of `#sessions`' open.
    sessions: u64,
    /// The thread of `#sessions`' group 0, which waits to apply.
    waits: usize,
    /// The thread held, and its stats: of `orders`' two the one that is not
    /// `waits`, group 1's when neither is.
    held: usize,
    one: Arc<Stats>,
    /// The last ask number.
    n: u64,
}

fn between_the_phases(dir: &Scratch, halts: &Halts) -> Result<Between, String> {
    let (s, hosts, mut room) = one_server(dir, halts)?;
    let sessions = open(&s, "#sessions");
    check!(sessions == nth(1), "`#sessions` is open {sessions}");
    let (waits, orders) = (seats(&s, sessions)?[0], seats(&s, 1)?);
    let held = if orders[1] == waits { orders[0] } else { orders[1] };
    let mut c = Client::new(&hosts[0]);
    let mut n = 0;
    let lease = format!("{SESSION:016x}");
    let code = told(&s, &mut c, &mut room, &mut n, |a| {
        write_to(a, "#sessions", &[&lease], (SESSION, 1), Some(1), id(dir, "#sessions"))
    })?;
    check!(code == DONE, "the lease told {code}");
    // Both `#sessions`' groups led and quiet, so nothing else waits.
    let _ = turn_all(&[&s], &mut room, 300, || false);
    let one = Arc::clone(&stats(&s)[held]);
    hold(&one)?;
    n += 1;
    c.send(&sealed(&write_to(n, "#sessions", &[&lease], (0x77, 1), None, id(dir, "#sessions"))));
    // The remove is told at its commit; its apply waits, form 2 out.
    check!(turn_all(&[&s], &mut room, 5_000, || c.codes(n) == [DONE]), "the lease's remove told {:?}", c.codes(n));
    thread::sleep(Duration::from_millis(200));
    Ok(Between { s, c, room, sessions, waits, held, one, n })
}

fn a_lapse_waits_until_every_thread_holds_it() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let Between { s, mut c, mut room, waits, held: slow, one, n: remove, .. } = between_the_phases(&dir, &halts)?;
    // An attempt at a thread that holds the session, and one at a resource
    // opened meanwhile: a thread made for it is told by form 4.
    let number = open(&s, "later");
    check!(number == nth(2), "`later` is open {number}");
    let ((p, own), (q, own_late)) = (free(&s, 1, slow, waits)?, free(&s, number, slow, waits)?);
    let at = seats(&s, number)?;
    let there = at.contains(&waits);
    // A resource comes up through its home group (spec/HEAL.md 2.3,
    // `growth.5`): on two shared threads its home may be the held one, and
    // then no group of it is led until the thread goes on.
    let up = at[0] != slow;
    check!(up || !beside().is_empty(), "`later`'s home is on the held thread under `group`");
    let (held, late) = (remove + 1, remove + 2);
    // Another session's write before each says its group is led, and one
    // behind it that its thread has stepped it.
    let mut n = remove + 10;
    for (name, p, ask) in tried(up, [("orders", &p, held), ("later", &q, late)]) {
        for number in 1..3 {
            let code = told(&s, &mut c, &mut room, &mut n, |a| {
                write_to(a, name, &[p, "y"], (0x99, number), Some(1), id(&dir, name))
            })?;
            check!(code == DONE, "another session's write to {name} told {code}");
            if number == 1 {
                c.send(&sealed(&write_to(ask, name, &[p, "x"], (SESSION, 1), Some(1), id(&dir, name))));
            }
        }
    }
    let early = tried(up, [c.codes(held), c.codes(late)]);
    let_go(&one)?;
    let all = || tried(up, [held, late]).iter().all(|&a| !c.codes(a).is_empty());
    check!(turn_all(&[&s], &mut room, 10_000, all), "the attempts held are answered");
    let _ = turn_all(&[&s], &mut room, 100, || false);
    let codes = tried(up, [c.codes(held), c.codes(late)]);
    // A resource opened after the lapse applied refuses the session too:
    // a thread made for it by form 4's lapsed set.
    let number = open(&s, "last");
    check!(number == nth(3), "`last` is open {number}");
    seats(&s, number)?;
    let code = told(&s, &mut c, &mut room, &mut n, |a| {
        write_to(a, "last", &[&p, "x"], (SESSION, 1), Some(1), id(&dir, "last"))
    })?;
    check!(s.stop(), "a clean stop");
    // The thread that waits judges as before until it applies the lapse.
    let want = tried(up, [own, own_late].map(between));
    check!(early == want, "told between the phases (held, late): {early:?}, not {want:?}");
    let want = tried(up, [own, own_late].map(|o| vec![if o { DONE } else { LAPSED }]));
    check!(codes == want, "told after (held, late): {codes:?}, not {want:?}");
    check!(code == LAPSED, "an attempt at a resource opened after the lapse told {code}");
    // Every other thread held it before `#sessions`' own applied it, and
    // heard once it had. Shared, the threads are all there by then, and
    // `#sessions`' group 1's may hold a resource too.
    let shared = !beside().is_empty();
    for (t, ev) in threads_events(dir.path())? {
        let forms: Vec<u32> =
            ev.iter().filter(|e| e.0 == kind::HAND && [2, 3, 4, 7].contains(&e.1)).map(|e| e.1).collect();
        let want: &[u32] = match t {
            // Told of its own lapse too, by the open of `later` there.
            _ if t == waits as u64 && there => &[3, 7],
            _ if t == waits as u64 => &[3],
            _ if shared => &[2, 7],
            0..=2 => &[2, 7],
            4 => &[],
            5 | 6 => &[4, 7],
            _ => &[4],
        };
        // Form 4 with two empty lists is no lapse: a thread made before.
        let seen: Vec<u32> = if shared || t < 5 { forms.into_iter().filter(|&f| f != 4).collect() } else { forms };
        check!(seen == want, "thread {t}'s hand-offs of the lapse: {seen:?}, not {want:?}");
    }
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_close_of_the_sessions_lets_the_held_attempts_go() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let Between { s, mut c, mut room, sessions, waits, held: slow, one, n: remove, .. } =
        between_the_phases(&dir, &halts)?;
    let (p, own) = free(&s, 1, slow, waits)?;
    let first = remove + 1;
    c.send(&sealed(&write_to(first, "orders", &[&p, "x"], (SESSION, 1), Some(1), id(&dir, "orders"))));
    let _ = turn_all(&[&s], &mut room, 200, || false);
    let early = c.codes(first);
    let _ = s.call(Call::Close { resource: sessions });
    // The held thread owes its word still: the close lets go without it.
    let judged = turn_all(&[&s], &mut room, 5_000, || !c.codes(first).is_empty());
    let_go(&one)?;
    let next = remove + 2;
    c.send(&sealed(&write_to(next, "orders", &[&p, "x"], (SESSION, 2), Some(2), id(&dir, "orders"))));
    let goes_on = turn_all(&[&s], &mut room, 5_000, || !c.codes(next).is_empty());
    check!(s.stop(), "a clean stop");
    check!(early == between(own), "the attempt is told {early:?} between the phases");
    check!(judged && c.codes(first) == [DONE], "the held attempt after the close: {:?}", c.codes(first));
    check!(goes_on && c.codes(next) == [DONE], "the session's next: {:?}", c.codes(next));
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_word_before_the_close_of_the_sessions_applies() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let Between { s, mut c, mut room, sessions, waits, held: slow, one, n: remove, .. } =
        between_the_phases(&dir, &halts)?;
    let (p, own) = free(&s, 1, slow, waits)?;
    let first = remove + 1;
    c.send(&sealed(&write_to(first, "orders", &[&p, "x"], (SESSION, 1), Some(1), id(&dir, "orders"))));
    let _ = turn_all(&[&s], &mut room, 200, || false);
    let early = c.codes(first);
    // `#sessions`' group 0's thread, which waits to apply, is held; then
    // the last thread says its word, which goes on the held one's queue.
    let sender = Arc::clone(&stats(&s)[waits]);
    hold(&sender)?;
    let_go(&one)?;
    thread::sleep(Duration::from_millis(300));
    let _ = s.call(Call::Close { resource: sessions });
    thread::sleep(Duration::from_millis(300));
    let at_close = c.codes(first);
    let_go(&sender)?;
    let judged = turn_all(&[&s], &mut room, 5_000, || !c.codes(first).is_empty());
    let _ = turn_all(&[&s], &mut room, 100, || false);
    let after = c.codes(first);
    check!(s.stop(), "a clean stop");
    check!(early == between(own), "the attempt is told {early:?} between the phases");
    check!(at_close == between(own), "the attempt is told {at_close:?} at the close, before the word applied");
    let want = if own { DONE } else { LAPSED };
    check!(judged && after == [want], "the held attempt after the word and the close: {after:?}, not {want}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_resource_opens_once_and_no_call_comes_before_it() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let _ = s.call(Call::Close { resource: 1 });
    let _ = turn_all(&[&s], &mut room, 300, || false);
    // Group 0's thread, the home, held: group 1's half waits on its queue.
    let home = Arc::clone(&stats(&s)[1]);
    hold(&home)?;
    let number = open(&s, "orders");
    let mut m = Vec::new();
    call(&mut m, 500, 1, 1);
    // Group 1 leads once a write to it is `done`; then the call.
    let mut n = 0;
    let mut got = Vec::new();
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        n += 1;
        let mut w = Vec::new();
        write_row(&mut w, n, (0x500, 1), (1, "w"));
        c.send(&sealed(&w));
        while c.codes(n).is_empty() && Instant::now() < end {
            got.append(&mut take(&s, &mut room));
            thread::sleep(Duration::from_millis(2));
        }
        check!(Instant::now() < end, "group 1 never led");
        if c.codes(n) == [DONE] {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    c.send(&sealed(&m));
    got.append(&mut takes(&s, &mut room, 300, |_| false));
    let early = kinds(&got, &[2, 10]);
    let_go(&home)?;
    let after = takes(&s, &mut room, 10_000, |i| i.iter().any(|x| x.0 == 2));
    let rest = takes(&s, &mut room, 200, |_| false);
    check!(s.stop(), "a clean stop");
    check!(early.is_empty(), "with one half of the open the takes gave {early:?}");
    check!(kinds(&after, &[2, 10]) == [10, 2], "then {:?}, not kind 10 and the call", kinds(&after, &[2, 10]));
    check!(kinds(&rest, &[2, 10]).is_empty(), "and again {:?}", kinds(&rest, &[2, 10]));
    let opened = after.iter().find(|i| i.0 == 10).map(|i| Reader::new(&i.1).varint());
    check!(opened == Some(Ok(number)), "kind 10 names {opened:?}, not {number}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_fresh_point_waits_for_both_halves() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, _hosts, mut room) = one_server(&dir, &halts)?;
    let all = stats(&s);
    let points = |i: &[(u8, Vec<u8>)]| -> Vec<(u64, u8)> {
        i.iter()
            .filter(|x| x.0 == 12)
            .map(|x| {
                let mut r = Reader::new(&x.1);
                (r.varint().unwrap(), r.u8().unwrap())
            })
            .collect()
    };
    let _ = takes(&s, &mut room, 100, |_| false);
    let mut seen = Vec::new();
    for (k, late) in [(1u64, &all[2]), (2, &all[1])] {
        hold(late)?;
        let number = s.call(Call::Fresh { resource: 1 }).line;
        check!(number == k, "point {number}, not {k}");
        let early = points(&takes(&s, &mut room, 300, |_| false));
        let_go(late)?;
        let after = points(&takes(&s, &mut room, 5_000, |i| i.iter().any(|x| x.0 == 12)));
        seen.push((early, after));
    }
    let rest = points(&takes(&s, &mut room, 100, |_| false));
    check!(s.stop(), "a clean stop");
    let want = [(vec![], vec![(1, 0)]), (vec![], vec![(2, 0)])];
    check!(seen == want, "each point's ends with a half on its way, and after: {seen:?}");
    check!(rest.is_empty(), "and again: {rest:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

/// Call 1's entry of an own ask: local link 0, then the whole message.
fn own(link: u32, message: &[u8]) -> Vec<u8> {
    [&link.to_le_bytes()[..], message].concat()
}

fn a_take_of_two_threads_is_one_list_in_any_room() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, _, mut room) = one_server(&dir, &halts)?;
    let _ = s.call(Call::Listen { resource: 1, on: true, fields: vec![0] });
    let _ = takes(&s, &mut room, 300, |_| false);
    let mut rounds = Vec::new();
    let mut size = 1usize << 20;
    for round in 1..4u64 {
        // Two own asks in each group, in one hand-in, so one batch a group
        // and one step that applies and answers it: the take its thread
        // makes ahead holds them all (spec/ROWSTORE.md part 2). No take
        // until both groups have applied them. The first round's rows are
        // read again (kind 8), since nothing listened when the window
        // before them opened.
        let applied = |g: usize| s.stats().applied[g].load(Ordering::Acquire);
        // Nothing older is left: a thread makes no take ahead while one of
        // its own waits.
        two_ticks(&s)?;
        while !take(&s, &mut room).is_empty() {
            two_ticks(&s)?;
        }
        let from = [applied(0), applied(1)];
        let mut entries = Vec::new();
        for g in 0..2u16 {
            let p = part(g);
            for (j, row) in [(0, "own"), (1, "two")] {
                let k = 10 * round + 2 * u64::from(g) + j;
                entries.extend(own(0, &write_to(k, "orders", &[&p, row], (0x600 + k, 1), Some(1), id(&dir, "orders"))));
            }
        }
        let _ = s.call(Call::HandIn(entries));
        let end = Instant::now() + Duration::from_secs(10);
        while applied(0) == from[0] || applied(1) == from[1] {
            check!(Instant::now() < end, "round {round}: the writes are applied");
            thread::sleep(Duration::from_millis(1));
        }
        two_ticks(&s)?;
        let mut got = Vec::new();
        let mut lent = Room::new(size);
        let mut n = 0;
        loop {
            let i = take(&s, &mut lent);
            n += 1;
            let more = i.last().is_some_and(|x| x.0 == 13);
            got.extend(i.into_iter().filter(|x| x.0 != 13));
            if !more {
                break;
            }
        }
        // The last round's room holds an item of one group's two notices,
        // with its head and kind 13, and no more.
        if round == 2 {
            size = got.iter().map(|x: &(u8, Vec<u8>)| x.1.len()).max().unwrap_or(0) + 10;
        }
        rounds.push((kinds(&got, &[7, 8, 9]), got, n));
    }
    check!(s.stop(), "a clean stop");
    // Shared, what a neighbour did since may have opened a thread's window
    // again after the listen, and its group then sends notices.
    let first = &rounds[0].0;
    let read_again = |k: &u8| *k == 8 || (*k == 7 && !beside().is_empty());
    check!(
        first.len() == 6 && first[..2].iter().all(read_again) && first[2..] == [9; 4],
        "the first window: {first:?}"
    );
    check!(rounds[1].0 == [7, 7, 9, 9, 9, 9], "a wide take's items: {:?}", rounds[1].0);
    check!(rounds[1].2 == 1 && rounds[2].2 > 1, "takes: a wide room {}, a small {}", rounds[1].2, rounds[2].2);
    // In any room: the two groups' notices side by side, whole, then the
    // own answers.
    let mut said = Vec::new();
    for (k, got, _) in &rounds[1..] {
        let mut groups: Vec<(u8, Vec<u8>)> = Vec::new();
        for i in got.iter().filter(|x| x.0 == 7) {
            match groups.last_mut() {
                Some(g) if g.0 == i.1[16] => g.1.extend(&i.1[18..]),
                _ => groups.push((i.1[16], i.1[18..].to_vec())),
            }
        }
        check!(groups.iter().map(|g| g.0).eq([0, 1]), "the notices' groups: {groups:?}");
        check!(k[k.len() - 4..] == [9; 4] && !k[..k.len() - 4].contains(&9), "own answers come last: {k:?}");
        said.push(groups.iter().map(|g| g.1.len()).collect::<Vec<_>>());
    }
    check!(said[0] == said[1], "each group's notices in a wide room {:?} bytes, in a small {:?}", said[0], said[1]);
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_start_reads_the_journal_once_for_both_groups() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let mut room = Room::new(1 << 20);
    let mut read = Vec::new();
    let mut codes = Vec::new();
    for life in 0..2u64 {
        let s = Server::start(opts(&dir, &hosts, 0, &halts)).map_err(|e| e.to_string())?;
        let mut number = open(&s, "orders");
        let mut c = Client::new(&hosts[0]);
        let mut n = 0;
        for open_no in 0..2u64 {
            check!(turn_all(&[&s], &mut room, 10_000, || leads(&s)), "the server leads both groups");
            // A row of each group written by the open before, guarded as
            // new, is there; then one of this open's.
            let k = 2 * life + open_no;
            for g in 0..2u16 {
                for of in [k.checked_sub(1), Some(k)].into_iter().flatten() {
                    let (row, stream) = (format!("r{of}"), 0x800 + 100 * k + 10 * of + u64::from(g));
                    let code = told(&s, &mut c, &mut room, &mut n, |a| {
                        let mut m = Vec::new();
                        write_row(&mut m, a, (stream, 1), (g, &row));
                        m
                    })?;
                    codes.push((of == k, code));
                }
            }
            // Both groups judged a write, so both restores are in.
            read.push(s.reads());
            if open_no == 0 {
                let _ = s.call(Call::Close { resource: number });
                number = open(&s, "orders");
                let _ = turn_all(&[&s], &mut room, 50, || false);
            }
        }
        check!(s.stop(), "a clean stop");
    }
    // Each life: its take's one pass, whose rows the first open's two
    // restores take; then one pass for the reopen's two.
    check!(read == [1, 2, 1, 2], "the passes over the table's lines after each open: {read:?}, not once an open");
    let bad: Vec<&(bool, u8)> =
        codes.iter().filter(|(new, code)| *code != if *new { DONE } else { kernel::judge::CONFLICT }).collect();
    check!(bad.is_empty(), "a row guarded as new (new, code): {bad:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn no_wake_after_a_stop() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let mut o = opts(&dir, &hosts, 0, &halts);
    // The wake as the addon makes it: a value that lives until the last
    // thread that can call it has let it go.
    let wakes = Arc::new(AtomicU64::new(0));
    let w = Arc::clone(&wakes);
    let main = ::io::kthread::unpark(thread::current());
    o.wake = Some(Box::new(move || {
        w.fetch_add(1, Ordering::AcqRel);
        main();
    }));
    let s = Server::start(o).map_err(|e| e.to_string())?;
    open(&s, "orders");
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 10_000, || leads(&s)), "the server leads both groups");
    let last = Arc::clone(&stats(&s)[2]);
    last.gap.store(3, Ordering::Release);
    held(&last, 4)?;
    let stopper = thread::spawn(move || {
        let clean = s.stop();
        // Read as the stop returns: the wake's count, and who holds it.
        (clean, wakes.load(Ordering::Acquire), Arc::strong_count(&wakes), wakes)
    });
    thread::sleep(Duration::from_millis(300));
    let waited = !stopper.is_finished();
    last.gap.store(0, Ordering::Release);
    let (clean, at, held, wakes) = stopper.join().map_err(|_| "the stop panicked")?;
    thread::sleep(Duration::from_millis(100));
    check!(waited, "the stop returned while a kernel thread ran");
    check!(clean, "a clean stop");
    check!(last.tape_closed.load(Ordering::Acquire), "the held thread did not end");
    check!(held == 1, "after the stop {held} hold the wake, not this thread alone");
    check!(wakes.load(Ordering::Acquire) == at, "a wake after the stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

/// Whether every kernel thread ends within 20 s.
fn ends(s: &Server) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while !s.ended() && Instant::now() < end {
        thread::sleep(Duration::from_millis(2));
    }
    s.ended()
}

/// The last kinds, `n` at most, on each thread's tape, by thread, but what
/// a thread may step at any time between its last input and its halt: ticks,
/// and the disk's free space, posted when any program on the disk moves it.
fn last_kinds(dir: &Scratch, n: usize) -> Result<Vec<Vec<(u8, u32)>>, String> {
    let of = |e: &[Seen]| {
        let mut k: Vec<_> =
            e.iter().rev().skip_while(|x| matches!(x.0, kind::TICK | kind::FREE)).take(n).map(|x| (x.0, x.1)).collect();
        k.reverse();
        k
    };
    Ok(threads_events(dir.path())?.iter().map(|(_, e)| of(e)).collect())
}

fn a_call_that_faults_a_group_s_thread_is_on_the_front_s_tape() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, _hosts, mut room) = one_server(&dir, &halts)?;
    let _ = turn_all(&[&s], &mut room, 100, || false);
    // An own ask on local link 1, which group 0's Node faults on. A hand-in
    // is queued and no more, so the call itself comes back.
    let entries = own(1, &write_to(1, "orders", &[&part(0), "x"], (0x61, 1), Some(1), id(&dir, "orders")));
    // The front is held past its line read until the fault, so no pass of
    // its own steps the record left for it.
    let front = Arc::clone(&stats(&s)[0]);
    hold(&front)?;
    let _ = s.call(Call::HandIn(entries));
    thread::sleep(Duration::from_millis(200));
    let_go(&front)?;
    check!(ends(&s), "a kernel thread did not end at the fault");
    drop(s);
    let h = halted(&halts);
    check!(h.len() == 1 && h[0].contains("an own ask on local link 1"), "the halts: {h:?}");
    let last = last_kinds(&dir, 1)?;
    check!(last[1] == [(kind::HAND_IN, 0)], "group 0's tape ends with {:?}", last[1]);
    check!(last[0] == [(kind::CALL, 1)], "the front's tape ends with {:?}, not the call's record", last[0]);
    Ok(())
}

/// A call of no open resource: its name, SHAPES 10.1's number, the tape
/// kind of its record, and the call.
type Unopened = (&'static str, u32, u8, fn() -> Call);

fn a_call_of_no_open_resource_faults_the_front() -> Result<(), String> {
    let calls: [Unopened; 4] = [
        ("read", 6, kind::READ, || Call::Read { resource: 9, form: 4, operands: Vec::new(), room: Room::new(64) }),
        ("listen", 7, kind::LISTEN, || Call::Listen { resource: 9, on: true, fields: vec![0] }),
        ("close", 8, kind::OPEN, || Call::Close { resource: 9 }),
        ("fresh point", 9, kind::FRESH, || Call::Fresh { resource: 9 }),
    ];
    for (what, number, tape, make) in calls {
        let dir = Scratch::new();
        let halts: Halts = Arc::default();
        let (s, _hosts, _room) = one_server(&dir, &halts)?;
        // The call waits for the front, which never answers: this thread's
        // call unwinds once every kernel thread has ended.
        let out = quietly(|| s.call(make()).line);
        check!(out.is_err(), "a {what} of no open resource gave {out:?}");
        check!(ends(&s), "{what}: a kernel thread did not end at the fault");
        drop(s);
        let h = halted(&halts);
        check!(h.len() == 1 && h[0].starts_with("Fault("), "{what}: the halts: {h:?}");
        let last = last_kinds(&dir, 2)?;
        let want = [(kind::CALL, number), (tape, 0)];
        check!(last[0] == want, "{what}: the front's tape ends with {:?}, not {want:?}", last[0]);
    }
    Ok(())
}

/// Runs `f`, its panic caught and not printed.
fn quietly<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|p| {
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(ToString::to_string))
            .unwrap_or_default()
    })
}

fn a_fault_in_the_hub_stops_with_every_tape_written() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    // The halt reads each thread's tape on disk as it is called.
    let at_halt: Arc<Mutex<Option<BTreeMap<u64, u64>>>> = Arc::default();
    let (h, a, folder) = (Arc::clone(&halts), Arc::clone(&at_halt), dir.path().to_path_buf());
    let o = Opts {
        halt: Box::new(move |x| {
            *a.lock().unwrap_or_else(PoisonError::into_inner) = Some(tape_bytes(&folder));
            h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"));
        }),
        ..opts(&dir, &hosts, 0, &halts)
    };
    let (s, mut room) = started(o)?;
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(2) == [DONE]), "the writes are done");
    // Group 1's thread, told to nobody's take, holds for half a second
    // from here; the answer to an own ask at group 0's thread is waiting,
    // more than a take of 1 byte holds.
    let _ = takes(&s, &mut room, 300, |_| false);
    let late = Arc::clone(&stats(&s)[2]);
    hold(&late)?;
    let _ =
        s.call(Call::HandIn(own(0, &write_to(1, "orders", &[&part(0), "x"], (0x61, 1), Some(1), id(&dir, "orders")))));
    thread::sleep(Duration::from_millis(100));
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        let_go(&late)
    });
    let out = quietly(|| {
        let mut small = Room::new(1);
        while take(&s, &mut small).is_empty() {
            thread::sleep(Duration::from_millis(2));
        }
    });
    let why = out.err().unwrap_or_default();
    release.join().map_err(|_| "the release panicked")??;
    check!(ends(&s), "a kernel thread did not end at the fault");
    let then = at_halt.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default();
    drop(s);
    let now = tape_bytes(dir.path());
    check!(then == now, "at the halt the tapes held {then:?}, at the end {now:?}: a thread had not handed its tape");
    let h = halted(&halts);
    check!(!why.is_empty() && h.len() == 1, "the take's panic {why:?}, the halts {h:?}");
    check!(h[0].starts_with("Fault(") && h[0].contains("cannot hold the next item"), "the halt: {h:?}");
    let ev = threads_events(dir.path())?;
    check!(ev.len() == 3, "{} threads' tapes, not 3", ev.len());
    let last = last_kinds(&dir, 1)?;
    check!(last[0] == [(kind::CALL, 2)], "the front's tape ends with {:?}, not the take's record", last[0]);
    for (t, e) in &ev[1..] {
        let gathers = e.iter().filter(|x| x.0 == kind::HAND && x.1 == 12).count();
        check!(gathers > 0, "thread {t}'s tape holds no gather");
    }
    // The take's gather was made ahead, so a tape ends at the take's form
    // 25, or at the gather when the halt came before it (spec/ROWSTORE.md
    // part 2).
    let at_take = |e: &Vec<(u8, u32)>| e[..] == [(kind::HAND, 12)] || e[..] == [(kind::HAND, 25)];
    check!(last.iter().any(at_take), "no tape ends at the take: {last:?}");
    Ok(())
}

/// `o`'s server with `orders` open and led, and this thread's room.
fn started(o: Opts) -> Result<(Server, Room), String> {
    let s = Server::start(o).map_err(|e| e.to_string())?;
    open(&s, "orders");
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 10_000, || leads(&s)), "the server leads both groups");
    Ok((s, room))
}

fn a_hand_in_that_waits_on_the_front_wakes_it() -> Result<(), String> {
    const CALLS: u64 = 21;
    const TICK: Duration = Duration::from_millis(50);
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let mut o = opts(&dir, &hosts, 0, &halts);
    // A tick long enough that a busy box does not reach half of it.
    o.run.tick_ns = 50_000_000;
    let (s, mut room) = started(o)?;
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    for ask in 1..=CALLS {
        root_call(&mut m, ask);
    }
    c.send(&sealed(&m));
    let calls = |g: &[(u8, Vec<u8>)]| g.iter().filter(|i| i.0 == 2).count() as u64;
    let got = takes(&s, &mut room, 10_000, |g| calls(g) == CALLS);
    check!(calls(&got) == CALLS, "{} of {CALLS} root calls came up", calls(&got));
    let link = got.iter().find(|i| i.0 == 2).map(|i| u32::from_le_bytes([i.1[0], i.1[1], i.1[2], i.1[3]]));
    let link = link.ok_or("no root call")?;
    // Each hand-in but the last is made while a root call is kept.
    let mut took = Vec::new();
    for ask in 1..CALLS {
        let at = Instant::now();
        let _ = s.call(Call::HandIn(root_end(link, ask)));
        took.push(at.elapsed());
    }
    let _ = s.call(Call::HandIn(root_end(link, CALLS)));
    let answered = turn_all(&[&s], &mut room, 10_000, || c.codes(CALLS) == [DONE]);
    check!(s.stop(), "a clean stop");
    check!(answered, "the last root call was not answered");
    took.sort_unstable();
    let middle = took[took.len() / 2];
    check!(middle < TICK / 2, "the middle hand-in took {middle:?}, of a tick of {TICK:?}: {took:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

/// Call 4: its rows, each its kind and body.
fn health(s: &Server, room: &mut Room) -> Vec<(u8, Vec<u8>)> {
    let a = s.call(Call::Health(std::mem::take(room)));
    *room = a.room.expect("health's room");
    let mut r = Reader::new(room.filled(a.line));
    let mut out = Vec::new();
    while !r.is_done() {
        let kind = r.u8().expect("a row's kind");
        let len = r.varint().expect("a row's length");
        out.push((kind, r.take(len).expect("a row's body").to_vec()));
    }
    out
}

fn health_lends_sixteen_rooms_and_its_mark_moves() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    for k in 2..=8 {
        let n = open(&s, &format!("r{k}"));
        seats(&s, n)?;
    }
    let threads = s.views().len();
    // A thread a group, or no more than the most shared ones.
    let (all, wide) = (16 + 2 * beside().len(), if beside().is_empty() { 17 } else { 1 + holders() });
    let groups = |r: &[(u8, Vec<u8>)]| r.iter().filter(|x| x.0 == 1).count();
    let mark = |r: &[(u8, Vec<u8>)]| Reader::new(&r[0].1).varint().ok().filter(|_| r[0].0 == 3);
    // An open has its threads before they hold its groups.
    let (mut first, end) = (health(&s, &mut room), Instant::now() + Duration::from_secs(10));
    while groups(&first) < all && Instant::now() < end {
        thread::sleep(Duration::from_millis(2));
        first = health(&s, &mut room);
    }
    let at_home = s.rooms();
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    c.send(&sealed(&m));
    let done = turn_all(&[&s], &mut room, 10_000, || c.codes(1) == [DONE]);
    let after = health(&s, &mut room);
    let kept = s.rooms();
    check!(s.stop(), "a clean stop");
    check!(done, "the write is not done");
    check!(threads == wide && groups(&first) == all, "{threads} threads and {} groups' rows", groups(&first));
    let rooms = threads.min(16);
    check!((at_home, kept) == (rooms, rooms), "{at_home} rooms at home after health of {threads} threads, then {kept}");
    let marks = (mark(&first), mark(&after));
    check!(marks.0.is_some() && marks.1 > marks.0, "the journal's mark before and after a write: {marks:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}
