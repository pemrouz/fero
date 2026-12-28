//! The rows of the directory's table. Each names the rule it holds; a rule
//! HEAL places in the crate (`soft-directory.4`, `.11`, `.12`) has the row
//! HEAL 4 names, and the other records' rows hold the directory's half of
//! what a server or a client does.

use directory::{Counts, Directory, Effect, Effects, Input, Takeover, Why, MAX_ENTRIES};
use wire::frame::{CAP, HELLO, HINT, LISTING};
use wire::link_heal::Link;

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("announce_then_lookup_is_golden", announce_then_lookup_is_golden),
    ("lookup_of_nothing_is_none", lookup_of_nothing_is_none),
    ("machines_listing_is_golden", machines_listing_is_golden),
    ("machine_announce_golden_is_taken", machine_announce_golden_is_taken),
    ("withdraw_goldens_take_out", withdraw_goldens_take_out),
    ("projects_are_apart", projects_are_apart),
    ("second_machine_on_a_link_replaces_the_first", second_machine_on_a_link_replaces_the_first),
    ("machine_announced_again_updates_in_place", machine_announced_again_updates_in_place),
    ("announce_again_on_the_same_link_changes_nothing", announce_again_on_the_same_link_changes_nothing),
    ("withdraw_takes_the_entry_out", withdraw_takes_the_entry_out),
    ("withdraw_machine_takes_only_the_machine", withdraw_machine_takes_only_the_machine),
    ("withdraw_of_nothing_changes_nothing", withdraw_of_nothing_changes_nothing),
    ("listing_keeps_announce_order", listing_keeps_announce_order),
    ("listing_leaves_out_what_would_pass_a_frame", listing_leaves_out_what_would_pass_a_frame),
    ("a_long_address_hides_no_short_one", a_long_address_hides_no_short_one),
    ("lookup_answers_on_the_asking_link_only", lookup_answers_on_the_asking_link_only),
    ("down_drops_every_entry_of_the_link", down_drops_every_entry_of_the_link),
    ("silent_link_is_dropped_after_20_beats", silent_link_is_dropped_after_20_beats),
    ("heard_link_is_kept", heard_link_is_kept),
    ("any_message_is_heard", any_message_is_heard),
    ("later_announcement_takes_the_entry_over", later_announcement_takes_the_entry_over),
    ("old_announcer_cannot_withdraw_the_new_entry", old_announcer_cannot_withdraw_the_new_entry),
    ("silent_old_link_does_not_drop_the_new_entry", silent_old_link_does_not_drop_the_new_entry),
    ("clean_leave_leaves_no_dead_address", clean_leave_leaves_no_dead_address),
    ("leave_in_the_beat_of_its_announcement", leave_in_the_beat_of_its_announcement),
    ("listing_names_every_address_whatever_its_id", listing_names_every_address_whatever_its_id),
    ("announce_with_a_new_id_takes_the_new_id", announce_with_a_new_id_takes_the_new_id),
    ("fresh_table_rebuilds_from_announcements", fresh_table_rebuilds_from_announcements),
    ("bad_message_ends_the_link", bad_message_ends_the_link),
    ("verb_not_on_a_directory_link_ends_it", verb_not_on_a_directory_link_ends_it),
    ("ping_is_heard_and_a_bad_ping_ends_the_link", ping_is_heard_and_a_bad_ping_ends_the_link),
    ("message_on_a_link_not_up_is_passed_over", message_on_a_link_not_up_is_passed_over),
    ("up_again_starts_the_link_afresh", up_again_starts_the_link_afresh),
    ("ended_link_is_passed_over", ended_link_is_passed_over),
    ("same_inputs_any_seed_same_effects", same_inputs_any_seed_same_effects),
    ("link_holds_at_most_4096_entries", link_holds_at_most_4096_entries),
    ("full_link_takes_over_nothing_but_keeps_its_own", full_link_takes_over_nothing_but_keeps_its_own),
    ("takeover_waits_50_to_249_ms_then_twice_the_range", takeover_waits_50_to_249_ms_then_twice_the_range),
    ("takeover_tries_again_after_each_failure", takeover_tries_again_after_each_failure),
];

/// `soft-directory.1`: each announced copy is found, in the order
/// announced, byte for byte as `wire`'s golden listing.
fn announce_then_lookup_is_golden() -> Result<(), String> {
    let mut t = T::new();
    t.quiet(L1, &golden("heal-link-announce-resource"), "the golden announcement")?;
    t.announce(L2, "orders", ID, B)?;
    t.send(L3, &golden("heal-link-lookup-resource"));
    same("the listing", t.sent(L3)?, golden("heal-link-listing-addresses"))
}

/// `soft-directory.10`'s directory half: a lookup that finds nothing is
/// answered, with a count of 0, so the asker can ask again.
fn lookup_of_nothing_is_none() -> Result<(), String> {
    let mut t = T::new();
    same("the listing", t.lookup_bytes(L3, 4, "orders")?, golden("heal-link-listing-none"))?;
    t.announce(L1, "items", ID, A)?;
    same("another name's listing", t.lookup_bytes(L3, 4, "orders")?, golden("heal-link-listing-none"))
}

/// `soft-directory.2`: each machine is listed with its room and code
/// hashes, byte for byte as `wire`'s golden listing.
fn machines_listing_is_golden() -> Result<(), String> {
    let mut t = T::new();
    t.machine(L1, &Mach { peer: 5, address: "host-a:1".into(), copies: 3, room: 128, hashes: vec![0xa1; 16] })?;
    t.machine(L2, &mach(2, "host-b:1", 0, 255))?;
    t.send(L3, &msg(&Link::LookupMachines { number: 7 }));
    same("the listing", t.sent(L3)?, golden("heal-link-listing-machines"))
}

/// `soft-directory.2`: the golden machine announcement is listed as it
/// came, its two code hashes in order.
fn machine_announce_golden_is_taken() -> Result<(), String> {
    let mut t = T::new();
    t.quiet(L1, &golden("heal-link-announce-machine"), "the golden announcement")?;
    let mut hashes = vec![0xa1; 16];
    hashes.extend([0xb2; 16]);
    let want = Mach { peer: 2_111_197_187_544_134_066, address: "host-a:47101".into(), copies: 12, room: 200, hashes };
    same("the machines", t.machines(L2)?, vec![want])
}

/// `soft-directory.5`'s directory half, from the golden withdrawals.
fn withdraw_goldens_take_out() -> Result<(), String> {
    let mut t = T::new();
    t.quiet(L1, &golden("heal-link-announce-resource"), "the golden announcement")?;
    t.quiet(L1, &golden("heal-link-announce-machine"), "the golden machine")?;
    t.quiet(L1, &golden("heal-link-withdraw-resource"), "the golden withdrawal")?;
    same("orders", t.lookup(L2, "orders")?, list(&[]))?;
    same("the machines before", t.machines(L2)?.len(), 1)?;
    t.quiet(L1, &golden("heal-link-withdraw-machine"), "the golden machine's withdrawal")?;
    same("the machines", t.machines(L2)?, vec![])
}

/// A directory serves every project on its box, and each link's lookups
/// see its own project's entries alone (SHAPES 7.3, a directory link's
/// `HELLO`s; the `directory` monitor's "never another project's copy").
fn projects_are_apart() -> Result<(), String> {
    let mut t = T::new();
    t.up(L4, Q);
    t.announce(L1, "orders", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    same("orders from the other project", t.lookup(L4, "orders")?, list(&[]))?;
    same("machines from the other project", t.machines(L4)?, vec![])?;
    t.announce(L4, "orders", OLD, B)?;
    same("orders in the first project", t.lookup(L3, "orders")?, list(&[A]))?;
    same("orders in the other project", t.lookup(L4, "orders")?, list(&[B]))?;
    t.withdraw(L4, "orders")?;
    same("orders in the first project after the other's withdrawal", t.lookup(L3, "orders")?, list(&[A]))
}

/// SHAPES 7.3: a second machine announced on one link replaces the first;
/// the new machine joins the listing's end.
fn second_machine_on_a_link_replaces_the_first() -> Result<(), String> {
    let mut t = T::new();
    t.machine(L1, &mach(5, A, 1, 9))?;
    t.machine(L2, &mach(7, B, 1, 9))?;
    t.machine(L1, &mach(6, A, 1, 9))?;
    same("the machines", t.peers(L3)?, vec![7, 6])?;
    same("the machines counted", t.d.counts().machines, 2)
}

/// A machine announced again with new numbers keeps its place.
fn machine_announced_again_updates_in_place() -> Result<(), String> {
    let mut t = T::new();
    t.machine(L1, &Mach { peer: 5, address: A.into(), copies: 3, room: 100, hashes: vec![0xa1; 16] })?;
    t.machine(L2, &mach(7, B, 1, 9))?;
    let again = Mach { peer: 5, address: C.into(), copies: 9, room: 10, hashes: vec![0xb2; 32] };
    t.machine(L1, &again)?;
    same("the machines", t.machines(L3)?, vec![again, mach(7, B, 1, 9)])
}

/// An announcement made twice on one link is one entry.
fn announce_again_on_the_same_link_changes_nothing() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.announce(L1, "orders", ID, A)?;
    same("orders", t.lookup(L3, "orders")?, list(&[A]))?;
    same("the resources counted", t.d.counts().resources, 1)
}

/// `soft-directory.5`'s directory half: a withdrawal takes its link's
/// entry of the name out, and the name goes with its last entry.
fn withdraw_takes_the_entry_out() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.announce(L2, "orders", ID, B)?;
    t.withdraw(L1, "orders")?;
    same("orders", t.lookup(L3, "orders")?, list(&[B]))?;
    t.withdraw(L2, "orders")?;
    same("orders at the end", t.lookup(L3, "orders")?, list(&[]))?;
    same("the names counted", t.d.counts().names, 0)
}

/// `WITHDRAW` kind 2 takes the machine out and leaves the link's
/// resources.
fn withdraw_machine_takes_only_the_machine() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    t.withdraw_machine(L1)?;
    same("the machines", t.machines(L3)?, vec![])?;
    same("orders", t.lookup(L3, "orders")?, list(&[A]))
}

/// A withdrawal of what the link never announced changes nothing.
fn withdraw_of_nothing_changes_nothing() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    let before = t.d.counts();
    t.withdraw(L2, "items")?;
    t.withdraw(L2, "orders")?;
    t.withdraw_machine(L2)?;
    same("the counts", t.d.counts(), before)?;
    same("orders", t.lookup(L3, "orders")?, list(&[A]))
}

/// A listing names its addresses in the order they were announced; one
/// taken out and announced again goes to the end.
fn listing_keeps_announce_order() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, C)?;
    t.announce(L2, "orders", ID, A)?;
    t.announce(L3, "orders", ID, B)?;
    same("orders", t.lookup(L3, "orders")?, list(&[C, A, B]))?;
    t.withdraw(L2, "orders")?;
    same("orders after a withdrawal", t.lookup(L3, "orders")?, list(&[C, B]))?;
    t.announce(L2, "orders", ID, A)?;
    same("orders announced again", t.lookup(L3, "orders")?, list(&[C, B, A]))
}

/// An answer goes to the link that asked, alone.
fn lookup_answers_on_the_asking_link_only() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.send(L2, &msg(&Link::LookupResource { number: 1, name: "orders" }));
    t.sent(L2).map(|_| ())?;
    t.send(L2, &msg(&Link::LookupMachines { number: 2 }));
    t.sent(L2).map(|_| ())
}

/// `soft-directory.4`: a closed link drops every entry it made, and no
/// other link's.
fn down_drops_every_entry_of_the_link() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.announce(L1, "items", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    t.announce(L2, "orders", ID, B)?;
    t.announce(L2, "items", ID, A)?;
    t.machine(L2, &mach(6, B, 1, 9))?;
    same("the down's effects", t.down(L1), vec![])?;
    same("orders", t.lookup(L3, "orders")?, list(&[B]))?;
    same("items", t.lookup(L3, "items")?, list(&[A]))?;
    same("the machines", t.peers(L3)?, vec![6])?;
    same(
        "the counts",
        t.d.counts(),
        Counts { links: 2, projects: 1, names: 2, resources: 2, machines: 1, passed: 0, beat: 0 },
    )
}

/// `soft-directory.4`: a link silent for 20 of the host's beats is ended
/// and drops every entry it made; a link that made none is ended too.
fn silent_link_is_dropped_after_20_beats() -> Result<(), String> {
    let mut t = T::new();
    t.up(L4, P);
    t.announce(L1, "orders", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    for beat in 1..20 {
        same(&format!("beat {beat}'s effects"), t.tick(1), vec![])?;
        t.ping(L2)?;
        t.ping(L3)?;
    }
    same("orders at beat 19", t.lookup(L2, "orders")?, list(&[A]))?;
    same("beat 20's effects", t.tick(1), vec![silent(L1), silent(L4)])?;
    same("orders at beat 20", t.lookup(L2, "orders")?, list(&[]))?;
    same("the machines at beat 20", t.machines(L2)?, vec![])?;
    same("the links counted", t.d.counts().links, 2)
}

/// A link heard within every 20 beats is kept, however long.
fn heard_link_is_kept() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    for beat in 1..=200 {
        let fx = t.tick(1);
        hold(!fx.contains(&silent(L1)), &format!("link 1 ended at beat {beat}"))?;
        if beat % 19 == 0 {
            t.ping(L1)?;
        }
        t.ping(L2)?;
    }
    same("orders", t.lookup(L2, "orders")?, list(&[A]))
}

/// Any message is a sign of life, not only a `PING`: a lookup heard at
/// beat 15 keeps the link to beat 34, and it goes at 35.
fn any_message_is_heard() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    let mut ended = None;
    for beat in 1..=40 {
        if t.tick(1).contains(&silent(L1)) {
            ended = Some(beat);
            break;
        }
        if beat == 15 {
            t.lookup(L1, "items")?;
        }
    }
    same("the beat link 1 ended", ended, Some(35))
}

/// `soft-directory.11`, first half: a later announcement of the same entry
/// (a server on a new link while its old one is still open) takes it over,
/// so the old link's end does not drop it; and it stays one entry.
fn later_announcement_takes_the_entry_over() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    t.announce(L2, "orders", ID, A)?;
    t.machine(L2, &mach(5, A, 2, 9))?;
    same("the counts after the take-over", (t.d.counts().resources, t.d.counts().machines), (1, 1))?;
    t.down(L1);
    same("orders after the old link's end", t.lookup(L3, "orders")?, list(&[A]))?;
    same("the machines after the old link's end", t.machines(L3)?, vec![mach(5, A, 2, 9)])?;
    t.down(L2);
    same("orders after the new link's end", t.lookup(L3, "orders")?, list(&[]))?;
    same("the machines after the new link's end", t.machines(L3)?, vec![])
}

/// `soft-directory.11`, second half: only the entry's current announcer's
/// link may drop it, by a withdrawal too.
fn old_announcer_cannot_withdraw_the_new_entry() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    t.announce(L2, "orders", ID, A)?;
    t.machine(L2, &mach(5, A, 1, 9))?;
    t.withdraw(L1, "orders")?;
    t.withdraw_machine(L1)?;
    same("orders after the old link's withdrawal", t.lookup(L3, "orders")?, list(&[A]))?;
    same("the machines after the old link's withdrawal", t.peers(L3)?, vec![5])?;
    t.withdraw(L2, "orders")?;
    t.withdraw_machine(L2)?;
    same("orders after the new link's withdrawal", t.lookup(L3, "orders")?, list(&[]))?;
    same("the machines after the new link's withdrawal", t.peers(L3)?, vec![])
}

/// `soft-directory.11` with `.4`: the old link, silent, is ended; the entry
/// its successor took over stays.
fn silent_old_link_does_not_drop_the_new_entry() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.announce(L2, "orders", ID, A)?;
    let mut fx = Vec::new();
    for _ in 0..20 {
        fx.extend(t.tick(1));
        t.ping(L2)?;
        t.ping(L3)?;
    }
    same("the effects", fx, vec![silent(L1)])?;
    same("orders", t.lookup(L3, "orders")?, list(&[A]))
}

/// `soft-directory.12`: a server that announces is the entries' announcer
/// at once, so when it leaves cleanly (its machine withdrawn, then its
/// link closed) it leaves no dead address.
fn clean_leave_leaves_no_dead_address() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.announce(L1, "items", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    t.tick(1);
    same("orders before the leave", t.lookup(L2, "orders")?, list(&[A]))?;
    same("items before the leave", t.lookup(L2, "items")?, list(&[A]))?;
    same("the machines before the leave", t.peers(L2)?, vec![5])?;
    t.withdraw_machine(L1)?;
    t.down(L1);
    same("orders", t.lookup(L2, "orders")?, list(&[]))?;
    same("items", t.lookup(L2, "items")?, list(&[]))?;
    same("the machines", t.machines(L2)?, vec![])?;
    same(
        "the counts",
        t.d.counts(),
        Counts { links: 2, projects: 1, names: 0, resources: 0, machines: 0, passed: 0, beat: 1 },
    )
}

/// `soft-directory.12` in v4's shape (I-34): a server that announces and
/// leaves before the host's next beat leaves no dead address.
fn leave_in_the_beat_of_its_announcement() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    same("orders before the leave", t.lookup(L2, "orders")?, list(&[A]))?;
    same("the machines before the leave", t.peers(L2)?, vec![5])?;
    t.down(L1);
    same("orders", t.lookup(L2, "orders")?, list(&[]))?;
    same("the machines", t.machines(L2)?, vec![])?;
    for _ in 0..30 {
        t.tick(1);
        t.ping(L2)?;
    }
    same("orders after 30 beats", t.lookup(L2, "orders")?, list(&[]))
}

/// HEAL 7.2 item 8, as far as the directory goes (`soft-directory.8`,
/// `.13`): a listing carries addresses and no id, and names every address
/// announced for the name, whatever id each was announced with. The
/// directory decides nothing; a client checks each address against the
/// resource and binds to the first id it checks, on its own side. The
/// table keeps each entry's id, for health.
fn listing_names_every_address_whatever_its_id() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", OLD, A)?;
    t.announce(L2, "orders", ID, B)?;
    same("orders", t.lookup(L3, "orders")?, list(&[A, B]))?;
    same("the ids", t.ids(P, "orders"), vec![(A.to_string(), OLD), (B.to_string(), ID)])
}

/// An address announced again with another id holds the later id, as one
/// entry.
fn announce_with_a_new_id_takes_the_new_id() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", OLD, A)?;
    t.announce(L1, "orders", ID, A)?;
    same("orders", t.lookup(L3, "orders")?, list(&[A]))?;
    same("the ids", t.ids(P, "orders"), vec![(A.to_string(), ID)])
}

/// `soft-directory.3`'s directory half: a fresh host's table is empty, and
/// the announcements made again on its new links rebuild it whole, to the
/// answers written here.
fn fresh_table_rebuilds_from_announcements() -> Result<(), String> {
    let mut t = T::new();
    same("a fresh table's orders", t.lookup(L3, "orders")?, list(&[]))?;
    same("a fresh table's machines", t.machines(L3)?, vec![])?;
    t.announce(L1, "orders", ID, A)?;
    t.announce(L1, "items", ID, A)?;
    t.machine(L1, &mach(5, A, 3, 9))?;
    t.announce(L2, "orders", ID, B)?;
    t.machine(L2, &mach(6, B, 1, 200))?;
    same("orders", t.lookup(L3, "orders")?, list(&[A, B]))?;
    same("items", t.lookup(L3, "items")?, list(&[A]))?;
    same("the machines", t.machines(L3)?, vec![mach(5, A, 3, 9), mach(6, B, 1, 200)])?;
    same(
        "the counts",
        t.d.counts(),
        Counts { links: 3, projects: 1, names: 2, resources: 3, machines: 2, passed: 0, beat: 0 },
    )
}

/// A message that does not decode ends its link, with `wire`'s reason,
/// and the link's entries go with it (SHAPES 7.2; `soft-directory.4`).
fn bad_message_ends_the_link() -> Result<(), String> {
    for name in [
        "bad-heal-link-announce-flag-0",
        "bad-heal-link-announce-hashes-short",
        "bad-heal-link-announce-kind-3",
        "bad-heal-link-announce-name-not-utf8",
        "bad-heal-link-announce-trailing",
        "bad-heal-link-lookup-kind-3",
        "bad-heal-link-lookup-number-long",
        "bad-heal-link-withdraw-empty",
        "bad-heal-link-withdraw-kind-0",
        "bad-heal-link-withdraw-machine-trailing",
    ] {
        let bad = golden(name);
        let (verb, flags, body) = split(&bad)?;
        let why = link_heal::read(verb, flags, body).err().ok_or(format!("{name} decodes"))?;
        let mut t = T::new();
        t.announce(L1, "orders", ID, A)?;
        same(&format!("orders before {name}"), t.lookup(L2, "orders")?, list(&[A]))?;
        same(name, t.send(L1, &bad), vec![Effect::End { link: L1, why: Why::Bad(why) }])?;
        same(&format!("orders after {name}"), t.lookup(L2, "orders")?, list(&[]))?;
        same(&format!("the links after {name}"), t.d.counts().links, 2)?;
    }
    Ok(())
}

/// A verb a directory link does not carry ends it: a `LISTING` or a `HINT`
/// from its caller, a second `HELLO`, an unknown verb (SHAPES 7.3).
fn verb_not_on_a_directory_link_ends_it() -> Result<(), String> {
    let mut hello = Vec::new();
    let h = wire::link::Hello::client(P, 1, [3; 16]);
    wire::link::put_hello(&mut hello, &h).unwrap();
    for (what, m, verb) in [
        ("a listing", golden("heal-link-listing-addresses"), LISTING),
        ("a hint", golden("heal-link-hint-gone"), HINT),
        ("a hello", hello, HELLO),
        ("an unknown verb", vec![0x7f, 0, 0, 0, 0, 0], 0x7f),
    ] {
        let mut t = T::new();
        t.announce(L1, "orders", ID, A)?;
        same(&format!("orders before {what}"), t.lookup(L2, "orders")?, list(&[A]))?;
        same(what, t.send(L1, &m), vec![Effect::End { link: L1, why: Why::Verb(verb) }])?;
        same(&format!("orders after {what}"), t.lookup(L2, "orders")?, list(&[]))?;
    }
    Ok(())
}

/// A `PING` is heard and answered by nothing; one that does not decode
/// ends the link.
fn ping_is_heard_and_a_bad_ping_ends_the_link() -> Result<(), String> {
    let mut t = T::new();
    t.ping(L1)?;
    let mut long = ping_msg();
    long.push(0);
    long[2] += 1;
    same("a long ping", t.send(L1, &long), vec![Effect::End { link: L1, why: Why::Bad(wire::Refused::Trailing) }])
}

/// A message or a `Down` on a link the table does not hold is passed over.
fn message_on_a_link_not_up_is_passed_over() -> Result<(), String> {
    let mut t = T::new();
    same("an announcement", t.send(L9, &msg(&Link::AnnounceResource { name: "orders", id: ID, address: A })), vec![])?;
    same("a lookup", t.send(L9, &msg(&Link::LookupResource { number: 1, name: "orders" })), vec![])?;
    same("a down", t.down(L9), vec![])?;
    same("orders", t.lookup(L1, "orders")?, list(&[]))?;
    same("the links counted", t.d.counts().links, 3)
}

/// An `Up` for a link number already up starts it afresh: the old link's
/// entries go as at its end, and the new one has its own project.
fn up_again_starts_the_link_afresh() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    same("the second up's effects", t.up(L1, Q), vec![])?;
    same("orders in the first project", t.lookup(L2, "orders")?, list(&[]))?;
    t.announce(L1, "orders", ID, B)?;
    same("orders in the first project after", t.lookup(L2, "orders")?, list(&[]))?;
    t.up(L4, Q);
    same("orders in the second project", t.lookup(L4, "orders")?, list(&[B]))
}

/// A link the directory ended says nothing more: its later messages and
/// its `Down` are passed over.
fn ended_link_is_passed_over() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L1, "orders", ID, A)?;
    same("orders before the silence", t.lookup(L2, "orders")?, list(&[A]))?;
    for _ in 0..20 {
        t.tick(1);
        t.ping(L2)?;
    }
    same("orders", t.lookup(L2, "orders")?, list(&[]))?;
    same(
        "a late announcement",
        t.send(L1, &msg(&Link::AnnounceResource { name: "orders", id: ID, address: A })),
        vec![],
    )?;
    same("a late lookup", t.send(L1, &msg(&Link::LookupResource { number: 1, name: "orders" })), vec![])?;
    same("the late down", t.down(L1), vec![])?;
    same("orders after", t.lookup(L2, "orders")?, list(&[]))
}

/// The hash's seed changes no effect: the same inputs give the same bytes
/// with any seed, so a replay needs no seed (HEAL 3.6, the tape).
fn same_inputs_any_seed_same_effects() -> Result<(), String> {
    let run = |seed: u64| -> Vec<(Vec<Effect>, Vec<u8>)> {
        let mut d = Directory::new(seed);
        let mut fx = Effects::new();
        let mut draw = Draw::new(5);
        let mut out = Vec::new();
        let names = ["orders", "items", "users", "carts", "a", "b", "c", "d"];
        let addrs = [A, B, C, "host-a:1", "host-b:1"];
        for step in 0..4_000u64 {
            let link = u32::try_from(draw.below(12)).unwrap();
            let m;
            let input = match draw.below(20) {
                0 => Input::Up { link, project: if draw.below(4) == 0 { Q } else { P } },
                1 => Input::Down { link },
                2 => Input::Tick,
                k => {
                    let name = names[usize::try_from(draw.below(8)).unwrap()];
                    let address = addrs[usize::try_from(draw.below(5)).unwrap()];
                    m = match k {
                        3..=8 => {
                            msg(&Link::AnnounceResource { name, id: [u8::try_from(step % 7).unwrap(); 16], address })
                        }
                        9 | 10 => msg(&Link::WithdrawResource(name)),
                        11 => msg(&Link::AnnounceMachine(Machine {
                            peer: draw.below(6),
                            address,
                            copies: draw.below(9),
                            room: 7,
                            hashes: &[],
                        })),
                        12 => msg(&Link::WithdrawMachine),
                        13 => msg(&Link::LookupMachines { number: step }),
                        _ => msg(&Link::LookupResource { number: step, name }),
                    };
                    let (verb, flags, body) = split(&m).unwrap();
                    Input::Message { link, verb, flags, body }
                }
            };
            d.step(input, &mut fx);
            out.push((fx.list.clone(), fx.bytes.clone()));
        }
        out
    };
    let one = run(1);
    hold(one.iter().any(|(fx, _)| fx.iter().any(|e| matches!(e, Effect::Send { .. }))), "the run sent listings")?;
    hold(one.iter().any(|(_, b)| b.len() > 10), "the run listed something")?;
    for seed in [2, 0, u64::MAX] {
        hold(run(seed) == one, &format!("seed {seed} gave other effects"))?;
    }
    Ok(())
}

/// A link's 4,096 entries: names `r0` and on, at `A`.
fn full(t: &mut T, link: LinkNo) -> Result<(), String> {
    for k in 0..MAX_ENTRIES {
        t.announce(link, &format!("r{k}"), ID, A)?;
    }
    Ok(())
}

/// `soft-directory.4` (V5-83; spec/HEAL.md 2.13, "Its port"): one link
/// holds at most 4,096 entries. The 4,097th, a resource or a machine, is
/// passed over and counted, and the link stays: its entries are listed
/// and a beat after a `PING` keeps it.
fn link_holds_at_most_4096_entries() -> Result<(), String> {
    let mut t = T::new();
    full(&mut t, L1)?;
    t.announce(L1, "past", ID, A)?;
    t.machine(L1, &mach(5, A, 1, 9))?;
    same("past the cap", t.lookup(L2, "past")?, list(&[]))?;
    same("the machines past the cap", t.machines(L2)?, vec![])?;
    same("the last entry under the cap", t.lookup(L2, "r4095")?, list(&[A]))?;
    let c = t.d.counts();
    same("the entries and those passed over", (c.resources, c.machines, c.passed), (4096, 0, 2))?;
    t.ping(L1)?;
    same("a beat's effects", t.tick(1), vec![])?;
    t.announce(L2, "past", ID, B)?;
    same("another link's entry", t.lookup(L3, "past")?, list(&[B]))
}

/// `links.4` at the directory: a listing fits a frame, whatever was
/// announced. An address or a machine with no room left for it is left
/// out, and those after it are still listed.
fn listing_leaves_out_what_would_pass_a_frame() -> Result<(), String> {
    let cap = usize::try_from(CAP).map_err(|e| format!("{e}"))?;
    let (x, y) = ("x".repeat(cap / 2), "y".repeat(cap / 2));
    let mut t = T::new();
    for (l, a) in [(L1, x.as_str()), (L2, y.as_str()), (L3, A)] {
        t.announce(l, "orders", ID, a)?;
        t.machine(l, &mach(u64::from(l), a, 1, 9))?;
    }
    same("the addresses", t.lookup(L1, "orders")? == list(&[&x, A]), true)?;
    same("the machines", t.machines(L1)?.len(), 2)?;
    for m in [&Link::LookupResource { number: 1, name: "orders" }, &Link::LookupMachines { number: 2 }] {
        t.send(L1, &msg(m));
        same("within a frame", t.sent(L1)?.len() <= cap, true)?;
    }
    Ok(())
}

/// A listing with no room for all leaves out the longest first: whatever a
/// link announced before it, an address of a usual length is listed
/// (`soft-directory.7`), and the listing's whole frame is within the cap
/// (`links.4`).
fn a_long_address_hides_no_short_one() -> Result<(), String> {
    let cap = usize::try_from(CAP).map_err(|e| format!("{e}"))?;
    let frame = cap - usize::try_from(wire::frame::HEAD).map_err(|e| format!("{e}"))?;
    // An announcement's own bytes beside its address: its head, its kind,
    // the name, the id and the length.
    let beside = msg(&Link::AnnounceResource { name: "orders", id: ID, address: "" }).len() + 3;
    // The longest address a frame brings, then each a little shorter, past
    // where the server's own fits behind it.
    for less in 0..120 {
        let x = "x".repeat(frame - beside - less);
        let mut t = T::new();
        t.announce(L1, "orders", ID, &x)?;
        t.machine(L1, &mach(1, &x, 1, 9))?;
        t.announce(L2, "orders", ID, A)?;
        t.machine(L2, &mach(2, A, 1, 9))?;
        let got = t.lookup(L3, "orders")?;
        same(
            &format!("the short address behind one {less} less than a frame's most"),
            got.iter().any(|a| a == A),
            true,
        )?;
        same("the short machine", t.machines(L3)?.iter().any(|m| m.address == A), true)?;
        for m in
            [&Link::LookupResource { number: u64::MAX, name: "orders" }, &Link::LookupMachines { number: u64::MAX }]
        {
            t.send(L3, &msg(m));
            same("within a frame", t.sent(L3)?.len() <= frame, true)?;
        }
    }
    Ok(())
}

/// The cap counts a link's own entries: a full link takes over no other
/// link's entry, which stays the other's, and an entry it holds is taken
/// again, with its new id; one freed by a withdrawal makes room.
fn full_link_takes_over_nothing_but_keeps_its_own() -> Result<(), String> {
    let mut t = T::new();
    t.announce(L2, "orders", ID, B)?;
    full(&mut t, L1)?;
    t.announce(L1, "orders", ID, B)?;
    t.down(L2);
    same("orders after its announcer's end", t.lookup(L3, "orders")?, list(&[]))?;
    t.announce(L1, "r7", OLD, A)?;
    same("an entry held, announced again", t.ids(P, "r7"), vec![(A.to_string(), OLD)])?;
    t.withdraw(L1, "r7")?;
    t.announce(L1, "orders", ID, C)?;
    same("orders once a withdrawal made room", t.lookup(L3, "orders")?, list(&[C]))?;
    same("passed over", t.d.counts().passed, 1)
}

/// `soft-directory.6` (spec/HEAL.md 2.13, "The take-over"): after one
/// failure the wait is drawn from 50 to 249 ms, the range doubling with
/// each further failure before a link is up, at most 5 s; an up starts it
/// again. Over many seeds each range is met near both its ends.
fn takeover_waits_50_to_249_ms_then_twice_the_range() -> Result<(), String> {
    let mut seen = [(u64::MAX, 0u64); 8];
    for seed in 0..2_000u64 {
        let mut k = Takeover::new(seed);
        for (fails, s) in seen.iter_mut().enumerate() {
            let wait = k.failed().ok_or("a failure with no try after it")?;
            *s = (s.0.min(wait), s.1.max(wait));
            let most = (50 + (200u64 << fails) - 1).min(5_000);
            hold((50..=most).contains(&wait), &format!("failure {fails} waits {wait} ms, past 50 to {most}"))?;
        }
        k.up();
        let wait = k.failed().ok_or("a failure after an up with no try")?;
        hold((50..=249).contains(&wait), &format!("after an up the wait is {wait} ms"))?;
    }
    for (fails, (low, high)) in seen.iter().enumerate() {
        let most = (50 + (200u64 << fails) - 1).min(5_000);
        hold(
            *low < 50 + (200u64 << fails) / 20 && *high + most / 20 > most,
            &format!("failure {fails}: waits from {low} to {high} ms"),
        )?;
    }
    same("the longest wait", seen[7].1 <= 5_000 && seen[7].1 > 4_500, true)
}

/// `soft-directory.6`: whatever has failed, a server tries again, so one of
/// the box's servers takes the host's place; the same seed draws the same
/// waits.
fn takeover_tries_again_after_each_failure() -> Result<(), String> {
    let mut a = Takeover::new(9);
    let mut b = Takeover::new(9);
    for n in 0..40 {
        let wait = a.failed();
        hold(wait.is_some(), &format!("failure {n} has no try after it"))?;
        same("the same seed's wait", wait, b.failed())?;
    }
    Ok(())
}
