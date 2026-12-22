//! The rows of a kernel thread a group on real queues and sockets
//! (spec/SHELL.md 2.15 item 7; as built at HT4, pick 17): servers in this
//! process under `group`, clients on loopback sockets, each row's
//! number the item's.
//!
//! - (3) `asks_for_both_groups_in_one_frame_are_judged_once_a_group`: one
//!   frame, a write in each group; each is answered once, `done`, and each
//!   group's thread takes the frame in part (kind 25), its own ask alone.
//! - (4) `an_ask_before_the_open_is_refused_by_the_front_and_none_after`:
//!   an ask for a resource not open is answered `wrong-cluster` once; one
//!   sent once call 8 has returned is answered `done`.
//! - (5) `a_call_number_used_again_across_groups_closes_the_link`: path
//!   calls numbered 5 on group 0 and then 5 on group 1, on one link: the
//!   link thread closes it (`links.3`'s second site).
//! - (6) `answers_to_two_threads_forwards_on_one_member_link_reach_each`:
//!   both groups led by server 0 (the transfer's test dial); a client of
//!   server 1 writes to both groups in one frame, and each of server 1's
//!   two threads forwards its ask on the one member link to server 0;
//!   each answer comes back to its own thread, and both are `done`.
//! - (7) `a_thread_made_after_its_links_are_up_holds_them`: three servers
//!   link up first, then open: each group's new thread holds the links
//!   handed over, and both groups elect and answer writes; each group's
//!   thread steps a Tick before anything else (HT4's review fixes, pick
//!   2).
//! - `calls_forwarded_from_two_threads_keep_their_member_link` (HT4's
//!   review fixes, pick 1): both groups led by server 0; a client of
//!   server 1 calls each group in turn, and server 1's two threads
//!   forward the calls, each with its own count, on the one member link.
//!   No link closes `bad-shape` and every call is answered: the link
//!   thread keeps a member link's call numbers a peer thread.
//! - `an_ask_read_after_a_reopen_is_stepped_after_its_open` (HT4's
//!   review fixes, pick 3): `orders` closed; group 0's thread held, by
//!   the test's gap, between a line read and its inbox take; the reopen's
//!   call 8 returns and a write of group 0 is sent; once the thread goes
//!   on, the write is not told `wrong-cluster`: the thread takes its line
//!   queue, the reopen's form 10 in it, before it steps the ask it took.
//! - `an_open_of_a_name_open_gives_its_number` (HT4's review fixes, pick
//!   6): call 8 on `orders`, open already, answers its number, makes no
//!   thread, and both groups answer writes after it.
//! - (15) `a_joined_client_frame_is_read_whole`: answers of both groups'
//!   threads joined into one frame on the client link, each frame read
//!   strictly, its header's version checked (`cluster-version.1`'s `io`
//!   site: off, a joined frame of version 0).
//! - (16) `a_fault_on_a_group_thread_stops_with_every_tape_written`: a
//!   planted panic on a group's thread halts the process `Fault`, and at
//!   the halt every thread's tape holds its events, the others' handed
//!   (`input-recorder.5`'s second site; off, the halt comes first).
//! - (17) `one_wake_until_a_take`: writes on both groups wake the main
//!   thread no more often than it takes, and at most once in 200 ms with
//!   no take (`main-wake.1`'s `io` site).
//! - (18) `a_sub_number_used_again_across_groups_drops_the_old_sub`: sub
//!   5 on group 0, then sub 5 again on group 1, on one link: the old sub
//!   ends with no `END`, and no delta of group 0 follows the new sub's
//!   first picture (pick 9: form 9 to the old thread first).
//! - (20) `every_line_call_is_on_the_front_s_tape_in_order`: each call the
//!   main thread made is a kind 24 record on the front's tape, in order
//!   (`input-recorder.6`'s `io` site).
//!
//! Three rows for plants HT4's review saw stay green (HT4's review fixes,
//! pick 7):
//!
//! - `call_8_returns_once_every_link_thread_holds_the_table`: `orders`
//!   closed; the link threads held by the test's switch (`Links::hold`)
//!   for 300 ms; the reopen's call 8 returns only once they are let go,
//!   and a write sent the moment it returns is not told `wrong-cluster`.
//! - `a_sub_number_used_again_in_one_frame_drops_the_old_sub`: sub 5 on
//!   group 0 and sub 5 on group 1 in one frame, group 0's thread held by
//!   the test's gap: no `END`, and nothing of group 0 for sub 5 once the
//!   new sub's picture came (the rest of the frame waits for form 9).
//! - `an_end_then_a_sub_of_its_number_waits_for_the_old_thread` ("An
//!   `END`, then a `SUB` of its number: the pick"): sub 5 on group 0;
//!   group 0's thread held by the test's gap; `END` of 5 and sub 5 on
//!   group 1 in one frame: no picture of the new sub while the old thread
//!   is held, and nothing of group 0 for sub 5 once it came.
//! - `each_thread_hears_what_its_own_link_sent`: one client link, a sub of
//!   each group, a queue cap of 16 KiB; each group's thread sends it four
//!   times that, and each sub gets every `DELTA` and no `END`: each thread
//!   is told `Sent` for its own bytes.
//! - `a_take_s_record_names_each_thread_it_gathered`: every thread is
//!   gathered as often as the takes' records on the front's tape name it.
//! - `a_late_thread_holds_each_member_s_last_ping`: three servers whose
//!   fronts ping once in 20 s link up, then server 0 alone opens; each
//!   thread it makes holds the last `PING` of both member links.
//! - `a_late_thread_hears_each_link_down`: three servers link up, then
//!   open; server 2 stops; on servers 0 and 1, every thread's tape holds
//!   each link down the front's does, the threads made late too.
//!
//! The rows of HT4's second fix round (spec/SHELL.md 2.15, "HT4's second
//! fix round: the picks"):
//!
//! - `a_stop_with_a_client_leaving_ends_every_thread_as_a_stop` (item 1):
//!   group 0's thread held through the stop by the test's gap at 3, an
//!   ask waiting on its inbox; the front ends, the client leaves and its
//!   link thread ends; the held thread's answer then finds the links'
//!   queue gone, and no thread halts.
//! - `three_servers_stopped_in_a_flood_end_as_stops` (item 1): clients of
//!   each of three servers write to both groups, and each server stops
//!   while they write; no thread halts.
//! - `a_clean_stop_steps_every_part_handed_out` ("The clean stop: the
//!   picks", 3): a kernel thread that takes one input a pass, held while a
//!   client's ten frames of an ask each group come, then a stop: each
//!   thread's tape holds its part of every frame.
//! - `a_clean_stop_hands_out_what_a_link_holds` (picks 1 and 3): the same
//!   with forty frames and inboxes of two items, so that most parts wait
//!   on the link thread when the stop comes.
//! - `a_clean_stop_hands_out_a_frame_that_waits_at_a_sub` (pick 1): a stop
//!   while a frame's last write waits behind a `SUB` whose number is live
//!   at the held thread: the write is on its thread's tape.
//! - `a_link_that_ends_hands_out_a_frame_that_waits_at_a_sub` (pick 7
//!   (a)): the client leaves while such a frame waits; the frame's last
//!   write is on its thread's tape all the same.
//! - `a_link_one_thread_closes_hands_out_what_waits_for_another` (pick 7
//!   (b)): group 0's thread closes a link past its queue's cap while parts
//!   wait for group 1's; each thread's tape holds its part of every frame.
//! - `a_call_behind_a_sub_used_again_keeps_its_link` (pick 7 (c)): a frame
//!   of a `SUB` that waits and a call: the link stays up.
//! - `a_frame_behind_two_that_wait_is_read` (pick 8 (c)): three frames in
//!   one read, two that each wait at a `SUB` and a write: the write is
//!   done though no more bytes come.
//! - `a_closed_resource_leaves_each_thread_s_table` (item 5 (a)): `orders`
//!   closed and opened again 20 times; each thread's table holds its own
//!   resource at most.
//! - `a_root_call_s_end_follows_the_front_s_order` (item 6 (c)): a root
//!   call taken, then its link's down stepped by the front before the
//!   call's end is handed in: the end goes to the front. Again with the
//!   front held by the test's gap until after the hand-in's record: it
//!   steps that record before the down, and the end goes to the home
//!   thread.
//! - `a_reopen_behind_writes_on_their_way_loses_none` (item 5 (d)): rounds
//!   of writes to both groups, `orders` closed and opened again while
//!   some are on their way; each write told `done` is there after the
//!   last reopen: a write of its row guarded as new is told `conflict`.

use std::cell::Cell;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::RealDisk;
use ::io::journal;
use ::io::kthread::{Call, Loop};
use ::io::links;
use ::io::load::{self, Load};
use ::io::room::Room;
use ::io::server::{Opts, Server};
use ::io::tape::{Threads, Trace};
use kernel::resource_id;
use wire::answer::{DONE, WRONG_CLUSTER};
use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, begin, end_message, seal, ANSWER, CAP, VERSION};
use wire::link::{put_hello, Hello, Role};
use wire::tape::{kind, Event};
use wire::value::{put_value, Value};
use wire::Keys;

use super::srows::{ports, turn_all, Halts};
use super::{Row, Scratch, DIALS};
use crate::check;

/// The rows under `group`.
pub const GROUP_ROWS: &[(&str, Row)] = &[
    (
        "asks_for_both_groups_in_one_frame_are_judged_once_a_group",
        asks_for_both_groups_in_one_frame_are_judged_once_a_group,
    ),
    (
        "an_ask_before_the_open_is_refused_by_the_front_and_none_after",
        an_ask_before_the_open_is_refused_by_the_front_and_none_after,
    ),
    ("a_call_number_used_again_across_groups_closes_the_link", a_call_number_used_again_across_groups_closes_the_link),
    (
        "answers_to_two_threads_forwards_on_one_member_link_reach_each",
        answers_to_two_threads_forwards_on_one_member_link_reach_each,
    ),
    ("a_thread_made_after_its_links_are_up_holds_them", a_thread_made_after_its_links_are_up_holds_them),
    (
        "calls_forwarded_from_two_threads_keep_their_member_link",
        calls_forwarded_from_two_threads_keep_their_member_link,
    ),
    ("an_ask_read_after_a_reopen_is_stepped_after_its_open", an_ask_read_after_a_reopen_is_stepped_after_its_open),
    ("a_joined_client_frame_is_read_whole", a_joined_client_frame_is_read_whole),
    ("an_open_of_a_name_open_gives_its_number", an_open_of_a_name_open_gives_its_number),
    (
        "a_fault_on_a_group_thread_stops_with_every_tape_written",
        a_fault_on_a_group_thread_stops_with_every_tape_written,
    ),
    ("one_wake_until_a_take", one_wake_until_a_take),
    (
        "a_sub_number_used_again_across_groups_drops_the_old_sub",
        a_sub_number_used_again_across_groups_drops_the_old_sub,
    ),
    ("every_line_call_is_on_the_front_s_tape_in_order", every_line_call_is_on_the_front_s_tape_in_order),
    ("call_8_returns_once_every_link_thread_holds_the_table", call_8_returns_once_every_link_thread_holds_the_table),
    ("a_sub_number_used_again_in_one_frame_drops_the_old_sub", a_sub_number_used_again_in_one_frame_drops_the_old_sub),
    (
        "an_end_then_a_sub_of_its_number_waits_for_the_old_thread",
        an_end_then_a_sub_of_its_number_waits_for_the_old_thread,
    ),
    ("each_thread_hears_what_its_own_link_sent", each_thread_hears_what_its_own_link_sent),
    ("a_take_s_record_names_each_thread_it_gathered", a_take_s_record_names_each_thread_it_gathered),
    ("a_late_thread_holds_each_member_s_last_ping", a_late_thread_holds_each_member_s_last_ping),
    ("a_late_thread_hears_each_link_down", a_late_thread_hears_each_link_down),
    (
        "a_stop_with_a_client_leaving_ends_every_thread_as_a_stop",
        a_stop_with_a_client_leaving_ends_every_thread_as_a_stop,
    ),
    ("three_servers_stopped_in_a_flood_end_as_stops", three_servers_stopped_in_a_flood_end_as_stops),
    ("a_clean_stop_steps_every_part_handed_out", a_clean_stop_steps_every_part_handed_out),
    ("a_clean_stop_hands_out_what_a_link_holds", a_clean_stop_hands_out_what_a_link_holds),
    ("a_clean_stop_hands_out_a_frame_that_waits_at_a_sub", a_clean_stop_hands_out_a_frame_that_waits_at_a_sub),
    ("a_link_that_ends_hands_out_a_frame_that_waits_at_a_sub", a_link_that_ends_hands_out_a_frame_that_waits_at_a_sub),
    (
        "a_link_one_thread_closes_hands_out_what_waits_for_another",
        a_link_one_thread_closes_hands_out_what_waits_for_another,
    ),
    ("a_call_behind_a_sub_used_again_keeps_its_link", a_call_behind_a_sub_used_again_keeps_its_link),
    ("a_frame_behind_two_that_wait_is_read", a_frame_behind_two_that_wait_is_read),
    ("a_closed_resource_leaves_each_thread_s_table", a_closed_resource_leaves_each_thread_s_table),
    ("a_reopen_behind_writes_on_their_way_loses_none", a_reopen_behind_writes_on_their_way_loses_none),
    ("a_root_call_s_end_follows_the_front_s_order", a_root_call_s_end_follows_the_front_s_order),
];

thread_local! {
    /// How the rows of this test thread place the groups.
    static SETTING: Cell<Threads> = const { Cell::new(Threads::Group) };
}

/// Runs every row, these and `calls.rs`'s, on this thread with the groups
/// placed as `threads` says, and gives the red ones, each with why.
pub fn red_rows(threads: Threads, only: Option<&str>) -> Vec<String> {
    SETTING.set(threads);
    let mut red = Vec::new();
    for (name, row) in GROUP_ROWS.iter().chain(super::calls::CALL_ROWS) {
        if only.is_some_and(|o| o != *name) {
            continue;
        }
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => red.push(format!("{name}: {why}")),
            Err(_) => red.push(format!("{name}: panicked")),
        }
    }
    red
}

/// The resources a row opens after its own when groups share the threads
/// (spec/SHARED.md, R1), so each thread holds groups of several.
pub fn beside() -> &'static [&'static str] {
    match SETTING.get() {
        Threads::Shared(_) => &["stock", "users"],
        _ => &[],
    }
}

/// The threads that hold groups once `orders` and those beside it are open.
pub fn holders() -> usize {
    match SETTING.get() {
        Threads::Shared(t) => usize::try_from(t).unwrap().min(2 + 2 * beside().len()),
        _ => 2,
    }
}

/// Opens `orders`, resource 1, and those beside it.
fn open_orders(s: &Server) {
    for name in std::iter::once(&"orders").chain(beside()) {
        let _ = s.call(Call::Open { name: (*name).into(), options: vec![8, 0] });
    }
}

/// Server `me` of `hosts` under this thread's setting, the test thread its
/// main.
pub fn opts(dir: &Scratch, hosts: &[String], me: usize, halts: &Halts) -> Opts {
    let h = Arc::clone(halts);
    let l = Arc::clone(halts);
    Opts {
        project: "shop".into(),
        hosts: hosts.to_vec(),
        me,
        dir: dir.path().to_path_buf(),
        disk: Arc::new(RealDisk),
        lease: DIALS,
        journal: journal::Dials::SHELL,
        links: links::Dials::default(),
        raft: kernel::Dials::default(),
        flow: kernel::flow::Dials::default(),
        run: Loop::SHELL,
        tape: ::io::tape::Dials::SHELL,
        wake: Some(::io::kthread::unpark(thread::current())),
        on_lost: Box::new(move |r| l.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{r}"))),
        halt: Box::new(move |x| h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"))),
        early: false,
        asks: None,
        tape_off: false,
        split: false,
        tls: None,
        meter: None,
        threads: SETTING.get(),
    }
}

pub fn leads(s: &Server) -> bool {
    let st = s.stats();
    st.leads[0].load(Ordering::Acquire) && st.leads[1].load(Ordering::Acquire)
}

/// A server of one under `group` with `orders` open and led.
pub fn one_server(dir: &Scratch, halts: &Halts) -> Result<(Server, Vec<String>, Room), String> {
    let hosts = ports(1);
    let s = Server::start(opts(dir, &hosts, 0, halts)).map_err(|e| e.to_string())?;
    open_orders(&s);
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 10_000, || leads(&s)), "the server leads both groups");
    Ok((s, hosts, room))
}

/// A partition of `orders` whose slot is in group `g`.
pub fn part(g: u16) -> String {
    (0..).map(|i| format!("p{i}")).find(|p| u16::from(wire::slot::slot_of(p.as_bytes(), 4095) >= 2048) == g).unwrap()
}

fn hello() -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    let h = Hello {
        project: "shop",
        version: VERSION,
        lowest: VERSION,
        role: Role::Client,
        member: [0; 16],
        nonce: [6; 16],
    };
    put_hello(&mut f, &h).unwrap();
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

pub fn head<'a>(ask: u64, kind: AskKind, stream: u64, number: u64, path: &'a [u8], count: u64) -> AskHead<'a> {
    AskHead {
        ask,
        kind,
        resource: resource_id("shop", "orders"),
        check: None,
        stream,
        number,
        floor: number.min(1),
        copy: 0,
        call_id: ask,
        time_left: 5_000,
        before: number.saturating_sub(1),
        stage: 0,
        path,
        count,
    }
}

/// An `ASK` message, ask `n`: write `number` of stream `100 + g`, of
/// `[<group g's partition>, "r<n>"]` (a stream a group, so each group's
/// judge sees its numbers rise one by one).
pub fn write(m: &mut Vec<u8>, n: u64, number: u64, g: u16) {
    let at = begin_ask(m, &head(n, AskKind::Write, 100 + u64::from(g), number, NO_PATH, 1));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(i32::try_from(n).unwrap()));
    let (p, r) = (part(g), format!("r{n}"));
    put_ask_write(m, Type::Update, &[Step::Text(&p), Step::Text(&r)], &[], None, Some(&v), Guard::None);
    end_message(m, at, 0).unwrap();
}

/// An `ASK` message, ask `n`: write `number` of `stream`, of `[<group g's
/// partition>, row]`, guarded as a new row.
pub fn write_row(m: &mut Vec<u8>, n: u64, (stream, number): (u64, u64), (g, row): (u16, &str)) {
    let at = begin_ask(m, &head(n, AskKind::Write, stream, number, NO_PATH, 1));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(i32::try_from(n).unwrap()));
    let new = Guard::Version(wire::version::Version::ZERO);
    put_ask_write(m, Type::Update, &[Step::Text(&part(g)), Step::Text(row)], &[], None, Some(&v), new);
    end_message(m, at, 0).unwrap();
}

/// What `write` of ask `n` is told once it is not `no-leader`, `moved` or
/// `retry`: each such answer brings a new ask of it after 20 ms, at most
/// 100 asks.
pub fn told(
    s: &Server,
    c: &mut Client,
    room: &mut Room,
    n: &mut u64,
    write: impl Fn(u64) -> Vec<u8>,
) -> Result<u8, String> {
    for _ in 0..100 {
        *n += 1;
        let ask = *n;
        c.send(&sealed(&write(ask)));
        check!(turn_all(&[s], room, 10_000, || !c.codes(ask).is_empty()), "ask {ask} is answered");
        match c.codes(ask)[0] {
            140..=142 => thread::sleep(Duration::from_millis(20)),
            code => return Ok(code),
        }
    }
    Err("100 asks told to ask again".into())
}

/// An `ASK` message, ask `n`: a write of `[<group g's partition>, "r<n>"]`
/// in stream 0, which the door answers `forbidden` at once, on whatever
/// copy takes it.
fn forbidden(m: &mut Vec<u8>, n: u64, g: u16) {
    let at = begin_ask(m, &head(n, AskKind::Write, 0, 1, NO_PATH, 1));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(i32::try_from(n).unwrap()));
    let (p, r) = (part(g), format!("r{n}"));
    put_ask_write(m, Type::Update, &[Step::Text(&p), Step::Text(&r)], &[], None, Some(&v), Guard::None);
    end_message(m, at, 0).unwrap();
}

/// An `ASK` message: a call of method `m` on `[<group g's partition>,
/// "r"]`, ask `ask`, numbered `number`.
pub fn call(m: &mut Vec<u8>, ask: u64, number: u64, g: u16) {
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&part(g)), Step::Text("r")], &[]);
    let at = begin_ask(m, &head(ask, AskKind::Call, 200 + u64::from(g), number, &path, 0));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(m, "m", &v);
    end_message(m, at, 0).unwrap();
}

/// An `ASK` message: a root call (no row key) of method `m`, ask `ask`.
pub fn root_call(m: &mut Vec<u8>, ask: u64) {
    let at = begin_ask(m, &head(ask, AskKind::Call, 300, 0, NO_PATH, 0));
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(m, "m", &v);
    end_message(m, at, 0).unwrap();
}

/// Call 1's entry: the end of root call `ask` on `link`, group "none".
pub fn root_end(link: u32, ask: u64) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(8));
    let mut b = Vec::new();
    wire::hand::put_hand_in(&mut b, &wire::hand::Head::of_no_group(link, ask), wire::hand::Outcome::Ended(&v), 0);
    let len = u32::try_from(b.len()).unwrap().to_le_bytes();
    [&0u32.to_le_bytes()[..], &[0, 0], &len, &b].concat()
}

/// Takes until a call (kind 2) comes: its link. Nothing taken is handed
/// in.
fn taken_call(s: &Server, room: &mut Room) -> Result<u32, String> {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        let a = s.call(Call::Take(std::mem::take(room)));
        *room = a.room.ok_or("a take's answer gives its room back")?;
        let buf = room.filled(a.line);
        let mut at = 0;
        while at < buf.len() {
            let len =
                usize::try_from(u32::from_le_bytes([buf[at + 1], buf[at + 2], buf[at + 3], buf[at + 4]])).unwrap();
            if buf[at] == 2 {
                return Ok(u32::from_le_bytes([buf[at + 5], buf[at + 6], buf[at + 7], buf[at + 8]]));
            }
            at += 5 + len;
        }
        thread::sleep(Duration::from_millis(5));
    }
    Err("no call taken in 10 s".into())
}

pub fn sealed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    f.extend_from_slice(messages);
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// Each answer's leaders as the client read them, by ask.
type Leaders = Arc<Mutex<Vec<(u64, Vec<u8>)>>>;

/// A client link reading on a thread of its own: each frame read strictly,
/// each answer kept by ask with its frame's number, and how it ended.
pub struct Client {
    sock: TcpStream,
    answers: Arc<Mutex<Vec<(u64, u8, u64)>>>,
    leaders: Leaders,
    flows: Arc<Mutex<Vec<Flowed>>>,
    ended: Arc<Mutex<Option<String>>>,
    frames: Arc<AtomicU64>,
}

/// A `SNAP`, `DELTA` or `END` as the client read it: its verb, its sub,
/// and for a `DELTA` the group of the first slot it touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Flowed {
    verb: u8,
    sub: u64,
    group: Option<u16>,
}

impl Client {
    pub fn new(host: &str) -> Client {
        let mut sock = TcpStream::connect(host).unwrap();
        sock.set_nodelay(true).unwrap();
        sock.write_all(&hello()).unwrap();
        let answers = Arc::new(Mutex::new(Vec::new()));
        let leaders = Arc::new(Mutex::new(Vec::new()));
        let flows = Arc::new(Mutex::new(Vec::new()));
        let ended = Arc::new(Mutex::new(None));
        let frames = Arc::new(AtomicU64::new(0));
        let (a, e, n) = (Arc::clone(&answers), Arc::clone(&ended), Arc::clone(&frames));
        let (fl, le) = (Arc::clone(&flows), Arc::clone(&leaders));
        let mut r = sock.try_clone().unwrap();
        thread::spawn(move || {
            let mut inb = Vec::new();
            let mut buf = [0u8; 65536];
            let why = loop {
                while inb.len() >= 12 {
                    let len = usize::try_from(u32::from_le_bytes([inb[4], inb[5], inb[6], inb[7]])).unwrap();
                    if inb.len() < 12 + len {
                        break;
                    }
                    let f: Vec<u8> = inb.drain(..12 + len).collect();
                    let k = n.fetch_add(1, Ordering::AcqRel);
                    // The header's version as `cluster-version.1` gives it:
                    // a frame of another is the link's end.
                    if f[1] != VERSION {
                        *e.lock().unwrap() = Some(format!("frame {k} of version {}", f[1]));
                        return;
                    }
                    let Ok(read) = frame::read(&f, CAP) else {
                        *e.lock().unwrap() = Some(format!("frame {k} does not read"));
                        return;
                    };
                    for m in read.messages() {
                        if m.verb == ANSWER {
                            let x = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                            if let Some(c) = x.check {
                                le.lock().unwrap().push((x.ask, c.groups.map(|g| g.leader).collect()));
                            }
                            a.lock().unwrap().push((x.ask, x.code, k));
                        } else if matches!(m.verb, frame::SNAP | frame::DELTA | frame::END) {
                            let sub = wire::Reader::new(m.body).varint().unwrap();
                            let group = match m.verb {
                                frame::DELTA => {
                                    let mut d = wire::flow::delta(m.body, &mut Keys::new()).unwrap();
                                    Some(d.touched.next().map_or(0, |(slot, _)| u16::from(slot >= 2048)))
                                }
                                // A picture's last part: its place's group.
                                frame::SNAP => wire::flow::snap(m.flags, m.body, &mut Keys::new())
                                    .unwrap()
                                    .place
                                    .and_then(|mut p| p.next())
                                    .map(|(slot, _)| u16::from(slot >= 2048)),
                                _ => None,
                            };
                            fl.lock().unwrap().push(Flowed { verb: m.verb, sub, group });
                        }
                    }
                }
                match r.read(&mut buf) {
                    Ok(0) => break "ended".to_string(),
                    Err(err) => break err.to_string(),
                    Ok(got) => inb.extend_from_slice(&buf[..got]),
                }
            };
            *e.lock().unwrap() = Some(why);
        });
        Client { sock, answers, leaders, flows, ended, frames }
    }

    fn flows(&self) -> Vec<Flowed> {
        self.flows.lock().unwrap().clone()
    }

    pub fn send(&mut self, f: &[u8]) {
        let _ = self.sock.write_all(f);
    }

    pub fn codes(&self, ask: u64) -> Vec<u8> {
        self.answers.lock().unwrap().iter().filter(|a| a.0 == ask).map(|a| a.1).collect()
    }

    /// The leaders each check of ask `ask`'s answers names, by group.
    pub fn leaders(&self, ask: u64) -> Vec<Vec<u8>> {
        self.leaders.lock().unwrap().iter().filter(|a| a.0 == ask).map(|a| a.1.clone()).collect()
    }

    pub fn ended(&self) -> Option<String> {
        self.ended.lock().unwrap().clone()
    }
}

/// A gather's form among the hand-offs (SHAPES 10.4, kind 23).
const GATHER: u32 = 12;

/// One tape event as a row reads it: its kind, its link, its call or its
/// hand-off's form, and its bytes when the row needs them; of a call's
/// record, its threads.
pub(super) type Seen = (u8, u32, Vec<u8>);

/// Each kernel thread's events of the dir's last life, by thread.
pub fn threads_events(dir: &Path) -> Result<Vec<(u64, Vec<Seen>)>, String> {
    let trace = Trace::read(&RealDisk, dir).map_err(|e| e.to_string())?;
    let last = trace.lives.last().ok_or("no life")?.epoch;
    let mut out = Vec::new();
    for life in trace.lives.iter().filter(|l| l.epoch == last) {
        let mut r = wire::Reader::new(&life.tape[usize::try_from(wire::file::HEADER).unwrap()..]);
        let mut ev = Vec::new();
        while !r.is_done() {
            let e = r.tape_event().map_err(|b| format!("thread {}: {b:?}", life.thread))?;
            ev.push(match e {
                Event::Frame { link, frame } => (kind::FRAME, link, frame.to_vec()),
                Event::LinkUp { link, .. } => (kind::LINK_UP, link, Vec::new()),
                Event::Part { link, list, .. } => (kind::PART, link, list.to_vec()),
                Event::Called { call, threads, .. } => (kind::CALL, u32::from(call), threads.to_vec()),
                Event::LinkDown { link } => (kind::LINK_DOWN, link, Vec::new()),
                Event::HandIn(b) => (kind::HAND_IN, 0, b.to_vec()),
                Event::Hand(h) => (kind::HAND, u32::from(h.form()), Vec::new()),
                e => (e.kind(), 0, Vec::new()),
            });
        }
        out.push((life.thread, ev));
    }
    Ok(out)
}

pub fn halted(halts: &Halts) -> Vec<String> {
    halts.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn asks_for_both_groups_in_one_frame_are_judged_once_a_group() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1).len() + c.codes(2).len() == 2), "both asks answered");
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(c.codes(1) == [DONE] && c.codes(2) == [DONE], "each answered once, done: {:?} {:?}", c.codes(1), c.codes(2));
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    // Each group's thread took the frame in part, its own ask alone.
    let mut parts = 0;
    for (t, ev) in threads_events(dir.path())? {
        let up = ev.iter().find(|e| e.0 == kind::LINK_UP).map(|e| e.1);
        let whole = ev.iter().filter(|e| e.0 == kind::FRAME && Some(e.1) == up).count();
        check!(whole == 0, "thread {t} took the client's frame whole");
        for e in ev.iter().filter(|e| e.0 == kind::PART && Some(e.1) == up) {
            check!(wire::tape::rising(&e.2).count() == 1, "thread {t} took more than its own ask");
            parts += 1;
        }
    }
    check!(parts == 2, "{parts} threads took the frame in part, not 2");
    Ok(())
}

fn an_ask_before_the_open_is_refused_by_the_front_and_none_after() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let s = Server::start(opts(&dir, &hosts, 0, &halts)).map_err(|e| e.to_string())?;
    let mut room = Room::new(1 << 20);
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || !c.codes(1).is_empty()), "the ask before the open is answered");
    open_orders(&s);
    // Once call 8 returns, no ask is told the resource is not here.
    let mut m = Vec::new();
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || !c.codes(2).is_empty()), "the ask after the open is answered");
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(c.codes(1) == [WRONG_CLUSTER], "before the open: {:?}", c.codes(1));
    check!(c.codes(2) != [WRONG_CLUSTER], "an ask read after call 8 returned was told wrong-cluster");
    check!(c.codes(2).len() == 1, "after the open: {:?}", c.codes(2));
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_call_number_used_again_across_groups_closes_the_link() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    // Ask 5 on group 0's thread, then ask 5 again on group 1's: each Node
    // sees its own rise; only the link thread sees both.
    let mut m = Vec::new();
    call(&mut m, 5, 1, 0);
    c.send(&sealed(&m));
    let mut m = Vec::new();
    call(&mut m, 5, 1, 1);
    c.send(&sealed(&m));
    let closed = turn_all(&[&s], &mut room, 5_000, || c.ended().is_some());
    check!(s.stop(), "a clean stop");
    check!(closed, "the link stays up with call 5 twice, once a group");
    Ok(())
}

fn answers_to_two_threads_forwards_on_one_member_link_reach_each() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        let mut o = opts(dir, &hosts, me, &halts);
        // Both groups' leaders on server 0, so server 1's two threads
        // forward on its one member link to it.
        o.raft.transfer = Some((kernel::Dials::EVERY_GROUP, 0));
        started.push(Server::start(o).map_err(|e| e.to_string())?);
    }
    let servers: Vec<&Server> = started.iter().collect();
    for s in &servers {
        open_orders(s);
    }
    let mut room = Room::new(1 << 20);
    let heard = |s: &Server| (0..2).all(|g| s.stats().commit[g].load(Ordering::Acquire) > 0);
    let ready = || leads(servers[0]) && heard(servers[1]) && !servers[1].stats().leads[0].load(Ordering::Acquire);
    check!(turn_all(&servers, &mut room, 20_000, ready), "server 0 leads both groups, server 1 follows");
    // Server 1 may have heard of an earlier leader alone, and answer
    // `no-leader` until it hears from server 0: a client that sends such a
    // write again gets one through on both groups first.
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x79);
    (o.first, o.rows, o.spread) = (1, 64, true);
    let first = thread::spawn(move || Load::new(o).run(64, &AtomicBool::new(false), true));
    check!(turn_all(&servers, &mut room, 20_000, || first.is_finished()), "the first writes end");
    first.join().map_err(|_| "load panicked".to_string())??;
    let mut c = Client::new(&hosts[1]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    let both = || c.codes(1).len() + c.codes(2).len() == 2;
    check!(turn_all(&servers, &mut room, 10_000, both), "both forwards answered: {:?} {:?}", c.codes(1), c.codes(2));
    let _ = turn_all(&servers, &mut room, 300, || false);
    check!(c.codes(1) == [DONE] && c.codes(2) == [DONE], "each answered once, done: {:?} {:?}", c.codes(1), c.codes(2));
    let follows = (0..2).all(|g| !servers[1].stats().leads[g].load(Ordering::Acquire));
    for s in started {
        check!(s.stop(), "a clean stop");
    }
    check!(follows, "server 1 led a group: the asks were not forwarded");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_thread_made_after_its_links_are_up_holds_them() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        started.push(Server::start(opts(dir, &hosts, me, &halts)).map_err(|e| e.to_string())?);
    }
    let servers: Vec<&Server> = started.iter().collect();
    let mut room = Room::new(1 << 20);
    let linked = || servers.iter().all(|s| s.links().is_some_and(|l| l.held().iter().sum::<usize>() == 2));
    check!(turn_all(&servers, &mut room, 20_000, linked), "the links come up before any open");
    // Each group's thread is made now, after its links: it holds them by
    // the hand-over alone.
    for s in &servers {
        open_orders(s);
    }
    let led = |g: usize| servers.iter().any(|s| s.stats().leads[g].load(Ordering::Acquire));
    check!(turn_all(&servers, &mut room, 20_000, || led(0) && led(1)), "both groups elect a leader");
    let stop = Arc::new(AtomicBool::new(false));
    let o = load::Opts::new("shop", &hosts, "orders", 0x7a);
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(400, &st, true));
    check!(turn_all(&servers, &mut room, 30_000, || writer.is_finished()), "the writes end");
    writer.join().unwrap()?;
    for s in started {
        check!(s.stop(), "a clean stop");
    }
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    // Each group's thread stepped a Tick before its first link up, so its
    // first `PING` and the readings handed to it carry a clock (HT4's
    // review fixes, pick 2).
    for (k, dir) in dirs.iter().enumerate() {
        for (t, ev) in threads_events(dir.path())? {
            let first = ev.first().map(|e| e.0);
            check!(t == 0 || first == Some(kind::TICK), "server {k}'s thread {t} began with kind {first:?}, no Tick");
        }
    }
    Ok(())
}

fn calls_forwarded_from_two_threads_keep_their_member_link() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        let mut o = opts(dir, &hosts, me, &halts);
        o.raft.transfer = Some((kernel::Dials::EVERY_GROUP, 0));
        started.push(Server::start(o).map_err(|e| e.to_string())?);
    }
    let servers: Vec<&Server> = started.iter().collect();
    for s in &servers {
        let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
    }
    let mut room = Room::new(1 << 20);
    let heard = |s: &Server| (0..2).all(|g| s.stats().commit[g].load(Ordering::Acquire) > 0);
    let ready = || leads(servers[0]) && heard(servers[1]) && !servers[1].stats().leads[0].load(Ordering::Acquire);
    check!(turn_all(&servers, &mut room, 20_000, ready), "server 0 leads both groups, server 1 follows");
    let mut c = Client::new(&hosts[1]);
    // Calls on group 1 and then group 0 in turn, a frame each: server 1's
    // group 1 thread, made second, forwards under a higher tag than its
    // group 0 thread, so the numbers fall across threads on the link.
    let mut n = 0;
    for i in 0..20 {
        for g in [1u16, 0] {
            n += 1;
            let mut m = Vec::new();
            call(&mut m, n, i + 1, g);
            c.send(&sealed(&m));
        }
        let all = |c: &Client| (1..=n).all(|a| !c.codes(a).is_empty());
        check!(turn_all(&servers, &mut room, 10_000, || all(&c)), "calls 1 to {n} answered");
    }
    let shape: u64 = servers.iter().filter_map(|s| s.links()).map(|l| l.closes(links::Close::Shape)).sum();
    let ended = c.ended();
    for s in started {
        check!(s.stop(), "a clean stop");
    }
    check!(shape == 0, "{shape} links closed bad-shape: forwards from two threads on one member link");
    check!(ended.is_none(), "the client's link: {ended:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn an_ask_read_after_a_reopen_is_stepped_after_its_open() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let _ = s.call(Call::Close { resource: 1 });
    // Group 0's thread holds after its next line read, the close stepped.
    let views = s.views();
    let n = 1 + holders();
    check!(views.len() == n, "{} kernel threads, not {n}", views.len());
    let gap = &views[1].stats.gap;
    gap.store(1, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while gap.load(Ordering::Acquire) != 2 && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(gap.load(Ordering::Acquire) == 2, "group 0's thread never held");
    // The reopen: form 10 waits on the held thread's line queue, and the
    // table is on every link thread once call 8 returns.
    let number = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] }).line;
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    c.send(&sealed(&m));
    // The write reaches the held thread's ask inbox; then it goes on.
    thread::sleep(Duration::from_millis(200));
    gap.store(0, Ordering::Release);
    check!(turn_all(&[&s], &mut room, 10_000, || !c.codes(1).is_empty()), "the write is answered");
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(s.stop(), "a clean stop");
    let next = 2 + beside().len() as u64;
    check!(number == next, "the reopen's number is {number}, not {next}");
    check!(c.codes(1) != [WRONG_CLUSTER], "a write read after call 8 returned was told wrong-cluster");
    check!(c.codes(1).len() == 1, "answered {:?}", c.codes(1));
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn an_open_of_a_name_open_gives_its_number() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    // `orders` is open as 1: a second open answers 1, makes no thread and
    // sends no form 10, as Node does under `one`.
    let again = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] }).line;
    let threads = s.views().len();
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1).len() + c.codes(2).len() >= 2), "the writes are answered");
    check!(s.stop(), "a clean stop");
    check!(again == 1, "the second open's number is {again}, not 1");
    let n = 1 + holders();
    check!(threads == n, "{threads} kernel threads, not {n}");
    check!(c.codes(1) == [DONE] && c.codes(2) == [DONE], "answered {:?} and {:?}", c.codes(1), c.codes(2));
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_joined_client_frame_is_read_whole() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    // Many writes of both groups in each frame: their answers come from
    // two threads at once, and the link thread joins what waits. A join
    // needs both threads' frames queued at once: rounds until one comes.
    let mut n = 0;
    let mut numbers = [0u64; 2];
    let joined = |c: &Client| {
        let answers = c.answers.lock().unwrap();
        answers.iter().any(|a| answers.iter().any(|b| a.2 == b.2 && a.0 % 2 != b.0 % 2))
    };
    for _ in 0..20 {
        for _ in 0..200 {
            let mut m = Vec::new();
            for g in [0u16, 1, 0, 1] {
                n += 1;
                numbers[usize::from(g)] += 1;
                write(&mut m, n, numbers[usize::from(g)], g);
            }
            c.send(&sealed(&m));
        }
        let all = |c: &Client| c.answers.lock().unwrap().len() as u64 >= n;
        let done = turn_all(&[&s], &mut room, 30_000, || all(&c) || c.ended().is_some());
        check!(c.ended().is_none(), "the client's link: {:?}", c.ended());
        check!(done, "{} of {n} asks answered", c.answers.lock().unwrap().len());
        if joined(&c) {
            break;
        }
    }
    // A frame that holds answers to asks of both groups was joined.
    check!(joined(&c), "no frame joined both threads' answers in {} frames", c.frames.load(Ordering::Acquire));
    let answers = c.answers.lock().unwrap().clone();
    check!(answers.iter().all(|a| a.1 == DONE), "an ask not done");
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_fault_on_a_group_thread_stops_with_every_tape_written() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    // The halt reads each thread's tape on disk as it is called.
    let at_halt: Arc<Mutex<Option<std::collections::BTreeMap<u64, u64>>>> = Arc::default();
    let (h, a, folder) = (Arc::clone(&halts), Arc::clone(&at_halt), dir.path().to_path_buf());
    let o = Opts {
        halt: Box::new(move |x| {
            *a.lock().unwrap_or_else(PoisonError::into_inner) = Some(tape_bytes(&folder));
            h.lock().unwrap_or_else(PoisonError::into_inner).push(format!("{x:?}"));
        }),
        // No buffer goes by its age: the halt alone hands each tape.
        tape: ::io::tape::Dials { age_ns: u64::MAX, ..::io::tape::Dials::SHELL },
        ..opts(&dir, &hosts, 0, &halts)
    };
    let s = Server::start(o).map_err(|e| e.to_string())?;
    open_orders(&s);
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 10_000, || leads(&s)), "the server leads both groups");
    let views = s.views();
    let n = 1 + holders();
    check!(views.len() == n, "{} kernel threads, not {n}", views.len());
    // Group 1's thread panics at its next tick, outside any step.
    views[2].stats.plant.store(true, Ordering::Release);
    check!(turn_all(&[&s], &mut room, 10_000, || !halted(&halts).is_empty()), "the process halts");
    let end = Instant::now() + Duration::from_secs(15);
    while !s.ended() && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
    check!(s.ended(), "the kernel threads end");
    let h = halted(&halts);
    check!(h.len() == 1 && h[0].starts_with("Fault("), "one halt, a fault: {h:?}");
    let then = at_halt.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default();
    drop(s);
    let now = tape_bytes(dir.path());
    // Each thread stepped inputs before the fault: at the halt each one's
    // tape holds them, and nothing is written after.
    let header = u64::from(wire::file::HEADER);
    let held = (0..n as u64).all(|k| then.get(&k).is_some_and(|&n| n > header));
    check!(held, "at the halt a thread's tape held no event: {then:?}");
    check!(then == now, "at the halt the tapes held {then:?}, at the end {now:?}: a thread had not handed its tape");
    Ok(())
}

/// Every tape file's bytes in the dir's life folders, by kernel thread
/// (`tape-<E>-<k>-<n>`).
pub fn tape_bytes(dir: &Path) -> std::collections::BTreeMap<u64, u64> {
    let mut by = std::collections::BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(d) = folders.pop() {
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if f.path().is_dir() {
                folders.push(f.path());
            } else if let Some(k) = name.strip_prefix("tape-").and_then(|r| r.split('-').nth(1)) {
                let k: u64 = k.parse().unwrap_or(u64::MAX);
                *by.entry(k).or_insert(0) += f.metadata().map_or(0, |m| m.len());
            }
        }
    }
    by
}

fn one_wake_until_a_take() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    // Calls on both groups: each answer's end is a take's item and a wake
    // on its group's thread.
    let mut c = Client::new(&hosts[0]);
    let wakes = s.stats().wakes.load(Ordering::Acquire);
    let mut takes = 0;
    let mut n = 0;
    for i in 0..100 {
        let mut m = Vec::new();
        for g in [0, 1] {
            n += 1;
            call(&mut m, n, i + 1, g);
        }
        c.send(&sealed(&m));
    }
    // No take for 200 ms: the calls' items wait, and each thread's steps
    // and ticks go on. One wake at most is owed until a take.
    thread::sleep(Duration::from_millis(200));
    let first = s.stats().wakes.load(Ordering::Acquire) - wakes;
    check!(first <= 1, "{first} wakes before any take");
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end && (c.answers.lock().unwrap().len() as u64) < n {
        if s.wait_wake(Duration::from_millis(5)) {
            takes += s.turn(&mut room, None).takes;
        }
    }
    let given = s.stats().wakes.load(Ordering::Acquire) - wakes;
    check!(c.answers.lock().unwrap().len() as u64 >= n, "{} of {n} calls answered", c.answers.lock().unwrap().len());
    check!(given <= takes + 1, "{given} wakes for {takes} takes");
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_sub_number_used_again_across_groups_drops_the_old_sub() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let id = resource_id("shop", "orders");
    let sub = |g: u16| {
        let mut m = Vec::new();
        wire::flow::put_sub(&mut m, 5, &id, wire::flow::WHOLE, wire::flow::STATE, g, &[], None).unwrap();
        sealed(&m)
    };
    let snaps = |c: &Client| c.flows().iter().filter(|f| f.verb == frame::SNAP && f.sub == 5).count();
    let deltas = |c: &Client| c.flows().iter().filter(|f| f.verb == frame::DELTA).count();
    c.send(&sub(0));
    check!(turn_all(&[&s], &mut room, 10_000, || snaps(&c) > 0), "the first sub's picture");
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || deltas(&c) > 0), "the first sub's delta");
    // Sub 5 again, on group 1: group 0's thread drops its sub 5 first.
    let before = snaps(&c);
    c.send(&sub(1));
    check!(turn_all(&[&s], &mut room, 10_000, || snaps(&c) > before), "the new sub's picture");
    let mut m = Vec::new();
    write(&mut m, 2, 2, 0);
    write(&mut m, 3, 1, 1);
    c.send(&sealed(&m));
    let both = || c.codes(2).len() + c.codes(3).len() == 2;
    check!(turn_all(&[&s], &mut room, 10_000, both), "both writes answered");
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(s.stop(), "a clean stop");
    let f = c.flows();
    check!(!f.iter().any(|x| x.verb == frame::END && x.sub == 5), "an END for the dropped sub: {f:?}");
    let new = f.iter().enumerate().filter(|(_, x)| x.verb == frame::SNAP && x.sub == 5).nth(before).map(|(i, _)| i);
    let after: Vec<&Flowed> = f[new.unwrap_or(0)..].iter().filter(|x| x.verb == frame::DELTA).collect();
    check!(after.iter().all(|x| x.group == Some(1)), "the old sub's delta after the new sub's first: {f:?}");
    check!(!after.is_empty(), "no delta for the new sub: {f:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn every_line_call_is_on_the_front_s_tape_in_order() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut made = vec![8];
    // The whole row: a count of 0 fields.
    let _ = s.call(Call::Listen { resource: 1, on: true, fields: vec![0] });
    made.push(7);
    let _ = s.call(Call::Fresh { resource: 1 });
    made.push(9);
    let stop = Arc::new(AtomicBool::new(false));
    let o = load::Opts::new("shop", &hosts, "orders", 0x20);
    let st = Arc::clone(&stop);
    let writer = thread::spawn(move || Load::new(o).run(200, &st, true));
    let end = Instant::now() + Duration::from_secs(30);
    let mut takes = 0;
    while Instant::now() < end && !writer.is_finished() {
        if s.wait_wake(Duration::from_millis(5)) {
            let t = s.turn(&mut room, None);
            takes += t.takes + t.hands;
        }
    }
    writer.join().unwrap()?;
    let _ = s.call(Call::Close { resource: 1 });
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let events = threads_events(dir.path())?;
    let front = &events.iter().find(|(t, _)| *t == 0).ok_or("no front's tape")?.1;
    let calls: Vec<u32> = front.iter().filter(|e| e.0 == kind::CALL).map(|e| e.1).collect();
    // The leads' turns took before the listen: every call from the open on.
    let first: Vec<u32> = calls.iter().copied().filter(|&c| c != 2 && c != 1).collect();
    check!(first.first() == Some(&8), "the open's record is not the first of its kind: {first:?}");
    let mut want = vec![8; 1 + beside().len()];
    want.extend([7, 9]);
    check!(first.starts_with(&want) && first.last() == Some(&8), "the records out of order: {first:?}");
    let turns = calls.iter().filter(|&&c| c == 2 || c == 1).count() as u64;
    check!(turns >= takes, "{turns} records of takes and hand-ins for {takes} made");
    Ok(())
}

fn call_8_returns_once_every_link_thread_holds_the_table() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let _ = s.call(Call::Close { resource: 1 });
    let links = s.links().ok_or("no link threads")?;
    // The link threads take nothing the hub tells them until the hold is
    // let go, 300 ms on: call 8 returns after that, and a write sent the
    // moment it returns finds the table on its link thread.
    links.hold(true);
    let let_go = AtomicBool::new(false);
    let (number, early) = thread::scope(|sc| {
        sc.spawn(|| {
            thread::sleep(Duration::from_millis(300));
            let_go.store(true, Ordering::Release);
            links.hold(false);
        });
        let number = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] }).line;
        let early = !let_go.load(Ordering::Acquire);
        let mut m = Vec::new();
        write(&mut m, 1, 1, 0);
        c.send(&sealed(&m));
        (number, early)
    });
    check!(turn_all(&[&s], &mut room, 10_000, || !c.codes(1).is_empty()), "the write is answered");
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(s.stop(), "a clean stop");
    check!(!early, "call 8 returned before every link thread held the table");
    let next = 2 + beside().len() as u64;
    check!(number == next, "the reopen's number is {number}, not {next}");
    // Answered once by its group's thread: not `wrong-cluster`, the front's
    // answer to a resource its table's copy does not hold.
    check!(c.codes(1) != [WRONG_CLUSTER], "a write sent once call 8 returned was told wrong-cluster");
    check!(c.codes(1).len() == 1, "answered {:?}", c.codes(1));
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_sub_number_used_again_in_one_frame_drops_the_old_sub() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let id = resource_id("shop", "orders");
    // A row in each group, so each group's picture names its group.
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1).len() + c.codes(2).len() == 2), "the rows are written");
    // Group 0's thread held, by the test's gap, while the frame comes:
    // sub 5 on group 0, then sub 5 on group 1, in one frame.
    let views = s.views();
    let gap = &views[1].stats.gap;
    gap.store(1, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while gap.load(Ordering::Acquire) != 2 && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(gap.load(Ordering::Acquire) == 2, "group 0's thread never held");
    let mut m = Vec::new();
    for g in [0u16, 1] {
        wire::flow::put_sub(&mut m, 5, &id, wire::flow::WHOLE, wire::flow::STATE, g, &[], None).unwrap();
    }
    c.send(&sealed(&m));
    let _ = turn_all(&[&s], &mut room, 200, || false);
    gap.store(0, Ordering::Release);
    let new = |c: &Client| c.flows().iter().any(|f| f.verb == frame::SNAP && f.sub == 5 && f.group == Some(1));
    check!(turn_all(&[&s], &mut room, 10_000, || new(&c)), "the new sub's picture");
    let mut m = Vec::new();
    write(&mut m, 3, 2, 0);
    write(&mut m, 4, 2, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(3).len() + c.codes(4).len() == 2), "both writes answered");
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(s.stop(), "a clean stop");
    // The old sub ends with no `END`, and nothing of group 0 comes for
    // sub 5 once the new sub's first picture has: its thread dropped it
    // before the rest of the frame went on (pick 9).
    let f: Vec<Flowed> = c.flows().into_iter().filter(|x| x.sub == 5).collect();
    check!(!f.iter().any(|x| x.verb == frame::END), "an END for the dropped sub: {f:?}");
    let first = f.iter().position(|x| x.verb == frame::SNAP && x.group == Some(1)).unwrap_or(0);
    check!(f[first..].iter().all(|x| x.group != Some(0)), "group 0's flow after the new sub's picture: {f:?}");
    check!(f[first..].iter().any(|x| x.verb == frame::DELTA), "no delta for the new sub: {f:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

/// Sub 5 on group 0, its picture come; then, group 0's thread held by the
/// test's gap, `END` of 5 and sub 5 on group 1 in one frame: the new sub
/// waits for the old thread's form 9, so no picture of it comes while that
/// thread is held, and nothing of group 0 comes for sub 5 once it has
/// (spec/SHELL.md 2.15, "An `END`, then a `SUB` of its number: the pick").
/// Red on HT4's router, which forgot the sub at its `END`: the new picture
/// came at once.
fn an_end_then_a_sub_of_its_number_waits_for_the_old_thread() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let id = resource_id("shop", "orders");
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1).len() + c.codes(2).len() == 2), "the rows are written");
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, 5, &id, wire::flow::WHOLE, wire::flow::STATE, 0, &[], None).unwrap();
    c.send(&sealed(&m));
    let pictured =
        |c: &Client, g: u16| c.flows().iter().any(|f| f.verb == frame::SNAP && f.sub == 5 && f.group == Some(g));
    check!(turn_all(&[&s], &mut room, 10_000, || pictured(&c, 0)), "the old sub's picture");
    let views = s.views();
    let gap = &views[1].stats.gap;
    gap.store(1, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while gap.load(Ordering::Acquire) != 2 && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(gap.load(Ordering::Acquire) == 2, "group 0's thread never held");
    let mut m = Vec::new();
    wire::flow::put_end(&mut m, 5, wire::flow::ENDED, None, None).unwrap();
    wire::flow::put_sub(&mut m, 5, &id, wire::flow::WHOLE, wire::flow::STATE, 1, &[], None).unwrap();
    c.send(&sealed(&m));
    let early = turn_all(&[&s], &mut room, 300, || pictured(&c, 1));
    gap.store(0, Ordering::Release);
    check!(turn_all(&[&s], &mut room, 10_000, || pictured(&c, 1)), "the new sub's picture");
    let mut m = Vec::new();
    write(&mut m, 3, 2, 0);
    write(&mut m, 4, 2, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(3).len() + c.codes(4).len() == 2), "both writes answered");
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(s.stop(), "a clean stop");
    check!(!early, "the new sub's picture came while the old thread was held");
    let f: Vec<Flowed> = c.flows().into_iter().filter(|x| x.sub == 5).collect();
    let first = f.iter().position(|x| x.verb == frame::SNAP && x.group == Some(1)).unwrap_or(0);
    check!(f[first..].iter().all(|x| x.group != Some(0)), "group 0's flow after the new sub's picture: {f:?}");
    check!(f[first..].iter().any(|x| x.verb == frame::DELTA), "no delta for the new sub: {f:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn each_thread_hears_what_its_own_link_sent() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    // A link may have 16 KiB of one thread's bytes on its way.
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.flow = kernel::flow::Dials { queue_cap: 16 << 10, ..o.flow };
    let s = Server::start(o).map_err(|e| e.to_string())?;
    let mut room = Room::new(1 << 20);
    open_orders(&s);
    check!(turn_all(&[&s], &mut room, 20_000, || leads(&s)), "both groups led");
    let mut c = Client::new(&hosts[0]);
    let id = resource_id("shop", "orders");
    let mut m = Vec::new();
    for g in [0u16, 1] {
        wire::flow::put_sub(&mut m, 5 + u64::from(g), &id, wire::flow::WHOLE, wire::flow::STATE, g, &[], None).unwrap();
    }
    c.send(&sealed(&m));
    let of = |c: &Client, verb: u8, sub: u64| c.flows().iter().filter(|f| f.verb == verb && f.sub == sub).count();
    let pictures = || of(&c, frame::SNAP, 5) > 0 && of(&c, frame::SNAP, 6) > 0;
    check!(turn_all(&[&s], &mut room, 10_000, pictures), "both pictures");
    // Each thread sends the link some 60 KiB, four times the cap: 150
    // rounds of one write a group, each of a row's 400 bytes.
    let text = "x".repeat(400);
    let mut n = 0;
    for round in 1..=150u64 {
        let mut m = Vec::new();
        for g in [0u16, 1] {
            n += 1;
            write_row(&mut m, n, (0x500 + u64::from(g), round), (g, &format!("{text}{round}")));
        }
        c.send(&sealed(&m));
        let told = || c.codes(n - 1) == [DONE] && c.codes(n) == [DONE];
        check!(turn_all(&[&s], &mut room, 10_000, told), "round {round}'s writes are done");
    }
    let last = || of(&c, frame::DELTA, 5) == 150 && of(&c, frame::DELTA, 6) == 150;
    let _ = turn_all(&[&s], &mut room, 5_000, last);
    let read = [frame::DELTA, frame::END].map(|v| [of(&c, v, 5), of(&c, v, 6)]);
    check!(s.stop(), "a clean stop");
    check!(read == [[150, 150], [0, 0]], "the `DELTA`s and `END`s of subs 5 and 6: {read:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_take_s_record_names_each_thread_it_gathered() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let _ = s.call(Call::Listen { resource: 1, on: true, fields: vec![0] });
    let mut o = load::Opts::new("shop", &hosts, "orders", 0x21);
    o.spread = true;
    let stop = AtomicBool::new(false);
    let writer = thread::spawn(move || Load::new(o).run(200, &stop, true));
    check!(turn_all(&[&s], &mut room, 30_000, || writer.is_finished()), "the writes end");
    writer.join().unwrap()?;
    let _ = turn_all(&[&s], &mut room, 100, || false);
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let events = threads_events(dir.path())?;
    let front = &events.iter().find(|(t, _)| *t == 0).ok_or("no front's tape")?.1;
    let mut named = std::collections::BTreeMap::new();
    for e in front.iter().filter(|e| e.0 == kind::CALL && e.1 == 2) {
        for t in wire::tape::rising(&e.2) {
            *named.entry(t).or_insert(0) += 1;
        }
    }
    for (t, ev) in &events {
        let gathers = ev.iter().filter(|e| e.0 == kind::HAND && e.1 == GATHER).count();
        let said = named.get(t).copied().unwrap_or(0);
        check!(gathers == said, "thread {t} was gathered {gathers} times, the takes' records name it {said} times");
        check!(*t == 0 || *t > 2 || gathers > 0, "thread {t}, of `orders`, was never gathered");
    }
    Ok(())
}

fn a_late_thread_holds_each_member_s_last_ping() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        // Each front pings as its links come up, and then not for 20 s.
        let mut o = opts(dir, &hosts, me, &halts);
        o.links.ping_ms = 20_000;
        o.raft.ping_ms = 20_000;
        started.push(Server::start(o).map_err(|e| e.to_string())?);
    }
    let mut room = Room::new(1 << 20);
    {
        let servers: Vec<&Server> = started.iter().collect();
        let linked = || servers.iter().all(|s| s.links().is_some_and(|l| l.held().iter().sum::<usize>() == 2));
        check!(turn_all(&servers, &mut room, 10_000, linked), "the links come up before any open");
        let _ = turn_all(&servers, &mut room, 300, || false);
        // Server 0 alone opens, so no thread made on another pings it.
        open_orders(servers[0]);
        let _ = turn_all(&servers, &mut room, 300, || false);
    }
    for s in started {
        check!(s.stop(), "a clean stop");
    }
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let events = threads_events(dirs[0].path())?;
    check!(events.len() == 1 + holders(), "{} kernel threads' tapes, not {}", events.len(), 1 + holders());
    for (t, ev) in &events {
        let ups: Vec<u32> = ev.iter().filter(|e| e.0 == kind::LINK_UP).map(|e| e.1).collect();
        check!(ups.len() == 2, "thread {t} holds links {ups:?}, not two");
        for l in ups {
            let pinged = ev
                .iter()
                .filter(|e| e.0 == kind::FRAME && e.1 == l)
                .any(|e| frame::read(&e.2, CAP).is_ok_and(|f| f.messages().any(|m| m.verb == frame::PING)));
            check!(pinged, "thread {t} was not given link {l}'s last `PING`");
        }
    }
    Ok(())
}

fn a_late_thread_hears_each_link_down() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        started.push(Server::start(opts(dir, &hosts, me, &halts)).map_err(|e| e.to_string())?);
    }
    let mut room = Room::new(1 << 20);
    {
        let servers: Vec<&Server> = started.iter().collect();
        let linked = || servers.iter().all(|s| s.links().is_some_and(|l| l.held().iter().sum::<usize>() == 2));
        check!(turn_all(&servers, &mut room, 20_000, linked), "the links come up before any open");
        // Each group's thread is made now, after its links are up.
        for s in &servers {
            let _ = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] });
        }
        let led = |g: usize| servers.iter().any(|s| s.stats().leads[g].load(Ordering::Acquire));
        check!(turn_all(&servers, &mut room, 20_000, || led(0) && led(1)), "both groups elect a leader");
    }
    // Server 2 stops: each of the others' links to it goes down.
    let last = started.pop().ok_or("no server 2")?;
    check!(last.stop(), "server 2's clean stop");
    let servers: Vec<&Server> = started.iter().collect();
    let down = || servers.iter().all(|s| s.links().is_some_and(|l| l.held().iter().sum::<usize>() == 1));
    check!(turn_all(&servers, &mut room, 20_000, down), "the links to server 2 go down");
    let _ = turn_all(&servers, &mut room, 300, || false);
    for s in started {
        check!(s.stop(), "a clean stop");
    }
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    // Every thread hears each link down that the front hears, the threads
    // made after the links came up too.
    for (k, dir) in dirs.iter().take(2).enumerate() {
        let events = threads_events(dir.path())?;
        let downs = |ev: &[Seen]| ev.iter().filter(|e| e.0 == kind::LINK_DOWN).map(|e| e.1).collect::<Vec<u32>>();
        let front = downs(&events.iter().find(|(t, _)| *t == 0).ok_or("no front's tape")?.1);
        check!(!front.is_empty(), "server {k}'s front heard no link down");
        check!(events.len() == 3, "server {k}: {} kernel threads' tapes, not 3", events.len());
        for (t, ev) in &events {
            let mine = downs(ev);
            check!(
                front.iter().all(|l| mine.contains(l)),
                "server {k}'s thread {t} heard downs {mine:?}, the front {front:?}"
            );
        }
    }
    Ok(())
}

fn a_stop_with_a_client_leaving_ends_every_thread_as_a_stop() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1) == [DONE]), "the first write is done");
    // Group 0's thread holds through the stop (the gap at 3).
    let views = s.views();
    check!(views.len() == 1 + holders(), "{} kernel threads, not {}", views.len(), 1 + holders());
    let (front, held) = (Arc::clone(&views[0].stats), Arc::clone(&views[1].stats));
    held.gap.store(3, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while held.gap.load(Ordering::Acquire) != 4 && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(held.gap.load(Ordering::Acquire) == 4, "group 0's thread never held");
    // A write answered at once waits on the held thread's inbox.
    let mut m = Vec::new();
    forbidden(&mut m, 2, 0);
    c.send(&sealed(&m));
    thread::sleep(Duration::from_millis(200));
    // The stop ends the front first, then waits for the held thread.
    let stopper = thread::spawn(move || s.stop());
    let end = Instant::now() + Duration::from_secs(10);
    while !front.tape_closed.load(Ordering::Acquire) && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(front.tape_closed.load(Ordering::Acquire), "the front never ended");
    thread::sleep(Duration::from_millis(100));
    // The client leaves: its link thread finds the front's queue gone and
    // ends; then the held thread steps the write, whose answer finds the
    // links' queue gone.
    let _ = c.sock.shutdown(Shutdown::Both);
    thread::sleep(Duration::from_millis(300));
    held.gap.store(0, Ordering::Release);
    let clean = stopper.join().map_err(|_| "the stop panicked")?;
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    check!(clean, "a clean stop");
    check!(held.tape_closed.load(Ordering::Acquire), "group 0's thread did not close its tape as at a stop");
    Ok(())
}

fn three_servers_stopped_in_a_flood_end_as_stops() -> Result<(), String> {
    let hosts = ports(3);
    let halts: Halts = Arc::default();
    let dirs: Vec<Scratch> = (0..3).map(|_| Scratch::new()).collect();
    let mut started = Vec::new();
    for (me, dir) in dirs.iter().enumerate() {
        started.push(Server::start(opts(dir, &hosts, me, &halts)).map_err(|e| e.to_string())?);
    }
    let mut room = Room::new(1 << 20);
    {
        let servers: Vec<&Server> = started.iter().collect();
        for s in &servers {
            open_orders(s);
        }
        let led = |g: usize| servers.iter().any(|s| s.stats().leads[g].load(Ordering::Acquire));
        check!(turn_all(&servers, &mut room, 20_000, || led(0) && led(1)), "both groups elect a leader");
    }
    // Server 0's group 0 thread holds, the gap at 3, a client's write
    // answered at once first on its inbox.
    let views = started[0].views();
    check!(views.len() == 1 + holders(), "{} kernel threads, not {}", views.len(), 1 + holders());
    let (front, held) = (Arc::clone(&views[0].stats), Arc::clone(&views[1].stats));
    held.gap.store(3, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while held.gap.load(Ordering::Acquire) != 4 && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(held.gap.load(Ordering::Acquire) == 4, "server 0's thread never held");
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    forbidden(&mut m, 1, 0);
    c.send(&sealed(&m));
    thread::sleep(Duration::from_millis(100));
    // The flood: a client of each server writes to rows of both groups, as
    // fast as its window lets, until the row ends.
    let stop = Arc::new(AtomicBool::new(false));
    let mut loads = Vec::new();
    for me in 0..3u64 {
        let mut o = load::Opts::new("shop", &hosts, "orders", 0x70 + me);
        o.first = usize::try_from(me).unwrap();
        o.rows = 64;
        o.spread = true;
        o.window = 64;
        let st = Arc::clone(&stop);
        loads.push(thread::spawn(move || Load::new(o).run(u64::MAX, &st, false)));
    }
    {
        let servers: Vec<&Server> = started.iter().collect();
        let _ = turn_all(&servers, &mut room, 500, || false);
    }
    // Server 0 stops in the flood: the front ends; the client leaves, and
    // its link thread ends; the held thread then steps what queued.
    let first = started.remove(0);
    let stopper = thread::spawn(move || first.stop());
    let end = Instant::now() + Duration::from_secs(10);
    while !front.tape_closed.load(Ordering::Acquire) && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(front.tape_closed.load(Ordering::Acquire), "server 0's front never ended");
    thread::sleep(Duration::from_millis(100));
    let _ = c.sock.shutdown(Shutdown::Both);
    thread::sleep(Duration::from_millis(300));
    held.gap.store(0, Ordering::Release);
    let _ = stopper.join().map_err(|_| "server 0's stop panicked")?;
    // The others stop while the clients still write.
    for s in started {
        let _ = s.stop();
    }
    stop.store(true, Ordering::Release);
    for l in loads {
        let _ = l.join();
    }
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    check!(held.tape_closed.load(Ordering::Acquire), "server 0's held thread did not close its tape as at a stop");
    Ok(())
}

/// A thread's parts of frames, each the places of its messages.
pub type Places = (u64, Vec<Vec<u64>>);

/// Each thread's parts of frames on the tapes of `dir`'s last life, those
/// that took none left out.
pub fn places(dir: &Path) -> Result<Vec<Places>, String> {
    let mut out = Vec::new();
    for (t, ev) in threads_events(dir)? {
        let parts = ev.iter().filter(|e| e.0 == kind::PART).map(|e| wire::tape::rising(&e.2).collect());
        out.push((t, parts.collect::<Vec<Vec<u64>>>()));
    }
    Ok(out.into_iter().filter(|(_, p)| !p.is_empty()).collect())
}

/// A server whose kernel threads take one input a pass and whose inboxes
/// hold `queue` items: `frames` frames of a write each group come while
/// group 0's thread is held through the stop, let go 200 ms after it.
/// Each group's thread took its part of every frame.
fn a_stop_with_parts_queued(queue: usize, frames: u64) -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.links.queue = queue;
    o.run.inputs = 1;
    let s = Server::start(o).map_err(|e| e.to_string())?;
    open_orders(&s);
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 10_000, || leads(&s)), "the server leads both groups");
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    forbidden(&mut m, 1, 0);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1).len() == 1), "the link is up");
    let held = Arc::clone(&s.views()[1].stats);
    held_through(&held)?;
    // Sent at once, so the link thread reads every frame at once.
    let mut all = Vec::new();
    for n in 1..=frames {
        let mut m = Vec::new();
        write(&mut m, 2 * n, n, 0);
        write(&mut m, 2 * n + 1, n, 1);
        all.extend_from_slice(&sealed(&m));
    }
    c.send(&all);
    thread::sleep(Duration::from_millis(200));
    let stopper = thread::spawn(move || s.stop());
    thread::sleep(Duration::from_millis(200));
    held.gap.store(0, Ordering::Release);
    check!(stopper.join().map_err(|_| "the stop panicked")?, "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let parts = places(dir.path())?;
    let took: Vec<(u64, usize)> = parts.iter().map(|(t, p)| (*t, p.len())).collect();
    let n = usize::try_from(frames).unwrap();
    check!(took.len() == 2 && took.iter().all(|t| t.1 == n), "{n} frames in two parts, taken by thread: {took:?}");
    check!(parts.iter().all(|(_, p)| p.iter().all(|l| l.len() == 1)), "each part is one ask: {parts:?}");
    Ok(())
}

/// The thread of `stats` holds, through a stop too (the gap at 3).
pub fn held_through(stats: &::io::kthread::Stats) -> Result<(), String> {
    stats.gap.store(3, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(10);
    while stats.gap.load(Ordering::Acquire) != 4 {
        check!(Instant::now() < end, "the thread never held");
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Red on HT5's stop: the held thread took one more input and ended.
fn a_clean_stop_steps_every_part_handed_out() -> Result<(), String> {
    a_stop_with_parts_queued(1024, 10)
}

/// Red on HT5's stop, and with the kernel thread's last pass alone: what
/// waits on the link thread is on no kernel thread's queue.
fn a_clean_stop_hands_out_what_a_link_holds() -> Result<(), String> {
    a_stop_with_parts_queued(2, 40)
}

/// Sub 5 on group 0; its thread held through the stop; then a frame of a
/// write of group 1, sub 5 on group 1 and a second write of group 1: the
/// frame waits at the `SUB` for the held thread's form 9. Every message of
/// it is on group 1's thread's tape. Red on HT5's stop: that thread had
/// ended when the form 9 came back.
fn a_clean_stop_hands_out_a_frame_that_waits_at_a_sub() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1) == [DONE]), "the row is written");
    let mut m = Vec::new();
    put_sub(&mut m, 5, 0);
    c.send(&sealed(&m));
    let pictured = |c: &Client| c.flows().iter().any(|f| f.verb == frame::SNAP && f.sub == 5);
    check!(turn_all(&[&s], &mut room, 10_000, || pictured(&c)), "the sub's picture");
    let held = Arc::clone(&s.views()[1].stats);
    held_through(&held)?;
    let mut m = Vec::new();
    write(&mut m, 2, 1, 1);
    put_sub(&mut m, 5, 1);
    write(&mut m, 3, 2, 1);
    c.send(&sealed(&m));
    thread::sleep(Duration::from_millis(200));
    let stopper = thread::spawn(move || s.stop());
    thread::sleep(Duration::from_millis(200));
    held.gap.store(0, Ordering::Release);
    check!(stopper.join().map_err(|_| "the stop panicked")?, "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let parts = places(dir.path())?;
    let mut took: Vec<u64> = parts.iter().flat_map(|(_, p)| p.iter().flatten().copied()).collect();
    took.sort_unstable();
    check!(took == [0, 1, 2], "the frame's messages 0, 1 and 2, taken: {parts:?}");
    Ok(())
}

/// A `SUB` of `orders`, sub `sub`, of group `g`'s state.
fn put_sub(m: &mut Vec<u8>, sub: u64, g: u16) {
    let id = resource_id("shop", "orders");
    wire::flow::put_sub(m, sub, &id, wire::flow::WHOLE, wire::flow::STATE, g, &[], None).unwrap();
}

/// Red before pick 7 (a): the frame's rest went with the link, and the
/// second write of group 1 was on no thread's tape.
fn a_link_that_ends_hands_out_a_frame_that_waits_at_a_sub() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    for (sub, g) in [(5, 0), (6, 1)] {
        let mut m = Vec::new();
        put_sub(&mut m, sub, g);
        c.send(&sealed(&m));
    }
    let pictured = |c: &Client| (5..7).all(|n| c.flows().iter().any(|f| f.verb == frame::SNAP && f.sub == n));
    check!(turn_all(&[&s], &mut room, 10_000, || pictured(&c)), "both subs' pictures");
    let held = Arc::clone(&s.views()[1].stats);
    held_through(&held)?;
    let mut m = Vec::new();
    write(&mut m, 2, 1, 1);
    put_sub(&mut m, 5, 1);
    write(&mut m, 3, 2, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(2) == [DONE]), "the frame's first write is done");
    // The client leaves. Its link is not read while the frame waits, so
    // another client's writes, which sub 6 hears, find it gone.
    let _ = c.sock.shutdown(Shutdown::Both);
    let mut other = Client::new(&hosts[0]);
    for n in 10..15 {
        let mut m = Vec::new();
        write_row(&mut m, n, (100 + n, 1), (1, &format!("o{n}")));
        other.send(&sealed(&m));
        check!(turn_all(&[&s], &mut room, 10_000, || other.codes(n) == [DONE]), "write {n} is done");
    }
    let _ = turn_all(&[&s], &mut room, 100, || false);
    held.gap.store(0, Ordering::Release);
    let _ = turn_all(&[&s], &mut room, 200, || false);
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let parts = places(dir.path())?;
    let mut took: Vec<u64> = parts.iter().flat_map(|(_, p)| p.iter().flatten().copied()).collect();
    took.sort_unstable();
    check!(took == [0, 1, 2], "the frame's messages 0, 1 and 2, taken: {parts:?}");
    Ok(())
}

/// Sub 5 on group 0 with a queue cap of 16 KiB; group 1's thread held, its
/// inbox of two items; then 20 frames of a write each group, group 0's of
/// 20 KiB: the first one's delta is past the cap, so group 0's thread
/// closes the link while parts wait on the link thread. Red before pick 7
/// (b): they went with the link, group 1's part of the second frame among
/// them, whose other part group 0's thread had taken.
fn a_link_one_thread_closes_hands_out_what_waits_for_another() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let hosts = ports(1);
    let mut o = opts(&dir, &hosts, 0, &halts);
    o.flow = kernel::flow::Dials { queue_cap: 16 << 10, ..o.flow };
    o.links.queue = 2;
    let s = Server::start(o).map_err(|e| e.to_string())?;
    open_orders(&s);
    let mut room = Room::new(1 << 20);
    check!(turn_all(&[&s], &mut room, 10_000, || leads(&s)), "the server leads both groups");
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    put_sub(&mut m, 5, 0);
    c.send(&sealed(&m));
    let pictured = |c: &Client| c.flows().iter().any(|f| f.verb == frame::SNAP && f.sub == 5);
    check!(turn_all(&[&s], &mut room, 10_000, || pictured(&c)), "the sub's picture");
    let held = Arc::clone(&s.views()[2].stats);
    held_through(&held)?;
    let mut all = Vec::new();
    for n in 1..=20 {
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head(2 * n, AskKind::Write, 100, n, NO_PATH, 1));
        let mut v = Vec::new();
        put_value(&mut v, &Value::Text("x".repeat(20 << 10)));
        let (p, r) = (part(0), format!("r{n}"));
        put_ask_write(&mut m, Type::Update, &[Step::Text(&p), Step::Text(&r)], &[], None, Some(&v), Guard::None);
        end_message(&mut m, at, 0).unwrap();
        write(&mut m, 2 * n + 1, n, 1);
        all.extend_from_slice(&sealed(&m));
    }
    c.send(&all);
    check!(turn_all(&[&s], &mut room, 10_000, || c.ended().is_some()), "group 0's thread closes the link");
    held.gap.store(0, Ordering::Release);
    let _ = turn_all(&[&s], &mut room, 200, || false);
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    let took: Vec<(u64, usize)> = places(dir.path())?.iter().map(|(t, p)| (*t, p.len())).collect();
    check!(took.len() == 2 && took[0].1 == took[1].1, "each frame in two parts, taken by thread: {took:?}");
    check!(took[0].1 > 1, "one frame alone was cut: {took:?}");
    Ok(())
}

/// Red before pick 7 (c): the call's number was checked again when the
/// frame went on, and the link closed `bad-shape`.
fn a_call_behind_a_sub_used_again_keeps_its_link() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    write(&mut m, 1, 1, 0);
    write(&mut m, 2, 1, 1);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || c.codes(1).len() + c.codes(2).len() == 2), "the rows are written");
    let pictured =
        |c: &Client, g: u16| c.flows().iter().any(|f| f.verb == frame::SNAP && f.sub == 5 && f.group == Some(g));
    let mut m = Vec::new();
    put_sub(&mut m, 5, 0);
    c.send(&sealed(&m));
    check!(turn_all(&[&s], &mut room, 10_000, || pictured(&c, 0)), "the old sub's picture");
    let mut m = Vec::new();
    put_sub(&mut m, 5, 1);
    call(&mut m, 7, 1, 1);
    c.send(&sealed(&m));
    let up = turn_all(&[&s], &mut room, 10_000, || pictured(&c, 1) || c.ended().is_some());
    let mut m = Vec::new();
    write(&mut m, 8, 2, 0);
    c.send(&sealed(&m));
    let answered = turn_all(&[&s], &mut room, 5_000, || c.codes(8) == [DONE]);
    let ended = c.ended();
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    check!(up && answered && ended.is_none(), "the link ended: {ended:?}; the new sub's picture {up}");
    Ok(())
}

/// Red before pick 8 (c): the read that met the second wait had found the
/// socket empty, so the third frame stayed uncut.
fn a_frame_behind_two_that_wait_is_read() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let mut c = Client::new(&hosts[0]);
    let mut m = Vec::new();
    put_sub(&mut m, 5, 0);
    c.send(&sealed(&m));
    let pictured = |c: &Client| c.flows().iter().any(|f| f.verb == frame::SNAP && f.sub == 5);
    check!(turn_all(&[&s], &mut room, 10_000, || pictured(&c)), "the sub's picture");
    // Sub 5 moves to group 1 and back, a frame each, then a write.
    let mut all = Vec::new();
    for g in [1, 0] {
        let mut m = Vec::new();
        put_sub(&mut m, 5, g);
        all.extend_from_slice(&sealed(&m));
    }
    let mut m = Vec::new();
    write(&mut m, 9, 1, 0);
    all.extend_from_slice(&sealed(&m));
    c.send(&all);
    let done = turn_all(&[&s], &mut room, 5_000, || c.codes(9) == [DONE]);
    let ended = c.ended();
    check!(s.stop(), "a clean stop");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    check!(done, "the frame behind two that wait is not answered in 5 s; the link's end: {ended:?}");
    Ok(())
}

fn a_closed_resource_leaves_each_thread_s_table() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, _hosts, mut room) = one_server(&dir, &halts)?;
    let mut number = 1;
    for _ in 0..20 {
        let _ = s.call(Call::Close { resource: number });
        number = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] }).line;
    }
    let views = s.views();
    let tables = || views.iter().map(|v| v.stats.routes.load(Ordering::Acquire)).collect::<Vec<u64>>();
    // Each thread steps what the hub put on its line queue.
    let _ = turn_all(&[&s], &mut room, 300, || false);
    let held = tables();
    check!(s.stop(), "a clean stop");
    // Those opened beside `orders` stay open, one number and at most one
    // entry each.
    let beside = beside().len() as u64;
    check!(number == 21 + beside, "the last open's number is {number}, not {}", 21 + beside);
    check!(held.iter().all(|&n| n <= 1 + beside), "each thread's table, by thread: {held:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_reopen_behind_writes_on_their_way_loses_none() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let views = s.views();
    check!(views.len() == 1 + holders(), "{} kernel threads, not {}", views.len(), 1 + holders());
    let asks = || views.iter().map(|v| v.stats.asks.load(Ordering::Acquire)).sum::<u64>();
    let mut c = Client::new(&hosts[0]);
    let (mut ask, mut number) = (0u64, 1u64);
    // Each write of the rounds: its ask, its group and its row.
    let mut sent = Vec::new();
    for round in 0..10u64 {
        // Both groups led: a write to each told other than `no-leader`.
        for g in 0..2u16 {
            let row = format!("led{round}");
            let stream = 0x700 + 2 * round + u64::from(g);
            let code = told(&s, &mut c, &mut room, &mut ask, |a| {
                let mut m = Vec::new();
                write_row(&mut m, a, (stream, 1), (g, &row));
                m
            })?;
            check!(code == DONE, "round {round}: group {g}'s first write told {code}");
        }
        let from = asks();
        // 40 writes, each in a frame of its own, a stream a group a round.
        for n in 1..=40u64 {
            ask += 1;
            let g = u16::try_from(n % 2).unwrap();
            let row = format!("w{ask}");
            let mut m = Vec::new();
            write_row(&mut m, ask, (0x800 + 2 * round + u64::from(g), n.div_ceil(2)), (g, &row));
            c.send(&sealed(&m));
            sent.push((ask, g, row));
        }
        // Most taken by the threads and four told `done`, the rest on
        // their way: the close and the reopen behind them.
        let round_done = || (ask - 39..=ask).filter(|&a| c.codes(a) == [DONE]).count();
        let come = turn_all(&[&s], &mut room, 10_000, || asks() >= from + 30 && round_done() >= 4);
        check!(come, "round {round}: the writes come");
        let _ = s.call(Call::Close { resource: number });
        number = s.call(Call::Open { name: "orders".into(), options: vec![8, 0] }).line;
        check!(halted(&halts).is_empty(), "round {round}: halted: {:?}", halted(&halts));
    }
    let _ = turn_all(&[&s], &mut room, 300, || false);
    let mut codes = std::collections::BTreeMap::new();
    for (a, _, _) in &sent {
        *codes.entry(c.codes(*a)).or_insert(0) += 1;
    }
    let done: Vec<&(u64, u16, String)> = sent.iter().filter(|(a, _, _)| c.codes(*a) == [DONE]).collect();
    check!(done.len() >= 40, "only {} writes of {} told `done`: {codes:?}", done.len(), sent.len());
    // Each one told `done` is there: a write of its row guarded as new is
    // told `conflict`.
    let mut c = Client::new(&hosts[0]);
    let mut n = 0;
    let mut lost = Vec::new();
    for &&(w, g, ref row) in &done {
        let code = told(&s, &mut c, &mut room, &mut n, |a| {
            let mut m = Vec::new();
            write_row(&mut m, a, (0x9000 + w, 1), (g, row));
            m
        })?;
        if code != kernel::judge::CONFLICT {
            lost.push((w, code));
        }
    }
    check!(s.stop(), "a clean stop");
    let last = 11 + beside().len() as u64;
    check!(number == last, "the last open's number is {number}, not {last}");
    check!(lost.is_empty(), "writes told `done`, then not there (ask, code): {lost:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}

fn a_root_call_s_end_follows_the_front_s_order() -> Result<(), String> {
    let dir = Scratch::new();
    let halts: Halts = Arc::default();
    let (s, hosts, mut room) = one_server(&dir, &halts)?;
    let views = s.views();
    check!(views.len() == 1 + holders(), "{} kernel threads, not {}", views.len(), 1 + holders());
    let front = Arc::clone(&views[0].stats);
    let mut ends = Vec::new();
    for held in [false, true] {
        let mut c = Client::new(&hosts[0]);
        let mut m = Vec::new();
        root_call(&mut m, 1);
        c.send(&sealed(&m));
        let link = taken_call(&s, &mut room)?;
        if held {
            // The front holds after its next line read, so the down waits
            // on its inbox.
            front.gap.store(1, Ordering::Release);
            let end = Instant::now() + Duration::from_secs(10);
            while front.gap.load(Ordering::Acquire) != 2 && Instant::now() < end {
                thread::sleep(Duration::from_millis(1));
            }
            check!(front.gap.load(Ordering::Acquire) == 2, "the front never held");
        }
        // The link ends; every thread not held steps its down.
        let _ = c.sock.shutdown(Shutdown::Both);
        drop(c);
        thread::sleep(Duration::from_millis(300));
        // Held, the front goes on 300 ms after the hand-in's record is on
        // its line queue: it steps the record, then the down.
        let release = held.then(|| {
            let f = Arc::clone(&front);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(300));
                f.gap.store(0, Ordering::Release);
            })
        });
        let e = root_end(link, 1);
        let _ = s.call(Call::HandIn(e.clone()));
        if let Some(r) = release {
            r.join().map_err(|_| "the release panicked")?;
        }
        ends.push(e);
    }
    let _ = turn_all(&[&s], &mut room, 300, || false);
    check!(s.stop(), "a clean stop");
    let events = threads_events(dir.path())?;
    let hand_ins = |t: u64| -> Vec<Vec<u8>> {
        events
            .iter()
            .filter(|(k, _)| *k == t)
            .flat_map(|(_, ev)| ev.iter().filter(|e| e.0 == kind::HAND_IN).map(|e| e.2.clone()))
            .collect()
    };
    let (on_front, on_home) = (hand_ins(0), hand_ins(1));
    let which = |e: &Vec<u8>| (on_front.contains(e), on_home.contains(e));
    let (first, second) = (which(&ends[0]), which(&ends[1]));
    check!(on_front.len() + on_home.len() == 2, "{} hand-ins, not 2", on_front.len() + on_home.len());
    check!(first == (true, false), "the end after the front's down is on (the front, the home thread): {first:?}");
    check!(second == (false, true), "the end before the front's down is on (the front, the home thread): {second:?}");
    check!(halted(&halts).is_empty(), "halted: {:?}", halted(&halts));
    Ok(())
}
