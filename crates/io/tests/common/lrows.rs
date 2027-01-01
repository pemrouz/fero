//! The links table's rows (spec/SHELL.md 5.3; 2.7).
//!
//! `LINK_ROWS` drive one link's reader, `io::link::Inbound`, with byte
//! streams: cut at every place and at seeded places, the peer's `HELLO`
//! checked, frames past their caps, frames that do not read, asks written
//! again, Raft numbers past the bound and asks marked `forbidden`.
//! `SOCKET_ROWS` run the link threads on real loopback sockets with a fake
//! kernel side, a test thread that reads the queues and sends frames, and
//! one row with a real Node there; their peers are raw sockets or another
//! server's link threads.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{channel, sync_channel, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::io::link::{self, Came, Got, Inbound, Why};
use ::io::links::{Arrived, Close, Dials, Links, Opts, Out, Outgoing, Returned, Shared, Siblings, ToLinks, Ups};
use ::io::names::Cluster;
use ::io::port::Bell;
use kernel::{Node, NodeIn, NodeOpts, NodeOut, Tape};
use wire::ask::{begin_ask, put_ask_write, put_call, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::crc::crc32;
use wire::frame::{self, begin, seal, Splice, ASK, CAP, HELLO, VERSION};
use wire::link::{put_hello, put_ping, Hello, Ping, Role};
use wire::num::put_u32;
use wire::parts::Body;
use wire::raft::{self, AppendHead, Data, Head as RaftHead, Kind};
use wire::tape::{Group, Header};
use wire::value::{put_value, Value};

use super::server::ports;
use super::Row;
use crate::check;

/// The rows that drive one link's reader with bytes.
pub const LINK_ROWS: &[(&str, Row)] = &[
    ("a_stream_cut_anywhere_gives_the_same_frames", a_stream_cut_anywhere_gives_the_same_frames),
    ("member_hellos_are_checked_against_the_list", member_hellos_are_checked_against_the_list),
    ("a_peer_of_another_project_is_refused", a_peer_of_another_project_is_refused),
    ("a_directory_hello_on_a_member_port_closes_bad_shape", a_directory_hello_on_a_member_port_closes_bad_shape),
    ("a_frame_that_does_not_read_closes_bad_shape", a_frame_that_does_not_read_closes_bad_shape),
    ("a_frame_past_the_cap_closes_before_its_body", a_frame_past_the_cap_closes_before_its_body),
    ("a_frame_is_cut_only_once_its_header_is_whole", a_frame_is_cut_only_once_its_header_is_whole),
    ("a_batch_past_its_cap_closes_too_large", a_batch_past_its_cap_closes_too_large),
    ("an_ask_in_a_long_form_goes_on_written_again", an_ask_in_a_long_form_goes_on_written_again),
    ("raft_numbers_past_the_bound_close_bad_shape", raft_numbers_past_the_bound_close_bad_shape),
    ("outside_writes_and_calls_in_stream_0_are_marked", outside_writes_and_calls_in_stream_0_are_marked),
    ("a_client_may_not_send_what_only_a_member_sends", a_client_may_not_send_what_only_a_member_sends),
    ("a_first_frame_that_does_not_read_gives_no_up", a_first_frame_that_does_not_read_gives_no_up),
];

/// The rows on real sockets.
pub const SOCKET_ROWS: &[(&str, Row)] = &[
    ("two_members_link_up_and_frames_go_both_ways", two_members_link_up_and_frames_go_both_ways),
    ("a_clients_hello_and_ask_in_one_frame_go_up_in_order", a_clients_hello_and_ask_in_one_frame_go_up_in_order),
    ("another_projects_peer_is_closed_unheard", another_projects_peer_is_closed_unheard),
    ("a_member_not_on_the_list_is_closed_unheard", a_member_not_on_the_list_is_closed_unheard),
    ("a_silent_member_link_is_closed_and_dialled_again", a_silent_member_link_is_closed_and_dialled_again),
    ("a_link_with_no_hello_is_closed_for_silence", a_link_with_no_hello_is_closed_for_silence),
    ("a_client_link_is_never_closed_for_silence", a_client_link_is_never_closed_for_silence),
    ("a_failed_dial_is_made_again", a_failed_dial_is_made_again),
    ("a_start_of_the_root_is_dialled_while_it_is_followed", a_start_of_the_root_is_dialled_while_it_is_followed),
    (
        "of_two_member_links_the_higher_number_stays_with_a_real_node",
        of_two_member_links_the_higher_number_stays_with_a_real_node,
    ),
    (
        "appends_with_no_ping_keep_a_member_heard_with_a_real_node",
        appends_with_no_ping_keep_a_member_heard_with_a_real_node,
    ),
    ("shared_parts_are_written_in_place", shared_parts_are_written_in_place),
    ("a_full_inbox_holds_frames_in_order", a_full_inbox_holds_frames_in_order),
    ("a_kernel_close_writes_what_is_queued_then_shuts", a_kernel_close_writes_what_is_queued_then_shuts),
    ("a_member_link_past_its_cap_is_closed_and_dialled_again", a_member_link_past_its_cap_is_closed_and_dialled_again),
    ("accepted_links_go_to_the_thread_with_fewest", accepted_links_go_to_the_thread_with_fewest),
    ("one_port_on_this_machine_alone", one_port_on_this_machine_alone),
    ("sent_counts_only_what_the_socket_took", sent_counts_only_what_the_socket_took),
    ("a_link_waiting_for_its_inbox_is_not_read", a_link_waiting_for_its_inbox_is_not_read),
    ("a_link_closed_while_frames_wait_goes_down_after_them", a_link_closed_while_frames_wait_goes_down_after_them),
    ("a_read_cut_by_its_budget_goes_on_at_once", a_read_cut_by_its_budget_goes_on_at_once),
    ("a_taken_link_hears_this_servers_hello_first", a_taken_link_hears_this_servers_hello_first),
    (
        "a_client_links_deliveries_wait_and_an_answer_goes_at_once",
        a_client_links_deliveries_wait_and_an_answer_goes_at_once,
    ),
];

const PROJECT: &str = "shop";
const SEED: [u8; 16] = [3; 16];
/// Member `me`'s root id, which its `HELLO` names: each its own, since
/// the peer id is made from it alone (spec/DISK.md 2.9).
fn disk(me: usize) -> [u8; 16] {
    [0x0d + u8::try_from(me).unwrap(); 16]
}

// ---- bytes ----

/// A message's bytes: `verb`, `flags`, then `body`, its length made right.
fn msg(verb: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![verb, flags];
    put_u32(&mut m, u32::try_from(body.len()).unwrap());
    m.extend_from_slice(body);
    m
}

/// A frame of `messages`, sealed at version 1.
fn frame_of(messages: &[Vec<u8>]) -> Vec<u8> {
    let mut f = Vec::new();
    begin(&mut f);
    for m in messages {
        f.extend_from_slice(m);
    }
    seal(&mut f, VERSION, &[]).unwrap();
    f
}

/// A `HELLO` message.
fn hello_msg(project: &str, role: Role, member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    let h = Hello { role, member, ..Hello::client(project, VERSION, [5; 16]) };
    put_hello(&mut m, &h).unwrap();
    m
}

/// The id of the root the server here is on.
const ROOT: [u8; 16] = [0xee; 16];

/// A client's `HELLO` message.
fn client_hello() -> Vec<u8> {
    hello_msg(PROJECT, Role::Client, [0; 16])
}

/// A `PING` message.
fn ping(clock: u64) -> Vec<u8> {
    let mut m = Vec::new();
    put_ping(&mut m, Ping::at(clock)).unwrap();
    m
}

/// An ask: a write of one item (`count` 1) or of none, or a root call,
/// in `stream`.
fn an_ask(kind: AskKind, stream: u64, count: u64) -> Vec<u8> {
    let write = matches!(kind, AskKind::Write);
    let head = AskHead {
        ask: 3,
        kind,
        resource: [7; 16],
        check: None,
        stream,
        number: if write { 4 } else { 0 },
        floor: if write { 2 } else { 0 },
        copy: 0,
        call_id: 7,
        time_left: 5000,
        before: if write { 3 } else { 0 },
        stage: 0,
        path: NO_PATH,
        count,
    };
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head);
    if write && count > 0 {
        put_ask_write(&mut m, Type::Update, &[Step::Text("u1")], &[Step::Text("a")], None, Some(&[5, 10]), Guard::None);
    } else if !write {
        let mut arg = Vec::new();
        put_value(&mut arg, &Value::Int(3));
        put_call(&mut m, "add", &arg);
    }
    frame::end_message(&mut m, at, 0).unwrap();
    m
}

/// A cluster of three on loopback, this server the one whose name is
/// highest, so the other two dial it.
fn three() -> Cluster {
    let hosts = ["127.0.0.1:7001", "127.0.0.1:7002", "127.0.0.1:7003"];
    let c = Cluster::new(PROJECT, &hosts, 0).unwrap();
    let top = (0..3).max_by_key(|&k| c.members[k].name).unwrap();
    Cluster::new(PROJECT, &hosts, top).unwrap()
}

/// A member of `c` with a lower name than this server's.
fn lower(c: &Cluster) -> [u8; 16] {
    c.members.iter().find(|m| m.name < c.mine().name).unwrap().name
}

/// Everything `bytes` gives a fresh reader of a link come as `came`, fed
/// in the pieces `cuts` makes: the things, then the close if one came.
fn feed(c: &Cluster, came: Came, bytes: &[u8], cuts: &[usize]) -> (Vec<Got>, Option<Why>) {
    let mut i = Inbound::new(came, ROOT);
    let mut got = Vec::new();
    let mut from = 0;
    for &to in cuts.iter().chain([&bytes.len()]) {
        i.push(&bytes[from..to]);
        from = to;
        loop {
            match i.next(c) {
                Ok(Some(g)) => got.push(g),
                Ok(None) => break,
                Err(why) => return (got, Some(why)),
            }
        }
    }
    (got, None)
}

/// A member link taken, its peer's `HELLO` passed, then `frames`.
fn as_member(frames: &[Vec<u8>]) -> (Vec<Got>, Option<Why>) {
    let c = three();
    let mut bytes = frame_of(&[hello_msg(PROJECT, Role::Member, lower(&c))]);
    for f in frames {
        bytes.extend_from_slice(f);
    }
    feed(&c, Came::Taken, &bytes, &[])
}

/// A client link, its `HELLO` passed, then `frames`.
fn as_client(frames: &[Vec<u8>]) -> (Vec<Got>, Option<Why>) {
    let mut bytes = frame_of(&[client_hello()]);
    for f in frames {
        bytes.extend_from_slice(f);
    }
    feed(&three(), Came::Taken, &bytes, &[])
}

fn a_stream_cut_anywhere_gives_the_same_frames() -> Result<(), String> {
    let c = three();
    // A client's `HELLO` and two asks in one frame, then three frames.
    let first = frame_of(&[client_hello(), an_ask(AskKind::Write, 9, 1), an_ask(AskKind::Call, 9, 0)]);
    let mut bytes = first.clone();
    for f in [frame_of(&[ping(1)]), frame_of(&[an_ask(AskKind::Write, 9, 1), ping(2)]), frame_of(&[ping(3)])] {
        bytes.extend_from_slice(&f);
    }
    let (whole, end) = feed(&c, Came::Taken, &bytes, &[]);
    check!(end.is_none(), "the stream closed: {end:?}");
    check!(whole.len() == 5, "{} things, not 5", whole.len());
    let Got::Up { hello, role } = &whole[0] else { return Err("the first is not the up".into()) };
    check!(hello[..] == client_hello()[6..] && *role == Role::Client, "the up is not the client's HELLO");
    // The rest of the first frame goes on sealed again with its version.
    let rest = frame_of(&[an_ask(AskKind::Write, 9, 1), an_ask(AskKind::Call, 9, 0)]);
    let Got::Frame { frame, parts, .. } = &whole[1] else { return Err("no rest".into()) };
    check!(*frame == rest, "the rest is not the first frame's asks sealed again");
    check!(parts.messages.len() == 2, "the rest has {} parts", parts.messages.len());
    for at in 0..=bytes.len() {
        let got = feed(&c, Came::Taken, &bytes, &[at]);
        check!(got == (whole.clone(), None), "cut at {at}: {got:?}");
    }
    let mut x: u64 = 1;
    for seed in 0..64 {
        let mut cuts = Vec::new();
        let mut at = 0;
        loop {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            at += 1 + usize::try_from((x >> 33) % 48).unwrap();
            if at >= bytes.len() {
                break;
            }
            cuts.push(at);
        }
        let got = feed(&c, Came::Taken, &bytes, &cuts);
        check!(got == (whole.clone(), None), "seed {seed}, cuts {cuts:?}: {got:?}");
    }
    Ok(())
}

fn member_hellos_are_checked_against_the_list() -> Result<(), String> {
    let c = three();
    let me = c.mine().name;
    let low = lower(&c);
    let up = |came, who: [u8; 16], role| {
        let (got, end) = feed(&c, came, &frame_of(&[hello_msg(PROJECT, role, who)]), &[]);
        match (got.first(), end) {
            (Some(Got::Up { .. }), None) => Ok(()),
            (_, Some(why)) => Err(why),
            _ => Err(Why::Shape),
        }
    };
    check!(up(Came::Taken, low, Role::Member) == Ok(()), "a lower member is refused");
    check!(up(Came::Taken, me, Role::Member) == Err(Why::Cluster), "this server itself is taken");
    check!(up(Came::Taken, [1; 16], Role::Member) == Err(Why::Cluster), "a member not on the list is taken");
    check!(up(Came::Taken, [0; 16], Role::Client) == Ok(()), "a client is refused");
    // Another start of this server's root is no member of the list, and any
    // name will do (spec/DISK.md 2.13). It sends no `PING`; a member does.
    for (disk, pinged) in [(ROOT, false), ([7; 16], true)] {
        let mut m = Vec::new();
        let who = if pinged { low } else { [1; 16] };
        put_hello(&mut m, &Hello::member(PROJECT, VERSION, who, disk, [5; 16])).unwrap();
        let mut i = Inbound::new(Came::Taken, ROOT);
        i.push(&frame_of(&[m]));
        check!(matches!(i.next(&c), Ok(Some(Got::Up { role: Role::Member, .. }))), "root {disk:?} is refused");
        check!(
            i.pinged() == pinged,
            "root {disk:?}: a PING is {}",
            if pinged { "not waited for" } else { "waited for" }
        );
    }
    // This server dials a member with a higher name, and wants that one.
    let d = Cluster::new(PROJECT, &["127.0.0.1:7001", "127.0.0.1:7002", "127.0.0.1:7003"], 0).unwrap();
    let mut by_name: Vec<_> = d.members.iter().map(|m| m.name).collect();
    by_name.sort_unstable();
    let low_c = Cluster::new(PROJECT, &["127.0.0.1:7001", "127.0.0.1:7002", "127.0.0.1:7003"], {
        (0..3).find(|&k| d.members[k].name == by_name[0]).unwrap()
    })
    .unwrap();
    let high = by_name[2];
    let mid = by_name[1];
    let dial = |came, who: [u8; 16], role| {
        let (got, end) = feed(&low_c, came, &frame_of(&[hello_msg(PROJECT, role, who)]), &[]);
        match (got.first(), end) {
            (Some(Got::Up { .. }), None) => Ok(()),
            (_, Some(why)) => Err(why),
            _ => Err(Why::Shape),
        }
    };
    check!(dial(Came::Dialled(high), high, Role::Member) == Ok(()), "the member dialled is refused");
    check!(dial(Came::Dialled(high), mid, Role::Member) == Err(Why::Cluster), "another member on a dial is taken");
    check!(dial(Came::Dialled(high), [0; 16], Role::Client) == Err(Why::Cluster), "a client on a dial is taken");
    // A higher member on a link taken: it should not have dialled.
    check!(dial(Came::Taken, high, Role::Member) == Err(Why::Cluster), "a higher member's dial is taken");
    // A frame of version 2, and a first message that is no `HELLO`.
    let mut v2 = Vec::new();
    begin(&mut v2);
    v2.extend_from_slice(&client_hello());
    seal(&mut v2, 2, &[]).unwrap();
    check!(feed(&c, Came::Taken, &v2, &[]).1 == Some(Why::Shape), "a frame of version 2 is taken");
    let no_hello = frame_of(&[ping(1), client_hello()]);
    check!(feed(&c, Came::Taken, &no_hello, &[]).1 == Some(Why::Shape), "a first frame with no HELLO first is taken");
    Ok(())
}

fn a_peer_of_another_project_is_refused() -> Result<(), String> {
    let c = three();
    for (role, who) in [(Role::Client, [0; 16]), (Role::Member, lower(&c))] {
        let (got, end) = feed(&c, Came::Taken, &frame_of(&[hello_msg("other", role, who)]), &[]);
        check!(got.is_empty() && end == Some(Why::Project), "{role:?} of another project: {got:?}, {end:?}");
    }
    Ok(())
}

fn a_directory_hello_on_a_member_port_closes_bad_shape() -> Result<(), String> {
    // A member port takes no directory link (SHAPES 7.3), taken or
    // dialled, whatever member id it names.
    let c = three();
    let low = lower(&c);
    for came in [Came::Taken, Came::Dialled(low)] {
        for who in [[0; 16], low] {
            let (got, end) = feed(&c, came, &frame_of(&[hello_msg(PROJECT, Role::Directory, who)]), &[]);
            check!(got.is_empty() && end == Some(Why::Shape), "{came:?}, {who:?}: {got:?}, {end:?}");
        }
    }
    Ok(())
}

fn a_frame_that_does_not_read_closes_bad_shape() -> Result<(), String> {
    // A checksum gone wrong.
    let mut bad = frame_of(&[ping(1)]);
    bad[8] ^= 1;
    let (got, end) = as_client(&[frame_of(&[ping(1)]), bad]);
    check!(got.len() == 2 && end == Some(Why::Shape), "a bad checksum: {} things, {end:?}", got.len());
    // A write of no item (the kernel's open point, count 0), and a ping
    // with a byte after it.
    let mut long_ping = ping(1);
    long_ping.push(0);
    let long_ping = msg(long_ping[0], long_ping[1], &long_ping[6..]);
    for f in [frame_of(&[an_ask(AskKind::Write, 9, 0)]), frame_of(&[long_ping])] {
        let (got, end) = as_client(&[f]);
        check!(got.len() == 1 && end == Some(Why::Shape), "a bad message: {} things, {end:?}", got.len());
    }
    Ok(())
}

fn a_frame_past_the_cap_closes_before_its_body() -> Result<(), String> {
    let c = three();
    let mut bytes = frame_of(&[client_hello()]);
    let mut at_cap = bytes.clone();
    // A header saying 2^22 + 1 bytes of body, and no body: closed at once.
    let mut head = vec![frame::MAGIC, VERSION, 0, 0];
    put_u32(&mut head, CAP + 1);
    put_u32(&mut head, 0);
    bytes.extend_from_slice(&head);
    let (got, end) = feed(&c, Came::Taken, &bytes, &[]);
    check!(got.len() == 1 && end == Some(Why::TooLarge), "a frame past the cap: {got:?}, {end:?}");
    // At the cap it waits for its body.
    head[4..8].copy_from_slice(&CAP.to_le_bytes());
    at_cap.extend_from_slice(&head);
    let (got, end) = feed(&c, Came::Taken, &at_cap, &[]);
    check!(got.len() == 1 && end.is_none(), "a frame at the cap: {got:?}, {end:?}");
    Ok(())
}

/// A frame's length is read only once its header's 12 bytes are there
/// (SHELL 2.7; 2.2): a header whose length is past the cap closes nothing
/// at 8 to 11 bytes, and `too-large` at 12.
fn a_frame_is_cut_only_once_its_header_is_whole() -> Result<(), String> {
    let c = three();
    let hello = frame_of(&[client_hello()]);
    let mut head = vec![frame::MAGIC, VERSION, 0, 0];
    put_u32(&mut head, CAP + 1);
    put_u32(&mut head, 0);
    for n in 8..12 {
        let mut bytes = hello.clone();
        bytes.extend_from_slice(&head[..n]);
        let (got, end) = feed(&c, Came::Taken, &bytes, &[]);
        check!(got.len() == 1 && end.is_none(), "{n} bytes of a header: {got:?}, {end:?}");
    }
    let mut bytes = hello;
    bytes.extend_from_slice(&head);
    let (got, end) = feed(&c, Came::Taken, &bytes, &[]);
    check!(got.len() == 1 && end == Some(Why::TooLarge), "the whole header: {got:?}, {end:?}");
    Ok(())
}

/// An `APPEND` of one entry carrying `batch`.
fn an_append(batch: &[u8]) -> Vec<u8> {
    let head = RaftHead { group: Group { resource: [7; 16], group: 1 }, incarnation: 0, from: 1, to: 2, term: 6 };
    let fields = AppendHead { head, prev_term: 5, prev_index: 70, commit: 69, kind: Kind::Entries, context: None };
    let mut m = Vec::new();
    let at = raft::begin_append(&mut m, &fields, 1);
    raft::put_entry(&mut m, 5, Data::Batch(batch));
    raft::end_append(&mut m, at, &fields).unwrap();
    m
}

/// A heartbeat, an `APPEND` with no entry, from peer id `from` to `to`.
fn a_heartbeat(from: u64, to: u64) -> Vec<u8> {
    let head = RaftHead { group: Group { resource: [7; 16], group: 1 }, incarnation: 0, from, to, term: 6 };
    let fields = AppendHead { head, prev_term: 0, prev_index: 0, commit: 0, kind: Kind::Heartbeat, context: None };
    let mut m = Vec::new();
    let at = raft::begin_append(&mut m, &fields, 0);
    raft::end_append(&mut m, at, &fields).unwrap();
    m
}

/// A batch of `n` bytes as an `APPEND` carries it, read only by its own
/// length, its first field: the rest is not read at the link.
fn a_batch(n: usize) -> Vec<u8> {
    let mut b = vec![0; n];
    b[..4].copy_from_slice(&u32::try_from(n).unwrap().to_le_bytes());
    b
}

fn a_batch_past_its_cap_closes_too_large() -> Result<(), String> {
    let (got, end) = as_member(&[frame_of(&[an_append(&a_batch(1 << 20))])]);
    check!(got.len() == 2 && end.is_none(), "a batch at its cap: {} things, {end:?}", got.len());
    let (got, end) = as_member(&[frame_of(&[an_append(&a_batch((1 << 20) + 1))])]);
    check!(got.len() == 1 && end == Some(Why::TooLarge), "a batch past its cap: {} things, {end:?}", got.len());
    Ok(())
}

fn an_ask_in_a_long_form_goes_on_written_again() -> Result<(), String> {
    let legal = an_ask(AskKind::Write, 9, 1);
    // Field 1, the ask's number 3, in two bytes.
    let mut body = vec![0x83, 0x00];
    body.extend_from_slice(&legal[7..]);
    let long = msg(ASK, legal[1], &body);
    let (got, end) = as_client(&[frame_of(&[long])]);
    check!(end.is_none(), "closed: {end:?}");
    let Some(Got::Frame { frame, parts, .. }) = got.get(1) else { return Err(format!("no frame: {got:?}")) };
    let p = parts.messages.first().ok_or("no part")?;
    check!(matches!(p.body, Body::Again { .. }), "the ask was not written again");
    check!(parts.body(frame, p) == &legal[6..], "the ask written again is not its legal form");
    Ok(())
}

/// The golden Raft messages with a term or an index at 2^62.
fn past_the_bound() -> Vec<(String, Vec<u8>)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../wire/golden");
    let mut all = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !(name.starts_with("bad-raft-") && name.ends_with("-2-62.txt")) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut bytes = Vec::new();
        for line in text.lines().filter(|l| !l.starts_with('=')) {
            let code = line.split('#').next().unwrap_or("");
            bytes.extend(code.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()));
        }
        all.push((name, bytes));
    }
    all.sort();
    all
}

fn raft_numbers_past_the_bound_close_bad_shape() -> Result<(), String> {
    let all = past_the_bound();
    check!(all.len() >= 15, "{} golden files at 2^62", all.len());
    for (name, m) in all {
        let (got, end) = as_member(&[frame_of(&[m])]);
        check!(got.len() == 1 && end == Some(Why::Shape), "{name}: {} things, {end:?}", got.len());
    }
    Ok(())
}

fn outside_writes_and_calls_in_stream_0_are_marked() -> Result<(), String> {
    let f = frame_of(&[
        an_ask(AskKind::Write, 0, 1),
        an_ask(AskKind::Write, 9, 1),
        ping(1),
        an_ask(AskKind::Call, 0, 0),
        an_ask(AskKind::Call, 9, 0),
    ]);
    let (got, end) = as_client(&[f]);
    check!(end.is_none(), "closed: {end:?}");
    let Some(Got::Frame { forbidden, .. }) = got.get(1) else { return Err(format!("no frame: {got:?}")) };
    check!(*forbidden == [0, 3], "marked {forbidden:?}, not [0, 3]");
    Ok(())
}

/// `links.3`: a first frame whose `HELLO` passes and whose later message
/// does not read closes its link, and none of it goes on, the up included.
fn a_first_frame_that_does_not_read_gives_no_up() -> Result<(), String> {
    let c = three();
    let bad: [(&str, Vec<u8>); 3] = [
        ("a second HELLO", client_hello()),
        ("a member's verb", msg(frame::ANSWER, 0, &[1])),
        ("a PING cut short", msg(frame::PING, 0, &[1])),
    ];
    for (what, m) in bad {
        let (got, end) = feed(&c, Came::Taken, &frame_of(&[client_hello(), m]), &[]);
        check!(end == Some(Why::Shape), "{what}: closed {end:?}");
        check!(got.is_empty(), "{what}: {} things went on before the close: {got:?}", got.len());
    }
    Ok(())
}

fn a_client_may_not_send_what_only_a_member_sends() -> Result<(), String> {
    let append = frame_of(&[an_append(&a_batch(64))]);
    let (_, end) = as_member(std::slice::from_ref(&append));
    check!(end.is_none(), "a member's append closed: {end:?}");
    let (_, end) = as_client(&[append]);
    check!(end == Some(Why::Shape), "a client's append: {end:?}");
    // A second `HELLO` from anyone.
    let (_, end) = as_client(&[frame_of(&[client_hello()])]);
    check!(end == Some(Why::Shape), "a second HELLO: {end:?}");
    Ok(())
}

// ---- sockets ----

/// The links table's dials: two threads, and a `ping_ms` of 20, so a link
/// is silent after 200 ms, unless a row gives its own.
const DIALS: Dials = Dials {
    threads: 2,
    ping_ms: 20,
    redial_ms: 20,
    retry_ms: 1,
    queue: 1024,
    outbox: 8 << 20,
    member_cap: 64 << 20,
    read: 64 << 10,
    pass: 1 << 20,
    wait_ns: 0,
};

/// Dials under which no row waits on silence.
const QUIET: Dials = Dials { ping_ms: 60_000, ..DIALS };

/// The longest a row waits for something to come.
const WAIT_MS: u64 = 5_000;

/// A server's link threads with a fake kernel side: the test thread,
/// which takes from the queues and sends frames.
struct Side {
    links: Option<Links>,
    to: ToLinks,
    members: Receiver<Arrived>,
    asks: Receiver<Arrived>,
    returns: Receiver<Returned>,
    /// What came on the member inbox and the ask inbox, in order.
    m: Vec<Arrived>,
    a: Vec<Arrived>,
    /// The `Sent` counts, summed by link.
    sent: BTreeMap<u32, u64>,
    /// The other starts of its root that it follows.
    siblings: Arc<Siblings>,
}

impl Side {
    fn start(hosts: &[String], me: usize, dials: Dials, inbox: usize) -> Result<Side, String> {
        Side::start_with(hosts, me, dials, inbox, None, false)
    }

    /// A side whose links run under the test feature's `keys`, if given,
    /// and route by the table when `routed` (spec/SHELL.md 2.15).
    fn start_with(
        hosts: &[String],
        me: usize,
        dials: Dials,
        inbox: usize,
        keys: Option<::io::sock::Keys>,
        routed: bool,
    ) -> Result<Side, String> {
        let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
        let cluster = Cluster::new(PROJECT, &hosts, me).map_err(|e| format!("{e:?}"))?;
        let (mtx, members) = sync_channel(inbox);
        let (atx, asks) = sync_channel(inbox);
        let (rtx, returns) = channel();
        let ups = Ups { members: mtx, asks: atx, returns: rtx, kernel: Some(bound_bell()) };
        let siblings = Arc::default();
        let opts = Opts {
            cluster,
            open: false,
            seed: SEED,
            disk: disk(me),
            dials,
            asks: None,
            keys,
            rendezvous: Vec::new(),
            siblings: Arc::clone(&siblings),
            watch: None,
        };
        let start = if routed { Links::start_routed } else { Links::start };
        let (links, to) = start(opts, ups).map_err(|e| format!("{e:?}"))?;
        let (m, a, sent) = (Vec::new(), Vec::new(), BTreeMap::new());
        Ok(Side { links: Some(links), to, members, asks, returns, m, a, sent, siblings })
    }

    fn links(&self) -> &Links {
        self.links.as_ref().unwrap()
    }

    /// Takes all that waits on the queues.
    fn take(&mut self) {
        while let Ok(x) = self.members.try_recv() {
            self.m.push(x);
        }
        while let Ok(x) = self.asks.try_recv() {
            self.a.push(x);
        }
        while let Ok(Returned::Sent { link, count }) = self.returns.try_recv() {
            *self.sent.entry(link).or_default() += count;
        }
    }

    /// Takes until `done` holds or `ms` pass: whether it held.
    fn until(&mut self, ms: u64, done: impl Fn(&Side) -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            self.take();
            if done(self) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            thread::park_timeout(Duration::from_millis(1));
        }
    }

    fn send(&mut self, out: Out) {
        self.to.try_send(out).unwrap();
    }

    fn stop(&mut self) -> Result<(), String> {
        let clean = self.links.take().is_some_and(Links::stop);
        check!(clean, "a link thread panicked");
        Ok(())
    }
}

/// The links of `items` that came up, in order.
fn ups(items: &[Arrived]) -> Vec<u32> {
    items.iter().filter_map(|x| if let Arrived::Up { link, .. } = x { Some(*link) } else { None }).collect()
}

/// A raw peer on `addr`, its reads bounded in time.
fn connect(addr: SocketAddr) -> TcpStream {
    let s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_millis(WAIT_MS))).unwrap();
    s
}

/// One whole frame from a raw peer's socket.
fn read_frame(s: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let mut f = vec![0; 12];
    s.read_exact(&mut f)?;
    let len = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
    f.resize(12 + usize::try_from(len).unwrap(), 0);
    s.read_exact(&mut f[12..])?;
    Ok(f)
}

/// The server's `HELLO` from a raw peer's socket: its member name.
fn their_hello(s: &mut impl Read) -> Result<[u8; 16], String> {
    let f = read_frame(s).map_err(|e| format!("no HELLO: {e}"))?;
    let read = frame::read(&f, CAP).map_err(|e| format!("{e:?}"))?;
    let m = read.messages().next().ok_or("an empty frame")?;
    check!(m.verb == HELLO, "the first frame is not a HELLO");
    let h = wire::link::hello(m.body).map_err(|e| format!("{e:?}"))?;
    check!(h.project == PROJECT && h.role == Role::Member, "the server's HELLO: {h:?}");
    Ok(h.member)
}

/// Whether the server ends the raw peer's link within `ms`.
fn ended_within(s: &mut TcpStream, ms: u64) -> bool {
    s.set_read_timeout(Some(Duration::from_millis(ms))).unwrap();
    let mut buf = [0; 4096];
    loop {
        match s.read(&mut buf) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::ConnectionReset => return true,
            Err(_) => return false,
        }
    }
}

/// The `HELLO` frame member `me` of `hosts` sends on `link`.
fn member_hello(hosts: &[String], me: usize, link: u32) -> Vec<u8> {
    let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let c = Cluster::new(PROJECT, &hosts, me).unwrap();
    let mut f = Vec::new();
    link::hello(&c, disk(me), &SEED, link, &mut f);
    f
}

/// The place in `hosts` of the member with the lower name of the two.
fn lower_of_two(hosts: &[String]) -> usize {
    let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let c = Cluster::new(PROJECT, &hosts, 0).unwrap();
    usize::from(c.members[1].name < c.members[0].name)
}

fn two_members_link_up_and_frames_go_both_ways() -> Result<(), String> {
    two_members(None)
}

/// Two members' link, under the test feature's `keys` if given.
fn two_members(keys: Option<::io::sock::Keys>) -> Result<(), String> {
    let hosts = ports(2);
    let lo = lower_of_two(&hosts);
    // The side that does not dial starts first, so the lower name's one
    // dial finds a listener: a dial refused is made again, and counted.
    let mut sides = [None, None];
    for me in [1 - lo, lo] {
        sides[me] = Some(Side::start_with(&hosts, me, QUIET, 64, keys.clone(), false)?);
    }
    let [Some(mut a), Some(mut b)] = sides else { return Err("a side did not start".into()) };
    let both = a.until(WAIT_MS, |s| !s.m.is_empty()) && b.until(WAIT_MS, |s| !s.m.is_empty());
    check!(both, "no link came up: {:?} {:?}", a.m, b.m);
    check!(
        [a.links().dials(), b.links().dials()] == if lo == 0 { [1, 0] } else { [0, 1] },
        "dials {} and {}: the lower name dials once",
        a.links().dials(),
        b.links().dials()
    );
    let mut links = [0; 2];
    for (k, (side, other)) in [(&a, 1), (&b, 0)].into_iter().enumerate() {
        let Some(Arrived::Up { link, hello }) = side.m.first() else { return Err("no up".into()) };
        let h = wire::link::hello(hello).map_err(|e| format!("{e:?}"))?;
        let other_hello = member_hello(&hosts, other, 1);
        let want = wire::link::hello(&other_hello[18..]).unwrap().member;
        check!(h.role == Role::Member && h.member == want, "side {k}: the up is not the other member's");
        links[k] = *link;
    }
    one_way(&mut a, &mut b, links[0])?;
    one_way(&mut b, &mut a, links[1])?;
    check!(ups(&a.m).len() == 1 && ups(&b.m).len() == 1, "more than one link: {:?} {:?}", a.m, b.m);
    a.stop()?;
    b.stop()
}

/// A frame from `from` on its `link` comes whole to `to`, and `from` hears
/// its bytes `Sent`.
fn one_way(from: &mut Side, to: &mut Side, link: u32) -> Result<(), String> {
    let f = frame_of(&[ping(1), ping(2)]);
    from.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    let came = to.until(WAIT_MS, |s| s.m.iter().any(|x| matches!(x, Arrived::Frame { frame, .. } if *frame == f)));
    check!(came, "the frame did not come: {:?}", to.m);
    let len = u64::try_from(f.len()).unwrap();
    check!(from.until(WAIT_MS, |s| s.sent.get(&link) == Some(&len)), "sent {:?}, not {len}", from.sent);
    Ok(())
}

fn a_clients_hello_and_ask_in_one_frame_go_up_in_order() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, DIALS, 64)?;
    let mut c = connect(side.links().local_addr());
    c.write_all(&frame_of(&[client_hello(), an_ask(AskKind::Write, 9, 1)])).unwrap();
    check!(their_hello(&mut c)? == lower_than_none(&hosts), "the server's HELLO names another member");
    check!(side.until(WAIT_MS, |s| s.a.len() >= 2), "came: {:?}", side.a);
    let Arrived::Up { link, hello } = &side.a[0] else { return Err(format!("not an up first: {:?}", side.a)) };
    let link = *link;
    check!(hello[..] == client_hello()[6..], "the up's body is not the client's HELLO");
    let rest = frame_of(&[an_ask(AskKind::Write, 9, 1)]);
    check!(
        matches!(&side.a[1], Arrived::Frame { link: l, frame, .. } if *l == link && *frame == rest),
        "the ask did not follow: {:?}",
        side.a[1]
    );
    let f = frame_of(&[ping(7)]);
    side.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    check!(read_frame(&mut c).ok() == Some(f.clone()), "the client did not read the frame");
    let len = u64::try_from(f.len()).unwrap();
    check!(side.until(WAIT_MS, |s| s.sent.get(&link) == Some(&len)), "sent {:?}, not {len}", side.sent);
    // Two outside asks in stream 0, a write and a call, and one in stream
    // 9: the frame goes up whole, and the two are counted `forbidden`.
    c.write_all(&frame_of(&[an_ask(AskKind::Write, 0, 1), an_ask(AskKind::Call, 0, 0), an_ask(AskKind::Write, 9, 1)]))
        .unwrap();
    check!(side.until(WAIT_MS, |s| s.a.len() == 3), "the frame did not come: {:?}", side.a);
    check!(side.links().forbidden() == 2, "{} marked forbidden, not 2", side.links().forbidden());
    drop(c);
    check!(side.until(WAIT_MS, |s| s.a.len() == 4), "no down: {:?}", side.a);
    check!(side.a[3] == Arrived::Down { link }, "not the down last: {:?}", side.a[3]);
    check!(side.m.is_empty(), "the member inbox has {:?}", side.m);
    check!(side.links().closes(Close::Ended) == 1, "closes: {}", side.links().closes(Close::Ended));
    side.stop()
}

/// The member name of the one server of `hosts`.
fn lower_than_none(hosts: &[String]) -> [u8; 16] {
    let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
    Cluster::new(PROJECT, &hosts, 0).unwrap().mine().name
}

/// A raw peer whose `HELLO` is `hello` is closed unheard, counted under
/// `why`.
fn closed_unheard(hello: Vec<u8>, why: Close) -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut c = connect(side.links().local_addr());
    c.write_all(&frame_of(&[hello])).unwrap();
    their_hello(&mut c)?;
    check!(ended_within(&mut c, WAIT_MS), "the link stayed open");
    check!(side.until(WAIT_MS, |s| s.links().closes(why) == 1), "not closed {why:?}");
    side.until(50, |_| false);
    check!(side.a.is_empty() && side.m.is_empty(), "heard: {:?} {:?}", side.a, side.m);
    side.stop()
}

fn another_projects_peer_is_closed_unheard() -> Result<(), String> {
    closed_unheard(hello_msg("other", Role::Client, [0; 16]), Close::Project)
}

fn a_member_not_on_the_list_is_closed_unheard() -> Result<(), String> {
    closed_unheard(hello_msg(PROJECT, Role::Member, [1; 16]), Close::Cluster)
}

/// The next link a raw listener takes within the row's wait.
fn accept_within(l: &TcpListener) -> Result<TcpStream, String> {
    l.set_nonblocking(true).unwrap();
    let end = Instant::now() + Duration::from_millis(WAIT_MS);
    loop {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_millis(WAIT_MS))).unwrap();
                return Ok(s);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < end => {
                thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Err(format!("no dial came: {e}")),
        }
    }
}

/// Two members, this server the one with the lower name, so it dials; the
/// other's address held by a raw listener.
fn dialler() -> (Vec<String>, usize, TcpListener) {
    let hosts = ports(2);
    let lo = lower_of_two(&hosts);
    let other = TcpListener::bind(&hosts[1 - lo]).unwrap();
    (hosts, lo, other)
}

fn a_silent_member_link_is_closed_and_dialled_again() -> Result<(), String> {
    let (hosts, lo, other) = dialler();
    let mut side = Side::start(&hosts, lo, DIALS, 64)?;
    let mut first = accept_within(&other)?;
    first.write_all(&member_hello(&hosts, 1 - lo, 1)).unwrap();
    their_hello(&mut first)?;
    check!(side.until(WAIT_MS, |s| s.m.len() == 1), "no up: {:?}", side.m);
    // Silent from here: closed after 10 x 20 ms, and dialled again.
    let at = Instant::now();
    check!(ended_within(&mut first, WAIT_MS), "the silent link stayed open");
    check!(at.elapsed() >= Duration::from_millis(150), "closed after {:?}, before its silence", at.elapsed());
    let mut second = accept_within(&other)?;
    their_hello(&mut second)?;
    check!(side.until(WAIT_MS, |s| s.m.len() == 2), "no down: {:?}", side.m);
    let Arrived::Up { link, .. } = side.m[0] else { return Err("no up".into()) };
    check!(side.m[1] == Arrived::Down { link }, "not the down: {:?}", side.m[1]);
    check!(side.links().closes(Close::Silent) >= 1, "not counted silent");
    check!(side.links().dials() >= 2, "dials: {}", side.links().dials());
    side.stop()
}

/// A link taken whose peer's `HELLO` does not come is closed, whatever part
/// of it came: this server speaks once the first 8 bytes are there, the last
/// of them alone among them, and not before (spec/BROWSER.md 2).
fn a_link_with_no_hello_is_closed_for_silence() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, DIALS, 64)?;
    let hello = frame_of(&[client_hello()]);
    for (k, n) in (1..).zip([0, 1, 7, 8, 12, hello.len() - 1]) {
        let mut c = connect(side.links().local_addr());
        c.write_all(&hello[..n]).unwrap();
        if n < 8 {
            let got = c.read(&mut [0; 1]).map_err(|e| format!("{n} bytes: {e}"))?;
            check!(got == 0, "{n} bytes said nothing of the link, and were answered");
        } else {
            their_hello(&mut c).map_err(|e| format!("{n} bytes: {e}"))?;
            check!(ended_within(&mut c, WAIT_MS), "a link with {n} bytes of a HELLO stayed open");
        }
        check!(side.until(WAIT_MS, |s| s.links().closes(Close::Silent) == k), "{n} bytes: not counted silent");
    }
    check!(side.a.is_empty() && side.m.is_empty(), "heard: {:?} {:?}", side.a, side.m);
    side.stop()
}

fn a_client_link_is_never_closed_for_silence() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, DIALS, 64)?;
    let mut c = connect(side.links().local_addr());
    c.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut c)?;
    check!(side.until(WAIT_MS, |s| s.a.len() == 1), "no up");
    let Arrived::Up { link, .. } = side.a[0] else { return Err("no up".into()) };
    // Three times its silence.
    side.until(600, |_| false);
    let f = frame_of(&[ping(9)]);
    side.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    check!(read_frame(&mut c).ok() == Some(f), "the quiet client's link was closed");
    check!(side.a.len() == 1 && side.links().closes(Close::Silent) == 0, "closed: {:?}", side.a);
    side.stop()
}

fn a_failed_dial_is_made_again() -> Result<(), String> {
    let (hosts, lo, other) = dialler();
    // Nothing listens there now.
    drop(other);
    let mut side = Side::start(&hosts, lo, DIALS, 64)?;
    check!(side.until(WAIT_MS, |s| s.links().dials() >= 3), "dials: {}", side.links().dials());
    check!(side.m.is_empty(), "heard: {:?}", side.m);
    side.stop()
}

/// DISK 2.13: another start of this server's root is dialled, and again when
/// that fails, for as long as the reader says this one follows it.
fn a_start_of_the_root_is_dialled_while_it_is_followed() -> Result<(), String> {
    let hosts = ports(2);
    let mut side = Side::start(&hosts[..1], 0, DIALS, 64)?;
    for _ in 0..2 {
        let before = side.links().dials();
        side.siblings.say([hosts[1].clone()].into());
        check!(side.until(WAIT_MS, |s| s.links().dials() >= before + 3), "dials: {}", side.links().dials());
        side.siblings.say([].into());
        // One may be on its way as it is said.
        side.until(100, |_| false);
        let after = side.links().dials();
        check!(!side.until(200, |s| s.links().dials() > after), "dialled and not followed");
    }
    side.stop()
}

/// `links.1` (spec/HEAL.md 2.1, "Two links that meet"): of two member
/// links one side dialled, a real Node keeps the one with the higher link
/// number, here the newer, and closes the other.
fn of_two_member_links_the_higher_number_stays_with_a_real_node() -> Result<(), String> {
    let hosts = ports(2);
    let lo = lower_of_two(&hosts);
    let hi = 1 - lo;
    let mut side = Side::start(&hosts, hi, QUIET, 64)?;
    let (mut node, mut tape, mut out) = real_node(&hosts, hi);
    let mut stepped = 0;
    // The lower member dials twice; the second link is the newer.
    let mut links = Vec::new();
    for k in 0..2 {
        let mut s = connect(side.links().local_addr());
        s.write_all(&member_hello(&hosts, lo, 1)).unwrap();
        their_hello(&mut s)?;
        check!(side.until(WAIT_MS, |s| s.m.len() > k), "link {k} did not come up");
        links.push(s);
        while let Some(x) = side.m.get(stepped).cloned() {
            stepped += 1;
            if let Arrived::Up { link, hello } = &x {
                node.step(NodeIn::LinkUp { link: *link, hello }, &mut tape, &mut out);
                for &(l, code) in &out.closed {
                    side.send(Out::Close { link: l, code });
                }
            }
        }
    }
    check!(ended_within(&mut links[0], WAIT_MS), "the older link stayed open");
    check!(!ended_within(&mut links[1], 300), "the newer link was closed");
    check!(
        side.links().closes(Close::Kernel) == 1,
        "closes on the kernel's word: {}",
        side.links().closes(Close::Kernel)
    );
    side.until(100, |_| false);
    check!(side.m.len() == 2, "a down came for a link Node closed: {:?}", side.m);
    side.stop()
}

/// A real Node as member `me` of `hosts`, its clock stepped by the row.
fn real_node(hosts: &[String], me: usize) -> (Node, Tape, NodeOut) {
    let refs: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let cluster = Cluster::new(PROJECT, &refs, me).unwrap();
    let members = cluster.for_node(&disk(me), &[]);
    let node = Node::new(&NodeOpts {
        project: PROJECT,
        member: cluster.mine().name,
        disk: disk(me),
        seed: SEED,
        index_key: kernel::index::Key::FIXED,
        members: &members,
        disks: &[],
        dials: kernel::flow::Dials::default(),
        fresh_ms: 20,
        session_ms: 1_500,
        election_ms: 10,
        consensus: kernel::Dials::default(),
        threads: kernel::Threads::One,
        ids: &[],
        one_box: true,
    });
    (node, Tape::new(&Header { epoch: 1, member: cluster.mine().name }, 1), NodeOut::default())
}

/// Whether health's one machine row (SHAPES 10.5, kind 5) says gone.
fn gone_in_health(node: &mut Node, tape: &mut Tape, out: &mut NodeOut) -> Result<bool, String> {
    let mut buf = vec![0; 4096];
    node.step(NodeIn::Line(kernel::LineCall::Health(&mut buf)), tape, out);
    let mut r = wire::Reader::new(&buf[..usize::try_from(out.line).unwrap()]);
    let mut gone = Vec::new();
    while !r.is_done() {
        let (kind, len) = (r.u8().unwrap(), r.varint().unwrap());
        let mut b = wire::Reader::new(r.take(len).unwrap());
        if kind == 5 {
            let (_peer, _link, _since) = (b.u64().unwrap(), b.u32().unwrap(), b.varint().unwrap());
            gone.push(b.u8().unwrap() == 1);
        }
    }
    gone.first().copied().filter(|_| gone.len() == 1).ok_or(format!("machine rows: {gone:?}"))
}

/// `link-pings.2` over real sockets: a member that sends `APPEND`s and no
/// `PING` is heard, so not gone past `evict.after` (10 minutes, on the
/// row's clock); once it is silent that long it is.
fn appends_with_no_ping_keep_a_member_heard_with_a_real_node() -> Result<(), String> {
    const EVICT_MS: u64 = 600_000;
    let hosts = ports(2);
    let lo = lower_of_two(&hosts);
    let mut side = Side::start(&hosts, 1 - lo, QUIET, 64)?;
    let (mut node, mut tape, mut out) = real_node(&hosts, 1 - lo);
    let tick = |node: &mut Node, tape: &mut Tape, out: &mut NodeOut, ms: u64| {
        node.step(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: ms }, tape, out);
    };
    tick(&mut node, &mut tape, &mut out, 1);
    let mut s = connect(side.links().local_addr());
    s.write_all(&member_hello(&hosts, lo, 1)).unwrap();
    their_hello(&mut s)?;
    let peer = |k: usize| kernel::members::peer_id(&disk(k));
    let append = frame_of(&[a_heartbeat(peer(lo), peer(1 - lo))]);
    for k in 0..=4 {
        if k > 0 {
            s.write_all(&append).unwrap();
        }
        check!(side.until(WAIT_MS, |s| s.m.len() > k), "frame {k} did not come up");
        match &side.m[k] {
            Arrived::Up { link, hello } => node.step(NodeIn::LinkUp { link: *link, hello }, &mut tape, &mut out),
            Arrived::Frame { link, frame, .. } => {
                node.step(NodeIn::Frame { link: *link, bytes: frame }, &mut tape, &mut out)
            }
            other => return Err(format!("came: {other:?}")),
        };
        check!(out.closed.is_empty(), "Node closed {:?} at frame {k}", out.closed);
        tick(&mut node, &mut tape, &mut out, 1 + k as u64 * EVICT_MS / 3);
    }
    check!(!gone_in_health(&mut node, &mut tape, &mut out)?, "a member heard by its appends is gone");
    tick(&mut node, &mut tape, &mut out, 2 + 4 * EVICT_MS / 3 + EVICT_MS);
    check!(gone_in_health(&mut node, &mut tape, &mut out)?, "a member silent past evict.after is not gone");
    side.stop()
}

fn shared_parts_are_written_in_place() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut c = connect(side.links().local_addr());
    c.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut c)?;
    check!(side.until(WAIT_MS, |s| s.a.len() == 1), "no up");
    let Arrived::Up { link, .. } = side.a[0] else { return Err("no up".into()) };
    // A frame of four pings, the second and the fourth shared parts.
    let (p1, p2, p3, p4) = (ping(1), ping(2), ping(3), ping(4));
    let mut own = Vec::new();
    begin(&mut own);
    own.extend_from_slice(&p1);
    let at2 = u64::try_from(own.len()).unwrap();
    own.extend_from_slice(&p3);
    let at4 = u64::try_from(own.len()).unwrap();
    let splice = |at, p: &[u8]| Splice { at, len: u32::try_from(p.len()).unwrap(), crc: crc32(p) };
    seal(&mut own, VERSION, &[splice(at2, &p2), splice(at4, &p4)]).unwrap();
    let parts = vec![Shared { at: at2, bytes: Arc::from(&p2[..]) }, Shared { at: at4, bytes: Arc::from(&p4[..]) }];
    let out = Outgoing { bytes: own, parts };
    let total = out.len();
    side.send(Out::Frame { link, frame: out });
    let got = read_frame(&mut c).map_err(|e| e.to_string())?;
    check!(got.len() == total, "{} bytes, not {total}", got.len());
    let read = frame::read(&got, CAP).map_err(|e| format!("{e:?}"))?;
    let bodies: Vec<&[u8]> = read.messages().map(|m| m.body).collect();
    check!(bodies == [&p1[6..], &p2[6..], &p3[6..], &p4[6..]], "the pings are out of place");
    let total = u64::try_from(total).unwrap();
    check!(side.until(WAIT_MS, |s| s.sent.get(&link) == Some(&total)), "sent {:?}", side.sent);
    side.stop()
}

/// Client DESIGN 2.10, "The wait before a frame": with a wait on, a
/// client link writes a frame of `DELTA`s alone at once only when its last
/// write is older than the wait; else the frame waits for it, unless a frame
/// of anything else comes, which takes what waits with it, in order.
fn a_client_links_deliveries_wait_and_an_answer_goes_at_once() -> Result<(), String> {
    const W: u64 = 500;
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, Dials { wait_ns: W * 1_000_000, ..QUIET }, 64)?;
    let mut c = connect(side.links().local_addr());
    c.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut c)?;
    check!(side.until(WAIT_MS, |s| s.a.len() == 1), "no up");
    let Arrived::Up { link, .. } = side.a[0] else { return Err("no up".into()) };
    let delta = |k: u8| frame_of(&[msg(frame::DELTA, 0, &[k; 9])]);
    // A frame of two DELTAs, the second's body a shared part.
    let two = {
        let mut own = Vec::new();
        begin(&mut own);
        own.extend_from_slice(&msg(frame::DELTA, 0, &[2; 5]));
        own.extend_from_slice(&[frame::DELTA, 0]);
        put_u32(&mut own, 7);
        let at = u64::try_from(own.len()).unwrap();
        seal(&mut own, VERSION, &[Splice { at, len: 7, crc: crc32(&[4; 7]) }]).unwrap();
        Outgoing { bytes: own, parts: vec![Shared { at, bytes: Arc::from(&[4u8; 7][..]) }] }
    };
    let at = usize::try_from(two.parts[0].at).unwrap();
    let two_bytes = [&two.bytes[..at], &two.parts[0].bytes[..], &two.bytes[at..]].concat();
    let quiet = |c: &mut TcpStream, ms: u64| {
        c.set_read_timeout(Some(Duration::from_millis(ms))).unwrap();
        let mut b = [0u8; 1];
        let got = c.read(&mut b);
        c.set_read_timeout(Some(Duration::from_millis(WAIT_MS))).unwrap();
        matches!(got, Err(ref e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut))
    };
    // The link's last write, its HELLO, is older than the wait: a DELTA
    // goes at once.
    side.until(W + 100, |_| false);
    let sent = Instant::now();
    side.send(Out::Frame { link, frame: Outgoing::whole(delta(1)) });
    check!(read_frame(&mut c).ok() == Some(delta(1)), "the first DELTA did not come");
    check!(sent.elapsed() < Duration::from_millis(W / 2), "the first DELTA waited: {:?}", sent.elapsed());
    // The next waits, its DELTAs read across its shared part.
    side.send(Out::Frame { link, frame: two });
    check!(quiet(&mut c, W / 4), "a DELTA did not wait");
    // A frame of something else takes it, at once and in order.
    let sent = Instant::now();
    side.send(Out::Frame { link, frame: Outgoing::whole(frame_of(&[ping(9)])) });
    check!(read_frame(&mut c).ok() == Some(two_bytes), "what waited is not first");
    check!(read_frame(&mut c).ok() == Some(frame_of(&[ping(9)])), "the ping did not come");
    check!(sent.elapsed() < Duration::from_millis(W / 2), "the ping waited: {:?}", sent.elapsed());
    // The last write was the ping: a DELTA now waits, then goes on its own.
    side.send(Out::Frame { link, frame: Outgoing::whole(delta(3)) });
    check!(quiet(&mut c, W / 4), "a DELTA after the ping did not wait");
    check!(read_frame(&mut c).ok() == Some(delta(3)), "the DELTA that waited never came");
    side.stop()
}

fn a_full_inbox_holds_frames_in_order() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 1)?;
    let mut c = connect(side.links().local_addr());
    let mut bytes = frame_of(&[client_hello()]);
    let frames: Vec<Vec<u8>> = (0..300).map(|k| frame_of(&[ping(k)])).collect();
    for f in &frames {
        bytes.extend_from_slice(f);
    }
    c.write_all(&bytes).unwrap();
    // The kernel side takes one item each millisecond or so.
    let end = Instant::now() + Duration::from_millis(WAIT_MS);
    while side.a.len() < 301 && Instant::now() < end {
        if let Ok(x) = side.asks.try_recv() {
            side.a.push(x);
        }
        thread::park_timeout(Duration::from_micros(200));
    }
    check!(side.a.len() == 301, "{} items came", side.a.len());
    check!(matches!(side.a[0], Arrived::Up { .. }), "the up is not first");
    for (k, f) in frames.iter().enumerate() {
        check!(
            matches!(&side.a[k + 1], Arrived::Frame { frame, .. } if frame == f),
            "frame {k} is out of order or lost"
        );
    }
    side.stop()
}

fn a_kernel_close_writes_what_is_queued_then_shuts() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut c = connect(side.links().local_addr());
    c.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut c)?;
    check!(side.until(WAIT_MS, |s| s.a.len() == 1), "no up");
    let Arrived::Up { link, .. } = side.a[0] else { return Err("no up".into()) };
    let big = frame_of(&(0..40_000).map(ping).collect::<Vec<_>>());
    side.send(Out::Frame { link, frame: Outgoing::whole(big.clone()) });
    side.send(Out::Close { link, code: 102 });
    check!(read_frame(&mut c).ok() == Some(big), "the queued frame was not written whole");
    check!(ended_within(&mut c, WAIT_MS), "the link stayed open");
    side.until(100, |_| false);
    check!(side.a.len() == 1, "a down came for a link the kernel closed: {:?}", side.a);
    check!(side.links().closes(Close::Kernel) == 1, "not counted");
    side.stop()
}

fn a_member_link_past_its_cap_is_closed_and_dialled_again() -> Result<(), String> {
    let (hosts, lo, other) = dialler();
    let mut side = Side::start(&hosts, lo, Dials { member_cap: 1 << 10, ..QUIET }, 64)?;
    let mut first = accept_within(&other)?;
    first.write_all(&member_hello(&hosts, 1 - lo, 1)).unwrap();
    their_hello(&mut first)?;
    check!(side.until(WAIT_MS, |s| s.m.len() == 1), "no up");
    let Arrived::Up { link, .. } = side.m[0] else { return Err("no up".into()) };
    // The peer reads nothing: 64 MiB fill its socket and pass the cap.
    for _ in 0..64 {
        side.send(Out::Frame { link, frame: Outgoing::whole(vec![0; 1 << 20]) });
    }
    check!(side.until(WAIT_MS, |s| s.m.len() == 2), "the link was not closed");
    check!(side.m[1] == Arrived::Down { link }, "not the down: {:?}", side.m[1]);
    check!(side.links().closes(Close::Cap) == 1, "not counted past the cap");
    let mut second = accept_within(&other)?;
    their_hello(&mut second)?;
    side.stop()
}

fn accepted_links_go_to_the_thread_with_fewest() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let mut held = Vec::new();
    for _ in 0..4 {
        let mut c = connect(side.links().local_addr());
        c.write_all(&frame_of(&[client_hello()])).unwrap();
        their_hello(&mut c)?;
        held.push(c);
    }
    check!(side.until(WAIT_MS, |s| s.a.len() == 4), "{} ups", side.a.len());
    check!(side.links().held() == [2, 2], "held: {:?}", side.links().held());
    let mut by_thread = [0; 2];
    for link in ups(&side.a) {
        by_thread[::io::links::thread_of(link, 2)] += 1;
    }
    check!(by_thread == [2, 2], "links by thread: {by_thread:?}");
    side.stop()
}

fn one_port_on_this_machine_alone() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let want: SocketAddr = hosts[0].parse().unwrap();
    check!(side.links().local_addr() == want, "bound {}, not {want}", side.links().local_addr());
    // The port taken refuses a second start, `config`.
    let again = Side::start(&hosts, 0, QUIET, 64).err().unwrap_or_default();
    check!(again.contains("120"), "a port taken: {again}");
    side.stop()?;
    // An address not this machine's, without the test setting.
    let far = vec!["192.0.2.1:7000".to_string()];
    let refused = Side::start(&far, 0, QUIET, 64).err().unwrap_or_default();
    check!(refused.contains("120") && refused.contains("not built yet"), "another machine's address: {refused}");
    let bad = Side::start(&ports(1), 0, Dials { threads: 3, ..QUIET }, 64).err().unwrap_or_default();
    check!(bad.contains("120"), "three link threads: {bad}");
    Ok(())
}

/// A client link up on `side`: the raw client, and the link's number.
fn client_up(side: &mut Side) -> Result<(TcpStream, u32), String> {
    let mut c = connect(side.links().local_addr());
    c.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut c)?;
    check!(side.until(WAIT_MS, |s| s.a.len() == 1), "no up");
    let Arrived::Up { link, .. } = side.a[0] else { return Err("no up".into()) };
    Ok((c, link))
}

/// SHELL 2.2: `Sent` counts what the socket took, so a 4 MiB frame that a
/// slow client reads in many pieces sums to its length exactly.
fn sent_counts_only_what_the_socket_took() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let (mut c, link) = client_up(&mut side)?;
    let len = 4 << 20;
    side.send(Out::Frame { link, frame: Outgoing::whole(vec![7; len]) });
    let mut got = 0;
    let mut buf = vec![0; 64 << 10];
    while got < len {
        let n = c.read(&mut buf).map_err(|e| format!("after {got} bytes: {e}"))?;
        check!(n > 0, "the link ended after {got} bytes");
        got += n;
        // Slowly, so the socket takes the frame in many writes.
        thread::sleep(Duration::from_millis(1));
    }
    let total = u64::try_from(len).unwrap();
    check!(side.until(WAIT_MS, |s| s.sent.get(&link).is_some_and(|&n| n >= total)), "sent {:?}", side.sent);
    side.until(100, |_| false);
    check!(side.sent.get(&link) == Some(&total), "sent {:?}, not {total}", side.sent);
    side.stop()
}

/// A link whose items wait for room on its inbox is not read, so TCP holds
/// its peer back. With the inbox full and never taken, a client writing 64
/// MiB of frames stalls before 32 MiB.
fn a_link_waiting_for_its_inbox_is_not_read() -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    let hosts = ports(1);
    let side = Side::start(&hosts, 0, QUIET, 1)?;
    let c = connect(side.links().local_addr());
    let f = frame_of(&(0..1000).map(ping).collect::<Vec<_>>());
    let wrote = Arc::new(AtomicU64::new(0));
    let w = Arc::clone(&wrote);
    let mut out = c.try_clone().unwrap();
    out.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
    let writer = thread::spawn(move || {
        out.write_all(&frame_of(&[client_hello()])).unwrap();
        let mut left = 64u64 << 20;
        let mut at = 0;
        while left > 0 {
            match out.write(&f[at..]) {
                Ok(n) if n > 0 => {
                    w.fetch_add(u64::try_from(n).unwrap(), Ordering::Relaxed);
                    left = left.saturating_sub(u64::try_from(n).unwrap());
                    at = (at + n) % f.len();
                }
                _ => return,
            }
        }
    });
    // Until the client's writes stop moving for 500 ms, or 64 MiB went.
    let end = Instant::now() + Duration::from_secs(20);
    let (mut last, mut since) = (0, Instant::now());
    while since.elapsed() < Duration::from_millis(500) && !writer.is_finished() && Instant::now() < end {
        let now = wrote.load(Ordering::Relaxed);
        if now != last {
            (last, since) = (now, Instant::now());
        }
        thread::sleep(Duration::from_millis(5));
    }
    let took = wrote.load(Ordering::Relaxed);
    let _ = c.shutdown(std::net::Shutdown::Both);
    let _ = writer.join();
    let mut side = side;
    side.stop()?;
    check!(took < 32 << 20, "the client wrote {took} bytes to a link that waits for its inbox");
    Ok(())
}

/// A member link whose frames wait for a full inbox falls silent and is
/// closed; its down comes after every frame held.
fn a_link_closed_while_frames_wait_goes_down_after_them() -> Result<(), String> {
    let (hosts, lo, other) = dialler();
    let mut side = Side::start(&hosts, lo, DIALS, 4)?;
    let mut peer = accept_within(&other)?;
    their_hello(&mut peer)?;
    let frames: Vec<Vec<u8>> = (0..50).map(|k| frame_of(&[ping(k)])).collect();
    let mut bytes = member_hello(&hosts, 1 - lo, 1);
    for f in &frames {
        bytes.extend_from_slice(f);
    }
    peer.write_all(&bytes).unwrap();
    // Nothing is taken until the link is closed: silent from here.
    let end = Instant::now() + Duration::from_millis(WAIT_MS);
    while side.links().closes(Close::Silent) == 0 && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    check!(side.links().closes(Close::Silent) == 1, "the link was not closed for silence");
    check!(side.until(WAIT_MS, |s| s.m.len() >= 52), "{} items came", side.m.len());
    let Arrived::Up { link, .. } = side.m[0] else { return Err(format!("not an up first: {:?}", side.m[0])) };
    for (k, f) in frames.iter().enumerate() {
        check!(
            matches!(&side.m[k + 1], Arrived::Frame { frame, .. } if frame == f),
            "item {} is not frame {k}: {:?}",
            k + 1,
            side.m[k + 1]
        );
    }
    check!(side.m[51] == Arrived::Down { link }, "not the down last: {:?}", side.m[51]);
    side.stop()
}

/// A read cut short by the pass's budget goes on at once, with no new
/// readiness from the socket. With 64 KiB a pass, a client's 1 MiB of
/// frames, sent and then nothing, all come within 2 s.
fn a_read_cut_by_its_budget_goes_on_at_once() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, Dials { read: 64 << 10, pass: 64 << 10, ..QUIET }, 1024)?;
    let (mut c, _) = client_up(&mut side)?;
    let f = frame_of(&(0..100).map(ping).collect::<Vec<_>>());
    let n = (1 << 20) / f.len() + 1;
    let mut bytes = Vec::with_capacity(n * f.len());
    for _ in 0..n {
        bytes.extend_from_slice(&f);
    }
    c.write_all(&bytes).unwrap();
    check!(side.until(2_000, |s| s.a.len() > n), "{} of {n} frames came within 2 s", side.a.len() - 1);
    side.stop()
}

/// A link taken writes this server's `HELLO` whole before it reads
/// anything (SHELL 2.7; 2.2), so a client of another project, which sends
/// its `HELLO` at once, still reads the server's before its link ends.
/// Five times, so no luck of timing passes it.
fn a_taken_link_hears_this_servers_hello_first() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    for k in 0..5 {
        let mut c = connect(side.links().local_addr());
        c.write_all(&frame_of(&[hello_msg("other", Role::Client, [0; 16])])).unwrap();
        their_hello(&mut c).map_err(|e| format!("link {k}: {e}"))?;
        check!(ended_within(&mut c, WAIT_MS), "link {k} stayed open");
    }
    check!(side.until(WAIT_MS, |s| s.links().closes(Close::Project) == 5), "not closed wrong-project");
    check!(side.a.is_empty() && side.m.is_empty(), "heard: {:?} {:?}", side.a, side.m);
    side.stop()
}

/// A bell bound to the test thread, which stands for the kernel thread.
fn bound_bell() -> Bell {
    let b = Bell::new();
    b.bind(thread::current());
    b
}

/// Every handle this process may open but one, which a dial after takes. A
/// thread that just started may give one back a moment later, so they are
/// all taken once a pause frees none.
pub fn every_handle_but_one() -> Result<Vec<std::fs::File>, String> {
    let (mut held, mut full) = (Vec::new(), 0);
    loop {
        match std::fs::File::open("/dev/null") {
            Ok(f) => held.push(f),
            Err(e) if e.raw_os_error() == Some(nix::errno::Errno::EMFILE as i32) => {
                if full == held.len() {
                    break;
                }
                full = held.len();
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("a handle that did not open for its own reason: {e}")),
        }
        check!(held.len() < 1 << 22, "no limit on a process's handles");
    }
    drop(held.pop());
    Ok(held)
}

/// The row that runs a process out of handles (SHELL 7.2): every handle
/// but one opened, one link dialled with it, so the listener's accept
/// fails with `EMFILE`; once the handles are let go, the link must come up
/// with no other link to bring an event. Run only in a child process of
/// its own (`tests/links.rs`), since it takes every handle the process may
/// open.
pub fn an_accept_out_of_handles_is_tried_again() -> Result<(), String> {
    let hosts = ports(1);
    let mut side = Side::start(&hosts, 0, QUIET, 64)?;
    let addr = side.links().local_addr();
    let held = every_handle_but_one()?;
    let mut c = TcpStream::connect(addr).map_err(|e| format!("the dial: {e}"))?;
    c.write_all(&frame_of(&[client_hello()])).unwrap();
    c.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let mut buf = [0; 64];
    let early = c.read(&mut buf);
    check!(
        early.as_ref().is_err_and(|e| matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)),
        "the link was taken with no handle left: {early:?}"
    );
    drop(held);
    c.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    check!(
        their_hello(&mut c).is_ok(),
        "no HELLO within a second of the handles let go: the accept was not tried again"
    );
    check!(side.until(WAIT_MS, |s| s.links().held().iter().sum::<usize>() == 1), "the link is not held");
    side.stop()
}

/// The rows under the test feature `tls-timing` (spec/SHELL.md 2.11).
#[cfg(feature = "tls-timing")]
pub mod tls;

/// The rows on a link that waits, is closed or comes again.
pub mod turns;

/// The rows of a page's WebSocket.
pub mod web;

/// P2's rows on the link threads alone: a link's credit, forms 13 and 14.
pub mod credit;
