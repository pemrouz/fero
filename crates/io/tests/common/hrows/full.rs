//! A disk with no room (spec/DISK.md 2.3): what a take, a founding and a
//! start say of it, and how they go on once there is room. Rows of
//! `tests/holds.rs`, made of the servers and writes of `hrows.rs`.

use super::*;

pub const FULL_ROWS: &[(&str, Row)] = &[
    ("a_table_opened_on_a_full_disk_waits_for_room_alone", a_table_opened_on_a_full_disk_waits_for_room_alone),
    ("a_start_on_a_full_disk_is_refused_by_that_name", a_start_on_a_full_disk_is_refused_by_that_name),
];

/// The bytes a first open or a start writes before its log, more than
/// enough, and how far apart the disks of a row fill up.
const MOST: u64 = 1_200;
const STEP: usize = 60;

/// A first open of `stock` makes its holds, its `start` files, the store's
/// object and its note. The disk fills up at one of them: that open waits
/// and says so, `orders` and the server go on, and once there is room the
/// open ends and no side file is left.
fn a_table_opened_on_a_full_disk_waits_for_room_alone() -> Result<(), String> {
    let (root, world) = (Scratch::new(), World::new());
    let d = FaultDisk::new(who(41), &world);
    let a = start(root.path(), &d, 41)?;
    let na = open(&a.s, TABLE);
    check!(turn(&[&a], 10_000, || a.holds(na)), "orders is never held");
    let mut waited = 0;
    for room in (0..MOST).step_by(STEP) {
        let name = format!("{OTHER}{room}");
        d.room(room);
        let n = open(&a.s, &name);
        let said = || a.s.why(&name).filter(|w| w.starts_with("full\ndisk-full\n"));
        check!(
            turn(&[&a], 5_000, || a.s.is_open(n) || said().is_some()),
            "with room for {room} bytes {name} is not open and says {:?}; the server: {:?}",
            a.s.why(&name),
            a.stopped()
        );
        waited += usize::from(said().is_some());
        d.room(u64::MAX);
        check!(turn(&[&a], 5_000, || a.s.is_open(n)), "{name} is not open once there is room: {:?}", a.s.why(&name));
        check!(said().is_none(), "{name} is open and says {:?}", said());
    }
    check!(waited >= 5, "the disk was full at {waited} opens only");
    let w = Writer::new(&a.host, TABLE, FIRST, 0);
    check!(turn(&[&a], 5_000, || w.count() >= 3), "orders answers {} of 3 writes", w.count());
    let answered = w.end();
    check!(a.stopped().is_empty(), "the server stopped: {:?}", a.stopped());
    check!(a.stop(), "the stop is not clean");
    let left = side_files(root.path());
    check!(left.is_empty(), "side files are left: {left:?}");
    kept(root.path(), TABLE, &[(FIRST, answered)])
}

/// The side files left under `root`: a file made whole goes by a name
/// `*.new`.
pub(super) fn side_files(root: &Path) -> Vec<String> {
    let mut all = Vec::new();
    walk_down(root, false, &mut all);
    all.iter().map(|p| rel(root, p)).filter(|p| p.ends_with(".new")).collect()
}

/// Wherever the disk fills up in a start, the start is refused
/// `disk-full`, or it is up; the next one starts once there is room.
fn a_start_on_a_full_disk_is_refused_by_that_name() -> Result<(), String> {
    let mut refused = 0;
    for room in (0..MOST).step_by(STEP) {
        let (root, world) = (Scratch::new(), World::new());
        let d = FaultDisk::new(who(41), &world);
        d.room(room);
        match start(root.path(), &d, 41) {
            Ok(a) => a.die(&world),
            Err(e) => {
                check!(e.contains("disk-full (71): "), "with room for {room} bytes: {e}");
                let left = side_files(root.path());
                check!(left.is_empty(), "with room for {room} bytes side files are left: {left:?}");
                refused += 1;
            }
        }
        let b = start(root.path(), &FaultDisk::new(who(42), &world), 42)?;
        let nb = open(&b.s, TABLE);
        check!(turn(&[&b], 10_000, || b.holds(nb)), "with room again, the table is never held");
    }
    check!(refused >= 3, "the disk was full at {refused} starts only");
    Ok(())
}
