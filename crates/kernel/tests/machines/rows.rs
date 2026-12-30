//! The rows of the table of machines, each named for what it holds. The
//! ids that turn a row red when switched off are named in
//! `tests/members.rs`.

use kernel::members::{Change, Host, Machines, Opts, Refused, Roll, Who, DRAINED, DRAINING, FULL, RETIRING};

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("a_peer_id_is_the_hash_of_the_disk_id_alone", a_peer_id_is_the_hash_of_the_disk_id_alone),
    ("this_server_is_the_first_row", this_server_is_the_first_row),
    ("a_hello_makes_a_row_with_its_peer_id", a_hello_makes_a_row_with_its_peer_id),
    ("a_machine_back_with_its_disk_keeps_its_number", a_machine_back_with_its_disk_keeps_its_number),
    ("a_wiped_dir_is_a_new_peer", a_wiped_dir_is_a_new_peer),
    ("a_root_at_a_new_address_is_the_same_peer", a_root_at_a_new_address_is_the_same_peer),
    ("another_server_on_this_server_s_root_is_refused", another_server_on_this_server_s_root_is_refused),
    (
        "a_hello_with_another_disk_than_the_record_is_a_new_peer",
        a_hello_with_another_disk_than_the_record_is_a_new_peer,
    ),
    ("a_hello_finds_the_row_the_record_made", a_hello_finds_the_row_the_record_made),
    ("a_hello_fills_the_row_a_listing_made", a_hello_fills_the_row_a_listing_made),
    ("a_hello_of_this_server_itself_is_refused", a_hello_of_this_server_itself_is_refused),
    (
        "a_hello_of_this_servers_name_on_another_disk_is_refused",
        a_hello_of_this_servers_name_on_another_disk_is_refused,
    ),
    ("a_member_whose_peer_id_is_not_its_own_is_not_taken", a_member_whose_peer_id_is_not_its_own_is_not_taken),
    ("a_removed_member_stays_marked", a_removed_member_stays_marked),
    ("a_record_fills_the_row_a_listing_made", a_record_fills_the_row_a_listing_made),
    ("a_listing_makes_rows_and_keeps_their_load", a_listing_makes_rows_and_keeps_their_load),
    ("any_frame_is_a_sign_of_life", any_frame_is_a_sign_of_life),
    ("a_hello_is_a_sign_of_life", a_hello_is_a_sign_of_life),
    ("a_peer_silent_past_evict_after_is_gone", a_peer_silent_past_evict_after_is_gone),
    ("a_machine_never_heard_is_gone_from_when_it_was_known", a_machine_never_heard_is_gone_from_when_it_was_known),
    ("the_gone_mark_clears_when_it_answers", the_gone_mark_clears_when_it_answers),
    ("any_frame_clears_the_gone_mark", any_frame_clears_the_gone_mark),
    ("gone_is_told_once_and_again_only_after_a_whole_silence", gone_is_told_once_and_again_only_after_a_whole_silence),
    ("a_peer_pinged_every_ping_ms_is_never_gone", a_peer_pinged_every_ping_ms_is_never_gone),
    ("a_row_made_after_a_walk_that_found_none_falls_due", a_row_made_after_a_walk_that_found_none_falls_due),
    (
        "gone_is_told_once_while_another_peer_keeps_the_walks_going",
        gone_is_told_once_while_another_peer_keeps_the_walks_going,
    ),
    ("a_short_cut_link_is_no_change_at_all", a_short_cut_link_is_no_change_at_all),
    ("a_long_cut_link_is_gone_once_and_back_once", a_long_cut_link_is_gone_once_and_back_once),
    ("silence_counts_from_the_first_tick", silence_counts_from_the_first_tick),
    (
        "a_host_with_no_row_is_gone_past_evict_after_from_the_first_tick",
        a_host_with_no_row_is_gone_past_evict_after_from_the_first_tick,
    ),
    ("a_row_a_record_or_a_listing_made_is_not_reached", a_row_a_record_or_a_listing_made_is_not_reached),
    ("reached_is_when_the_last_frame_came", reached_is_when_the_last_frame_came),
    ("a_frame_before_the_first_tick_is_reached_at_it", a_frame_before_the_first_tick_is_reached_at_it),
    ("this_server_is_never_gone", this_server_is_never_gone),
    ("the_flags_are_kept_and_told_once_a_change", the_flags_are_kept_and_told_once_a_change),
    ("of_two_links_one_side_dialled_the_higher_number_stays", of_two_links_one_side_dialled_the_higher_number_stays),
    ("two_tables_fed_two_orders_close_the_same_link", two_tables_fed_two_orders_close_the_same_link),
    ("a_down_of_another_link_leaves_the_link", a_down_of_another_link_leaves_the_link),
    ("a_dial_is_asked_once_a_dials_time", a_dial_is_asked_once_a_dials_time),
    ("no_dial_with_no_address_or_to_this_server", no_dial_with_no_address_or_to_this_server),
    ("numbers_and_peer_ids_never_move", numbers_and_peer_ids_never_move),
    ("numbered_hosts_are_the_first_rows_in_their_order", numbered_hosts_are_the_first_rows_in_their_order),
    ("a_numbered_host_takes_its_first_hellos_disk", a_numbered_host_takes_its_first_hellos_disk),
    ("a_wiped_dir_under_a_numbered_hosts_name_is_a_new_peer", a_wiped_dir_under_a_numbered_hosts_name_is_a_new_peer),
    ("this_server_on_a_new_disk_is_a_row_after_the_hosts", this_server_on_a_new_disk_is_a_row_after_the_hosts),
    ("the_hosts_peer_ids_come_once_each_has_a_row", the_hosts_peer_ids_come_once_each_has_a_row),
    ("a_row_keeps_its_place_in_hosts_whatever_its_number", a_row_keeps_its_place_in_hosts_whatever_its_number),
];

/// `hosts` as the world gives it: each machine's peer id, its number plus
/// one, and its disk id, sixteen bytes of ten times its name.
const NUMBERED: [Host<'static>; 3] = [
    Host { name: name(1), address: A1, peer: 1, disk: Some([10; 16]) },
    Host { name: name(2), address: A2, peer: 2, disk: Some([20; 16]) },
    Host { name: name(3), address: A3, peer: 3, disk: Some([30; 16]) },
];

/// The table of machine `me` among `hosts`, at its first tick.
fn numbered(me: Who, hosts: &[Host<'_>]) -> (Machines, Fx) {
    let mut t = Machines::new(&Opts { me, address: A2, hosts, evict_ms: EVICT, dial_ms: DIAL });
    let mut fx = Fx::new();
    t.tick(T0, &mut fx);
    (t, fx)
}

/// HEAL 2.1, "The table's rows": the machines `hosts` numbers are the
/// first rows, in its order, this server's among them, so a server's
/// numbers are its places in `hosts`; nothing is told for them.
fn numbered_hosts_are_the_first_rows_in_their_order() -> Result<(), String> {
    let (t, mut fx) = numbered(who(2, 20), &NUMBERED);
    same("count", t.count(), 3)?;
    same("this server's number", t.me(), 1)?;
    for (k, h) in (0u32..).zip(&NUMBERED) {
        let m = t.get(k).ok_or("no row")?;
        same("peer id", m.peer, h.peer)?;
        same("address", m.address.as_str(), h.address)?;
        same("found by peer id", t.server(h.peer), Some(k))?;
    }
    same("told", told(&mut fx), vec![])?;
    same("a HELLO of host 3 on its disk", up(&mut t.clone(), &mut fx, 10, who(3, 30), T0)?, 2)
}

/// A host whose peer id is given and whose disk id is not takes its
/// first `HELLO`'s disk id, and keeps its peer id; a later `HELLO` of its
/// name on another disk is a new peer.
fn a_numbered_host_takes_its_first_hellos_disk() -> Result<(), String> {
    let hosts = NUMBERED.map(|h| Host { disk: None, ..h });
    let (mut t, mut fx) = numbered(who(2, 20), &hosts);
    same("this server's number", t.me(), 1)?;
    same("number", up(&mut t, &mut fx, 10, who(1, 11), T0)?, 0)?;
    let m = t.get(0).ok_or("no row 0")?;
    same("who", (m.who, m.peer), (Some(who(1, 11)), 1))?;
    same("told", told(&mut fx), vec![])?;
    t.down(0, 10);
    same("on another disk", up(&mut t, &mut fx, 11, who(1, 12), T0 + 1)?, 3)?;
    same("told", told(&mut fx), vec![Change::Made(3)])
}

/// `raft-config.15` on the rows `hosts` numbers: a `HELLO` of a host's
/// name on another disk id than the one given is a new peer, and the
/// host's row keeps its peer id, with no link.
fn a_wiped_dir_under_a_numbered_hosts_name_is_a_new_peer() -> Result<(), String> {
    let (mut t, mut fx) = numbered(who(2, 20), &NUMBERED);
    let n = up(&mut t, &mut fx, 10, who(3, 31), T0)?;
    same("the new disk's number", n, 3)?;
    same("its peer id", t.get(3).ok_or("no row 3")?.peer, peer(who(3, 31)))?;
    same("its address, the host's", t.get(3).ok_or("no row 3")?.address.as_str(), A3)?;
    same("the host's link", t.get(2).ok_or("no row 2")?.link, None)?;
    same("told", told(&mut fx), vec![Change::Made(3)])
}

/// A server whose dir was wiped boots under its old name on a new disk:
/// its own row is a new one after the hosts', its peer id its name's and
/// disk id's, and the row of its name stays the old peer's.
fn this_server_on_a_new_disk_is_a_row_after_the_hosts() -> Result<(), String> {
    let (t, _) = numbered(who(2, 21), &NUMBERED);
    same("count", t.count(), 4)?;
    same("this server's number", t.me(), 3)?;
    same("its peer id", t.get(3).ok_or("no row 3")?.peer, peer(who(2, 21)))?;
    same("the old peer's row", t.get(1).ok_or("no row 1")?.peer, 2)
}

/// The hosts' peer ids, in `hosts`' order, once each host has a row: a
/// host `io` does not number has one from its first `HELLO`.
fn the_hosts_peer_ids_come_once_each_has_a_row() -> Result<(), String> {
    let mut hosts = HOSTS;
    hosts[0].peer = peer(who(1, 1));
    let (mut t, mut fx) = numbered(who(1, 1), &hosts);
    same("before", t.hosts().map(Iterator::count), None)?;
    up(&mut t, &mut fx, 10, who(3, 30), T0)?;
    same("with one", t.hosts().map(Iterator::count), None)?;
    up(&mut t, &mut fx, 11, who(2, 20), T0)?;
    let peers: Option<Vec<u64>> = t.hosts().map(Iterator::collect);
    same("once each has a row", peers, Some(vec![peer(who(1, 1)), peer(who(2, 20)), peer(who(3, 30))]))
}

/// DISK 2.9's peer id: FNV-1a 64 over the disk id alone, so one root
/// under two names (at two addresses) is one peer.
fn a_peer_id_is_the_hash_of_the_disk_id_alone() -> Result<(), String> {
    for w in [who(1, 1), who(2, 20), who(2, 21), who(200, 7)] {
        same("peer id", kernel::members::peer_id(&w.disk), peer(w))?;
    }
    hold(peer(who(2, 20)) != peer(who(2, 21)), "two disks of one name make two peer ids")?;
    hold(peer(who(2, 20)) == peer(who(3, 20)), "one disk under two names makes one peer id")
}

/// The table starts with this server's own row, its peer id its name's
/// and disk id's.
fn this_server_is_the_first_row() -> Result<(), String> {
    let (t, _) = table();
    same("count", t.count(), 1)?;
    let me = t.get(0).ok_or("no row 0")?;
    same("my peer id", me.peer, peer(who(1, 1)))?;
    same("who I am", me.who, Some(who(1, 1)))?;
    same("my address", me.address.as_str(), A1)?;
    same("found by my peer id", t.server(peer(who(1, 1))), Some(0))
}

/// A `HELLO` of a machine not known makes a row: its peer id, its address
/// from `hosts`, its link, told as made.
fn a_hello_makes_a_row_with_its_peer_id() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let n = up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    same("number", n, 1)?;
    same("told", told(&mut fx), vec![Change::Made(1)])?;
    let m = t.get(1).ok_or("no row 1")?;
    same("peer id", m.peer, peer(who(2, 20)))?;
    same("who", m.who, Some(who(2, 20)))?;
    same("address from hosts", m.address.as_str(), A2)?;
    same("link", m.link, Some(10))?;
    same("found by peer id", t.server(peer(who(2, 20))), Some(1))
}

/// The same machine on a new link, its disk unchanged, keeps its row and
/// number, and nothing is told.
fn a_machine_back_with_its_disk_keeps_its_number() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    t.down(1, 10);
    same("link after its down", t.get(1).ok_or("no row 1")?.link, None)?;
    fx.clear();
    same("number again", up(&mut t, &mut fx, 11, who(2, 20), T0 + 5)?, 1)?;
    same("told", told(&mut fx), vec![])?;
    same("count", t.count(), 2)?;
    same("link", t.get(1).ok_or("no row 1")?.link, Some(11))
}

/// `disk-incarnation.2` (spec/DISK.md 2.9): the root of machine 2 comes
/// back at another address, the place `hosts` gives member 3, with its
/// disk the same. It is the same peer: its row and number, now under the
/// new name and at the new address, and nothing is told.
fn a_root_at_a_new_address_is_the_same_peer() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    t.down(1, 10);
    fx.clear();
    same("number at the new address", up(&mut t, &mut fx, 11, who(3, 20), T0 + 5)?, 1)?;
    same("told", told(&mut fx), vec![])?;
    same("count", t.count(), 2)?;
    let m = t.get(1).ok_or("no row 1")?;
    same("who", m.who, Some(who(3, 20)))?;
    same("address", m.address.as_str(), A3)?;
    same("link", m.link, Some(11))?;
    same("found by peer id", t.server(peer(who(3, 20))), Some(1))
}

/// Another server on this server's own root, at another address: its disk
/// is this server's, so it would be read as this server. Refused, and the
/// table is as it was.
fn another_server_on_this_server_s_root_is_refused() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let got = t.up(10, who(2, 1), T0, &mut fx);
    same("refused", got, Err(Refused::TwoMachines))?;
    same("count", t.count(), 1)?;
    same("who I am", t.get(0).ok_or("no row 0")?.who, Some(who(1, 1)))
}

/// `raft-config.15`: a machine whose dir was wiped comes back with another
/// disk id, so another peer id: a new row, and the old row stays as it
/// was, with no link.
fn a_wiped_dir_is_a_new_peer() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    t.down(1, 10);
    fx.clear();
    let n = up(&mut t, &mut fx, 11, who(2, 21), T0 + 5)?;
    same("the new disk's number", n, 2)?;
    same("told", told(&mut fx), vec![Change::Made(2)])?;
    let new = t.get(2).ok_or("no row 2")?;
    same("the new row's peer id", new.peer, peer(who(2, 21)))?;
    same("the new row's link", new.link, Some(11))?;
    let old = t.get(1).ok_or("no row 1")?;
    same("the old row's peer id", old.peer, peer(who(2, 20)))?;
    same("the old row's disk", old.who, Some(who(2, 20)))?;
    same("the old row's link", old.link, None)?;
    same("the old peer id finds the old row", t.server(peer(who(2, 20))), Some(1))
}

/// `raft-config.15`, HEAL 2.1's words: a `HELLO` that names a machine the
/// members record knows, with another disk id, is a new peer, and is never
/// counted as the old one.
fn a_hello_with_another_disk_than_the_record_is_a_new_peer() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    let bytes = record(&[(peer(who(1, 1)), who(1, 1), A1, false), (peer(who(2, 20)), who(2, 20), A2, false)]);
    same("refused", t.members(&members(&bytes), &mut roll, T0, &mut fx), 0)?;
    same("the record's row", t.server(peer(who(2, 20))), Some(1))?;
    fx.clear();
    let n = up(&mut t, &mut fx, 10, who(2, 21), T0 + 5)?;
    same("the HELLO's number", n, 2)?;
    same("told", told(&mut fx), vec![Change::Made(2)])?;
    same("the HELLO's peer id", t.get(2).ok_or("no row 2")?.peer, peer(who(2, 21)))?;
    same("the record's row's link", t.get(1).ok_or("no row 1")?.link, None)?;
    same("the roll's member", roll.get(peer(who(2, 20))).map(|m| m.server), Some(1))
}

/// A `HELLO` of the machine the members record names, its disk the same,
/// finds the record's row.
fn a_hello_finds_the_row_the_record_made() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    let bytes = record(&[(peer(who(3, 30)), who(3, 30), A3, false)]);
    t.members(&members(&bytes), &mut roll, T0, &mut fx);
    same("told", told(&mut fx), vec![Change::Made(1)])?;
    same("number", up(&mut t, &mut fx, 10, who(3, 30), T0 + 1)?, 1)?;
    same("told", told(&mut fx), vec![])?;
    same("count", t.count(), 2)
}

/// A directory's listing names a machine by its peer id alone; its
/// `HELLO` fills in its name and disk id, and keeps the listing's address.
fn a_hello_fills_the_row_a_listing_made() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let bytes = listing(&[(peer(who(5, 50)), "10.0.0.5:7000", 3, 128)]);
    t.listing(&listed(&bytes), T0, &mut fx);
    same("told", told(&mut fx), vec![Change::Made(1)])?;
    same("who before", t.get(1).ok_or("no row 1")?.who, None)?;
    same("number", up(&mut t, &mut fx, 10, who(5, 50), T0 + 1)?, 1)?;
    let m = t.get(1).ok_or("no row 1")?;
    same("who after", m.who, Some(who(5, 50)))?;
    same("address", m.address.as_str(), "10.0.0.5:7000")?;
    same("count", t.count(), 2)
}

/// A `HELLO` that names this server's own name and disk id is refused.
fn a_hello_of_this_server_itself_is_refused() -> Result<(), String> {
    let (mut t, mut fx) = table();
    same("refused", t.up(10, who(1, 1), T0, &mut fx), Err(Refused::Me))?;
    same("my link", t.get(0).ok_or("no row 0")?.link, None)?;
    same("told", told(&mut fx), vec![])
}

/// A `HELLO` that names this server's own member name with another disk id
/// is refused too, as `io`'s slice-1 check refuses this server itself on a
/// link (HEAL 2.1, "The table's rows"): no row is made, nothing is told.
fn a_hello_of_this_servers_name_on_another_disk_is_refused() -> Result<(), String> {
    let (mut t, mut fx) = table();
    same("refused", t.up(10, who(1, 2), T0, &mut fx), Err(Refused::Me))?;
    same("count", t.count(), 1)?;
    same("found by its peer id", t.server(peer(who(1, 2))), None)?;
    same("told", told(&mut fx), vec![])
}

/// A member whose peer id is not its name's and disk id's is not taken,
/// so a peer id never names two machines; the others are.
fn a_member_whose_peer_id_is_not_its_own_is_not_taken() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    let wrong = peer(who(3, 30)) ^ 1;
    let bytes = record(&[(peer(who(2, 20)), who(2, 20), A2, false), (wrong, who(3, 30), A3, false)]);
    same("not taken", t.members(&members(&bytes), &mut roll, T0, &mut fx), 1)?;
    same("count", t.count(), 2)?;
    same("the wrong peer id", t.server(wrong), None)?;
    same("the roll", roll.members().len(), 1)?;
    same("the roll's member", roll.get(peer(who(2, 20))).map(|m| (m.server, m.removed)), Some((1, false)))
}

/// A member the record marks gone stays in the roll, marked removed, and
/// its row stays; a later record that removes another keeps both.
fn a_removed_member_stays_marked() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    let (b, c) = (who(2, 20), who(3, 30));
    let first = record(&[(peer(b), b, A2, false), (peer(c), c, A3, true)]);
    same("refused", t.members(&members(&first), &mut roll, T0, &mut fx), 0)?;
    let (nb, nc) = (t.server(peer(b)).ok_or("no b")?, t.server(peer(c)).ok_or("no c")?);
    same("b", roll.get(peer(b)).map(|m| (m.server, m.removed)), Some((nb, false)))?;
    same("c", roll.get(peer(c)).map(|m| (m.server, m.removed)), Some((nc, true)))?;
    let second = record(&[(peer(b), b, A2, true), (peer(c), c, A3, true)]);
    t.members(&members(&second), &mut roll, T0 + 1, &mut fx);
    same("b removed", roll.get(peer(b)).map(|m| m.removed), Some(true))?;
    same("c still removed", roll.get(peer(c)).map(|m| m.removed), Some(true))?;
    same("count", t.count(), 3)?;
    same("numbers", (t.server(peer(b)), t.server(peer(c))), (Some(nb), Some(nc)))?;
    let rising: Vec<u64> = roll.members().iter().map(|m| m.peer).collect();
    let mut sorted = rising.clone();
    sorted.sort_unstable();
    same("the roll rises by peer id", rising, sorted)
}

/// A machine a listing named by its peer id is filled in by the members
/// record, not made again.
fn a_record_fills_the_row_a_listing_made() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    t.listing(&listed(&listing(&[(peer(who(3, 30)), "10.0.0.9:1", 1, 2)])), T0, &mut fx);
    fx.clear();
    t.members(&members(&record(&[(peer(who(3, 30)), who(3, 30), A3, false)])), &mut roll, T0, &mut fx);
    same("told", told(&mut fx), vec![])?;
    let m = t.get(1).ok_or("no row 1")?;
    same("who", m.who, Some(who(3, 30)))?;
    same("the record's address", m.address.as_str(), A3)?;
    same("count", t.count(), 2)
}

/// A listing makes a row for each peer id not known, with its address and
/// load, and a later one updates them; this server's own peer id, and a
/// peer id of 0, are passed over.
fn a_listing_makes_rows_and_keeps_their_load() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let (b, c) = (peer(who(2, 20)), peer(who(3, 30)));
    let first = listing(&[(b, "10.0.0.2:1", 4, 10), (c, "10.0.0.3:1", 0, 250), (0, "10.0.0.4:1", 1, 1)]);
    t.listing(&listed(&first), T0, &mut fx);
    same("told", told(&mut fx), vec![Change::Made(1), Change::Made(2)])?;
    let m = t.get(1).ok_or("no row 1")?;
    same("b", (m.address.as_str(), m.copies, m.room), ("10.0.0.2:1", 4, 10))?;
    let second = listing(&[(peer(who(1, 1)), "10.9.9.9:9", 9, 9), (b, "10.0.0.22:1", 5, 11)]);
    t.listing(&listed(&second), T0 + 1, &mut fx);
    same("told", told(&mut fx), vec![])?;
    let m = t.get(1).ok_or("no row 1")?;
    same("b again", (m.address.as_str(), m.copies, m.room), ("10.0.0.22:1", 5, 11))?;
    let me = t.get(0).ok_or("no row 0")?;
    same("my row", (me.address.as_str(), me.copies, me.room), (A1, 0, 0))?;
    same("count", t.count(), 3)
}

/// `link-pings.2`: a peer that sends frames, appends say, and never a
/// `PING` is heard, and never gone.
fn any_frame_is_a_sign_of_life() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    fx.clear();
    let mut now = T0;
    while now < T0 + 3 * EVICT {
        now += 1_000;
        t.frame(1, now, &mut fx);
        t.tick(now, &mut fx);
    }
    same("told", told(&mut fx), vec![])?;
    same("gone", t.get(1).ok_or("no row 1")?.gone, false)?;
    same("heard", t.get(1).ok_or("no row 1")?.heard, now)
}

/// `link-pings.2`: a `HELLO` on a new link is a frame, so a sign of life.
fn a_hello_is_a_sign_of_life() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    t.down(1, 10);
    up(&mut t, &mut fx, 11, who(2, 20), T0 + EVICT - 1)?;
    t.tick(T0 + EVICT + 5, &mut fx);
    same("gone", t.get(1).ok_or("no row 1")?.gone, false)?;
    same("heard", t.get(1).ok_or("no row 1")?.heard, T0 + EVICT - 1)
}

/// `link-pings.3`: silent for exactly `evict.after`, a peer is not gone;
/// silent past it, it is, told once.
fn a_peer_silent_past_evict_after_is_gone() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    fx.clear();
    t.tick(T0 + EVICT, &mut fx);
    same("gone at evict.after", t.get(1).ok_or("no row 1")?.gone, false)?;
    t.tick(T0 + EVICT + 1, &mut fx);
    same("gone past it", t.get(1).ok_or("no row 1")?.gone, true)?;
    same("told", told(&mut fx), vec![Change::Gone(1)])
}

/// `link-pings.3`: a machine the members record names, with no link ever,
/// is gone once silent past `evict.after` from when it was known.
fn a_machine_never_heard_is_gone_from_when_it_was_known() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    let at = T0 + 1_000;
    t.members(&members(&record(&[(peer(who(3, 30)), who(3, 30), A3, false)])), &mut roll, at, &mut fx);
    fx.clear();
    t.tick(at + EVICT, &mut fx);
    same("gone at evict.after", t.get(1).ok_or("no row 1")?.gone, false)?;
    t.tick(at + EVICT + 1, &mut fx);
    same("told", told(&mut fx), vec![Change::Gone(1)])
}

/// `link-pings.4`: a gone machine's mark clears as soon as it answers, a
/// `PING`, told once.
fn the_gone_mark_clears_when_it_answers() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    t.tick(T0 + EVICT + 1, &mut fx);
    fx.clear();
    t.ping(1, 0, T0 + EVICT + 7, &mut fx);
    same("gone", t.get(1).ok_or("no row 1")?.gone, false)?;
    same("told", told(&mut fx), vec![Change::Back(1)])
}

/// `link-pings.4` with `.2`: any frame clears the mark too.
fn any_frame_clears_the_gone_mark() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    t.tick(T0 + EVICT + 1, &mut fx);
    fx.clear();
    t.frame(1, T0 + EVICT + 7, &mut fx);
    same("gone", t.get(1).ok_or("no row 1")?.gone, false)?;
    same("told", told(&mut fx), vec![Change::Back(1)])
}

/// No churn: gone is told once however many ticks follow; once back, a
/// machine is gone again only after a whole `evict.after` of silence from
/// its answer.
fn gone_is_told_once_and_again_only_after_a_whole_silence() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    fx.clear();
    let mut now = T0;
    while now < T0 + 2 * EVICT {
        now += 5;
        t.tick(now, &mut fx);
    }
    same("told while silent", told(&mut fx), vec![Change::Gone(1)])?;
    let back = now + 3;
    t.ping(1, 0, back, &mut fx);
    t.ping(1, 0, back + 1, &mut fx);
    same("told at the answers", told(&mut fx), vec![Change::Back(1)])?;
    t.tick(back + 1 + EVICT, &mut fx);
    same("told at a whole evict.after", told(&mut fx), vec![])?;
    t.tick(back + 2 + EVICT, &mut fx);
    same("told past it", told(&mut fx), vec![Change::Gone(1)])
}

/// No churn: a peer pinged every `ping.ms`, ticked every 5 ms, is never
/// gone and nothing is told.
fn a_peer_pinged_every_ping_ms_is_never_gone() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    fx.clear();
    let mut now = T0;
    while now < T0 + 2 * EVICT {
        now += 5;
        if now.is_multiple_of(PING) {
            t.ping(1, 0, now, &mut fx);
        }
        t.tick(now, &mut fx);
    }
    same("told", told(&mut fx), vec![])?;
    same("gone", t.get(1).ok_or("no row 1")?.gone, false)
}

/// `link-pings.3`: a row made after a walk that found no row alive still
/// falls due. This server alone is ticked past `evict.after`, so its walk
/// finds no row to wait for; then a members record names a machine, which
/// is gone once silent past `evict.after` from its making.
fn a_row_made_after_a_walk_that_found_none_falls_due() -> Result<(), String> {
    let (mut t, mut fx) = table();
    t.tick(T0 + EVICT + 1, &mut fx);
    let at = T0 + EVICT + 2;
    let mut roll = Roll::new();
    t.members(&members(&record(&[(peer(who(3, 30)), who(3, 30), A3, false)])), &mut roll, at, &mut fx);
    same("told at the record", told(&mut fx), vec![Change::Made(1)])?;
    t.tick(at + EVICT, &mut fx);
    same("told at evict.after", told(&mut fx), vec![])?;
    t.tick(at + EVICT + 1, &mut fx);
    same("told past it", told(&mut fx), vec![Change::Gone(1)])
}

/// No churn: with one peer silent and one pinging, the table walks its
/// rows about once each `evict.after`, and the silent one is told gone
/// once in four of them.
fn gone_is_told_once_while_another_peer_keeps_the_walks_going() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    up(&mut t, &mut fx, 11, who(3, 30), T0)?;
    fx.clear();
    let mut now = T0;
    while now < T0 + 4 * EVICT {
        now += 5;
        if now.is_multiple_of(PING) {
            t.ping(2, 0, now, &mut fx);
        }
        t.tick(now, &mut fx);
    }
    same("told", told(&mut fx), vec![Change::Gone(1)])?;
    let gone = |n| t.get(n).map(|m| m.gone);
    same("gone", (gone(1), gone(2)), (Some(true), Some(false)))
}

/// `link-pings.4`'s `NoChurn` (HEAL 4: a link cut and healed): a link cut
/// for less than `evict.after` and made again changes nothing a healer
/// reads: no row, no gone, no back, the same number.
fn a_short_cut_link_is_no_change_at_all() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    fx.clear();
    t.ping(1, 0, T0 + 100, &mut fx);
    t.down(1, 10);
    let mut now = T0 + 100;
    while now < T0 + 100 + EVICT {
        now += 1_000;
        t.tick(now, &mut fx);
    }
    same("number", up(&mut t, &mut fx, 11, who(2, 20), now)?, 1)?;
    t.ping(1, 0, now + 1, &mut fx);
    t.tick(now + 2, &mut fx);
    same("told", told(&mut fx), vec![])
}

/// `link-pings.4`: a link cut past `evict.after` is gone once; healed, it
/// is back once, and stays while it pings.
fn a_long_cut_link_is_gone_once_and_back_once() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    fx.clear();
    t.down(1, 10);
    let mut now = T0;
    while now < T0 + EVICT + 30_000 {
        now += 1_000;
        t.tick(now, &mut fx);
    }
    same("number", up(&mut t, &mut fx, 11, who(2, 20), now)?, 1)?;
    for _ in 0..6_000 {
        now += PING;
        t.ping(1, 0, now, &mut fx);
        t.tick(now, &mut fx);
    }
    same("told", told(&mut fx), vec![Change::Gone(1), Change::Back(1)])?;
    same("gone", t.get(1).ok_or("no row 1")?.gone, false)
}

/// A row made before the life's first tick, at Node's clock of 0, counts
/// its silence from that tick, not from 0.
/// `link-pings.3` (HEAL 2.5, "Counting machines"): a host `hosts` names
/// with no row yet is unheard, and counts, until `evict.after` past the
/// first tick, as a row made before it would; then it is gone, told once
/// as `Unheard`, though no row falls due then. One whose `HELLO` came is
/// a row.
fn a_host_with_no_row_is_gone_past_evict_after_from_the_first_tick() -> Result<(), String> {
    let (mut t, mut fx) = table();
    same("two hosts with no row", t.unheard(), 2)?;
    up(&mut t, &mut fx, 10, who(2, 20), T0 + 5_000)?;
    same("one, once the other's HELLO came", t.unheard(), 1)?;
    fx.clear();
    t.tick(T0 + EVICT, &mut fx);
    same("at evict.after", (t.unheard(), fx.changes.clone()), (1, vec![]))?;
    t.tick(T0 + EVICT + 1, &mut fx);
    same("past it", (t.unheard(), fx.changes.clone()), (0, vec![Change::Unheard]))?;
    fx.clear();
    t.tick(T0 + EVICT + 4_000, &mut fx);
    same("told once", fx.changes.clone(), vec![])
}

fn silence_counts_from_the_first_tick() -> Result<(), String> {
    let (mut t, mut fx) = unclocked(who(1, 1));
    up(&mut t, &mut fx, 10, who(2, 20), 0)?;
    fx.clear();
    t.tick(T0, &mut fx);
    same("gone at the first tick", t.get(1).ok_or("no row 1")?.gone, false)?;
    t.tick(T0 + EVICT, &mut fx);
    same("told at evict.after", told(&mut fx), vec![])?;
    t.tick(T0 + EVICT + 1, &mut fx);
    same("told past it", told(&mut fx), vec![Change::Gone(1)])
}

/// A row a members record or a listing made has no reached time while no
/// frame of it came, though its silence counts from its making and it is
/// not gone for `evict.after`; its first frame, a `HELLO`, reaches it
/// (HEAL 2.1, "The table's rows"; `healing-self.16` reads it at G8).
fn a_row_a_record_or_a_listing_made_is_not_reached() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    let at = T0 + 1_000;
    t.members(&members(&record(&[(peer(who(3, 30)), who(3, 30), A3, false)])), &mut roll, at, &mut fx);
    t.listing(&listed(&listing(&[(peer(who(5, 50)), "10.0.0.5:7000", 1, 1)])), at, &mut fx);
    let reached = |t: &Machines, n| t.get(n).map(|m| (m.reached, m.gone));
    same("the record's row", reached(&t, 1), Some((None, false)))?;
    same("the listing's row", reached(&t, 2), Some((None, false)))?;
    t.tick(at + EVICT, &mut fx);
    same("the record's row at evict.after", reached(&t, 1), Some((None, false)))?;
    up(&mut t, &mut fx, 10, who(3, 30), at + EVICT + 7)?;
    same("the record's row at its HELLO", reached(&t, 1), Some((Some(at + EVICT + 7), false)))?;
    same("the listing's row still", reached(&t, 2), Some((None, false)))?;
    same("this server's own row", t.get(0).map(|m| m.reached), Some(None))
}

/// A row's reached time is when the last frame of it came, a `HELLO`, a
/// frame of any verb or a `PING`; a tick, a down and a gone mark leave it.
fn reached_is_when_the_last_frame_came() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let reached = |t: &Machines| t.get(1).and_then(|m| m.reached);
    up(&mut t, &mut fx, 10, who(2, 20), T0 + 3)?;
    same("at its HELLO", reached(&t), Some(T0 + 3))?;
    t.frame(1, T0 + 5, &mut fx);
    same("at a frame", reached(&t), Some(T0 + 5))?;
    t.ping(1, 0, T0 + 9, &mut fx);
    same("at a PING", reached(&t), Some(T0 + 9))?;
    t.down(1, 10);
    t.tick(T0 + 9 + EVICT + 1, &mut fx);
    same("gone", t.get(1).map(|m| m.gone), Some(true))?;
    same("after a down, a tick and gone", reached(&t), Some(T0 + 9))
}

/// A frame before the life's first tick, at Node's clock of 0, counts as
/// reached at that tick, as its silence does; a row with no frame stays
/// unreached.
fn a_frame_before_the_first_tick_is_reached_at_it() -> Result<(), String> {
    let (mut t, mut fx) = unclocked(who(1, 1));
    up(&mut t, &mut fx, 10, who(2, 20), 0)?;
    t.listing(&listed(&listing(&[(peer(who(5, 50)), "10.0.0.5:7000", 1, 1)])), 0, &mut fx);
    same("before the tick", t.get(1).and_then(|m| m.reached), Some(0))?;
    t.tick(T0, &mut fx);
    same("at the first tick", t.get(1).and_then(|m| m.reached), Some(T0))?;
    same("the listing's row", t.get(2).map(|m| m.reached), Some(None))
}

/// This server's own row is never gone, however long the clock runs.
fn this_server_is_never_gone() -> Result<(), String> {
    let (mut t, mut fx) = table();
    t.tick(T0 + 10 * EVICT, &mut fx);
    t.tick(T0 + 20 * EVICT, &mut fx);
    same("gone", t.get(0).ok_or("no row 0")?.gone, false)?;
    same("told", told(&mut fx), vec![])
}

/// What a `PING` says of its sender is kept, its four flags alone, and
/// told once a change.
fn the_flags_are_kept_and_told_once_a_change() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    fx.clear();
    t.ping(1, 0, T0 + 1, &mut fx);
    same("told at no flag", told(&mut fx), vec![])?;
    t.ping(1, DRAINING, T0 + 2, &mut fx);
    same("says", t.get(1).ok_or("no row 1")?.says, DRAINING)?;
    t.ping(1, DRAINING, T0 + 3, &mut fx);
    same("told", told(&mut fx), vec![Change::Said(1)])?;
    t.ping(1, RETIRING | FULL | DRAINED, T0 + 4, &mut fx);
    same("says", t.get(1).ok_or("no row 1")?.says, RETIRING | FULL | DRAINED)?;
    t.ping(1, 0xf0 | DRAINING, T0 + 5, &mut fx);
    same("says, past the four flags", t.get(1).ok_or("no row 1")?.says, DRAINING)?;
    same("told", told(&mut fx), vec![Change::Said(1), Change::Said(1)])
}

/// `links.1` (HEAL 2.1, "Two links to one machine"): of two links to one
/// machine, as after a drop the other side has seen and this side has
/// not, the one with the higher link number stays, whichever came first.
fn of_two_links_one_side_dialled_the_higher_number_stays() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    up(&mut t, &mut fx, 12, who(2, 20), T0 + 1)?;
    same("closed", fx.closed.clone(), vec![10])?;
    same("link", t.get(1).ok_or("no row 1")?.link, Some(12))?;
    fx.clear();
    up(&mut t, &mut fx, 14, who(3, 30), T0 + 2)?;
    up(&mut t, &mut fx, 13, who(3, 30), T0 + 3)?;
    same("closed, the lower second", fx.closed.clone(), vec![13])?;
    same("link", t.get(2).ok_or("no row 2")?.link, Some(14))
}

/// `links.1`: two kernel threads of one server, each with a table of its
/// own, see the same two ups of links to one machine in opposite orders,
/// as two link threads can hand them on. Both close the same link, so
/// `io` keeps one.
fn two_tables_fed_two_orders_close_the_same_link() -> Result<(), String> {
    let (mut a, mut fa) = table();
    let (mut b, mut fb) = table();
    up(&mut a, &mut fa, 3, who(2, 20), T0)?;
    up(&mut a, &mut fa, 4, who(2, 20), T0 + 1)?;
    up(&mut b, &mut fb, 4, who(2, 20), T0)?;
    up(&mut b, &mut fb, 3, who(2, 20), T0 + 1)?;
    same("closed, 3 then 4", fa.closed.clone(), vec![3])?;
    same("closed, 4 then 3", fb.closed.clone(), vec![3])?;
    let kept = (a.get(1).ok_or("no row 1")?.link, b.get(1).ok_or("no row 1")?.link);
    same("kept", kept, (Some(4), Some(4)))
}

/// A down of a link the row no longer holds changes nothing.
fn a_down_of_another_link_leaves_the_link() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(2, 20), T0)?;
    up(&mut t, &mut fx, 12, who(2, 20), T0 + 1)?;
    t.down(1, 10);
    same("link", t.get(1).ok_or("no row 1")?.link, Some(12))
}

/// A dial is asked once, again only after a dial's time while no link
/// came, never while a link is up, and again after its down.
fn a_dial_is_asked_once_a_dials_time() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    t.members(&members(&record(&[(peer(who(3, 30)), who(3, 30), A3, false)])), &mut roll, T0, &mut fx);
    fx.clear();
    t.reach(1, T0, &mut fx);
    same("first", fx.dials.clone(), vec![1])?;
    t.reach(1, T0 + DIAL - 1, &mut fx);
    same("within a dial's time", fx.dials.clone(), vec![1])?;
    t.reach(1, T0 + DIAL, &mut fx);
    same("after it", fx.dials.clone(), vec![1, 1])?;
    fx.clear();
    up(&mut t, &mut fx, 10, who(3, 30), T0 + DIAL + 1)?;
    t.reach(1, T0 + DIAL + 2, &mut fx);
    same("with the link up", fx.dials.clone(), vec![])?;
    t.down(1, 10);
    t.reach(1, T0 + DIAL + 3, &mut fx);
    same("after its down", fx.dials.clone(), vec![1])
}

/// No dial to a machine with no address, nor to this server.
fn no_dial_with_no_address_or_to_this_server() -> Result<(), String> {
    let (mut t, mut fx) = table();
    up(&mut t, &mut fx, 10, who(9, 90), T0)?;
    t.down(1, 10);
    same("no address", t.get(1).ok_or("no row 1")?.address.as_str(), "")?;
    t.reach(1, T0 + 1, &mut fx);
    t.reach(0, T0 + 1, &mut fx);
    same("dials", fx.dials.clone(), vec![])
}

/// Across a long run of every input, a number's peer id never moves, a
/// peer id keeps its number, and the table only grows.
fn numbers_and_peer_ids_never_move() -> Result<(), String> {
    let (mut t, mut fx) = table();
    let mut roll = Roll::new();
    let mut seen: Vec<u64> = vec![t.get(0).ok_or("no row 0")?.peer];
    let mut x: u64 = 7;
    let mut now = T0;
    let mut link = 100;
    for step in 0..5_000 {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let pick = u8::try_from((x >> 33) % 7).unwrap();
        let k = 2 + u8::try_from((x >> 40) % 6).unwrap();
        // 18 disks, as many peer ids as six names on three disks made when
        // the name was in the peer id; a disk drawn under two names is
        // one peer, refused the second time.
        let d = u8::try_from((x >> 48) % 18).unwrap();
        now += (x >> 20) % 2_000;
        match pick {
            0 | 1 => {
                link += 1;
                let _ = t.up(link, who(k, d), now, &mut fx);
            }
            2 => {
                let w = who(k, d);
                let _ = t.members(&members(&record(&[(peer(w), w, A3, x & 2 == 0)])), &mut roll, now, &mut fx);
            }
            3 => t.listing(&listed(&listing(&[(peer(who(k, d)), "10.1.1.1:1", 1, 1)])), now, &mut fx),
            4 => {
                if let Some(n) = t.server(peer(who(k, d))) {
                    let l = t.get(n).and_then(|m| m.link).unwrap_or(0);
                    t.down(n, l);
                }
            }
            5 => {
                if let Some(n) = t.server(peer(who(k, d))) {
                    t.ping(n, 0, now, &mut fx);
                }
            }
            _ => t.tick(now, &mut fx),
        }
        let count = t.count();
        if u64::from(count) < u64::try_from(seen.len()).unwrap() {
            return Err(format!("step {step}: the table shrank"));
        }
        for (n, m) in t.rows() {
            match seen.get(usize::try_from(n).unwrap()) {
                Some(&p) if p != m.peer => return Err(format!("step {step}: number {n} moved from {p} to {}", m.peer)),
                Some(_) => {}
                None => seen.push(m.peer),
            }
            if t.server(m.peer) != Some(n) {
                return Err(format!("step {step}: peer id {} does not find number {n}", m.peer));
            }
            if m.who.is_some_and(|w| peer(w) != m.peer) {
                return Err(format!("step {step}: number {n} holds a name and disk id of another peer id"));
            }
        }
        fx.clear();
    }
    hold(seen.len() > 10, "the run made rows")
}

/// A host whose row its first `HELLO` makes keeps its place in `hosts`
/// for health (SHAPES 10.5), whatever order the `HELLO`s came in; a wiped
/// dir's new peer has no place.
fn a_row_keeps_its_place_in_hosts_whatever_its_number() -> Result<(), String> {
    let (mut t, mut fx) = table();
    same("host 3 first", up(&mut t, &mut fx, 10, who(3, 30), T0)?, 1)?;
    same("then host 2", up(&mut t, &mut fx, 11, who(2, 20), T0)?, 2)?;
    t.down(1, 10);
    same("host 3 wiped", up(&mut t, &mut fx, 12, who(3, 31), T0 + 1)?, 3)?;
    let places: Vec<Option<u32>> = (0..4).map(|n| t.place(n)).collect();
    same("places", places, vec![Some(0), Some(2), Some(1), None])
}
