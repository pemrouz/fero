//! What a server start that died leaves behind, and the next one meets
//! (spec/DISK.md 2.2, 2.3): names no flush covers, a log damaged or gone.
//! Rows of `tests/holds.rs`, made of the servers and writes of `hrows.rs`.

use std::time::SystemTime;

use super::full::side_files;
use super::*;

pub const LEFT_ROWS: &[(&str, Row)] = &[
    (
        "a_first_start_killed_at_each_call_then_a_power_cut_loses_no_answered_write",
        a_first_start_killed_at_each_call_then_a_power_cut_loses_no_answered_write,
    ),
    (
        "a_dead_holder_s_log_gone_or_damaged_is_never_read_as_empty",
        a_dead_holder_s_log_gone_or_damaged_is_never_read_as_empty,
    ),
    ("a_start_file_waits_for_the_first_log_file_s_name", a_start_file_waits_for_the_first_log_file_s_name),
    ("a_side_file_a_crash_left_goes_at_a_later_start", a_side_file_a_crash_left_goes_at_a_later_start),
    ("a_broken_table_slows_no_other_and_no_clean_stop", a_broken_table_slows_no_other_and_no_clean_stop),
];

/// DISK 2.3: a first start is killed between the side file and the name of
/// `project`, the root's id, its record and a table's note. A start a lease
/// later deletes what it left; it keeps a side file made now, whose maker
/// may have no record yet, and the note of a table named as one is.
fn a_side_file_a_crash_left_goes_at_a_later_start() -> Result<(), String> {
    for at in ["project", "#id", "#log/*", "#held/*"] {
        let (root, world) = (Scratch::new(), World::new());
        let r = root.path();
        let d = FaultDisk::new(who(41), &world);
        d.crash_at(Op::HardLink, at);
        match start(r, &d, 41) {
            Ok(a) => {
                let _ = open(&a.s, TABLE);
                check!(turn(&[&a], 5_000, || d.down()), "{at} is never made");
                a.die(&world);
            }
            Err(_) => world.kill(41),
        }
        check!(side_files(r).len() == 1, "killed at {at}, it leaves {:?}", side_files(r));
        thread::sleep(Duration::from_nanos(DIALS.lease_ns + DIALS.touch_ns));
        let (held, log) = (r.join("data").join("#held"), r.join("data").join("#log"));
        let (note, new) = (held.join(format!("{TABLE}-{NOBODY}.new")), log.join(format!("{NOBODY}.new")));
        // Only a root with an id has either.
        let there = r.join("data").join("#id").exists();
        for (path, age) in [(&note, 60), (&new, 0)].into_iter().filter(|_| there) {
            let write = || {
                fs::create_dir_all(path.parent().unwrap_or(r))?;
                let f = fs::File::create(path)?;
                // Ahead of the clock, it stays new however slow the row is.
                f.set_modified(SystemTime::now() + Duration::from_secs(60) - Duration::from_secs(2 * age))
            };
            write().map_err(|e| e.to_string())?;
        }
        let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
        let nb = open(&b.s, TABLE);
        check!(turn(&[&b], 5_000, || b.holds(nb)), "killed at {at}, the next start never holds the table");
        check!(b.stop(), "the stop is not clean");
        let mut left = side_files(r);
        left.sort();
        let kept = if there { vec![rel(r, &note), rel(r, &new)] } else { Vec::new() };
        check!(left == kept, "killed at {at}, a later start leaves {left:?}, not {kept:?}");
    }
    Ok(())
}

/// The first start of an empty root is killed at each of its calls, its
/// take's among them. The next server takes the table and answers writes,
/// then the power goes: each folder and name it found there stands, and so
/// does every answered write.
fn a_first_start_killed_at_each_call_then_a_power_cut_loses_no_answered_write() -> Result<(), String> {
    let (probe, world) = (Scratch::new(), World::new());
    let d = FaultDisk::new(who(41), &world);
    let a = small(probe.path(), &d, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "a first start never holds the table");
    let calls = d.calls();
    a.die(&world);
    each(&(0..calls).collect::<Vec<_>>(), |&k| first_start_killed_at(k))
}

fn first_start_killed_at(k: u64) -> Result<(), String> {
    let at = |e: String| format!("the first start killed at call {k}: {e}");
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let da = FaultDisk::new(who(41), &world);
    da.track();
    da.crash_at_call(k);
    match small(r, &da, 41) {
        Ok(a) => {
            let n = open(&a.s, TABLE);
            let _ = turn(&[&a], 2_000, || da.down() || a.holds(n));
            a.die(&world);
        }
        Err(_) => world.kill(41),
    }
    let db = FaultDisk::after(&da, who(42));
    let b = small(r, &db, 42).map_err(at)?;
    let nb = open(&b.s, TABLE);
    check!(turn(&[&b], 5_000, || b.holds(nb)), "{}", at("the next never holds the table".into()));
    let w = Writer::new(&b.host, TABLE, FIRST, 0);
    check!(turn(&[&b], 5_000, || w.count() >= 3), "{}", at("the next answers no write".into()));
    let answered = w.end();
    db.power_cut_now(Keep::Nothing);
    b.die(&world);
    let c = small(r, &FaultDisk::after(&db, Who { boot: "boot-b".into(), ..who(43) }), 43).map_err(at)?;
    let nc = open(&c.s, TABLE);
    check!(turn(&[&c], 5_000, || c.holds(nc)), "{}", at("none holds the table after the cut".into()));
    check!(c.stop(), "{}", at("the last stop is not clean".into()));
    kept(r, TABLE, &[(FIRST, answered)]).map_err(at)
}

/// What happens to a dead holder's log: its files are deleted, or a byte
/// of the first one is changed.
#[derive(Clone, Copy, Debug)]
enum Hurt {
    Gone,
    Byte(usize),
}

/// DISK 2.3: a log whose files are gone, or whose first file's head or
/// first row does not read with whole rows after it, is no empty log: the
/// next server does not lead the table without what its holder answered,
/// and says why. The holder hurt is the table's only one so far, or the
/// second.
fn a_dead_holder_s_log_gone_or_damaged_is_never_read_as_empty() -> Result<(), String> {
    // A byte of the file's header, of its first chain number, and of the
    // first row's body.
    for hurt in [Hurt::Gone, Hurt::Byte(10), Hurt::Byte(37), Hurt::Byte(87)] {
        for lives in 1..=2 {
            hurt_log(hurt, lives).map_err(|e| format!("{hurt:?}, holder {lives}: {e}"))?;
        }
    }
    Ok(())
}

fn hurt_log(hurt: Hurt, lives: u64) -> Result<(), String> {
    let world = World::new();
    let (root, first) = a_dead_holder(&world, 41, 30)?;
    let r = root.path();
    let mut answered = vec![(FIRST, first)];
    if lives == 2 {
        let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
        let nb = open(&b.s, TABLE);
        check!(turn(&[&b], 10_000, || b.holds(nb)), "the second holder never holds the table");
        let w = Writer::new(&b.host, TABLE, 0xb2, 0);
        check!(turn(&[&b], 10_000, || w.count() >= 30), "the second holder answers {} of 30 writes", w.count());
        answered.push((0xb2, w.end()));
        b.die(&world);
    }
    let log = segments(r, &hold_word(r, TABLE, 0, lives)?);
    match hurt {
        Hurt::Gone => log.iter().try_for_each(fs::remove_file),
        Hurt::Byte(at) => fs::read(&log[0]).and_then(|mut bytes| {
            bytes[at] ^= 0xff;
            fs::write(&log[0], bytes)
        }),
    }
    .map_err(|e| e.to_string())?;
    let c = start(r, &FaultDisk::new(who(43), &world), 43)?;
    let nc = open(&c.s, TABLE);
    let said = || c.s.why(TABLE).is_some() || !c.stopped().is_empty();
    check!(turn(&[&c], 10_000, || c.holds(nc) || said()), "the open never ends and says nothing");
    check!(!c.holds(nc), "the table is led, and nothing is said: {:?}", kept(r, TABLE, &answered));
    check!(c.stopped().is_empty(), "the server stopped: {:?}", c.stopped());
    Ok(())
}

/// DISK 2.3 step 4: no `start` names a server start whose first log file
/// has no name yet, so a range with no file is a missing file.
fn a_start_file_waits_for_the_first_log_file_s_name() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let r = root.path();
    let d = FaultDisk::new(who(41), &world);
    let named = d.pause(&[Op::Rename], "*-spare-1");
    let a = start(r, &d, 41)?;
    let na = open(&a.s, TABLE);
    check!(named.arrived(), "no log file is named");
    check!(turn(&[&a], 2_000, || top(r, TABLE, 1) == Some(1)), "the take never makes its holds");
    let start_there = || {
        let word = hold_word(r, TABLE, 0, 1).unwrap_or_default();
        group(r, TABLE, 0).join(format!("start-1-{word}")).exists()
    };
    check!(!turn(&[&a], 300, start_there), "a start file names a server start with no log file");
    named.go();
    check!(turn(&[&a], 5_000, || a.holds(na)), "the table is never held once the file is named");
    check!(start_there(), "the table is held with no start file");
    Ok(())
}

/// DISK 2.3: a table whose `start` does not read is broken. Asked for again
/// and again, it slows no other table's writes, and the stop is clean.
fn a_broken_table_slows_no_other_and_no_clean_stop() -> Result<(), String> {
    // Both at once, so what else the box does slows both.
    let mut ups = Vec::new();
    for broken in [false, true] {
        let world = World::new();
        let (root, _) = a_dead_holder(&world, 41, 1)?;
        let r = root.path();
        if broken {
            let start = group(r, TABLE, 0).join(format!("start-1-{}", hold_word(r, TABLE, 0, 1)?));
            fs::write(start, "no start").map_err(|e| e.to_string())?;
        }
        let b = start(r, &FaultDisk::new(who(42), &world), 42)?;
        let n = open(&b.s, OTHER);
        check!(turn(&[&b], 10_000, || b.s.is_open(n)), "the other table is never held");
        ups.push((root, b));
    }
    let both: Vec<&Up> = ups.iter().map(|u| &u.1).collect();
    let round = |by: u64| {
        let writers: Vec<Writer> = both.iter().map(|b| Writer::new(&b.host, OTHER, by, 0)).collect();
        for _ in 0..10 {
            for b in &both {
                open(&b.s, TABLE);
            }
            let _ = turn(&both, 100, || false);
        }
        writers.into_iter().map(|w| w.end().len()).collect::<Vec<_>>()
    };
    // Other work of the computer may slow one of the two for a round, and
    // no more than one: what a broken table costs, it costs in each.
    let rounds: Vec<_> = (0xb1..0xb4).map(round).collect();
    for (broken, (_root, b)) in [false, true].into_iter().zip(ups) {
        let why = b.s.why(TABLE);
        check!(why.as_ref().is_some_and(|w| w.starts_with("broken")) == broken, "the table says {why:?}");
        check!(b.stop(), "the stop is not clean");
    }
    check!(rounds.iter().any(|r| r[1] * 2 > r[0]), "in a second each: {rounds:?} writes, with none broken and one");
    Ok(())
}
