//! What a server start that died leaves behind, and the next one meets
//! (spec/DISK.md 2.2, 2.3): names no flush covers, a log damaged or gone.
//! Rows of `tests/holds.rs`, made of the servers and writes of `hrows.rs`.

use super::*;

pub const LEFT_ROWS: &[(&str, Row)] = &[(
    "a_first_start_killed_at_each_call_then_a_power_cut_loses_no_answered_write",
    a_first_start_killed_at_each_call_then_a_power_cut_loses_no_answered_write,
)];

/// Segments of 1 MiB, since a cut that is followed reads each file whole.
const SMALL: journal::Dials =
    journal::Dials { segment: 1 << 20, margin: 128 << 10, cap: 64 << 10, row: 128 << 10, piece: 1 << 20 };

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
    // A few at a time: each is three servers' lives.
    thread::scope(|s| {
        let runs: Vec<_> = (0..4u8)
            .map(|t| s.spawn(move || (u64::from(t)..calls).step_by(4).try_for_each(first_start_killed_at)))
            .collect();
        runs.into_iter().try_for_each(|r| r.join().map_err(|_| "a run panicked".to_string())?)
    })
}

/// A server with small segments.
fn small(root: &Path, disk: &Arc<FaultDisk>, pid: u32) -> Result<Up, String> {
    start_on(root, disk, pid, (SMALL, Threads::One), thread::current())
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
