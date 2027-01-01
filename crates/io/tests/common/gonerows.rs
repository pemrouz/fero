//! A table dropped (spec/DROP.md 4 and 7, `gone.rs`): its id marked in the
//! store, its folder moved once and emptied, the name founded anew; and a
//! stop, or another start of the root, at each disk call of it. Each row is
//! one or two roots on a real temporary folder, each a `FaultDisk` process,
//! and one store folder they share.

use std::sync::Arc;

use ::io::hold::{Says, Taken};
use ::io::naps::Pace;
use ::io::port::Bell;
use ::io::reader::JournalReader;
use ::io::store::{name_hash, Done, Ends, StoreThread, Stored};
use kernel::opens::{StoreAsk, CREATE, FREE, KEEP, LEAVE, LOOK, MARK, WRITE};
use kernel::Restore;
use wire::start::Table;

use super::fault::{FaultDisk, Keep, World};
use super::idrows::{answers, ask, asked, asked_by, life, life_of, objects_of, thread_life, C1, C2, ME, NEXT, OTHER};
use super::jr::{Opened, JD};
use super::*;
use crate::check;

/// Every row, by name.
pub const GONE_ROWS: &[(&str, Row)] = &[
    ("a_name_dropped_is_founded_again_with_a_new_id", a_name_dropped_is_founded_again_with_a_new_id),
    ("a_root_alone_brings_its_marks_to_those_that_join_it", a_root_alone_brings_its_marks_to_those_that_join_it),
    ("a_server_stopped_as_its_id_lost_the_name_starts_again", a_server_stopped_as_its_id_lost_the_name_starts_again),
    ("a_start_that_founds_a_table_takes_both_its_groups", a_start_that_founds_a_table_takes_both_its_groups),
    ("an_ask_of_a_dropped_table_is_told_it_is_gone", an_ask_of_a_dropped_table_is_told_it_is_gone),
    ("asks_about_two_ids_at_once_are_each_answered", asks_about_two_ids_at_once_are_each_answered),
    ("an_open_that_comes_before_the_free_founds_the_name", an_open_that_comes_before_the_free_founds_the_name),
    (
        "a_drop_stopped_at_any_call_leaves_the_whole_table_or_none",
        a_drop_stopped_at_any_call_leaves_the_whole_table_or_none,
    ),
    ("a_start_that_hung_in_a_drop_moves_no_newer_table", a_start_that_hung_in_a_drop_moves_no_newer_table),
    (
        "a_take_that_a_drop_overtakes_at_any_call_founds_the_name_anew",
        a_take_that_a_drop_overtakes_at_any_call_founds_the_name_anew,
    ),
    ("the_last_start_to_hold_a_group_frees_the_table", the_last_start_to_hold_a_group_frees_the_table),
    ("a_server_that_was_away_frees_its_copy_at_its_start", a_server_that_was_away_frees_its_copy_at_its_start),
    ("a_table_closed_alone_is_let_go", a_table_closed_alone_is_let_go),
    ("a_table_closed_says_each_groups_own_last_line", a_table_closed_says_each_groups_own_last_line),
    ("a_take_that_waits_ends_at_the_close", a_take_that_waits_ends_at_the_close),
    (
        "a_table_closed_and_opened_again_is_held_by_the_later_open",
        a_table_closed_and_opened_again_is_held_by_the_later_open,
    ),
    ("a_table_opened_again_waits_its_turn_from_its_close", a_table_opened_again_waits_its_turn_from_its_close),
];

const C3: [u8; 16] = [0xc3; 16];
/// The first process of a root alone; the later ones of it count on.
const ALONE: u32 = 4300;

fn hex(id: [u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

/// Founds `orders` with `id`, kept.
fn found(ends: &Ends, id: [u8; 16]) -> Result<(), String> {
    for form in [WRITE, CREATE, KEEP] {
        let got = asked(ends, form, id)?;
        check!(got == Some((form, id)), "the ask of form {form} was answered {got:?}");
    }
    Ok(())
}

/// Founds `orders` with `id`, what each ask waits for passed over.
fn founded(ends: &Ends, id: [u8; 16]) -> Result<(), String> {
    for form in [WRITE, CREATE, KEEP] {
        check!(ends.ask(ask(7, form, id), 0, &Bell::new()), "the store thread is gone");
        let got = answered(ends)?;
        check!(matches!(got, Ok(Stored::Id(7, f, of)) if (f, of) == (form, id)), "form {form} was answered {got:?}");
    }
    Ok(())
}

/// The next answer that is no word of a holder; an error for a broken table.
fn answered(ends: &Ends) -> Result<Done, String> {
    loop {
        match answers(ends, 1)?.pop().ok_or("no answer")? {
            Ok(Stored::Holder(_, address)) => check!(!address.is_empty(), "the table is broken"),
            got => return Ok(got),
        }
    }
}

/// Marks `orders`, whose id is `id`, and frees it: whether both were done,
/// which a look asked after them tells.
fn dropped(ends: &Ends, id: [u8; 16]) -> Result<bool, String> {
    if asked(ends, MARK, id)? != Some((MARK, id)) {
        return Ok(false);
    }
    check!(ends.ask(ask(1, FREE, id), 0, &Bell::new()), "the store thread is gone");
    Ok(asked(ends, LOOK, id)? == Some((LOOK, id)))
}

fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// The one file of `orders`' folder of `#gone/` for `id`, and nothing else.
fn emptied(dir: &Scratch, id: [u8; 16]) -> Result<(), String> {
    let left = names(&dir.join("data").join("#gone").join(format!("orders-{}", hex(id))));
    check!(left == ["gone"], "what was moved holds {left:?}");
    Ok(())
}

/// Asks for group `g` of `orders` alone, which is free, and takes it.
fn take(o: &Opened, g: u16) -> Result<Taken, String> {
    let (own_from, mut pace) = (|| o.own_from(), Pace::default());
    let says = Says { own_from: &own_from, waiting: &|_, _| {}, mine: &|_| true, seen: &|_| None };
    loop {
        if let Some(taken) = o.takes.take("orders", &[g], &mut pace, says).map_err(|e| format!("the take: {e}"))? {
            return Ok(taken);
        }
    }
}

/// Whether one try takes group 1 of `orders`, which the share gives to
/// another start.
fn tries_1(o: &Opened) -> Result<bool, String> {
    let own_from = || o.own_from();
    let says = Says { own_from: &own_from, waiting: &|_, _| {}, mine: &|_| false, seen: &|_| None };
    let taken = o.takes.take("orders", &[1], &mut Pace::default(), says).map_err(|e| format!("the take: {e}"))?;
    Ok(taken.is_some())
}

/// The tables and ids the next start of `dir` reads at its boot.
fn boot(disk: &Arc<FaultDisk>, dir: &Scratch, objects: Option<&Scratch>) -> Result<Vec<(String, Table)>, String> {
    let (o, _) = life(disk, dir, objects)?;
    o.takes.boot().map_err(|e| format!("the boot: {e}"))
}

/// A name dropped and opened again is a new table: its own id at the next
/// name of the store, its own folder and note, and nothing of the old one
/// but the file that says it went. So again, and the next start reads the
/// last. A root alone does the same with no store, its marks beside what
/// went.
fn a_name_dropped_is_founded_again_with_a_new_id() -> Result<(), String> {
    for alone in [false, true] {
        a_name_dropped_twice(alone).map_err(|e| format!("alone {alone}: {e}"))?;
    }
    Ok(())
}

fn a_name_dropped_twice(alone: bool) -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let (a, store) = (process(&w, who(ME)), (!alone).then_some(&objects));
    let (_o, _t, ends) = thread_life(&a, &dir, store)?;
    found(&ends, C1)?;
    for (old, new) in [(C1, C2), (C2, C3)] {
        let looked = asked(&ends, LOOK, old)?;
        check!(looked == Some((LOOK, [0; 16])), "a look at a table that stands was answered {looked:?}");
        check!(dropped(&ends, old)?, "the drop is not done");
        check!(!dir.join("data").join("orders").exists(), "the folder is still there");
        emptied(&dir, old)?;
        found(&ends, new)?;
        let note = fs::read(dir.join("data").join("#held").join("orders")).map_err(|e| e.to_string())?;
        check!(note == new, "the note names {}", hex(note.try_into().unwrap_or_default()));
    }
    let hash = name_hash("shop", "orders");
    let named = [format!("id-{hash}"), format!("id-{hash}.{}", hex(C1)), format!("id-{hash}.{}", hex(C2))];
    let marked = [C1, C2].map(|id| format!("gone.{}", hex(id)));
    let want = if alone { Vec::new() } else { [&marked[..], &named[..]].concat() };
    check!(objects_of(&objects) == want, "the store holds {:?}", objects_of(&objects));
    let beside = names(&dir.join("data").join("#gone"));
    let marks: Vec<_> = beside.iter().filter(|n| n.starts_with("gone.")).collect();
    check!(marks == if alone { marked.iter().collect() } else { Vec::new() }, "`#gone/` holds {beside:?}");
    w.kill(ME);
    let known = boot(&FaultDisk::after(&a, who(NEXT)), &dir, store)?;
    check!(known == [("orders".into(), Table::Kept(C3))], "the next start reads {known:?}");
    Ok(())
}

/// The next life of a root, process `pid`, after the one before it was
/// killed: what it knows at its boot, in the store once it has one, and its
/// ends.
fn next(
    w: &Arc<World>,
    before: &Arc<FaultDisk>,
    pid: u32,
    dir: &Scratch,
    store: Option<&Scratch>,
) -> Result<(Arc<FaultDisk>, Opened, StoreThread, Ends), String> {
    before.kill();
    w.kill(pid - 1);
    let d = FaultDisk::after(before, who(pid));
    let (o, _, mut s) = life_of(&d, dir, store)?;
    let known = o.takes.boot().map_err(|e| format!("the boot: {e}"))?;
    s.join(known.iter().map(|(name, _)| name)).map_err(|e| format!("the join: {e}"))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let ends = t.ends();
    Ok((d, o, t, ends))
}

/// A server asks the store for a name with an id of its own, and is told
/// another's. Stopped before its `start` has that one, it starts again, in the
/// same table: what it noted is whose the table is, and not the id it tried.
fn a_server_stopped_as_its_id_lost_the_name_starts_again() -> Result<(), String> {
    let (one, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let (_one, _t, theirs) = thread_life(&process(&w, who(ALONE + 9)), &one, Some(&objects))?;
    founded(&theirs, C1)?;
    let d = process(&w, who(ALONE));
    let (_o, _t, ends) = thread_life(&d, &two, Some(&objects))?;
    check!(asked(&ends, WRITE, C2)? == Some((WRITE, C2)), "no candidate is written");
    check!(asked(&ends, CREATE, C2)? == Some((CREATE, C1)), "the name is not the first's");
    let (_d, _o, _t, ends) = next(&w, &d, ALONE + 1, &two, Some(&objects))?;
    check!(asked(&ends, CREATE, C2)? == Some((CREATE, C1)), "it goes on in another table");
    Ok(())
}

/// A server waits for one group of a table as another drops it: its take, of
/// that group alone, then founds the next table of the name. It has both
/// groups, so another start that comes to the free one finds what it stands on.
fn a_start_that_founds_a_table_takes_both_its_groups() -> Result<(), String> {
    let (dir, w) = (Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ALONE)), process(&w, who(ALONE + 1)));
    let (one, _a) = life(&a, &dir, None)?;
    for mut h in take(&one, 0)?.holds {
        let kept = one.takes.mark("orders", &mut h, Table::Kept(C1)).map_err(|e| format!("no mark: {e}"))?;
        check!(kept, "group {} was lost", h.group);
        if h.group > 0 {
            one.takes.let_go([&h], 0).map_err(|e| format!("not let go: {e}"))?;
        }
    }
    let (two, _b) = life(&b, &dir, None)?;
    let taken = take(&two, 1)?;
    let t = taken.holds.iter().map(|h| (h.group, h.start.table)).collect::<Vec<_>>();
    check!(t == [(1, Table::Kept(C1))], "the other start took {t:?}");
    Ok(())
}

/// A root alone that another knows a table of drops it with no store, and
/// founds the name again (spec/DROP.md 4). Once the two share a store again
/// the other opens the new one, and never the one that went.
fn a_root_alone_brings_its_marks_to_those_that_join_it() -> Result<(), String> {
    let (one, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ALONE));
    let (_o, _t, ends) = thread_life(&a, &one, None)?;
    found(&ends, C1)?;
    let (a, _o, _t, _ends) = next(&w, &a, ALONE + 1, &one, Some(&objects))?;
    let id = format!("id-{}", name_hash("shop", "orders"));
    check!(objects_of(&objects) == [id.clone()], "the store holds {:?}", objects_of(&objects));
    let (a, _o, _t, ends) = next(&w, &a, ALONE + 2, &one, None)?;
    asked(&ends, WRITE, C2)?;
    check!(dropped(&ends, C1)?, "the drop is not done");
    found(&ends, C2)?;
    let (_a, _o, _t, _ends) = next(&w, &a, ALONE + 3, &one, Some(&objects))?;
    let want = [format!("gone.{}", hex(C1)), id.clone(), format!("{id}.{}", hex(C1))];
    check!(objects_of(&objects) == want, "the store holds {:?}", objects_of(&objects));
    let (_ob, _tb, ends) = thread_life(&process(&w, who(OTHER)), &two, Some(&objects))?;
    asked(&ends, WRITE, C3)?;
    let got = asked(&ends, CREATE, C3)?;
    check!(got == Some((CREATE, C2)), "the other was answered {got:?}");
    Ok(())
}

/// A table dropped while this server had it open and lost, or had read its
/// id and not opened it: what asks for it by its id is told that it is gone,
/// and reads no newer table of the name.
fn an_ask_of_a_dropped_table_is_told_it_is_gone() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (o, tables, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let ends = t.ends();
    found(&ends, C1)?;
    o.takes.mark_gone(C1).map_err(|e| e.to_string())?;
    for form in [WRITE, CREATE, KEEP] {
        let got = asked(&ends, form, C1)?;
        check!(got == Some((LOOK, C1)), "the ask of form {form} was answered {got:?}");
    }
    let reader = JournalReader::new(Arc::clone(&tables), JD.piece);
    let restore = |id| Restore { resource: id, group: Some(0), last: 1, anew: true };
    found(&ends, C2)?;
    let (old, new) = (reader.restore(&restore(C1), 1), reader.restore(&restore(C2), 1));
    check!(matches!(&old, Ok(Some(steps)) if steps.is_empty()), "a restore of the old one gives {old:?}");
    check!(matches!(&new, Ok(Some(steps)) if !steps.is_empty()), "a restore of the new one gives {new:?}");
    Ok(())
}

/// Two drops at once in one kernel thread: it asks about each one's id while
/// the store's thread is at work, and each ask is answered, in turn.
fn asks_about_two_ids_at_once_are_each_answered() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (o, _a, ends) = thread_life(&a, &dir, Some(&objects))?;
    o.takes.mark_gone(C3).map_err(|e| e.to_string())?;
    let (bell, busy) = (Bell::new(), a.pause_at_call(a.calls()));
    for id in [C1, C2, C3] {
        let look = StoreAsk { name: String::new(), ..of(0, LOOK, id, None) };
        check!(ends.ask(look, 0, &bell), "the store thread is gone");
        check!(busy.arrived() || id != C1, "the store's thread looks nothing up");
    }
    busy.go();
    for (n, want) in [[0; 16], [0; 16], C3].into_iter().enumerate() {
        let got = answers(&ends, 1)?;
        check!(matches!(&got[..], [Ok(Stored::Id(0, LOOK, id))] if *id == want), "ask {n} was answered {got:?}");
    }
    Ok(())
}

/// A drop's free comes just after an open of the name anew, which freed the
/// table itself: the open still founds the name.
fn an_open_that_comes_before_the_free_founds_the_name() -> Result<(), String> {
    for _ in 0..20 {
        let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
        let a = process(&w, who(ME));
        let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
        found(&ends, C1)?;
        // Both wait while the mark is made, so the thread takes them up at once.
        let hangs = a.pause_at_call(a.calls());
        check!(ends.ask(ask(1, MARK, C1), 0, &Bell::new()), "the store thread is gone");
        check!(hangs.arrived(), "no mark is made");
        for (form, id) in [(WRITE, C2), (FREE, C1)] {
            check!(ends.ask(ask(7, form, id), 0, &Bell::new()), "the store thread is gone");
        }
        hangs.go();
        check!(matches!(answered(&ends)?, Ok(Stored::Id(1, MARK, C1))), "the mark");
        let got = answered(&ends).map_err(|e| format!("the open: {e}"))?;
        check!(matches!(got, Ok(Stored::Id(7, WRITE, C2))), "the open was answered {got:?}");
        founded(&ends, C2)?;
        emptied(&dir, C1)?;
    }
    Ok(())
}

/// A drop killed, or cut by the power, at each of its disk calls. The next
/// start has the whole table, its id not marked, or none of it, and an open
/// of the name then founds a new one.
fn a_drop_stopped_at_any_call_leaves_the_whole_table_or_none() -> Result<(), String> {
    for power in [false, true] {
        let mut ends = (0, 0);
        for at in 0.. {
            let (more, whole) = drop_stopped(at, power).map_err(|e| format!("call {at}, power {power}: {e}"))?;
            *(if whole { &mut ends.0 } else { &mut ends.1 }) += 1;
            if !more {
                break;
            }
        }
        check!(ends.0 > 0 && ends.1 > 5, "power {power}: {} whole, {} gone", ends.0, ends.1);
    }
    Ok(())
}

/// One drop stopped at call `at`, then the next start, whose own drop is
/// stopped there too, and the one after it: whether it made such a call, and
/// whether the table was whole.
fn drop_stopped(at: u64, power: bool) -> Result<(bool, bool), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let stop = |d: &FaultDisk, n: u64| {
        if power {
            d.cut_at_call(n, Keep::Nothing);
        } else {
            d.crash_at_call(n);
        }
    };
    let a = process(&w, who(ME));
    a.track();
    let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
    found(&ends, C1)?;
    let from = a.calls();
    stop(&a, from + at);
    let done = dropped(&ends, C1)?;
    let more = a.calls() > from + at;
    check!(done || more, "the drop is not done, and no call stopped it");
    a.kill();
    w.kill(ME);
    // The next start's own work, from its boot on, stops there too.
    let b = FaultDisk::after(&a, who(OTHER));
    b.track();
    let (o, _) = life(&b, &dir, Some(&objects))?;
    stop(&b, b.calls() + at);
    let _ = o.takes.boot();
    b.kill();
    w.kill(OTHER);
    let c = FaultDisk::after(&b, who(NEXT));
    let (o, _t, ends) = thread_life(&c, &dir, Some(&objects))?;
    let marked = o.takes.is_marked(C1).map_err(|e| e.to_string())?;
    let known = o.takes.boot().map_err(|e| format!("the boot: {e}"))?;
    let whole = known == [("orders".into(), Table::Kept(C1))];
    check!(whole || known.is_empty(), "the next start reads {known:?}");
    check!(whole != marked, "whole {whole}, and marked {marked}");
    if whole {
        let got = asked(&ends, WRITE, C2)?;
        check!(got == Some((KEEP, C1)), "the open of a whole table was answered {got:?}");
    } else {
        check!(!dir.join("data").join("orders").exists(), "the folder is still there");
        emptied(&dir, C1)?;
        found(&ends, C2)?;
    }
    Ok((more, whole))
}

/// Two starts of one root free one table. The first hangs at each disk call
/// of it in turn; the other frees the table, and founds the name anew. The
/// first then moves nothing, and goes on.
fn a_start_that_hung_in_a_drop_moves_no_newer_table() -> Result<(), String> {
    for at in 0.. {
        if !hung(at).map_err(|e| format!("call {at}: {e}"))? {
            check!(at > 10, "a drop made only {at} calls");
            break;
        }
    }
    Ok(())
}

/// One start hung at call `at` of its drop: whether it made such a call.
fn hung(at: u64) -> Result<bool, String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, _ta, one) = thread_life(&a, &dir, Some(&objects))?;
    found(&one, C1)?;
    check!(asked(&one, MARK, C1)? == Some((MARK, C1)), "the mark");
    let (_ob, tables, s) = life_of(&b, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let from = a.calls();
    let hangs = a.pause_at_call(from + at);
    check!(one.ask(ask(1, FREE, C1), 0, &Bell::new()), "the store thread is gone");
    let made = at < 60 && hangs.arrived();
    let two = t.ends();
    check!(two.ask(ask(7, WRITE, C2), 0, &Bell::new()), "the store thread is gone");
    // The first still holds its groups: the open waits for it.
    if matches!(answers(&two, 1)?[..], [Ok(Stored::Holder(..))]) {
        hangs.go();
        check!(matches!(answered(&two)?, Ok(Stored::Id(7, WRITE, C2))), "the open founded nothing");
    }
    founded(&two, C2)?;
    hangs.go();
    check!(asked(&one, LOOK, C1)? == Some((LOOK, C1)), "the first is not done");
    emptied(&dir, C1)?;
    let held = tables.held("orders", 0).ok_or("the new table is not held")?;
    check!(held.watch.holds(0), "the new table's folder went");
    check!(matches!(held.hold().start.table, Table::Kept(C2)), "the new table is {:?}", held.hold().start.table);
    Ok(made)
}

/// Another start of the root opens the name while the table is there, or is
/// being dropped: it stops at each disk call of its open in turn, and the
/// drop runs whole meanwhile. Its open then founds the name anew, or had the
/// old table, and is told that it is gone.
fn a_take_that_a_drop_overtakes_at_any_call_founds_the_name_anew() -> Result<(), String> {
    for at in 0.. {
        if !overtaken(at).map_err(|e| format!("call {at}: {e}"))? {
            break;
        }
    }
    Ok(())
}

/// One open overtaken at its call `at`: whether it made such a call.
fn overtaken(at: u64) -> Result<bool, String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, _ta, one) = thread_life(&a, &dir, Some(&objects))?;
    found(&one, C1)?;
    let (_ob, _tb, two) = thread_life(&b, &dir, Some(&objects))?;
    let from = b.calls();
    let hangs = b.pause_at_call(from + at);
    check!(two.ask(ask(7, WRITE, C2), 0, &Bell::new()), "the store thread is gone");
    // The drop runs while the open hangs, or waits for the live holder.
    while b.calls() <= from + at && b.calls() < from + 400 {
        thread::sleep(Duration::from_micros(200));
    }
    let made = b.calls() > from + at && hangs.arrived();
    check!(dropped(&one, C1)?, "the drop is not done");
    hangs.go();
    match answered(&two)? {
        Ok(Stored::Id(7, WRITE, C2)) => {}
        // The old table, by its holder's lines: its first read asks again.
        Ok(Stored::Id(7, KEEP, C1)) => {
            let got = asked(&two, WRITE, C1)?;
            check!(got == Some((LOOK, C1)), "the old table's next ask was answered {got:?}");
        }
        got => return Err(format!("the open was answered {got:?}")),
    }
    founded(&two, C2)?;
    emptied(&dir, C1)?;
    Ok(made && at < 120)
}

/// Two starts of one root each hold a group of one table. The first to
/// close it leaves the files to the other, which moves them.
fn the_last_start_to_hold_a_group_frees_the_table() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (oa, tables, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    found(&t.ends(), C1)?;
    let (ob, _) = life(&b, &dir, Some(&objects))?;
    let held = tables.held("orders", 1).ok_or("group 1 is not held")?;
    oa.takes.let_go([&*held.hold()], 0).map_err(|e| e.to_string())?;
    let taken = take(&ob, 1)?;
    oa.takes.mark_gone(C1).map_err(|e| e.to_string())?;
    let first = tables.free("orders", C1, 0).map_err(|e| e.to_string())?;
    check!(first.as_deref() == Some(ADDRESS), "the first was told {first:?}");
    check!(dir.join("data").join("orders").exists(), "the folder went under the other");
    ob.takes.let_go(&taken.holds, 0).map_err(|e| e.to_string())?;
    let last = ob.takes.free("orders", C1).map_err(|e| e.to_string())?;
    check!(last.is_none(), "the last was told {last:?}");
    emptied(&dir, C1)
}

/// Two servers with a folder each, one of them away while the other drops
/// the table: its copy goes at its next start, and its own id is given to
/// no open.
fn a_server_that_was_away_frees_its_copy_at_its_start() -> Result<(), String> {
    let (one, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, _ta, ends) = thread_life(&a, &one, Some(&objects))?;
    found(&ends, C1)?;
    let (_ob, _tb, away) = thread_life(&b, &two, Some(&objects))?;
    asked(&away, WRITE, C2)?;
    check!(asked(&away, CREATE, C2)? == Some((CREATE, C1)), "the other founded a table of its own");
    asked(&away, KEEP, C1)?;
    b.kill();
    w.kill(OTHER);
    check!(dropped(&ends, C1)?, "the drop is not done");
    let known = boot(&FaultDisk::after(&b, who(NEXT)), &two, Some(&objects))?;
    check!(known.is_empty(), "the one that was away reads {known:?}");
    emptied(&two, C1)
}

/// An ask of open `number` of `orders`.
fn of(number: u64, form: u8, id: [u8; 16], group: Option<u16>) -> StoreAsk {
    StoreAsk { group, ..ask(number, form, id) }
}

/// Waits for `what`, up to 5 s.
fn until(words: &str, what: impl Fn() -> bool) -> Result<(), String> {
    let from = Instant::now();
    while !what() {
        check!(from.elapsed() < Duration::from_secs(5), "{words}: not in 5 s");
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Hands the store thread `asks`, one after the other.
fn hand(ends: &Ends, asks: impl IntoIterator<Item = StoreAsk>) -> Result<(), String> {
    for a in asks {
        check!(ends.ask(a, 0, &Bell::new()), "the store thread is gone");
    }
    Ok(())
}

/// A table that one start holds and the other waits for (spec/DISK.md 2.6):
/// closed at the first, a thread at a time, both its groups go to the other
/// once the second closed, and it waits for no poll.
fn a_table_closed_alone_is_let_go() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, one, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    found(&t.ends(), C1)?;
    let (_ob, two, s) = life_of(&b, &dir, Some(&objects))?;
    let waits = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let got = asked(&waits.ends(), WRITE, C2)?;
    check!(got == Some((KEEP, C1)), "the second's open was answered {got:?}");
    let holds = |tables: &::io::tables::Tables| [0, 1].map(|g| tables.held("orders", g).is_some());
    check!(holds(&one) == [true; 2] && holds(&two) == [false; 2], "before its close");
    hand(&t.ends(), [0, 1].map(|g| of(1, LEAVE, C1, Some(g))))?;
    until("the other takes it", || holds(&two) == [true; 2])?;
    check!(holds(&one) == [false; 2], "held by both");
    // Open again, it waits for the one that holds it now.
    let got = asked_by(&t.ends(), of(9, WRITE, C1, None))?;
    check!(got == Some((KEEP, C1)), "the open after the close was answered {got:?}");
    check!(one.held("orders", 0).is_none(), "the first took it back");
    Ok(())
}

/// A table whose two threads closed apart: each group's hold says its own
/// thread's last line, and none is let go before both closed.
fn a_table_closed_says_each_groups_own_last_line() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_oa, one, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    found(&t.ends(), C1)?;
    let ends = || {
        let said = |g| fs::read_to_string(dir.path().join(format!("data/orders/{g}/hold-1"))).unwrap_or_default();
        [0, 1].map(|g| said(g).trim_end().rsplit_once("upto=").map_or(0, |(_, n)| n.parse().unwrap_or(0)))
    };
    hand(&t.ends(), [of(1, LEAVE, C1, Some(0))])?;
    asked_by(&t.ends(), of(2, LOOK, C1, None))?;
    check!(ends() == [0, 0], "group 0 went with group 1 held open: {:?}", ends());
    check!(asked_by(&t.ends(), of(3, WRITE, C1, None))? == Some((KEEP, C1)), "the next open");
    check!((0..2).all(|g| one.held("orders", g).is_some()), "the next open holds on to both");
    for (g, upto) in [(0, 9), (1, 7)] {
        check!(t.ends().ask(of(3, LEAVE, C1, Some(g)), upto, &Bell::new()), "the store thread is gone");
    }
    asked_by(&t.ends(), of(4, LOOK, C1, None))?;
    check!(ends() == [9, 7], "the last lines said: {:?}", ends());
    Ok(())
}

/// A start that follows a table, or waits for it, closes it: when the holder
/// stops, this one takes nothing, and a third does.
fn a_take_that_waits_ends_at_the_close() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, one, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    found(&t.ends(), C1)?;
    let (_ob, two, s) = life_of(&b, &dir, Some(&objects))?;
    let waits = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    asked(&waits.ends(), WRITE, C2)?;
    // The open's own ask, still in the queue, asks for nothing either.
    hand(&waits.ends(), [of(1, LEAVE, C1, None), of(1, WRITE, C2, None)])?;
    one.stop(0).map_err(|e| e.to_string())?;
    thread::sleep(Duration::from_millis(300));
    check!((0..2).all(|g| two.held("orders", g).is_none()), "a table closed was taken");
    let got = asked_by(&waits.ends(), of(3, WRITE, C2, None))?;
    check!(got == Some((KEEP, C1)), "the next open was answered {got:?}");
    until("the next open holds it", || (0..2).all(|g| two.held("orders", g).is_some()))
}

/// A table closed and opened again at once, at every order the two come in to
/// the store's thread: the later open holds it, whole.
fn a_table_closed_and_opened_again_is_held_by_the_later_open() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, tables, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let ends = t.ends();
    found(&ends, C1)?;
    let mut old = 1;
    for round in 0..60 {
        let new = old + 1;
        let (home, other) = (of(old, LEAVE, C1, Some(0)), of(old, LEAVE, C1, Some(1)));
        let open = of(new, WRITE, C2, None);
        hand(
            &ends,
            match round % 3 {
                0 => [home, other, open],
                1 => [home, open, other],
                _ => [open, home, other],
            },
        )?;
        let got = answered(&ends)?;
        check!(matches!(got, Ok(Stored::Id(n, KEEP, C1)) if n == new), "round {round}: the open was answered {got:?}");
        until("both groups are held", || (0..2).all(|g| tables.held("orders", g).is_some()))
            .map_err(|e| format!("round {round}: {e}"))?;
        old = new;
    }
    Ok(())
}

/// A start that closed a table and opens it again once the 50 ms of a turn
/// (1 s here) went by since: no other start wanted it, so it takes it at once,
/// where any other still waits for the one the share names (DISK 2.14).
fn a_table_opened_again_waits_its_turn_from_its_close() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (one, tables, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    found(&t.ends(), C1)?;
    let (two, _, _s) = life_of(&b, &dir, Some(&objects))?;
    hand(&t.ends(), [of(1, LEAVE, C1, None)])?;
    until("the table is let go", || (0..2).all(|g| tables.held("orders", g).is_none()))?;
    check!(!tries_1(&one)?, "it took the group back at once");
    thread::sleep(Duration::from_nanos(DIALS.turn_ns));
    check!(!tries_1(&two)?, "another start did not wait for its turn");
    check!(tries_1(&one)?, "it waited for its turn again");
    Ok(())
}
