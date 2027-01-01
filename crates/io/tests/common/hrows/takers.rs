//! Several server starts on one root at one moment (spec/DISK.md 2.2, 2.3):
//! what each makes is whole, and of two takers one goes on. Rows of
//! `tests/holds.rs`, most of a root opened and a take with no server.

use std::collections::BTreeSet;
use std::sync::Barrier;

use ::io::dir;
use ::io::hold::{Taken, Takes, Waits};
use ::io::lease::Error;

use super::*;
use crate::common::first_file;

pub const TAKER_ROWS: &[(&str, Row)] = &[
    ("two_takers_never_each_keep_one_group", two_takers_never_each_keep_one_group),
    ("a_holder_of_group_0_waits_for_no_live_start_at_group_1", a_holder_of_group_0_waits_for_no_live_start_at_group_1),
    ("a_take_beaten_at_group_0_leaves_group_1_alone", a_take_beaten_at_group_0_leaves_group_1_alone),
    ("a_taker_hung_before_its_read_is_beaten_not_broken", a_taker_hung_before_its_read_is_beaten_not_broken),
    ("a_folder_deleted_under_a_waiting_take_is_made_again", a_folder_deleted_under_a_waiting_take_is_made_again),
    ("a_hold_half_made_is_never_judged_free", a_hold_half_made_is_never_judged_free),
    ("starts_at_one_moment_on_an_empty_root_all_open_it", starts_at_one_moment_on_an_empty_root_all_open_it),
    ("a_condemned_start_s_mark_refuses_its_tables_alone", a_condemned_start_s_mark_refuses_its_tables_alone),
];

/// A take of `TABLE` by a start of its own, on its own thread: the holders
/// it was told it waits for, as they come.
struct Taker {
    disk: Arc<FaultDisk>,
    waits: Arc<Mutex<Vec<Option<String>>>>,
    thread: JoinHandle<(dir::Life, Result<Taken, Error>)>,
}

impl Taker {
    /// Opens `root` on `disk` at `address`, and takes.
    fn start(root: &Path, disk: &Arc<FaultDisk>, address: &str) -> Result<Taker, String> {
        let d: Arc<dyn Disk> = Arc::clone(disk) as Arc<dyn Disk>;
        let opts = dir::Opts { project: "shop".into(), address: address.into(), dials: DIALS };
        let life = dir::open(Arc::clone(&d), root, &opts, Box::new(|_| {})).map_err(|e| e.to_string())?;
        let me = life.lease().record().who.clone();
        let (word, member) = (life.word(), life.member());
        let takes = Takes {
            disk: d,
            root: root.into(),
            objects: Some(root.join("objects")),
            word,
            member,
            me,
            dials: DIALS,
            apart: true,
            held: Arc::default(),
            noted: Arc::default(),
            naps: Arc::default(),
        };
        let waits: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
        let told = Arc::clone(&waits);
        let waiting = move |w: Option<Waits>| {
            told.lock().unwrap_or_else(PoisonError::into_inner).push(w.map(|w| w.address));
        };
        // Its root stays open as long as it is looked at, its record touched.
        let thread = thread::spawn(move || {
            let taken = take_table(&takes, TABLE, &|| first_file(&life.files(), 1), &waiting);
            (life, taken)
        });
        Ok(Taker { disk: Arc::clone(disk), waits, thread })
    }

    fn waits_for(&self) -> Option<String> {
        self.waits.lock().unwrap_or_else(PoisonError::into_inner).last().cloned().flatten()
    }

    /// The take, done, and whether its look at each group still holds.
    fn done(self) -> Result<impl Fn() -> bool, String> {
        let (life, t) = self.thread.join().map_err(|_| "a take panicked".to_string())?;
        let t = t.map_err(|e| e.to_string())?;
        Ok(move || {
            let _open = &life;
            t.holds.iter().all(|h| h.eye.holds(&*self.disk).is_ok_and(|held| held))
        })
    }
}

/// Waits at most `ms` for `what`: whether it held.
fn within(ms: u64, what: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while !what() {
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
    true
}

/// DISK 2.3 step 1: a take that does not end with both groups lets go every
/// hold it made. A holds both and is held up past its lease before its
/// `start`; B takes group 0 above it, and A wakes while B judges it again at
/// group 1. One of the two takes ends.
fn two_takers_never_each_keep_one_group() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    // Of another pid namespace, so judged by its touch.
    let da = FaultDisk::new(who_ns2(41), &world);
    let start = da.pause(&[Op::CreateNew], "start-1-*");
    let a = Taker::start(r, &da, "127.0.0.1:4001")?;
    check!(start.arrived(), "A never writes its start");
    da.touches(false);
    let b = Taker::start(r, &FaultDisk::new(who(42), &world), "127.0.0.1:4002")?;
    check!(within(20_000, || top(r, TABLE, 0) == Some(2)), "B never takes group 0 above a hung start");
    da.touches(true);
    start.go();
    check!(
        within(10_000, || a.thread.is_finished() || b.thread.is_finished()),
        "neither take ends: A waits for {:?}, B for {:?}",
        a.waits_for(),
        b.waits_for()
    );
    Ok(())
}

/// A live start on `r` at `address` that takes nothing.
fn idle(r: &Path, world: &Arc<World>, pid: u32, address: &str) -> Result<dir::Life, String> {
    let d = FaultDisk::new(who(pid), world);
    let opts = dir::Opts { project: "shop".into(), address: address.into(), dials: DIALS };
    dir::open(d as Arc<dyn Disk>, r, &opts, Box::new(|_| {})).map_err(|e| e.to_string())
}

/// DISK 2.10: group 0's holder waits for nobody at group 1. A holder hung
/// past its lease wakes when a taker has group 0 above it and has yet to
/// come to group 1, whose hold the woken one, beaten, never let go: it lives,
/// and asks for the table again at group 0. Neither would ever end, the taker
/// waiting for it and it for the taker.
fn a_holder_of_group_0_waits_for_no_live_start_at_group_1() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let woken = idle(r, &world, 51, "127.0.0.1:4001")?;
    fs::create_dir_all(group(r, TABLE, 1)).map_err(|e| e.to_string())?;
    plant_hold(r, TABLE, 1, 1, &format!("{:016x}", woken.word()))?;
    let x = Taker::start(r, &FaultDisk::new(who(42), &world), "127.0.0.1:4003")?;
    check!(within(5_000, || x.thread.is_finished()), "the take never ends: it waits for {:?}", x.waits_for());
    let held = x.done()?;
    check!(held() && top(r, TABLE, 1) == Some(2), "the take ends without group 1: {:?}", holds(r, TABLE, 1));
    Ok(())
}

/// DISK 2.3 step 1: a take looks that group 0 is still its own before it
/// takes group 1. Another live start takes group 0 above X's hold while X is
/// held up as it judges group 1: X waits for that one from then on, with
/// nothing of its own in its way, group 1 not taken from it.
fn a_take_beaten_at_group_0_leaves_group_1_alone() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let at = "127.0.0.1:4002";
    let other = idle(r, &world, 51, at)?;
    let word = format!("{:016x}", other.word());
    fs::create_dir_all(group(r, TABLE, 1)).map_err(|e| e.to_string())?;
    plant_hold(r, TABLE, 1, 5, &word)?;
    let dx = FaultDisk::new(who(42), &world);
    let judges = dx.pause(&[Op::ReadSmall], "hold-5");
    let x = Taker::start(r, &dx, "127.0.0.1:4003")?;
    check!(judges.arrived(), "X never comes to group 1");
    plant_hold(r, TABLE, 0, 2, &word)?;
    judges.go();
    check!(within(5_000, || x.waits_for().as_deref() == Some(at)), "X waits for {:?}", x.waits_for());
    check!(let_go(r, TABLE, 0, 1), "X keeps the hold of group 0 it was beaten at");
    check!(top(r, TABLE, 1) == Some(5), "X took group 1 from the holder of group 0");
    x.disk.kill();
    Ok(())
}

/// DISK 2.3, "A missing file": A makes both its holds above a dead holder's
/// and hangs past its lease before it reads. B takes the table above it and
/// deletes the old `start`s. A wakes and finds no `start` below its hold: it
/// was beaten, so it waits for B, and its table is not broken.
fn a_taker_hung_before_its_read_is_beaten_not_broken() -> Result<(), String> {
    let world = World::new();
    let (root, _) = a_dead_holder(&world, 40, 1)?;
    let r = root.path();
    let da = FaultDisk::new(who_ns2(41), &world);
    // The first of these links is group 0's.
    let first = da.pause(&[Op::HardLink], "hold-2");
    let a = Taker::start(r, &da, "127.0.0.1:4001")?;
    check!(first.arrived(), "A never makes group 0's hold");
    let second = da.pause(&[Op::HardLink], "hold-2");
    first.go();
    check!(second.arrived(), "A never makes group 1's hold");
    let read = da.pause(&[Op::List], "0");
    second.go();
    check!(read.arrived(), "A never reads group 0");
    da.touches(false);
    let at = "127.0.0.1:4002";
    let b = Taker::start(r, &FaultDisk::new(who(42), &world), at)?;
    check!(within(20_000, || b.thread.is_finished()), "B never takes the table above a hung start");
    let b = b.done()?;
    da.touches(true);
    read.go();
    let waits = within(5_000, || a.waits_for().as_deref() == Some(at) || a.thread.is_finished());
    if a.thread.is_finished() {
        return Err(format!("A does not wait for B: {:?}", a.done().map(|_| "it holds the table")));
    }
    check!(waits && b(), "A waits for {:?}, or B lost the table", a.waits_for());
    da.kill();
    Ok(())
}

/// A take waits for a live holder, and the table's folder is deleted: the
/// holder has lost the table (DISK 2.6), and the take makes the folder
/// again and holds it.
fn a_folder_deleted_under_a_waiting_take_is_made_again() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let a = Taker::start(r, &FaultDisk::new(who(41), &world), "127.0.0.1:4001")?;
    check!(within(5_000, || a.thread.is_finished()), "A never takes the table");
    let a = a.done()?;
    // A's process lives, and so its record does.
    let b = Taker::start(r, &FaultDisk::new(who(42), &world), "127.0.0.1:4002")?;
    check!(within(5_000, || b.waits_for().is_some()), "B does not wait for A");
    rm_all(&r.join("data").join(TABLE)).map_err(|e| e.to_string())?;
    check!(within(5_000, || b.thread.is_finished()), "B still waits for {:?}", b.waits_for());
    check!(b.done()?() && !a(), "B holds nothing, or A still holds a table whose folder went");
    Ok(())
}

/// DISK 2.3 step 1: a hold is whole or not there. A is held up as it writes
/// its hold's line, and B takes the table meanwhile, held up in turn before
/// it makes a hold above A's, if it finds one: no take done by a live start
/// is ever taken from it.
fn a_hold_half_made_is_never_judged_free() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let (da, db) = (FaultDisk::new(who(41), &world), FaultDisk::new(who(42), &world));
    let line = da.pause(&[Op::WriteAllAt], "hold-1*");
    let a = Taker::start(r, &da, "127.0.0.1:4001")?;
    check!(line.arrived(), "A never writes its hold");
    let above = db.pause(&[Op::CreateNew, Op::HardLink], "hold-2*");
    let b = Taker::start(r, &db, "127.0.0.1:4002")?;
    let mut met = false;
    check!(
        within(8_000, || b.thread.is_finished()) || {
            met = above.try_arrived();
            met
        },
        "B neither takes the table nor makes a hold"
    );
    line.go();
    let first = if met { a.done()? } else { b.done()? };
    above.go();
    thread::sleep(Duration::from_millis(500));
    check!(first(), "a hold is made above a live start's: group 0's holds are {:?}", holds(r, TABLE, 0));
    Ok(())
}

/// DISK 2.2: starts at the same moment on an empty root all open it, with
/// one id; of two projects one gets the root, and the others are refused
/// `config`.
fn starts_at_one_moment_on_an_empty_root_all_open_it() -> Result<(), String> {
    for round in 0..150 {
        let root = Scratch::new();
        let go = Barrier::new(3);
        let two = round % 3 == 2;
        let got: Vec<(&str, Result<[u8; 16], Error>)> = thread::scope(|s| {
            let one = |k: u16| {
                let project = if two && k == 2 { "books" } else { "shop" };
                let opts = dir::Opts { project: project.into(), address: format!("127.0.0.1:400{k}"), dials: DIALS };
                go.wait();
                (project, dir::open(Arc::new(RealDisk), root.path(), &opts, Box::new(|_| {})).map(|l| l.member()))
            };
            let starts = [0, 1, 2].map(|k| s.spawn(move || one(k)));
            starts.into_iter().map(|t| t.join().expect("a start")).collect()
        });
        let opened: BTreeSet<_> = got.iter().filter_map(|(p, g)| Some((*p, *g.as_ref().ok()?))).collect();
        check!(opened.len() == 1, "round {round}: opened as {opened:?}: {got:?}");
        let other = |(p, g): &(&str, Result<_, Error>)| match g {
            Ok(_) => false,
            Err(Error::Refused(r) | Error::Group(_, r)) => r.name != "config" || opened.iter().any(|(o, _)| o == p),
            Err(Error::Disk(_)) => true,
        };
        check!(!got.iter().any(other), "round {round}: a start failed: {got:?}");
    }
    Ok(())
}

/// `journal.12`, DISK 2.3 step 3: a mark says that a flush of its own start
/// failed. A take that finds one refuses that table alone, and marks
/// nothing: the opener's other table goes on, and is read by the next start.
fn a_condemned_start_s_mark_refuses_its_tables_alone() -> Result<(), String> {
    let world = World::new();
    let (root, _) = a_dead_holder(&world, 41, 10)?;
    let r = root.path();
    let mark = format!("{}-condemned", hold_word(r, TABLE, 0, 1)?);
    let log = r.join("data").join("#log");
    fs::write(log.join(&mark), b"").map_err(|e| e.to_string())?;
    let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
    let nb = open(&b.s, OTHER);
    check!(turn(&[&b], 10_000, || b.holds(nb)), "the other table is never held");
    let w = Writer::new(&b.host, OTHER, 0xb2, 0);
    check!(turn(&[&b], 10_000, || w.count() >= 10), "the other table answers {} of 10 writes", w.count());
    let _ = open(&b.s, TABLE);
    let said = turn(&[&b], 10_000, || b.s.why(TABLE).is_some());
    check!(said, "a table whose holder is condemned is taken");
    broken(&b, "dir-condemned")?;
    let before = w.count();
    check!(turn(&[&b], 10_000, || w.count() >= before + 10), "the other table answers no more writes");
    let answered = w.end();
    b.die(&world);
    let marks: Vec<String> = fs::read_dir(&log)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with("-condemned"))
        .collect();
    check!(marks == [mark], "the marks are {marks:?}");
    let c = start(r, &FaultDisk::new(who(43), &world), 43)?;
    let nc = open(&c.s, OTHER);
    check!(turn(&[&c], 10_000, || c.holds(nc)), "the other table is never held again: {:?}", c.stopped());
    kept(r, OTHER, &[(0xb2, answered)])
}
