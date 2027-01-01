//! The store thread's rows (spec/DISK.md 2.9, spec/HEAL.md 2.3, "Wired in
//! Node and `io`"; SHAPES 6.12): a candidate and a kept id held in the
//! table's `start` and carried into the next life, the store's exclusive
//! create and its look at group 0's hold, and a power cut or a pause at
//! each step. Each row is one or two roots on a real temporary folder,
//! each a `FaultDisk` process, and one store folder they share.

use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use ::io::disk::Disk;
use ::io::journal::{Journal, Start};
use ::io::port::Bell;
use ::io::reader::JournalReader;
use ::io::store::{self, name_hash, Bad, Ends, Store, StoreThread, Stored};
use ::io::tables::Tables;
use kernel::opens::{StoreAsk, CREATE, KEEP, WRITE};
use kernel::Back;
use wire::file::Header;
use wire::journal::{kind, put_row, put_segment, Row as Line, Segment};
use wire::start::Table;
use wire::tape::Group;

use super::fault::{FaultDisk, Keep, Op, Pause, World};
use super::jr::{Opened, JD};
use super::*;
use crate::check;

/// Every row, by name.
pub const ID_ROWS: &[(&str, Row)] = &[
    ("a_candidate_is_read_back_by_the_next_life", a_candidate_is_read_back_by_the_next_life),
    ("a_kept_id_replaces_the_candidate", a_kept_id_replaces_the_candidate),
    ("a_kept_id_answers_kept_with_no_create", a_kept_id_answers_kept_with_no_create),
    ("a_cut_before_the_rename_leaves_the_candidate", a_cut_before_the_rename_leaves_the_candidate),
    ("a_cut_after_the_rename_reads_whole", a_cut_after_the_rename_reads_whole),
    ("a_free_name_stores_the_candidate", a_free_name_stores_the_candidate),
    ("a_taken_name_answers_the_stored_id", a_taken_name_answers_the_stored_id),
    ("a_create_in_flight_is_never_read_half_made", a_create_in_flight_is_never_read_half_made),
    ("a_crash_after_the_link_keeps_the_object", a_crash_after_the_link_keeps_the_object),
    ("a_cut_before_the_link_leaves_the_name_free", a_cut_before_the_link_leaves_the_name_free),
    ("a_store_s_folder_found_there_stands_a_cut", a_store_s_folder_found_there_stands_a_cut),
    ("another_project_s_object_is_refused", another_project_s_object_is_refused),
    ("a_create_looks_at_group_0_s_hold_first", a_create_looks_at_group_0_s_hold_first),
    ("the_thread_answers_each_ask_to_the_thread_that_asked", the_thread_answers_each_ask_to_the_thread_that_asked),
    (
        "an_ask_made_again_takes_the_place_of_the_one_that_waits",
        an_ask_made_again_takes_the_place_of_the_one_that_waits,
    ),
    ("an_open_of_a_lost_table_is_answered_under_threads", an_open_of_a_lost_table_is_answered_under_threads),
    (
        "a_founding_stopped_at_any_call_goes_on_and_none_is_made_twice",
        a_founding_stopped_at_any_call_goes_on_and_none_is_made_twice,
    ),
    ("a_failed_ask_stops_the_thread", a_failed_ask_stops_the_thread),
    ("a_slow_disk_call_holds_up_no_look_at_rest", a_slow_disk_call_holds_up_no_look_at_rest),
];

pub(super) const ME: u32 = 4201;
pub(super) const NEXT: u32 = 4202;
pub(super) const OTHER: u32 = 4203;
pub(super) const C1: [u8; 16] = [0xc1; 16];
pub(super) const C2: [u8; 16] = [0xc2; 16];

/// A life of `dir` on `disk`, and its store at `objects`, none for a root
/// alone.
pub(super) fn life(disk: &Arc<FaultDisk>, dir: &Scratch, objects: Option<&Scratch>) -> Result<(Opened, Store), String> {
    let (o, _, s) = life_of(disk, dir, objects)?;
    Ok((o, s))
}

/// The same, and its tables.
pub(super) fn life_of(
    disk: &Arc<FaultDisk>,
    dir: &Scratch,
    objects: Option<&Scratch>,
) -> Result<(Opened, Arc<Tables>, Store), String> {
    let life = open(disk, dir).map_err(|e| format!("not opened: {e}"))?;
    let d: Arc<dyn Disk> = Arc::clone(disk) as Arc<dyn Disk>;
    let mut o = Opened::new(life, d, dir.path().to_path_buf(), 1);
    o.takes.objects = objects.map(|o| o.join("objects"));
    // The journal gives its takes a place once its first file is named, and
    // goes: no row here writes a line.
    let feed = Journal::start(o.files(), Start { next: 1, ..Start::default() }, JD).map_err(|e| e.to_string())?.feed();
    check!(feed.place() == Some(1), "the journal named no file");
    let tables = Tables::new(o.takes.clone(), feed, &[]);
    let s = Store::open(Arc::clone(&tables), o.files(), objects.map(|o| o.join("objects")).as_deref(), "shop")
        .map_err(|e| format!("no store: {e}"))?;
    Ok((o, tables, s))
}

/// The same, with the store on its thread and one kernel thread's ends.
pub(super) fn thread_life(
    disk: &Arc<FaultDisk>,
    dir: &Scratch,
    objects: Option<&Scratch>,
) -> Result<(Opened, StoreThread, Ends), String> {
    let (o, s) = life(disk, dir, objects)?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let ends = t.ends();
    Ok((o, t, ends))
}

/// Asks `form` with `id` of `orders`, and waits for its answer: the form
/// and the id, or `None` when the thread answered what stops the server.
pub(super) fn asked(ends: &Ends, form: u8, id: [u8; 16]) -> Result<Option<(u8, [u8; 16])>, String> {
    asked_by(ends, ask(1, form, id))
}

/// The answer to `ask`.
pub(super) fn asked_by(ends: &Ends, ask: StoreAsk) -> Result<Option<(u8, [u8; 16])>, String> {
    check!(ends.ask(ask, 0, &Bell::new()), "the store thread is gone");
    match answers(ends, 1)?.pop() {
        Some(Ok(Stored::Id(_, form, id))) => Ok(Some((form, id))),
        Some(Err(_)) => Ok(None),
        other => Err(format!("answered {other:?}")),
    }
}

/// The tables and ids the next life of `dir` reads at its start (DISK
/// 2.9), on the machine `before` ran on, the life before dead.
fn next_life(w: &Arc<World>, before: &Arc<FaultDisk>, dir: &Scratch) -> Result<Vec<(String, Table)>, String> {
    w.kill(ME);
    let b = FaultDisk::after(before, who(NEXT));
    let life = open(&b, dir).map_err(|e| format!("the next life: {e}"))?;
    let d: Arc<dyn Disk> = Arc::clone(&b) as Arc<dyn Disk>;
    let o = Opened::new(life, d, dir.path().to_path_buf(), 1);
    let known = o.takes.known().map_err(|e| format!("the tables known: {e}"))?;
    // Its take carries the table's id into its own `start`.
    if let Some((name, t)) = known.first() {
        let taken = take_table(&o.takes, name, &|| o.own_from(), &|_| {}).map_err(|e| format!("the next take: {e}"))?;
        check!(taken.holds.iter().all(|h| h.start.table == *t), "the take did not carry {t:?}");
    }
    Ok(known)
}

/// The store folder's names.
pub(super) fn objects_of(objects: &Scratch) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(objects.join("objects"))
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// `genesis-conditional-create.2`'s `io` half: a write marks the candidate
/// in the table's `start`, flushed, and the next life reads it back.
fn a_candidate_is_read_back_by_the_next_life() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
    check!(asked(&ends, WRITE, C1)? == Some((WRITE, C1)), "the write was not answered with its candidate");
    check!(asked(&ends, WRITE, C2)? == Some((WRITE, C1)), "a second write did not keep the first candidate");
    let read = next_life(&w, &a, &dir)?;
    check!(read == [("orders".into(), Table::Candidate(C1))], "read {read:?}");
    Ok(())
}

/// The kept id is each group's `start` written again, so the next life
/// reads the id, not the candidate.
fn a_kept_id_replaces_the_candidate() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
    asked(&ends, WRITE, C1)?;
    check!(asked(&ends, KEEP, C2)? == Some((KEEP, C2)), "the keep was not answered");
    let read = next_life(&w, &a, &dir)?;
    check!(read == [("orders".into(), Table::Kept(C2))], "read {read:?}");
    Ok(())
}

/// DISK 2.9: a table whose `start` keeps an id answers a write and a
/// create with it, kept, and the store is never asked.
fn a_kept_id_answers_kept_with_no_create() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
    asked(&ends, KEEP, C2)?;
    check!(asked(&ends, WRITE, C1)? == Some((KEEP, C2)), "a write was not answered with the kept id");
    check!(asked(&ends, CREATE, C1)? == Some((KEEP, C2)), "a create was not answered with the kept id");
    check!(objects_of(&objects).is_empty(), "the store holds {:?}", objects_of(&objects));
    Ok(())
}

/// The power goes before a keep's `start` is renamed onto its name: the
/// candidate is read whole, and the side file is never read.
fn a_cut_before_the_rename_leaves_the_candidate() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
    asked(&ends, WRITE, C1)?;
    a.cut_at(Op::Rename, "start-*.new", Keep::Nothing);
    check!(asked(&ends, KEEP, C2)?.is_none(), "the keep ran past the cut");
    let read = next_life(&w, &a, &dir)?;
    check!(read == [("orders".into(), Table::Candidate(C1))], "read {read:?}");
    Ok(())
}

/// The power goes after a candidate's rename, before the folder's flush:
/// the next life reads no id or the candidate, whole.
fn a_cut_after_the_rename_reads_whole() -> Result<(), String> {
    for keep in [Keep::Nothing, Keep::Removals] {
        let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
        let a = process(&w, who(ME));
        let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
        // A create first, so the take's own `start` files are written
        // before the cut, which falls on the candidate's.
        check!(asked(&ends, CREATE, C1)? == Some((CREATE, C1)), "the create was not answered");
        a.cut_after(Op::Rename, "start-*.new", keep);
        check!(asked(&ends, WRITE, C1)?.is_none(), "the write ran past the cut");
        let read = next_life(&w, &a, &dir)?;
        let fine = read.is_empty()
            || read == [("orders".into(), Table::None)]
            || read == [("orders".into(), Table::Candidate(C1))];
        check!(fine, "{keep:?}: read {read:?}");
    }
    Ok(())
}

/// `store-calls.1`: a create of a free name stores the candidate and
/// leaves no side name.
fn a_free_name_stores_the_candidate() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, mut s) = life(&a, &dir, Some(&objects))?;
    let got = s.create("orders", C1).map_err(|e| format!("create: {e:?}"))?;
    check!(got == C1, "stored {got:?}");
    let names = objects_of(&objects);
    check!(names == [format!("id-{}", name_hash("shop", "orders"))], "the store holds {names:?}");
    Ok(())
}

/// `genesis-conditional-create.1`: two dirs create one name; the second is
/// answered with the first's id, and the store keeps it.
fn a_taken_name_answers_the_stored_id() -> Result<(), String> {
    let (one, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, mut sa) = life(&a, &one, Some(&objects))?;
    let (_ob, mut sb) = life(&b, &two, Some(&objects))?;
    let first = sa.create("orders", C1).map_err(|e| format!("a: {e:?}"))?;
    let second = sb.create("orders", C2).map_err(|e| format!("b: {e:?}"))?;
    check!(first == C1 && second == C1, "a stored {first:?}, b was answered {second:?}");
    let again = sa.create("orders", C1).map_err(|e| format!("a again: {e:?}"))?;
    check!(again == C1, "a asked again was answered {again:?}");
    Ok(())
}

/// `store-calls.1`: a create paused after its object's bytes began is
/// never read half made: the other dir's create meets a free name or a
/// whole object, and both are answered one id.
fn a_create_in_flight_is_never_read_half_made() -> Result<(), String> {
    let (one, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, mut sa) = life(&a, &one, Some(&objects))?;
    let (_ob, mut sb) = life(&b, &two, Some(&objects))?;
    let pause = a.pause(&[Op::WriteAllAt], "id-*");
    let ta = thread::spawn(move || sa.create("orders", C1));
    check!(pause.arrived(), "a's create never wrote");
    let second = sb.create("orders", C2);
    pause.go();
    let first = ta.join().map_err(|_| "a's create panicked".to_string())?;
    match (&first, &second) {
        (Ok(x), Ok(y)) if x == y => Ok(()),
        _ => Err(format!("a was answered {first:?}, b {second:?}")),
    }
}

/// `genesis-conditional-create.1`: a crash after the link, before the side
/// name goes: the object is whole, a later create is answered with it,
/// and the dir's next life unlinks the side name it left.
fn a_crash_after_the_link_keeps_the_object() -> Result<(), String> {
    let (dir, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, mut s) = life(&a, &dir, Some(&objects))?;
    a.crash_at(Op::RemoveFile, "id-*");
    check!(s.create("orders", C1).is_err(), "the create ran past the crash");
    check!(objects_of(&objects).len() == 2, "the store holds {:?}", objects_of(&objects));
    w.kill(ME);
    let n = FaultDisk::after(&a, who(NEXT));
    let (_on, _sn) = life(&n, &dir, Some(&objects))?;
    let names = objects_of(&objects);
    check!(names == [format!("id-{}", name_hash("shop", "orders"))], "the next life left {names:?}");
    let b = process(&w, who(OTHER));
    let (_ob, mut sb) = life(&b, &two, Some(&objects))?;
    let got = sb.create("orders", C2).map_err(|e| format!("b: {e:?}"))?;
    check!(got == C1, "b was answered {got:?}");
    Ok(())
}

/// `store-calls.1`: the power goes before the link: the name is free, and
/// a create of it after the cut stores its own candidate.
fn a_cut_before_the_link_leaves_the_name_free() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, mut s) = life(&a, &dir, Some(&objects))?;
    a.cut_at(Op::HardLink, "id-*", Keep::Nothing);
    check!(s.create("orders", C1).is_err(), "the create ran past the cut");
    w.kill(ME);
    let n = FaultDisk::after(&a, who(NEXT));
    let (_on, mut sn) = life(&n, &dir, Some(&objects))?;
    let got = sn.create("orders", C2).map_err(|e| format!("next: {e:?}"))?;
    check!(got == C2, "the next life was answered {got:?}");
    Ok(())
}

/// A start killed before it flushed the store's new folder into its parent
/// leaves it there: the next start flushes it, so the object it creates
/// stands a power cut.
fn a_store_s_folder_found_there_stands_a_cut() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    a.track();
    a.create_dir(&objects.join("objects")).map_err(|e| e.to_string())?;
    w.kill(ME);
    let n = FaultDisk::after(&a, who(NEXT));
    let (_on, mut sn) = life(&n, &dir, Some(&objects))?;
    let got = sn.create("orders", C1).map_err(|e| format!("next: {e:?}"))?;
    check!(got == C1, "the create was answered {got:?}");
    n.power_cut_now(Keep::Nothing);
    let names = objects_of(&objects);
    check!(names == [format!("id-{}", name_hash("shop", "orders"))], "the cut left {names:?}");
    Ok(())
}

/// SHAPES 6.12 field 2: an object of another project under the name's
/// hash is refused, never adopted.
fn another_project_s_object_is_refused() -> Result<(), String> {
    let (one, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, mut sa) = life(&a, &one, Some(&objects))?;
    sa.create("orders", C1).map_err(|e| format!("a: {e:?}"))?;
    another_project_s(&objects).map_err(|e| format!("{e}"))?;
    let (_ob, mut sb) = life(&b, &two, Some(&objects))?;
    let got = sb.create("orders", C1);
    check!(matches!(got, Err(Bad::Project(_))), "b was answered {got:?}");
    Ok(())
}

/// Puts an object of project `mall` under `orders`' hash.
fn another_project_s(objects: &Scratch) -> std::io::Result<()> {
    let mut bytes = Vec::new();
    let header = Header { epoch: 1, member: [9; 16] };
    wire::ids::put_store_id(&mut bytes, &wire::ids::StoreId { header, project: "mall", name: "orders", id: C2 });
    fs::write(objects.join("objects").join(format!("id-{}", name_hash("shop", "orders"))), bytes)
}

/// DISK 2.9: the store looks at group 0's hold before its create. Another
/// live start holds the table above this one's hold: the create is not
/// made, and its open waits, told who holds the table. Once that start is
/// dead the table is taken again above its hold, and the create made.
fn a_create_looks_at_group_0_s_hold_first() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
    asked(&ends, WRITE, C1)?;
    let at = |path: &str| dir.join("data").join(path);
    let put = |path: &str, line: &str| fs::write(at(path), line).map_err(|e| format!("{path}: {e}"));
    w.run(OTHER, who(OTHER).start);
    put("#log/00000000000000ff", &start_line(&who(OTHER), 0))?;
    put("orders/0/hold-2", "fero-hold 1 word=00000000000000ff made=1\n")?;
    check!(ends.ask(ask(1, CREATE, C1), 0, &Bell::new()), "the store thread is gone");
    let got = answers(&ends, 1)?;
    check!(matches!(&got[..], [Ok(Stored::Holder(1, address))] if address == ADDRESS), "answered {got:?}");
    check!(objects_of(&objects).is_empty(), "the store holds {:?}", objects_of(&objects));
    w.kill(OTHER);
    let got = answers(&ends, 1)?;
    check!(matches!(got[..], [Ok(Stored::Id(1, CREATE, C1))]), "answered {got:?}");
    check!(at("orders/0/hold-3").exists() && objects_of(&objects).len() == 1, "not taken again above");
    Ok(())
}

/// The store thread (HEAL 2.3, "Wired in Node and `io`"): two kernel
/// threads' asks, each answered in the order asked to the thread that
/// asked, as tape kind 5's number, form and id, its bell rung once an
/// answer.
fn the_thread_answers_each_ask_to_the_thread_that_asked() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, s) = life(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let (one, two, b1, b2) = (t.ends(), t.ends(), Bell::new(), Bell::new());
    check!(one.ask(ask(1, WRITE, C1), 0, &b1) && one.ask(ask(1, CREATE, C1), 0, &b1), "one asked");
    let got = answers(&one, 2)?;
    check!(
        matches!(got[..], [Ok(Stored::Id(1, WRITE, C1)), Ok(Stored::Id(1, CREATE, C1))]),
        "one was answered {got:?}"
    );
    check!(two.ask(ask(3, CREATE, C2), 0, &b2), "two asked");
    let got = answers(&two, 1)?;
    check!(matches!(got[..], [Ok(Stored::Id(3, CREATE, C1))]), "two was answered {got:?}: the name is taken");
    check!((b1.sent(), b2.sent()) == (2, 1), "rung {} and {}", b1.sent(), b2.sent());
    check!(matches!(one.done.try_recv(), Ok(None)), "one answer an ask");
    Ok(())
}

/// The store thread: a name opened, closed and opened again while its
/// table's take waits for a live holder asks again under a new number, and
/// the ask that waits is dropped with its open: the thread holds one ask a
/// thread, form and name, and answers the last. Another thread's stays.
fn an_ask_made_again_takes_the_place_of_the_one_that_waits() -> Result<(), String> {
    let (dir, w) = (Scratch::new(), World::new());
    let first = process(&w, who(ME));
    let (o1, _s1) = life(&first, &dir, Some(&Scratch::new()))?;
    let held =
        take_table(&o1.takes, "orders", &|| o1.own_from(), &|_| {}).map_err(|e| format!("the holder's take: {e}"))?;
    let (objects, b) = (Scratch::new(), process(&w, who(OTHER)));
    let (_o, s) = life(&b, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let (one, two, bell, other) = (t.ends(), t.ends(), Bell::new(), Bell::new());
    check!(two.ask(ask(9, WRITE, C2), 0, &other), "two asked");
    for resource in 1..=50 {
        check!(one.ask(ask(resource, WRITE, C1), 0, &bell), "one asked");
    }
    // Each told the holder, one at least.
    check!(matches!(answers(&two, 1)?[..], [Ok(Stored::Holder(9, _))]), "two is not told the holder");
    check!(matches!(answers(&one, 1)?[..], [Ok(Stored::Holder(..))]), "one is not told the holder");
    o1.takes.let_go(&held.holds, 0).map_err(|e| e.to_string())?;
    let done = |ends: &Ends| -> Result<Vec<u64>, String> {
        let mut got = Vec::new();
        while !matches!(got.last(), Some(50 | 9)) {
            for d in answers(ends, 1)? {
                match d {
                    Ok(Stored::Id(resource, WRITE, C1 | C2)) => got.push(resource),
                    Ok(Stored::Holder(..)) => {}
                    other => return Err(format!("answered {other:?}")),
                }
            }
        }
        Ok(got)
    };
    let (one, two) = (done(&one)?, done(&two)?);
    check!(one == [50] && two == [9], "one's asks answered {one:?}, two's {two:?}");
    Ok(())
}

/// The store thread: a table lost while its open waits for its id here, no
/// copy of it running yet, is taken again for that open's one ask, however
/// many kernel threads hold the groups of an open table.
fn an_open_of_a_lost_table_is_answered_under_threads() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, tables, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let ends = t.ends();
    check!(asked(&ends, WRITE, C1)? == Some((WRITE, C1)), "the first ask");
    let hold = |n: u64| dir.path().join("data").join("orders").join("0").join(format!("hold-{n}"));
    fs::write(hold(2), "fero-hold 1 word=00000000000000aa made=1700000000000000000\n").map_err(|e| e.to_string())?;
    tables.held("orders", 0).ok_or("the table is not held")?.watch.lose(|| {});
    check!(asked(&ends, WRITE, C2)? == Some((WRITE, C1)), "the ask after the loss");
    check!(hold(3).exists(), "the table is not taken again");
    Ok(())
}

/// Writes a line of `group` with no entry, chain 1, into this start's one log
/// file.
fn first_line(dir: &Scratch, group: Group) -> Result<(), String> {
    let log = dir.join("data").join("#log");
    let mut names =
        fs::read_dir(&log).map_err(|e| e.to_string())?.filter_map(|f| f.ok()?.file_name().into_string().ok());
    let path = log.join(names.find(|n| n.ends_with("-1")).ok_or("no log file")?);
    let mut line = Vec::new();
    put_segment(&mut line, &Segment { header: Header { epoch: 0, member: [0; 16] }, first: 1, reserve: false });
    let head = line.len();
    let body: Vec<u8> = [1u64, 1, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    put_row(&mut line, &Line { kind: kind::TERM_VOTE, chain: 1, group, body: &body });
    let mut bytes = fs::read(&path).map_err(|e| e.to_string())?;
    bytes[head..line.len()].copy_from_slice(&line[head..]);
    fs::write(&path, bytes).map_err(|e| e.to_string())
}

/// DISK 2.5: the lease's thread looks at each table at rest, and the main
/// thread asks why an open waits. Neither waits for a disk call another
/// thread makes for a table held: a create, a read of the log's names, a
/// let-go.
fn a_slow_disk_call_holds_up_no_look_at_rest() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, tables, s) = life_of(&a, &dir, Some(&objects))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let ends = t.ends();
    check!(asked(&ends, WRITE, C1)? == Some((WRITE, C1)), "the write");
    let looked = |what: &str, slow: &Pause| {
        check!(slow.arrived(), "{what} never comes to its call");
        let (tables, (done, told)) = (Arc::clone(&tables), mpsc::channel());
        let look = move || {
            tables.look();
            let _ = done.send(tables.why("orders"));
        };
        thread::spawn(look);
        let looked = told.recv_timeout(Duration::from_secs(2));
        slow.go();
        check!(looked.is_ok(), "{what} on a slow disk holds up the look at rest");
        Ok(())
    };
    let create = a.pause(&[Op::SyncAll], "id-*");
    check!(ends.ask(ask(1, CREATE, C1), 0, &Bell::new()), "the store thread is gone");
    looked("a create", &create)?;
    answers(&ends, 1)?;
    let group = Group { resource: C1, group: 0 };
    first_line(&dir, group)?;
    let list = a.pause(&[Op::List], "#log");
    let back = Back { group, voter: 1, first: 1, last: 1 };
    let reader = JournalReader::new(Arc::clone(&tables), JD.piece);
    let read = thread::spawn(move || reader.back(&back, 1));
    looked("a read of the log", &list)?;
    let read = read.join().map_err(|_| "the read panicked")?;
    check!(matches!(read, Ok(Some(None))), "the read gives {read:?}");
    let line = a.pause(&[Op::SyncData], "hold-1*");
    let stop = {
        let tables = Arc::clone(&tables);
        thread::spawn(move || tables.stop(0))
    };
    looked("a let-go", &line)?;
    stop.join().map_err(|_| "the stop panicked")?.map_err(|e| e.to_string())
}

/// DISK 2.9, "What a root remembers": a founding killed, or cut by the
/// power, at each of its disk calls. The next start goes on with the id it
/// was at. With the table's folder deleted between the two, a create that
/// was answered, whose copy may have opened and answered, is never made
/// again: the table is broken. So with a store, and for a root alone.
fn a_founding_stopped_at_any_call_goes_on_and_none_is_made_twice() -> Result<(), String> {
    for (power, alone) in [(false, false), (true, false), (false, true), (true, true)] {
        for at in 0.. {
            let got = founding_stopped(at, power, alone);
            if !got.map_err(|e| format!("call {at}, power {power}, alone {alone}: {e}"))? {
                break;
            }
        }
    }
    Ok(())
}

/// One founding stopped at call `at`, then each next start; false once it
/// makes no such call.
fn founding_stopped(at: u64, power: bool, alone: bool) -> Result<bool, String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let objects = (!alone).then_some(&objects);
    let a = process(&w, who(ME));
    a.track();
    let (_o, _t, ends) = thread_life(&a, &dir, objects)?;
    let from = a.calls();
    if power {
        a.cut_at_call(from + at, Keep::Nothing);
    } else {
        a.crash_at_call(from + at);
    }
    let mut done = 0;
    for form in [WRITE, CREATE, KEEP] {
        if asked(&ends, form, C1)? != Some((form, C1)) {
            break;
        }
        done = form;
    }
    let whole = a.calls() <= from + at;
    a.kill();
    w.kill(ME);
    for deleted in [false, true] {
        let b = FaultDisk::after(&a, who(if deleted { OTHER } else { NEXT }));
        if deleted {
            fs::remove_dir_all(dir.join("data").join("orders")).or_else(gone_already).map_err(|e| e.to_string())?;
        }
        let (_ob, _tb, ends) = thread_life(&b, &dir, objects)?;
        check!(ends.ask(ask(1, WRITE, C2), 0, &Bell::new()), "the store thread is gone");
        let got = answers(&ends, 1)?;
        let fine = match (got.first(), deleted) {
            (Some(Ok(Stored::Id(1, WRITE, C2))), false) => done == 0,
            (Some(Ok(Stored::Id(1, WRITE, C1))), false) => done < KEEP,
            (Some(Ok(Stored::Id(1, KEEP, C1))), false) => done >= CREATE,
            (Some(Ok(Stored::Id(1, WRITE, C2))), true) => done < CREATE,
            (Some(Ok(Stored::Holder(1, address))), true) => done >= WRITE && address.is_empty(),
            _ => false,
        };
        check!(fine, "stopped after form {done}, folder deleted {deleted}: answered {got:?}");
        b.kill();
        w.kill(who(NEXT).pid);
    }
    Ok(!whole)
}

fn gone_already(e: std::io::Error) -> std::io::Result<()> {
    if e.kind() == std::io::ErrorKind::NotFound {
        Ok(())
    } else {
        Err(e)
    }
}

/// The store thread: an ask that fails answers what stops the server, and
/// the thread stops: a later ask is done and answered never.
fn a_failed_ask_stops_the_thread() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, _t, ends) = thread_life(&a, &dir, Some(&objects))?;
    asked(&ends, WRITE, C1)?;
    another_project_s(&objects).map_err(|e| format!("{e}"))?;
    check!(asked(&ends, CREATE, C1)?.is_none(), "the create was answered");
    ends.ask(StoreAsk { name: "stock".into(), ..ask(2, WRITE, C2) }, 0, &Bell::new());
    thread::sleep(Duration::from_millis(50));
    check!(matches!(ends.done.try_recv(), Ok(None)), "a later ask is answered");
    check!(!dir.join("data").join("stock").exists(), "a later ask's table is taken");
    Ok(())
}

/// A store ask of open `resource`.
pub(super) fn ask(resource: u64, form: u8, id: [u8; 16]) -> StoreAsk {
    StoreAsk { resource, form, name: "orders".into(), id, group: None }
}

/// The next `n` answers on `ends`, waited for up to 10 s.
pub(super) fn answers(ends: &Ends, n: usize) -> Result<Vec<store::Done>, String> {
    let end = Instant::now() + Duration::from_secs(10);
    let mut got = Vec::new();
    while got.len() < n {
        match ends.done.try_recv() {
            Ok(Some(d)) => got.push(d),
            Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(1)),
            _ => return Err(format!("{} answers of {n}", got.len())),
        }
    }
    Ok(got)
}
