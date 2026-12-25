//! S1, a group's ties in seeded runs (`presence-rows.4`, `.6`;
//! spec/SURFACE.md 5.17, "The tests"): tied, untied and field writes,
//! whole-row ops, ttls, touches with a ttl and with none, removes, batches
//! and their puts back, lapses fed to each copy, seals, drops, applies,
//! losses and gains, on a leader and a follower, against a plain model of
//! the rows' ties and ends' lengths. After each step it
//! checks every answer, both layers of each row's tie on both copies, and
//! the tables' sizes; at each seal, each record's bit 1 and each expiry's
//! reason. The known sessions' half is `known.rs`'s.

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::judge::{ABSENT_ROW, BAD_ARG, CONFLICT, FIELD_TTL};
use wire::code::{DONE, LAPSED, RETRY};
use wire::record::Reason;
use wire::value::Value;

use super::{key, records, Two};
use crate::common::ask::{add, batch, obj, remove, set, touch, Ask, G};
use crate::common::draw::Seeded;

/// The rows: objects, then numbers, which take a whole-row op.
const ROWS: [&str; 6] = ["o0", "o1", "o2", "o3", "n0", "n1"];
/// The sessions' streams: 0x40 and up, this many.
const SESSIONS: u64 = 48;

/// A row as the model holds it: its tie, 0 for none, and its end and the
/// end's length, the ttl it came from, 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct M {
    tie: u64,
    end: u64,
    length: u64,
}

/// The rows there, by name.
type State = BTreeMap<&'static str, M>;

/// The model: the state after each entry placed, the leader's log end, the
/// entries each copy applied, the sessions fed to each, the leader's
/// queue, W, and the change records the open batch holds.
struct Model {
    log: Vec<State>,
    open: State,
    applied: usize,
    fed: [BTreeSet<u64>; 2],
    queue: Vec<u64>,
    w: Option<u64>,
    pending: Vec<(Vec<u8>, bool)>,
    /// The keys a whole-row set made there, in each entry placed and in
    /// the open batch, and the keys each copy holds a place for: those
    /// made in an entry it applied.
    made: Vec<BTreeSet<&'static str>>,
    making: BTreeSet<&'static str>,
    /// The sessions ended in the group's log (`lapse.rs`), as of each
    /// entry placed and at the leader's log end: a fed session's first
    /// attempt ends it, and every copy that holds the end says `lapsed`.
    ended: Vec<BTreeSet<u64>>,
    ending: BTreeSet<u64>,
    placed: [BTreeSet<&'static str>; 2],
}

impl Model {
    fn requeue(&mut self, lead: usize) {
        let open = &self.open;
        self.queue = self.fed[lead].iter().copied().filter(|s| open.values().any(|m| m.tie == *s)).collect();
    }
}

fn value(name: &str, n: i32) -> Value {
    if name.starts_with('n') {
        Value::Int(n)
    } else {
        obj(&[("f", Value::Int(n))])
    }
}

/// How often a run met each case: tied records, the ttl's expiries, the
/// sessions' removes, a batch put back with a tie in it, a drop that took
/// records, a switch with rows tied, `lapsed`, `field-ttl`, a touch of a
/// tied row that kept its tie and one that took it off, a touch with no
/// ttl that kept a tie, and the `bad-arg` of one on a row with no end.
#[derive(Debug, Default)]
struct Seen {
    tied: u32,
    ttl: u32,
    session: u32,
    back: u32,
    drops: u32,
    switches: u32,
    lapsed: u32,
    field_ttl: u32,
    touch_kept: u32,
    touch_untied: u32,
    kept_length: u32,
    bad_arg: u32,
}

/// One run of `steps` steps of seed `seed`.
fn run(seed: u64, steps: u32, seen: &mut Seen) {
    let mut r = Seeded(seed);
    let mut t = Two::new();
    let mut m = Model {
        log: vec![State::new()],
        open: State::new(),
        applied: 0,
        fed: [BTreeSet::new(), BTreeSet::new()],
        queue: Vec::new(),
        w: None,
        pending: Vec::new(),
        made: vec![BTreeSet::new()],
        making: BTreeSet::new(),
        ended: vec![BTreeSet::new()],
        ending: BTreeSet::new(),
        placed: [BTreeSet::new(), BTreeSet::new()],
    };
    let mut clock = 1_000;
    for step in 0..steps {
        let at = format!("seed {seed} step {step}");
        let lead = t.lead;
        let s = 0x40 + r.below(SESSIONS);
        let name = *r.pick(&ROWS);
        let num = name.starts_with('n');
        let lapsed = m.fed[lead].contains(&s) || m.ending.contains(&s);
        match r.below(20) {
            // A whole-row set, tied or not, with a ttl now and then: one
            // gone at the next seal, or one a touch with none can keep.
            0..=5 | 17 => {
                let tie = r.one_in(2);
                let ttl = if r.one_in(4) { [1, 5_000][usize::from(r.one_in(2))] } else { 0 };
                let mut a = set(name, &[], value(name, 1)).stream(s).ttl(ttl);
                if tie {
                    a = a.tied();
                }
                let n = t.ask(a);
                let want = if lapsed {
                    m.ending.insert(s);
                    LAPSED
                } else if ttl != 0 && m.w.is_none() {
                    RETRY
                } else {
                    let end = if ttl != 0 { m.w.unwrap_or(0) + ttl } else { 0 };
                    m.open.insert(name, M { tie: if tie { s } else { 0 }, end, length: ttl });
                    m.pending.push((key(name), tie));
                    m.making.insert(name);
                    DONE
                };
                assert_eq!(t.code(n), want, "{at}: a set");
            }
            // A field write, tied now and then, on an object row.
            6..=7 if !num => {
                let tie = r.one_in(3);
                let mut a = set(name, &["f"], Value::Int(2)).stream(s);
                if tie {
                    a = a.tied();
                }
                let n = t.ask(a);
                let want = if lapsed {
                    m.ending.insert(s);
                    LAPSED
                } else if tie {
                    FIELD_TTL
                } else if !m.open.contains_key(name) {
                    ABSENT_ROW
                } else {
                    m.pending.push((key(name), false));
                    DONE
                };
                assert_eq!(t.code(n), want, "{at}: a field write");
                seen.field_ttl += u32::from(want == FIELD_TTL);
            }
            // A whole-row op on a number row there, tied or not.
            6..=7 if m.open.contains_key(name) => {
                let tie = r.one_in(2);
                let mut a = add(name, &[], Value::Int(1)).stream(s);
                if tie {
                    a = a.tied();
                }
                let n = t.ask(a);
                let want = if lapsed {
                    m.ending.insert(s);
                    LAPSED
                } else {
                    m.open.insert(name, M { tie: if tie { s } else { 0 }, ..M::default() });
                    m.pending.push((key(name), tie));
                    m.making.insert(name);
                    DONE
                };
                assert_eq!(t.code(n), want, "{at}: an op");
            }
            // A whole remove.
            8 => {
                let n = t.ask(remove(name, &[]).stream(s));
                let want = if lapsed {
                    m.ending.insert(s);
                    LAPSED
                } else {
                    if m.open.remove(name).is_some() {
                        m.pending.push((key(name), false));
                    }
                    DONE
                };
                assert_eq!(t.code(n), want, "{at}: a remove");
            }
            // A batch of two sets on two rows, tied or not, put back now
            // and then by a third item whose guard fails.
            9..=10 => {
                let other = *r.pick(&ROWS);
                let names = if other == name { vec![name] } else { vec![name, other] };
                let ties: Vec<bool> = names.iter().map(|_| r.one_in(2)).collect();
                let back = r.one_in(3);
                let mut items: Vec<Ask> = names
                    .iter()
                    .zip(&ties)
                    .map(|(&x, &tie)| {
                        let a = set(x, &[], value(x, 3));
                        if tie {
                            a.tied()
                        } else {
                            a
                        }
                    })
                    .collect();
                if back {
                    items.push(set("z", &[], value("z", 1)).guard(G::Version(99)));
                }
                let n = t.ask(batch(&items).stream(s));
                let want = if lapsed {
                    m.ending.insert(s);
                    LAPSED
                } else if back {
                    CONFLICT
                } else {
                    for (&x, &tie) in names.iter().zip(&ties) {
                        m.open.insert(x, M { tie: if tie { s } else { 0 }, ..M::default() });
                        m.pending.push((key(x), tie));
                        m.making.insert(x);
                    }
                    DONE
                };
                assert_eq!(t.code(n), want, "{at}: a batch");
                seen.back += u32::from(want == CONFLICT && ties.contains(&true));
            }
            // A seal, the batch placed, or dropped now and then.
            11..=13 => {
                clock += 1_000;
                let dropped = r.one_in(5);
                let data = if dropped { t.seal_dropped(clock) } else { t.seal(clock) };
                m.w = Some(clock);
                let mut ttl = BTreeSet::new();
                let mut session = BTreeSet::new();
                for (x, row) in m.open.clone() {
                    if row.end != 0 && row.end < clock {
                        m.open.remove(x);
                        ttl.insert(key(x));
                    }
                }
                for q in core::mem::take(&mut m.queue) {
                    for (x, row) in m.open.clone() {
                        if row.tie == q {
                            m.open.remove(x);
                            session.insert(key(x));
                        }
                    }
                }
                let recs = data.as_deref().map(records).unwrap_or_default();
                let (writes, ends): (Vec<_>, Vec<_>) = recs.iter().partition(|r| r.reason.is_none());
                let writes: Vec<(Vec<u8>, bool)> = writes.iter().map(|r| (r.key.clone(), r.tie)).collect();
                assert_eq!(writes, core::mem::take(&mut m.pending), "{at}: the records and their bit 1");
                seen.tied += u32::try_from(writes.iter().filter(|w| w.1).count()).unwrap();
                seen.ttl += u32::try_from(ttl.len()).unwrap();
                seen.session += u32::try_from(session.len()).unwrap();
                seen.drops += u32::from(dropped && data.is_some());
                let got =
                    |why| ends.iter().filter(|r| r.reason == Some(why)).map(|r| r.key.clone()).collect::<BTreeSet<_>>();
                assert_eq!(got(Reason::Ttl), ttl, "{at}: the ttl's expiries");
                assert_eq!(got(Reason::Session), session, "{at}: the sessions' removes");
                assert!(ends.iter().all(|r| !r.tie && r.stream == 0), "{at}: an expiry ties nothing");
                let order: Vec<_> = ends.iter().map(|r| r.reason == Some(Reason::Session)).collect();
                assert!(order.windows(2).all(|w| w[0] <= w[1]), "{at}: the ends' expiries first");
                let making = core::mem::take(&mut m.making);
                if dropped && data.is_some() {
                    m.open = m.log.last().cloned().unwrap_or_default();
                    m.ending = m.ended.last().cloned().unwrap_or_default();
                    m.requeue(lead);
                } else if data.is_some() {
                    m.log.push(m.open.clone());
                    m.made.push(making);
                    m.ended.push(m.ending.clone());
                }
            }
            // Every batch placed committed and applied on both copies, or
            // the oldest alone.
            14..=15 => {
                let k = if r.one_in(2) { 1 } else { usize::MAX };
                t.apply(k);
                let was = m.applied;
                m.applied = (m.log.len() - 1).min(m.applied.saturating_add(k));
                for p in &mut m.placed {
                    p.extend(m.made[was + 1..=m.applied].iter().flatten());
                }
            }
            // A lapse fed to one copy, of a session with a row tied at the
            // log end now and then.
            16 => {
                let i = usize::from(r.one_in(2));
                let tied = m.open.values().map(|x| x.tie).find(|&x| x != 0);
                let s = if r.one_in(2) { tied.unwrap_or(s) } else { s };
                t.lapse(i, s);
                if m.fed[i].insert(s) && i == lead && m.open.values().any(|x| x.tie == s) {
                    m.queue.push(s);
                }
            }
            // A touch (5.13 pick 7), from the stream its row is tied to now
            // and then: from it the tie stays, from another it goes (5.17
            // pick 1). With no ttl one time in three: W + the row's length,
            // `bad-arg` on a row with no end. One time in two, on a tied
            // row with an end if there is one, from its tie's stream.
            19 => {
                let ended: Vec<&str> =
                    m.open.iter().filter(|(_, x)| x.tie != 0 && x.length != 0).map(|(&k, _)| k).collect();
                let aimed = !ended.is_empty() && r.one_in(2);
                let name = if aimed { *r.pick(&ended) } else { name };
                let row = m.open.get(name).copied().unwrap_or_default();
                let was = row.tie;
                let s = if was != 0 && (aimed || r.one_in(2)) { was } else { s };
                let lapsed = m.fed[lead].contains(&s) || m.ending.contains(&s);
                let ttl = [0, 1, 5_000][usize::try_from(r.below(3)).unwrap()];
                let length = if ttl == 0 { row.length } else { ttl };
                let n = t.ask(touch(name, ttl).stream(s));
                let want = if lapsed {
                    m.ending.insert(s);
                    LAPSED
                } else if m.w.is_none() {
                    RETRY
                } else if !m.open.contains_key(name) {
                    ABSENT_ROW
                } else if length == 0 {
                    BAD_ARG
                } else {
                    let tie = if was == s { s } else { 0 };
                    m.open.insert(name, M { tie, end: m.w.unwrap_or(0) + length, length });
                    m.pending.push((key(name), tie != 0));
                    m.making.insert(name);
                    seen.touch_kept += u32::from(tie != 0);
                    seen.touch_untied += u32::from(was != 0 && tie == 0);
                    seen.kept_length += u32::from(ttl == 0 && tie != 0);
                    DONE
                };
                assert_eq!(t.code(n), want, "{at}: a touch with ttl {ttl}");
                seen.bad_arg += u32::from(want == BAD_ARG);
            }
            // A loss and a gain on the other copy.
            18 => {
                seen.switches += u32::from(m.open.values().any(|x| x.tie != 0));
                t.switch();
                m.open = m.log.last().cloned().unwrap_or_default();
                m.ending = m.ended.last().cloned().unwrap_or_default();
                m.pending.clear();
                m.making.clear();
                m.w = None;
                m.requeue(t.lead);
            }
            _ => {}
        }
        check(&t, &m, &at);
    }
    seen.lapsed += u32::try_from(m.ended.last().map_or(0, BTreeSet::len)).unwrap();
}

/// Both layers of each row's tie on both copies, and the tables' sizes:
/// the table of the log end's own ties holds a row only while its two
/// layers differ, so it is empty on a follower and at rest.
fn check(t: &Two, m: &Model, at: &str) {
    let applied = &m.log[m.applied];
    for i in 0..2 {
        let leads = i == t.lead;
        let end = if leads { &m.open } else { applied };
        let (mut table, mut overlay, mut index, mut own) = (0, 0, 0, 0);
        for name in ROWS {
            let a = applied.get(name).map_or(0, |x| x.tie);
            let e = end.get(name).map_or(0, |x| x.tie);
            assert_eq!(t.ties(i, name).unwrap_or_default(), (a, e), "{at}: copy {i}'s ties of {name}");
            let placed = m.placed[i].contains(name);
            table += u64::from(placed && (a != 0 || e != 0));
            own += u64::from(placed && a != e);
            overlay += u64::from(!placed && e != 0);
            index += u64::from(e != 0);
        }
        let queue = if leads { u64::try_from(m.queue.len()).unwrap() } else { 0 };
        assert_eq!(t.tied(i), [table, overlay, index, queue], "{at}: copy {i}'s tables");
        assert_eq!(t.moved(i), own, "{at}: copy {i}'s table of the log end's own ties");
        if !leads || (m.applied + 1 == m.log.len() && m.open == *applied) {
            assert_eq!(t.moved(i), 0, "{at}: copy {i}'s, a follower's or at rest");
        }
    }
}

#[test]
fn s1_seeded_ties_against_a_plain_model() {
    let mut seen = Seen::default();
    for seed in 1..=80 {
        run(seed, 400, &mut seen);
    }
    let s = &seen;
    for (what, n) in [
        ("tied records", s.tied),
        ("ttl expiries", s.ttl),
        ("sessions' removes", s.session),
        ("puts back", s.back),
        ("drops", s.drops),
        ("switches", s.switches),
        ("sessions ended", s.lapsed),
        ("field-ttl", s.field_ttl),
        ("touches that kept a tie", s.touch_kept),
        ("touches that took one off", s.touch_untied),
        ("touches with no ttl that kept a tie", s.kept_length),
        ("touches with no ttl on a row with no end", s.bad_arg),
    ] {
        assert!(n >= 20, "the runs met {n} {what}: {seen:?}");
    }
}
