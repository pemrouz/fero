//! Sweeps over a root (spec/DISK.md 5): a server's life stopped at its disk
//! calls, each file harmed, `data/` deleted or copied in an order drawn. Each
//! run has a root of its own. The next start judges it: it holds the table
//! with every answered write, or says why it does not. Rows of
//! `tests/holds.rs`, made of the servers and writes of `hrows.rs`.

use super::super::fault::Tear;
use super::super::{Draws, BOOT};
use super::*;

pub const SWEEP_ROWS: &[(&str, Row)] = &[
    (
        "a_server_stopped_at_any_call_of_its_life_loses_no_answered_write",
        a_server_stopped_at_any_call_of_its_life_loses_no_answered_write,
    ),
    (
        "a_beaten_holder_stopped_at_any_call_of_its_next_take_loses_no_answered_write",
        a_beaten_holder_stopped_at_any_call_of_its_next_take_loses_no_answered_write,
    ),
    (
        "of_two_takers_one_stopped_at_any_call_leaves_the_table_to_the_other",
        of_two_takers_one_stopped_at_any_call_leaves_the_table_to_the_other,
    ),
    ("a_harmed_file_costs_no_answered_write_unsaid", a_harmed_file_costs_no_answered_write_unsaid),
    ("a_delete_in_any_order_leaves_no_answer_after_it", a_delete_in_any_order_leaves_no_answer_after_it),
    (
        "a_copy_made_under_a_live_server_is_whole_or_says_why_not",
        a_copy_made_under_a_live_server_is_whole_or_says_why_not,
    ),
];

/// The writes answered, by their stream.
type Answered = Vec<(u64, Vec<u64>)>;

/// A server that holds `TABLE`, and a load of `stream` it answered `n`
/// writes of.
fn holder(r: &Path, d: &Arc<FaultDisk>, pid: u32, (stream, n): (u64, usize)) -> Result<(Up, Writer), String> {
    let up = small(r, d, pid)?;
    let k = open(&up.s, TABLE);
    check!(
        turn(&[&up], 10_000, || up.holds(k)),
        "server {pid} never holds the table: {:?} {:?}",
        up.stopped(),
        up.s.why(TABLE)
    );
    let w = Writer::new(&up.host, TABLE, stream, 0);
    check!(turn(&[&up], 10_000, || w.count() >= n), "server {pid} answers {} of {n} writes", w.count());
    Ok((up, w))
}

/// A root that one server after another held, each stopped clean where
/// `clean` says so, else killed.
fn lived(clean: &[bool]) -> Result<(Scratch, Answered), String> {
    let (root, world) = (Scratch::new(), World::new());
    let mut answered = Vec::new();
    for (pid, &clean) in (21..).zip(clean) {
        let (up, w) = holder(root.path(), &FaultDisk::new(who(pid), &world), pid, (pid.into(), 10))?;
        answered.push((pid.into(), w.end()));
        if clean {
            check!(up.stop(), "the stop of server {pid} is not clean");
            world.kill(pid);
        } else {
            up.die(&world);
        }
    }
    Ok((root, answered))
}

/// A life on a disk that may go down in it: a server opens the table, answers
/// three writes and stops clean. What it was answered. A kernel thread that
/// goes in its caller's hands panics it: no answer then.
fn life(r: &Path, d: &Arc<FaultDisk>, pid: u32, world: &World) -> Vec<u64> {
    let one = || {
        let up = small(r, d, pid).ok()?;
        let n = open(&up.s, TABLE);
        let _ = turn(&[&up], 10_000, || d.down() || up.holds(n));
        let w = Writer::new(&up.host, TABLE, pid.into(), 0);
        let _ = turn(&[&up], 10_000, || d.down() || w.count() >= 3);
        // An answer sent before the stop comes in.
        let _ = turn(&[&up], 30, || false);
        let answered = w.end();
        if d.down() {
            up.die(world);
        } else {
            let _ = up.stop();
        }
        Some(answered)
    };
    let answered = catch_unwind(AssertUnwindSafe(one)).ok().flatten().unwrap_or_default();
    world.kill(pid);
    answered
}

/// The next start on `d`, in the next boot, holds the table with every
/// answered write.
pub(super) fn held_by_the_next(r: &Path, d: &Arc<FaultDisk>, answered: &[(u64, Vec<u64>)]) -> Result<(), String> {
    let (up, w) = holder(r, &FaultDisk::after(d, Who { boot: "boot-b".into(), ..who(49) }), 49, (49, 1))?;
    let _ = w.end();
    check!(up.stop(), "the last stop is not clean");
    kept(r, TABLE, answered)
}

/// How a server is stopped at a call: killed, or by a power cut. A cut that
/// leaves whole rows after a hole is not drawn: it taints the copy, as SHELL
/// 2.5 says.
#[derive(Clone, Copy, Debug)]
enum Stop {
    Kill,
    Cut(Keep, Tear),
}

const STOPS: [Stop; 3] = [Stop::Kill, Stop::Cut(Keep::Nothing, Tear::Lost), Stop::Cut(Keep::Removals, Tear::Prefix)];

/// Stops `d` at its call `k`.
fn stop_at(d: &FaultDisk, k: u64, how: Stop) {
    match how {
        Stop::Kill => d.crash_at_call(k),
        Stop::Cut(keep, tear) => {
            d.tear(tear);
            d.cut_at_call(k, keep);
        }
    }
}

/// Each `step`th of `calls` with each way to stop there.
fn stops(calls: u64, step: usize) -> Vec<(u64, Stop)> {
    (0..calls).step_by(step).flat_map(|k| STOPS.map(|how| (k, how))).collect()
}

/// A server's whole life, its clean stop among it, stopped at a call: after
/// one holder that was killed, and after three. The start after it answers,
/// is cut from power, and one more start holds it all.
fn a_server_stopped_at_any_call_of_its_life_loses_no_answered_write() -> Result<(), String> {
    for before in [&[false][..], &[false, true, false]] {
        let (root, first) = lived(before)?;
        let (probe, world) = (copied(root.path())?, World::new());
        let d = FaultDisk::new(who(43), &world);
        check!(life(probe.path(), &d, 43, &world).len() >= 3, "a whole life answers too little");
        each(&stops(d.calls(), 29), |&(k, how)| {
            let (root, world, mut answered) = (copied(root.path())?, World::new(), first.clone());
            let r = root.path();
            let d = FaultDisk::new(who(43), &world);
            d.track();
            stop_at(&d, k, how);
            answered.push((43, life(r, &d, 43, &world)));
            let boot = if matches!(how, Stop::Kill) { BOOT } else { "boot-a2" };
            let next = FaultDisk::after(&d, Who { boot: boot.into(), ..who(44) });
            let (up, w) = holder(r, &next, 44, (44, 3))?;
            answered.push((44, w.end()));
            next.power_cut_now(Keep::Removals);
            up.die(&world);
            held_by_the_next(r, &next, &answered)
        })?;
    }
    Ok(())
}

/// DISK 2.6: a holder beaten by a hold above its own, of a start that is
/// gone, takes the table again, and is stopped at a call of that.
fn a_beaten_holder_stopped_at_any_call_of_its_next_take_loses_no_answered_write() -> Result<(), String> {
    each(&stops(330, 47), |&(k, how)| {
        let (root, world) = (Scratch::new(), World::new());
        let r = root.path();
        let d = FaultDisk::new(who(41), &world);
        d.track();
        let (up, w) = holder(r, &d, 41, (FIRST, 5))?;
        stop_at(&d, d.calls() + k, how);
        let above = plant_hold(r, TABLE, 0, 2, NOBODY);
        let again = turn(&[&up], 5_000, || d.down() || (top(r, TABLE, 0) == Some(3) && leads(&up.s)));
        above?;
        let answered = w.end();
        up.die(&world);
        check!(again, "the beaten holder never takes the table again");
        held_by_the_next(r, &d, &[(FIRST, answered)])
    })
}

/// Two servers open the table of a dead holder at once, and one is stopped
/// at a call: the other holds the table, and answers.
fn of_two_takers_one_stopped_at_any_call_leaves_the_table_to_the_other() -> Result<(), String> {
    let (root, first) = lived(&[false])?;
    let jobs: Vec<u64> = (0..240).step_by(9).collect();
    each(&jobs, |&k| {
        let (root, world, mut answered) = (copied(root.path())?, World::new(), first.clone());
        let r = root.path();
        let d = FaultDisk::new(who(43), &world);
        let other = FaultDisk::after(&d, who(44));
        d.crash_at_call(k);
        thread::scope(|s| {
            let one = s.spawn(|| life(r, &d, 43, &world));
            let (up, w) = holder(r, &other, 44, (44, 3))?;
            answered.push((44, w.end()));
            up.die(&world);
            answered.push((43, one.join().map_err(|_| "the first taker panicked")?));
            Ok::<_, String>(())
        })?;
        held_by_the_next(r, &other, &answered)
    })
}

/// What is done to a file: it is deleted, cut to so many of its eight parts,
/// zeroed, or a byte is changed at the end of so many of them. A log file's
/// parts are those of its rows, which end long before its room does.
#[derive(Clone, Copy, Debug)]
enum Harm {
    Gone,
    Cut(usize),
    Zero,
    Byte(usize),
}

const HARMS: [Harm; 8] =
    [Harm::Gone, Harm::Cut(0), Harm::Cut(4), Harm::Zero, Harm::Byte(0), Harm::Byte(2), Harm::Byte(5), Harm::Byte(8)];

/// Each file under `data/` of a root whose last holder let go, harmed: the
/// next server holds the table with every answered write, or says why not,
/// and goes on. Only the root's own files keep it from a start.
fn a_harmed_file_costs_no_answered_write_unsaid() -> Result<(), String> {
    let (root, answered) = lived(&[false, false, true])?;
    let mut files = Vec::new();
    walk_down(&root.path().join("data"), false, &mut files);
    let jobs: Vec<(String, Harm)> =
        files.iter().filter(|f| f.is_file()).flat_map(|f| HARMS.map(|h| (rel(root.path(), f), h))).collect();
    each(&jobs, |(file, harm)| {
        let root = copied(root.path())?;
        let r = root.path();
        let path = r.join(file);
        let mut bytes = fs::read(&path).map_err(|e| e.to_string())?;
        let end = bytes.iter().rposition(|b| *b != 0).map_or(0, |k| k + 1);
        match *harm {
            Harm::Gone => fs::remove_file(&path),
            Harm::Cut(k) => fs::write(&path, &bytes[..end * k / 8]),
            Harm::Zero => fs::write(&path, vec![0; bytes.len()]),
            Harm::Byte(_) if end == 0 => return Ok(()),
            Harm::Byte(k) => {
                bytes[(end * k / 8).min(end - 1)] ^= 0x55;
                fs::write(&path, bytes)
            }
        }
        .map_err(|e| e.to_string())?;
        let up = match small(r, &FaultDisk::new(who(44), &World::new()), 44) {
            Ok(up) => up,
            Err(said) => {
                check!(file == "data/#id" && said.contains(file), "the start is refused: {said}");
                return Ok(());
            }
        };
        let n = open(&up.s, TABLE);
        let why = || up.s.why(TABLE).filter(|w| w.starts_with("broken"));
        check!(
            turn(&[&up], 10_000, || up.holds(n) || why().is_some()),
            "the table is not held, and nothing is said: {:?}",
            up.stopped()
        );
        let held = up.holds(n);
        check!(up.stop(), "the server does not go on");
        if held {
            kept(r, TABLE, &answered)
        } else {
            Ok(())
        }
    })
}

/// Everything under `dir`, each folder after what it holds, in an order
/// drawn.
fn any_order(dir: &Path, draws: &mut Draws, out: &mut Vec<PathBuf>) {
    let mut left: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    while !left.is_empty() {
        let p = left.swap_remove(draws.index(left.len()));
        if p.is_dir() {
            any_order(&p, draws, out);
        }
        out.push(p);
    }
}

/// DISK 2.6: `data/`, or one table's folder in it, is deleted in an order
/// drawn under two live servers. With `data/` gone, neither answers a write
/// sent after. With the table's folder gone, that table alone is broken. The
/// delete of the folder stopped midway, and the servers killed, the next
/// start holds each table whole, or says why not.
fn a_delete_in_any_order_leaves_no_answer_after_it() -> Result<(), String> {
    each(&(0..24).collect::<Vec<u64>>(), |&seed| {
        let mut draws = Draws::of(seed);
        let (root, world) = (Scratch::new(), World::new());
        let r = root.path();
        let (a, wa) = holder(r, &FaultDisk::new(who(41), &world), 41, (FIRST, 5))?;
        let b = small(r, &FaultDisk::new(who(42), &world), 42)?;
        let nb = open(&b.s, OTHER);
        check!(turn(&[&a, &b], 10_000, || b.s.is_open(nb)), "the second server never holds its table");
        if draws.below(2) == 0 {
            open(&b.s, TABLE);
        }
        let wb = Writer::new(&b.host, OTHER, 0xb1, 0);
        check!(turn(&[&a, &b], 10_000, || wb.count() >= 5), "the second server answers {}", wb.count());
        let (whole, midway) = (seed % 3 == 0, seed % 3 == 1);
        let target = r.join("data").join(if whole { "" } else { TABLE });
        let mut files = Vec::new();
        any_order(&target, &mut draws, &mut files);
        if midway {
            files.truncate(1 + draws.index(files.len() - 1));
        }
        let slow = 1 + draws.below(30);
        for f in &files {
            let _ = if f.is_dir() { fs::remove_dir(f) } else { fs::remove_file(f) };
            let _ = turn(&[&a, &b], draws.below(slow), || false);
        }
        let answers = |of: &[(u64, Vec<u64>)], table: &str, up: &Up| {
            let n = open(&up.s, table);
            let why = || up.s.why(table).filter(|w| w.starts_with("broken"));
            check!(turn(&[up], 10_000, || up.s.is_open(n) || why().is_some()), "{table}: nothing is said");
            if why().is_none() {
                kept(r, table, of)
            } else {
                Ok(())
            }
        };
        if midway {
            let (orders, stock) = (vec![(FIRST, wa.end())], vec![(0xb1, wb.end())]);
            a.die(&world);
            b.die(&world);
            let c = small(r, &FaultDisk::new(who(44), &world), 44)?;
            answers(&orders, TABLE, &c)?;
            return answers(&stock, OTHER, &c);
        }
        let _ = rm_all(&target);
        let _ = turn(&[&a, &b], 1_000, || false);
        let (late, on) = (Writer::new(&a.host, TABLE, 0x9a, 0), Writer::new(&b.host, OTHER, 0x9b, 0));
        let _ = turn(&[&a, &b], 5_000, || !whole && on.count() > 0);
        let _ = turn(&[&a, &b], 300, || false);
        let stopped = (a.stopped(), b.stopped());
        check!(late.end().is_empty(), "a write sent after the delete is answered");
        if whole {
            check!(on.end().is_empty(), "a write of the other table sent after the delete is answered");
            check!(!stopped.0.is_empty() && !stopped.1.is_empty(), "a server runs on with no data/: {stopped:?}");
            return Ok(());
        }
        check!(!on.end().is_empty(), "the other table answers no more: {stopped:?}");
        check!(a.s.why(TABLE).is_some_and(|w| w.starts_with("broken")), "it says {:?}", a.s.why(TABLE));
        check!(!target.exists(), "the folder is made again");
        check!(a.stop() && b.stop(), "a stop is not clean");
        Ok(())
    })
}

/// DISK 2.11: a root copied file by file, in an order drawn, under a server
/// that answers writes, and in half the runs dies and is followed midway. The
/// copy holds what was answered before it began, or says why it does not open.
fn a_copy_made_under_a_live_server_is_whole_or_says_why_not() -> Result<(), String> {
    each(&(0..40).collect::<Vec<u64>>(), |&seed| {
        let mut draws = Draws::of(seed);
        let (root, copy, world) = (Scratch::new(), Scratch::new(), World::new());
        let (r, to) = (root.path(), copy.path());
        let (mut up, mut w) = holder(r, &FaultDisk::new(who(41), &world), 41, (FIRST, 5))?;
        let before = w.count();
        let mut files = Vec::new();
        any_order(r, &mut draws, &mut files);
        files.retain(|f| f.is_file());
        let change = if seed % 2 == 0 { draws.index(files.len()) } else { files.len() };
        let mut answered = Vec::new();
        for (k, f) in files.iter().enumerate() {
            if k == change {
                answered = w.end();
                up.die(&world);
                (up, w) = holder(r, &FaultDisk::new(who(42), &world), 42, (0xb1, 5))?;
            }
            let t = to.join(rel(r, f));
            fs::create_dir_all(t.parent().unwrap_or(to)).map_err(|e| e.to_string())?;
            // A file that went since is not in the copy.
            let _ = fs::copy(f, &t);
            let _ = turn(&[&up], draws.below(20), || false);
        }
        let last = w.end();
        up.die(&world);
        if change == files.len() {
            answered = last;
        }
        answered.truncate(before);
        let c = small(to, &FaultDisk::new(who(44), &world), 44).map_err(|e| format!("the copy: {e}"))?;
        let n = open(&c.s, TABLE);
        let why = || c.s.why(TABLE).filter(|w| w.starts_with("broken"));
        check!(turn(&[&c], 10_000, || c.holds(n) || why().is_some()), "the copy is not held, and nothing is said");
        if why().is_none() {
            kept(to, TABLE, &[(FIRST, answered)])
        } else {
            Ok(())
        }
    })
}
