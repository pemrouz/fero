//! How a thread of many groups spreads its Raft ticks (spec/SHELL.md 2.15),
//! and the reading of a step's cost beside groups that do nothing.

use super::*;

/// How many Raft ticks each of the resources 1 to `n` had its copy take
/// in the tick at `ms`.
fn ticked(t: &mut T, n: u64, ms: u64) -> Vec<u64> {
    let all = |t: &T| -> Vec<u64> { (1..=n).map(|r| t.node.raft_ticks(r, home(r)).unwrap()).collect() };
    let before = all(t);
    t.tick(ms);
    all(t).iter().zip(&before).map(|(a, b)| a - b).collect()
}

/// The group of resource `r` the thread of [`crowd`] holds.
fn home(r: u64) -> u16 {
    u16::try_from(r % 2).unwrap()
}

/// A thread of `n` groups, each of a resource of its own, on the shell's
/// Raft tick.
fn crowd(n: u64) -> T {
    let mut t = T::with(1, kernel::Dials { tick_ms: 50, ..peers::DIALS });
    for r in 1..=n {
        t.open(r, home(r), &format!("r{r}"));
    }
    t
}

/// spec/SHELL.md 2.15: a thread of 100 groups gives at most 32 of them
/// their Raft tick in one of the shell's ticks, each one every 50 ms, and
/// a thread of 32 gives all of them in the same one; the places a close
/// leaves are taken by the next opens.
#[test]
fn a_thread_s_raft_ticks_go_in_turns() {
    let mut t = crowd(100);
    for round in 0..4 {
        let mut took = vec![0; 100];
        let mut steps = Vec::new();
        for k in 1..=10 {
            let d = ticked(&mut t, 100, 1 + 50 * round + 5 * k);
            steps.push(d.iter().filter(|&&n| n > 0).count());
            took.iter_mut().zip(d).for_each(|(a, b)| *a += b);
        }
        // The first turn falls at the 50 ms, the others in between.
        assert_eq!(steps, [32, 32, 4, 0, 0, 0, 0, 0, 0, 32], "round {round}: copies that took a Raft tick, by step");
        assert!(took.iter().all(|&n| n == 1), "round {round}: one each: {took:?}");
    }
    let mut few = crowd(32);
    let steps: Vec<u64> = (1..=10).map(|k| ticked(&mut few, 32, 1 + 5 * k).iter().sum()).collect();
    assert_eq!(steps, [0, 0, 0, 0, 0, 0, 0, 0, 0, 32], "few copies tick together, at the 50 ms");
    // Two of the first turn close, and the next to open take their places.
    for r in [3, 4] {
        t.form(&Hand::Close { resource: r });
    }
    for r in [101, 102, 103] {
        t.open(r, home(r), &format!("r{r}"));
    }
    let before: Vec<u64> = (101..=103).map(|r| t.node.raft_ticks(r, home(r)).unwrap()).collect();
    assert_eq!(before, [0, 0, 0]);
    let mut first = Vec::new();
    for k in 1..=10 {
        t.tick(201 + 5 * k);
        first.push((101..=103).map(|r| t.node.raft_ticks(r, home(r)).unwrap()).sum::<u64>());
    }
    assert_eq!(first, [0, 0, 1, 1, 1, 1, 1, 1, 1, 3], "two in the first turn, the third where there was room");
    // Copies of every turn close and open again: each still has one turn.
    let mut now: Vec<u64> = (1..=100).filter(|r| ![3, 4].contains(r)).chain(101..=103).collect();
    for (n, i) in (201..).zip([0, 40, 41, 70, 97, 98]) {
        t.form(&Hand::Close { resource: now[i] });
        let name = format!("r{}", now[i]);
        t.open(n, home(now[i]), &name);
        now[i] = n;
    }
    let group = |r: u64| [0, 1].into_iter().find(|&g| t.node.raft_ticks(r, g).is_some()).unwrap();
    let on: Vec<(u64, u16)> = now.iter().map(|&r| (r, group(r))).collect();
    let all = |t: &T| -> Vec<u64> { on.iter().map(|&(r, g)| t.node.raft_ticks(r, g).unwrap()).collect() };
    let before = all(&t);
    for k in 1..=10 {
        t.tick(251 + 5 * k);
    }
    let took: Vec<u64> = all(&t).iter().zip(&before).map(|(a, b)| a - b).collect();
    assert!(took.iter().all(|&n| n == 1), "one each: {took:?}");
}

/// S9's last part: past 320 copies the turns stay level.
#[test]
fn a_thread_of_many_groups_keeps_its_turns_level() {
    let mut t = crowd(405);
    let steps: Vec<usize> =
        (1..=10).map(|k| ticked(&mut t, 405, 1 + 5 * k).iter().filter(|&&n| n > 0).count()).collect();
    assert_eq!(steps, [41, 41, 41, 41, 40, 40, 40, 40, 40, 41]);
}

/// spec/SHELL.md 2.15: a tick that comes late gives each copy the Raft
/// ticks its turn came round for, at most ten, and the next ones fall on
/// time.
#[test]
fn a_late_tick_gives_each_copy_its_own_count() {
    let mut t = crowd(100);
    // At 121 ms, 120 after the first tick: the first turn passed at 50 and
    // 100, the second at 5, 55 and 105, the third and the fourth, at 10 and
    // 15, as often.
    let late = ticked(&mut t, 100, 121);
    assert!(late[..32].iter().all(|&n| n == 2) && late[32..].iter().all(|&n| n == 3), "{late:?}");
    let back = ticked(&mut t, 100, 60);
    assert!(back.iter().all(|&n| n == 0), "a time gone back gives none: {back:?}");
    let next: Vec<u64> = (1..=10).map(|k| ticked(&mut t, 100, 121 + 5 * k).iter().sum()).collect();
    assert_eq!(next, [0, 0, 0, 0, 0, 32, 32, 32, 4, 0], "and then each on time");
    // A second later: an election timeout's worth, and no more owed.
    let gone = ticked(&mut t, 100, 1_171);
    assert!(gone.iter().all(|&n| n == 10), "{gone:?}");
    let after: Vec<u64> = (1..=10).map(|k| ticked(&mut t, 100, 1_171 + 5 * k).iter().sum()).collect();
    assert_eq!(after, [32, 32, 4, 0, 0, 0, 0, 0, 0, 32]);
}

/// A step's cost beside quiet groups (spec/SHELL.md 2.15): one busy group
/// and `QUIET` others on one thread, each quiet one with `SUBS` live
/// subscriptions of a client; 200 writes to the busy one and then 200
/// ticks. It is not run in the suite: the page's reading counts the
/// instructions of `Node::step` under each of the two functions below, by
/// callgrind, for a few values of `QUIET`. That no group is missed is
/// checked at every step with the feature `tally` (`Node::none_missed`).
#[test]
#[ignore = "a reading, by callgrind (spec/SHELL.md 2.15)"]
fn a_step_s_cost_beside_quiet_groups() {
    let set = |name: &str| -> u64 { std::env::var(name).ok().and_then(|q| q.parse().ok()).unwrap_or(0) };
    let (quiet, subs) = (set("QUIET"), set("SUBS"));
    let mut t = T::new(1);
    t.open(1, 0, "busy");
    t.gain("busy", 0);
    for (k, group) in (0..quiet).zip([0u16, 1].into_iter().cycle()) {
        let name = format!("quiet{k}");
        t.open(2 + k, group, &name);
        t.follows(&name, group, 1);
    }
    t.client(LINK);
    t.gather();
    if subs > 0 {
        t.client(LINK + 1);
        let mut m = Vec::new();
        for (k, group) in (0..quiet).zip([0u16, 1].into_iter().cycle()) {
            for s in 0..subs {
                let (n, of) = (k * subs + s + 1, id(&format!("quiet{k}")));
                wire::flow::put_sub(&mut m, n, &of, wire::flow::WHOLE, wire::flow::STATE, group, &[], None).unwrap();
            }
        }
        t.send(LINK + 1, &m);
        let pictures = u64::try_from(t.verbs(LINK + 1).iter().filter(|&&v| v == SNAP).count()).unwrap();
        assert_eq!(pictures, quiet * subs, "each subscription has its picture");
    }
    cost_of_writes(&mut t);
    cost_of_ticks(&mut t);
}

#[inline(never)]
fn cost_of_writes(t: &mut T) {
    let p = part(0);
    for n in 1..=200 {
        t.send(LINK, &write(n, "busy", &[&p, &format!("r{}", n % 50)], 5, n));
        t.commit("busy", 0);
        t.gather();
    }
}

#[inline(never)]
fn cost_of_ticks(t: &mut T) {
    for k in 0..200 {
        t.tick(10 + 5 * k);
    }
}
