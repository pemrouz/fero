//! The store thread's rows (spec/HEAL.md 2.3, "Wired in Node and `io`";
//! SHAPES 6.10, 6.12): a resource id file written sealed and carried into
//! the next life, a kept id over a candidate, the store's exclusive create,
//! and a power cut or a pause at each step. Each row is one or two dirs on
//! a real temporary folder, each a `FaultDisk` process, and one store
//! folder they share.

use std::sync::Arc;
use std::thread;
use std::time::Instant;

use ::io::dir::Opened;
use ::io::port::Bell;
use ::io::store::{self, name_hash, Bad, Ends, Store, StoreThread};
use kernel::found::Dir;
use kernel::opens::{StoreAsk, CREATE, WRITE};
use wire::ids::State;

use super::fault::{FaultDisk, Keep, Op, World};
use super::*;
use crate::check;

/// Every row, by name.
pub const ID_ROWS: &[(&str, Row)] = &[
    ("a_candidate_is_read_back_by_the_next_life", a_candidate_is_read_back_by_the_next_life),
    ("a_kept_id_replaces_the_candidate", a_kept_id_replaces_the_candidate),
    ("a_cut_before_the_rename_leaves_the_candidate", a_cut_before_the_rename_leaves_the_candidate),
    ("a_cut_after_the_rename_reads_whole", a_cut_after_the_rename_reads_whole),
    ("a_free_name_stores_the_candidate", a_free_name_stores_the_candidate),
    ("a_taken_name_answers_the_stored_id", a_taken_name_answers_the_stored_id),
    ("a_create_in_flight_is_never_read_half_made", a_create_in_flight_is_never_read_half_made),
    ("a_crash_after_the_link_keeps_the_object", a_crash_after_the_link_keeps_the_object),
    ("a_cut_before_the_link_leaves_the_name_free", a_cut_before_the_link_leaves_the_name_free),
    ("another_project_s_object_is_refused", another_project_s_object_is_refused),
    ("a_create_waits_for_the_lock", a_create_waits_for_the_lock),
    ("the_thread_answers_each_ask_to_the_thread_that_asked", the_thread_answers_each_ask_to_the_thread_that_asked),
    ("a_failed_ask_stops_the_thread", a_failed_ask_stops_the_thread),
];

const ME: u32 = 4201;
const NEXT: u32 = 4202;
const OTHER: u32 = 4203;
const C1: [u8; 16] = [0xc1; 16];
const C2: [u8; 16] = [0xc2; 16];

/// A life of `dir` on `disk`, with its store at `objects`.
fn life(disk: &Arc<FaultDisk>, dir: &Scratch, objects: &Scratch) -> Result<(Opened, Store), String> {
    let o = open(disk, dir).map_err(|e| format!("not opened: {e}"))?;
    let look = o.life.look().map_err(|e| format!("no look: {e}"))?;
    let s =
        Store::open(o.life.files(), look, &objects.join("objects"), "shop").map_err(|e| format!("no store: {e}"))?;
    Ok((o, s))
}

/// The ids the next life of `dir` reads, on the machine `before` ran on.
/// The first life lets its lock go, if it still can.
fn next_life(w: &Arc<World>, before: &Arc<FaultDisk>, dir: &Scratch, o: Opened) -> Result<Vec<(String, Dir)>, String> {
    let _ = o.life.release();
    w.kill(ME);
    let b = FaultDisk::after(before, who(NEXT));
    let o = open(&b, dir).map_err(|e| format!("the next life: {e}"))?;
    let read = store::boot(&o.retired, &o.life.files()).map_err(|e| format!("boot: {e:?}"))?;
    // The ids are carried into the new life's folder.
    for (name, _) in &read {
        let carried = o.life.folder().join(format!("resource-{}-{}", name_hash("shop", name), o.life.epoch()));
        check!(carried.exists(), "{name}'s file is not carried into {}", o.life.folder().display());
    }
    Ok(read)
}

/// The store folder's names.
fn objects_of(objects: &Scratch) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(objects.join("objects"))
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// `genesis-conditional-create.2`'s `io` half: a candidate is on the disk,
/// sealed, and the next life reads it back from its own folder.
fn a_candidate_is_read_back_by_the_next_life() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (o, mut s) = life(&a, &dir, &objects)?;
    s.write("orders", State::Candidate, C1).map_err(|e| format!("write: {e:?}"))?;
    let read = next_life(&w, &a, &dir, o)?;
    check!(read == [("orders".into(), Dir::Candidate(C1))], "read {read:?}");
    Ok(())
}

/// SHAPES 6.10: the kept id is the file written again, so the next life
/// reads the id, not the candidate.
fn a_kept_id_replaces_the_candidate() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (o, mut s) = life(&a, &dir, &objects)?;
    s.write("orders", State::Candidate, C1).map_err(|e| format!("write: {e:?}"))?;
    s.write("orders", State::Id, C2).map_err(|e| format!("keep: {e:?}"))?;
    let read = next_life(&w, &a, &dir, o)?;
    check!(read == [("orders".into(), Dir::Id(C2))], "read {read:?}");
    Ok(())
}

/// HEAL 1.3: the power goes before the keep's part file is renamed: the
/// candidate is read whole, and the part file is never read.
fn a_cut_before_the_rename_leaves_the_candidate() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (o, mut s) = life(&a, &dir, &objects)?;
    s.write("orders", State::Candidate, C1).map_err(|e| format!("write: {e:?}"))?;
    a.cut_at(Op::Rename, "part-*", Keep::Nothing);
    check!(s.write("orders", State::Id, C2).is_err(), "the keep ran past the cut");
    let read = next_life(&w, &a, &dir, o)?;
    check!(read == [("orders".into(), Dir::Candidate(C1))], "read {read:?}");
    Ok(())
}

/// HEAL 1.3: the power goes after a candidate's rename, before the
/// folder's flush: the next life reads no file or the candidate, whole.
fn a_cut_after_the_rename_reads_whole() -> Result<(), String> {
    for keep in [Keep::Nothing, Keep::Removals] {
        let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
        let a = process(&w, who(ME));
        let (o, mut s) = life(&a, &dir, &objects)?;
        a.cut_after(Op::Rename, "part-*", keep);
        check!(s.write("orders", State::Candidate, C1).is_err(), "the write ran past the cut");
        let read = next_life(&w, &a, &dir, o)?;
        check!(read.is_empty() || read == [("orders".into(), Dir::Candidate(C1))], "{keep:?}: read {read:?}");
    }
    Ok(())
}

/// `store-calls.1`: a create of a free name stores the candidate and
/// leaves no side name.
fn a_free_name_stores_the_candidate() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, mut s) = life(&a, &dir, &objects)?;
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
    let (_oa, mut sa) = life(&a, &one, &objects)?;
    let (_ob, mut sb) = life(&b, &two, &objects)?;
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
    let (_oa, mut sa) = life(&a, &one, &objects)?;
    let (_ob, mut sb) = life(&b, &two, &objects)?;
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
    let (_o, mut s) = life(&a, &dir, &objects)?;
    a.crash_at(Op::RemoveFile, "id-*");
    check!(s.create("orders", C1).is_err(), "the create ran past the crash");
    check!(objects_of(&objects).len() == 2, "the store holds {:?}", objects_of(&objects));
    w.kill(ME);
    let n = FaultDisk::after(&a, who(NEXT));
    let (_on, _sn) = life(&n, &dir, &objects)?;
    let names = objects_of(&objects);
    check!(names == [format!("id-{}", name_hash("shop", "orders"))], "the next life left {names:?}");
    let b = process(&w, who(OTHER));
    let (_ob, mut sb) = life(&b, &two, &objects)?;
    let got = sb.create("orders", C2).map_err(|e| format!("b: {e:?}"))?;
    check!(got == C1, "b was answered {got:?}");
    Ok(())
}

/// `store-calls.1`: the power goes before the link: the name is free, and
/// a create of it after the cut stores its own candidate.
fn a_cut_before_the_link_leaves_the_name_free() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, mut s) = life(&a, &dir, &objects)?;
    a.cut_at(Op::HardLink, "id-*", Keep::Nothing);
    check!(s.create("orders", C1).is_err(), "the create ran past the cut");
    w.kill(ME);
    let n = FaultDisk::after(&a, who(NEXT));
    let (_on, mut sn) = life(&n, &dir, &objects)?;
    let got = sn.create("orders", C2).map_err(|e| format!("next: {e:?}"))?;
    check!(got == C2, "the next life was answered {got:?}");
    Ok(())
}

/// SHAPES 6.12 field 2: an object of another project under the name's
/// hash is refused, never adopted.
fn another_project_s_object_is_refused() -> Result<(), String> {
    let (one, two, objects, w) = (Scratch::new(), Scratch::new(), Scratch::new(), World::new());
    let (a, b) = (process(&w, who(ME)), process(&w, who(OTHER)));
    let (_oa, mut sa) = life(&a, &one, &objects)?;
    sa.create("orders", C1).map_err(|e| format!("a: {e:?}"))?;
    let target = objects.join("objects").join(format!("id-{}", name_hash("shop", "orders")));
    let mut bytes = Vec::new();
    let header = Header { epoch: 1, member: [9; 16] };
    wire::ids::put_store_id(&mut bytes, &wire::ids::StoreId { header, project: "mall", name: "orders", id: C2 });
    fs::remove_file(&target).map_err(|e| format!("{e}"))?;
    fs::write(&target, bytes).map_err(|e| format!("{e}"))?;
    let (_ob, mut sb) = life(&b, &two, &objects)?;
    let got = sb.create("orders", C1);
    check!(matches!(got, Err(Bad::Project(_))), "b was answered {got:?}");
    Ok(())
}

/// HEAL 2.3 step 3: a life that no longer holds the lock makes no create.
fn a_create_waits_for_the_lock() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, mut s) = life(&a, &dir, &objects)?;
    fs::remove_file(dir.join("lock")).map_err(|e| format!("{e}"))?;
    fs::write(dir.join("lock"), "another holder").map_err(|e| format!("{e}"))?;
    let got = s.create("orders", C1);
    check!(matches!(got, Err(Bad::Lost)), "the create was answered {got:?}");
    check!(objects_of(&objects).is_empty(), "the store holds {:?}", objects_of(&objects));
    Ok(())
}

/// A store ask of open `resource`.
fn ask(resource: u64, form: u8, id: [u8; 16]) -> StoreAsk {
    StoreAsk { resource, form, name: "orders".into(), id }
}

/// The next `n` answers on `ends`, waited for up to 10 s.
fn answers(ends: &Ends, n: usize) -> Result<Vec<store::Done>, String> {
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

/// The store thread (HEAL 2.3, "Wired in Node and `io`"): two kernel
/// threads' asks, each answered in the order asked to the thread that
/// asked, as tape kind 5's number, form and id, its bell rung once an
/// answer.
fn the_thread_answers_each_ask_to_the_thread_that_asked() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, s) = life(&a, &dir, &objects)?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let (one, two, b1, b2) = (t.ends(), t.ends(), Bell::new(), Bell::new());
    check!(one.ask(ask(1, WRITE, C1), &b1) && one.ask(ask(1, CREATE, C1), &b1), "one asked");
    let got = answers(&one, 2)?;
    check!(matches!(got[..], [Ok((1, WRITE, C1)), Ok((1, CREATE, C1))]), "one was answered {got:?}");
    check!(two.ask(ask(3, CREATE, C2), &b2), "two asked");
    let got = answers(&two, 1)?;
    check!(matches!(got[..], [Ok((3, CREATE, C1))]), "two was answered {got:?}: the name is taken");
    check!((b1.sent(), b2.sent()) == (2, 1), "rung {} and {}", b1.sent(), b2.sent());
    check!(matches!(one.done.try_recv(), Ok(None)), "one answer an ask");
    Ok(())
}

/// The store thread: an ask that fails answers what stops the server, and
/// the thread stops: a later ask is done and answered never.
fn a_failed_ask_stops_the_thread() -> Result<(), String> {
    let (dir, objects, w) = (Scratch::new(), Scratch::new(), World::new());
    let a = process(&w, who(ME));
    let (_o, s) = life(&a, &dir, &objects)?;
    fs::remove_file(dir.join("lock")).map_err(|e| format!("{e}"))?;
    fs::write(dir.join("lock"), "another holder").map_err(|e| format!("{e}"))?;
    let t = StoreThread::start(s).map_err(|e| format!("no thread: {e}"))?;
    let (ends, bell) = (t.ends(), Bell::new());
    check!(ends.ask(ask(1, CREATE, C1), &bell), "asked");
    let got = answers(&ends, 1)?;
    check!(matches!(got[..], [Err(_)]), "answered {got:?}");
    ends.ask(ask(1, WRITE, C1), &bell);
    thread::sleep(Duration::from_millis(50));
    check!(matches!(ends.done.try_recv(), Ok(None)), "a later ask is answered");
    check!(objects_of(&objects).is_empty(), "the store holds {:?}", objects_of(&objects));
    Ok(())
}
