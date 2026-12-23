//! The scripted scenarios of the leader-path model (the model's page,
//! "Schedules and chaos", "Scripted scenarios").
//!
//! Each is a calm, deterministic run built with the executive's
//! `crash_now`, `cut_now`, `cut_peers_now`, `restart_now` and `act`, in the
//! style of P2's `fresh`. Clients make no asks of their own: the script
//! makes each one. A script may hold a copy's applies past an index, so the
//! commit runs ahead of the apply, and may start a leader transfer.
//!
//! Each scenario passes with no planted mistake: it ends `Ok` with a report
//! that shows it reached the point it is for. With a planted mistake that
//! names it, a monitor panics on the way.
//!
//! Each runs on the path `P` (the kernel's design, 5.3): the model's, or
//! the kernel's driven through its door. A plant is the path's own: the
//! page's on the model's path, a rule id switched off on the kernel's
//! (`Plant::RuleOff`, since step B9).
//!
//! It also holds the **stand-in main thread** (the page's E13): what
//! JavaScript does on a server. It takes, reads rows as of the last take,
//! listens, and runs handlers, whose writes to their own group are handed
//! in one to three ticks after their turn (SHAPES 10.2, 10.7). The world
//! drives it; the handlers' programs are below.

use crate::exec::{Chaos, Exec};
use crate::lead::{AnswerOut, Path, Plant, Plantable, RowRead, StreamOption, Val, Verdict, Version, Writer};
use crate::lead::{Ask, AskBody, Call, CallId, Change, ChangeKind, Config, Guard, HandIn, Key, LeadWorld, Method};
use crate::lead::{GROUPS, MOVED, SERVERS};
use crate::lead_client::Status;
use crate::num::{ix, ix64, len64};
use crate::rng::Rng;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// What one step of a handler does, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A write: handed in when it is to the run's own group, else an ask
    /// through the server's session (all of a root call's writes are asks).
    Write(Change),
    /// A nested call, through the server's session.
    Call(Call),
    /// The handler returns.
    End(Val),
    /// The handler throws.
    Throw,
}

/// One step of a handler: what it does, and whether it then awaits the
/// last write or call it made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub acts: Vec<Act>,
    pub awaits: bool,
}

fn set_row(k: &Key, n: i32, guard: Guard) -> Change {
    let v = Val::Obj(vec![(b"f".to_vec(), Val::Int(n)), (b"g".to_vec(), Val::Int(1))]);
    Change { key: k.clone(), path: Vec::new(), kind: ChangeKind::Set(v), guard }
}

/// The handlers' programs (the page's "Handlers"). `row` is the call's row:
/// its path, or a root call's `other`; `pc` the step; `read` reads a row as
/// of the main thread's last take. Each await is on the last thing made.
#[must_use]
pub fn handler_step(call: &Call, row: &Key, pc: u8, read: &mut dyn FnMut(&Key) -> Option<RowRead>) -> Step {
    let n = i32::try_from(call.pick % 100).expect("small");
    let second = call.other.clone().unwrap_or_else(|| row.clone());
    let step = |acts: Vec<Act>, awaits: bool| Step { acts, awaits };
    match (call.method, pc) {
        // sell: read the row as of the last take, write it with that
        // version as its guard, return a field.
        (Method::Sell, _) => {
            let v = read(row).map_or(Version::default(), |(v, _)| v);
            let field = i32::try_from(v.seq % 1000).expect("small");
            step(vec![Act::Write(set_row(row, n, Guard::Version(v))), Act::End(Val::Int(field))], false)
        }
        // two: write a row, await its commit, write another row of the
        // same slot.
        (Method::Two, 0) => step(vec![Act::Write(set_row(row, n, Guard::None))], true),
        (Method::Two, _) => step(vec![Act::Write(set_row(&second, n + 1, Guard::None)), Act::End(Val::Int(2))], false),
        // other: write a row, then a row of the other group.
        (Method::Other, 0) => {
            step(vec![Act::Write(set_row(row, n, Guard::None)), Act::Write(set_row(&second, n, Guard::None))], true)
        }
        (Method::Other, _) => step(vec![Act::End(Val::Int(3))], false),
        // nest, nest2: call `sell` on the same partition (or another of the
        // same slot), await it, then write.
        (Method::Nest | Method::Nest2, 0) => {
            let on = if call.method == Method::Nest { row.clone() } else { second };
            let sell = Call { method: Method::Sell, path: Some(on), other: None, pick: call.pick + 1 };
            step(vec![Act::Call(sell)], true)
        }
        (Method::Nest | Method::Nest2, _) => {
            step(vec![Act::Write(set_row(row, n, Guard::None)), Act::End(Val::Int(4))], false)
        }
        // chain: call `back` on a row of the other group, await it, then
        // write its own row.
        (Method::Chain, 0) => {
            let back = Call { method: Method::Back, path: Some(second), other: Some(row.clone()), pick: call.pick };
            step(vec![Act::Call(back)], true)
        }
        (Method::Chain, _) => step(vec![Act::Write(set_row(row, n, Guard::None)), Act::End(Val::Int(5))], false),
        // back: by the pick, call `sell` on, or write, the row `chain` was
        // called on, through its own server's session.
        (Method::Back, 0) => {
            if call.pick.is_multiple_of(2) {
                let sell = Call { method: Method::Sell, path: Some(second), other: None, pick: call.pick + 1 };
                step(vec![Act::Call(sell)], true)
            } else {
                step(vec![Act::Write(set_row(&second, n, Guard::None))], true)
            }
        }
        (Method::Back, _) => step(vec![Act::End(Val::Int(6))], false),
        // empty: return at once.
        (Method::Empty, _) => step(vec![Act::End(Val::Null)], false),
        // throw: write a row, then throw.
        (Method::Throw, _) => step(vec![Act::Write(set_row(row, n, Guard::None)), Act::Throw], false),
    }
}

/// What a run waits for before its next step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    None,
    /// The answer to one of its handed-in writes, by its number.
    Hand(u64),
    /// The last answer to one of its asks: the session and its link ask.
    Ask(u64, u32),
}

/// One run: one start of a handler at one leader in one term, or of a root
/// call at the server the client reached.
#[derive(Clone, Debug)]
pub struct HandlerRun {
    pub id: u64,
    pub call: CallId,
    /// The call's ask, as taken.
    pub ask: Ask,
    /// Its own group, and the term that took it; none for a root call.
    pub group: Option<u32>,
    pub term: u64,
    pub pc: u8,
    pub wait: Wait,
    /// Stepped since the last take.
    pub stepped: bool,
    /// A root call's end, waiting for its asks: its answer code and value.
    pub end: Option<(u8, Option<Val>)>,
    /// The session its asks go through, and the asks it made.
    pub session: u64,
    pub asks: Vec<(u64, u32)>,
}

/// A hand-in on its way down to the kernel.
#[derive(Clone, Debug)]
pub struct Transit {
    pub due: u32,
    pub hand: HandIn,
    /// The term that took the call, the partition the call is on, and the
    /// call's writer.
    pub term: u64,
    pub part: Vec<u8>,
    pub writer: Writer,
}

/// The stand-in main thread of one server life.
#[derive(Clone, Debug)]
pub struct StandIn {
    pub server: u32,
    /// The session its handed-in writes are answered to.
    pub hand_session: u64,
    pub rng: Rng,
    pub next_take: u32,
    pub took: bool,
    /// Per group: a listener's mirror by row number, once it has its first
    /// state.
    pub mirrors: Vec<Option<BTreeMap<u32, RowRead>>>,
    pub runs: Vec<HandlerRun>,
    pub transit: Vec<Transit>,
    pub next_hand: u64,
    /// Answers to handed-in writes that came; seen at the next take.
    pub inbox: Vec<(u64, u8)>,
    /// Root calls that came, started at the next take.
    pub roots: Vec<Ask>,
}

impl StandIn {
    #[must_use]
    pub fn new(server: u32, hand_session: u64, seed: u64, now: u32) -> StandIn {
        StandIn {
            server,
            hand_session,
            rng: Rng::new(seed),
            next_take: now,
            took: false,
            mirrors: vec![None; ix(GROUPS)],
            runs: Vec::new(),
            transit: Vec::new(),
            next_hand: 0,
            inbox: Vec::new(),
            roots: Vec::new(),
        }
    }

    /// Nothing runs, nothing is on its way down, nothing waits to start.
    #[must_use]
    pub fn idle(&self) -> bool {
        self.runs.is_empty() && self.transit.is_empty() && self.roots.is_empty()
    }

    /// Whether a run of `call` is live here: its handler has not ended.
    #[must_use]
    pub fn running(&self, call: CallId) -> bool {
        self.runs.iter().any(|r| r.call == call && r.end.is_none())
    }
}

/// The scenarios, in the page's order.
pub const SCENARIOS: [&str; 21] = [
    "lag-two-writes",
    "new-key-tail",
    "remove-tail",
    "gain-fold",
    "cut-and-replace",
    "remove-add-write",
    "sell-race",
    "read-between",
    "listen-window",
    "late-hand-in",
    "answer-timing",
    "field-97",
    "transfer-drop",
    "call-unknown",
    "call-behind",
    "nested",
    "nest-pipe",
    "nest-cross",
    "chain",
    "cross-trees",
    "leader-stream",
];

/// The scenarios the writes-only reading runs (models/leader-path, "Stage
/// B: writes-only"): the 10 with no call and no free list, in the page's
/// order. Each makes its own asks with no draws, so writes-only changes
/// none of them.
pub const SCRIPTS_WRITES_ONLY: [&str; 10] = [
    "lag-two-writes",
    "new-key-tail",
    "remove-tail",
    "gain-fold",
    "cut-and-replace",
    "read-between",
    "listen-window",
    "answer-timing",
    "field-97",
    "transfer-drop",
];

/// What a scenario showed, when it passed.
#[derive(Clone, Debug)]
pub struct ScenarioReport {
    pub name: &'static str,
    /// One line on what happened at the point the scenario is for.
    pub what: String,
}

type World<P> = LeadWorld<P>;

/// A world for a script: calm, the clients make nothing of their own, and
/// every server's clock is the tick.
fn script_config(name: &'static str) -> Config {
    Config { name, chaos: Chaos { ticks: 0, ..Chaos::CALM }, burst_per_1000: 0, skew_max: 0, ..Config::BASE }
}

/// A script's run: the executive, and the scenario's name for messages.
struct Run<P: Path + Plantable> {
    e: Exec<World<P>>,
    name: &'static str,
}

fn key(group: u32, p: &str) -> Key {
    Key { group, partition: p.as_bytes().to_vec(), row: None }
}

fn set(k: &Key, v: Val, guard: Guard) -> AskBody {
    AskBody::Write(Change { key: k.clone(), path: Vec::new(), kind: ChangeKind::Set(v), guard })
}

fn field(k: &Key, f: &str, v: Val) -> AskBody {
    let path = vec![f.as_bytes().to_vec()];
    AskBody::Write(Change { key: k.clone(), path, kind: ChangeKind::Set(v), guard: Guard::None })
}

fn remove(k: &Key) -> AskBody {
    AskBody::Write(Change { key: k.clone(), path: Vec::new(), kind: ChangeKind::Remove, guard: Guard::None })
}

fn obj() -> Val {
    Val::Obj(vec![(b"g".to_vec(), Val::Int(1))])
}

impl<P: Path + Plantable> Run<P> {
    /// A calm world, ticked until both groups lead.
    fn new(name: &'static str, plant: Plant, opt: StreamOption) -> Result<Run<P>, String> {
        Run::with(name, plant, opt, script_config(name))
    }

    /// The same, with a configuration of the script's own.
    fn with(name: &'static str, plant: Plant, opt: StreamOption, cfg: Config) -> Result<Run<P>, String> {
        let mut w = World::new(cfg, opt);
        w.set_plant(plant);
        let mut e = Exec::new(w);
        e.begin(1, Chaos::CALM);
        e.world_mut().record(true);
        let mut r = Run { e, name };
        r.until(100, "both groups lead", |w| (0..GROUPS).all(|g| w.leader_of(g).is_some()))?;
        r.ticks(5);
        Ok(r)
    }

    fn w(&self) -> &World<P> {
        self.e.world()
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.e.tick();
        }
    }

    /// Ticks until `cond` holds, at most `max` ticks.
    fn until(&mut self, max: u32, what: &str, cond: impl Fn(&World<P>) -> bool) -> Result<(), String> {
        for _ in 0..max {
            if cond(self.e.world()) {
                return Ok(());
            }
            self.e.tick();
        }
        if cond(self.e.world()) {
            return Ok(());
        }
        Err(format!("{}: not reached in {max} ticks: {what}", self.name))
    }

    /// The one server whose copy of `group` leads, other than `not`.
    fn leader(&self, group: u32, not: Option<u32>) -> Option<u32> {
        (0..SERVERS).find(|s| Some(*s) != not && self.w().leads(*s, group))
    }

    /// Client `c` makes an ask, aimed at `server`. Returns its link ask.
    fn ask(&mut self, c: u32, server: u32, body: AskBody) -> u64 {
        let now = self.e.now();
        let group = body.key().expect("a script's ask has a row").group;
        let s = self.e.world_mut().client_session(c);
        s.aim(group, server);
        let n = len64(&s.asks);
        s.make(body, now);
        n
    }

    /// Server code on `server` makes an ask through its own session, aimed
    /// at its own kernel. Returns its session and link ask.
    fn server_ask(&mut self, server: u32, body: AskBody) -> (u64, u64) {
        let now = self.e.now();
        let group = body.key().expect("a script's ask has a row").group;
        let s = self.e.world_mut().server_session(server);
        s.aim(group, server);
        let n = len64(&s.asks);
        s.make(body, now);
        (s.id, n)
    }

    /// Ticks until an ask of session `s` is in a log; returns its index.
    fn appended(&mut self, s: u64, link_ask: u64) -> Result<u64, String> {
        let found = |w: &World<P>| {
            w.notes()
                .iter()
                .rev()
                .find(|n| n.session == s && n.link_ask == link_ask && n.index.is_some())
                .and_then(|n| n.index)
        };
        self.until(20, "an ask in a log", |w| found(w).is_some())?;
        Ok(found(self.w()).expect("found"))
    }

    fn session(&self, c: u32) -> u64 {
        self.w().clients()[ix(c)].session.id
    }

    /// The last judgement of a client's ask, and the entry it went in.
    fn judged(&self, c: u32, link_ask: u64) -> Option<(Verdict, Option<u64>)> {
        let s = self.session(c);
        self.w().notes().iter().rev().find(|n| n.session == s && n.link_ask == link_ask).map(|n| (n.verdict, n.index))
    }

    /// Ticks until a client's ask is judged; returns the verdict.
    fn judge(&mut self, c: u32, link_ask: u64) -> Result<Verdict, String> {
        self.until(20, "an ask judged", |w| {
            let s = w.clients()[ix(c)].session.id;
            w.notes().iter().any(|n| n.session == s && n.link_ask == link_ask)
        })?;
        Ok(self.judged(c, link_ask).expect("judged").0)
    }

    /// Ticks until a client's ask has its last answer; returns its code and
    /// version.
    fn done(&mut self, c: u32, link_ask: u64, max: u32) -> Result<(u8, Option<Version>), String> {
        self.until(max, "an ask answered", |w| {
            matches!(w.clients()[ix(c)].session.asks[ix64(link_ask)].status, Status::Done { .. })
        })?;
        match self.w().clients()[ix(c)].session.asks[ix64(link_ask)].status {
            Status::Done { code, version, .. } => Ok((code, version)),
            _ => unreachable!("done above"),
        }
    }

    /// Holds every copy of `group` at its applied index now.
    fn hold(&mut self, group: u32) {
        for s in 0..SERVERS {
            let a = self.w().applied_of(s, group);
            self.e.world_mut().hold_applies(s, group, a);
        }
    }

    fn release(&mut self, group: u32, limit: u64) {
        for s in 0..SERVERS {
            self.e.world_mut().hold_applies(s, group, limit);
        }
    }

    fn expect(&self, ok: bool, what: &str) -> Result<(), String> {
        if ok {
            Ok(())
        } else {
            Err(format!("{}: {what}", self.name))
        }
    }

    /// Client `c` calls, aimed at `server`. Returns its link ask.
    fn call(&mut self, c: u32, server: u32, call: Call) -> u64 {
        self.ask(c, server, AskBody::Call(call))
    }

    /// Ticks until an ask of session `id` has its last answer; returns its
    /// code.
    fn session_done(&mut self, id: u64, link: u64, max: u32) -> Result<u8, String> {
        let is_done =
            |w: &World<P>| w.session(id).is_some_and(|s| matches!(s.asks[ix64(link)].status, Status::Done { .. }));
        self.until(max, "a session's ask answered", is_done)?;
        match self.w().session(id).map(|s| s.asks[ix64(link)].status) {
            Some(Status::Done { code, .. }) => Ok(code),
            _ => unreachable!("done above"),
        }
    }

    /// The stand-in on `server` takes now.
    fn take(&mut self, server: u32) {
        self.e.act(|w, out| w.take_now(server, out));
    }

    /// Makes `server` lead both groups.
    fn lead_both(&mut self, server: u32) -> Result<(), String> {
        for g in 0..GROUPS {
            if !self.w().leads(server, g) {
                self.e.world_mut().transfer(g, server);
            }
            self.until(60, "the server leads the group", |w| {
                w.leads(server, g) && (0..SERVERS).all(|s| s == server || !w.leads(s, g))
            })?;
        }
        Ok(())
    }

    /// The end of a script: every link healed, every server up, at most
    /// 200 calm ticks until settled, then the `finish` monitor, as at the
    /// end of a seed.
    fn finish(&mut self) -> Result<(), String> {
        self.e.set_chaos(Chaos { ticks: 0, ..Chaos::CALM });
        self.e.heal();
        for g in 0..GROUPS {
            self.release(g, u64::MAX);
        }
        for s in 0..SERVERS {
            self.e.world_mut().hold_hands(s, false);
            self.e.world_mut().hold_takes(s, false);
        }
        let mut left = 200;
        while !self.w().settled() {
            if left == 0 {
                let why = self.w().unsettled().unwrap_or_default();
                panic!("monitor: finish: {}: not settled after 200 calm ticks: {why}", self.name);
            }
            self.e.tick();
            left -= 1;
        }
        self.e.world_mut().close_seed();
        self.e.world().finish_check();
        Ok(())
    }

    /// Writes `k` once and waits for its answer; returns its version.
    fn seed_row(&mut self, c: u32, server: u32, k: &Key, v: Val) -> Result<Version, String> {
        let a = self.ask(c, server, set(k, v, Guard::None));
        let (code, version) = self.done(c, a, 40)?;
        self.expect(code == 0, "a first write is done")?;
        version.ok_or_else(|| format!("{}: a done write has a version", self.name))
    }
}

/// Runs one scenario with a planted mistake switched on (or `Plant::None`).
/// A monitor that fires panics; a scenario that does not reach its point
/// returns an error.
pub fn scenario<P: Path + Plantable>(name: &str, plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    match name {
        "lag-two-writes" => lag_two_writes::<P>(plant, opt),
        "new-key-tail" => new_key_tail::<P>(plant, opt),
        "remove-tail" => remove_tail::<P>(plant, opt),
        "gain-fold" => gain_fold::<P>(plant, opt),
        "cut-and-replace" => cut_and_replace::<P>(plant, opt),
        "answer-timing" => answer_timing::<P>(plant, opt),
        "field-97" => field_97::<P>(plant, opt),
        "transfer-drop" => transfer_drop::<P>(plant, opt),
        "remove-add-write" => remove_add_write::<P>(plant, opt),
        "sell-race" => sell_race::<P>(plant, opt),
        "read-between" => read_between::<P>(plant, opt),
        "listen-window" => listen_window::<P>(plant, opt),
        "late-hand-in" => late_hand_in::<P>(plant, opt),
        "call-unknown" => call_unknown::<P>(plant, opt),
        "call-behind" => call_behind_run::<P>(plant, opt).map(|(r, b)| ScenarioReport { name: r, what: b.line() }),
        "nested" | "nest-pipe" | "nest-cross" | "chain" => nested::<P>(name, plant, opt),
        "cross-trees" => cross_trees::<P>(plant, opt),
        "leader-stream" => leader_stream::<P>(plant, opt),
        _ => Err(format!("no scenario {name} is built")),
    }
}

fn sell(k: &Key, pick: u32) -> Call {
    Call { method: Method::Sell, path: Some(k.clone()), other: None, pick }
}

/// `remove-add-write` (M4, the free list on): remove x, add y, write x, all
/// judged before the remove applies; the stand-ins take between the
/// remove's apply and the add's.
fn remove_add_write<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let cfg = Config { free_list: true, ..script_config("remove-add-write") };
    let mut r = Run::<P>::with("remove-add-write", plant, opt, cfg)?;
    for s in 0..SERVERS {
        r.e.world_mut().hold_takes(s, true);
    }
    let l = r.w().leader_of(0).expect("a leader");
    let (x, y) = (key(0, "a"), key(0, "n0"));
    r.seed_row(0, l, &x, obj())?;
    r.hold(0);
    let w1 = r.ask(0, l, remove(&x));
    r.judge(0, w1)?;
    r.ticks(1);
    let w2 = r.ask(0, l, set(&y, obj(), Guard::None));
    r.judge(0, w2)?;
    r.ticks(1);
    let w3 = r.ask(0, l, set(&x, Val::Int(3), Guard::None));
    r.judge(0, w3)?;
    let s = r.session(0);
    let i1 = r.appended(s, w1)?;
    let i2 = r.appended(s, w2)?;
    let i3 = r.appended(s, w3)?;
    r.expect(i1 < i2 && i2 < i3, "the three are in three entries")?;
    r.release(0, i1);
    r.until(30, "every copy applied the remove", |w| (0..SERVERS).all(|s| w.applied_of(s, 0) >= i1))?;
    for s in 0..SERVERS {
        r.take(s);
    }
    r.release(0, i2);
    r.until(30, "every copy applied the add", |w| (0..SERVERS).all(|s| w.applied_of(s, 0) >= i2))?;
    r.release(0, u64::MAX);
    r.done(0, w3, 40)?;
    let t = r.w().tally();
    r.expect(t.places_held >= 1, "the leader held the removed place back")?;
    r.expect(t.places_given >= 1, "a follower gave the place to the new key")?;
    r.finish()?;
    Ok(ScenarioReport {
        name: r.name,
        what: format!("places held back {}, given to another key {}", t.places_held, t.places_given),
    })
}

/// `sell-race` (M5): `sell` reads a hot row as of the last take; a plain
/// write to it is taken meanwhile; the hand-in comes late.
fn sell_race<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("sell-race", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let p = key(0, "a");
    r.seed_row(0, l, &p, obj())?;
    let c = r.call(0, l, sell(&p, 1));
    r.until(40, "the handler handed its write in", |w| w.in_transit(l) >= 1)?;
    r.e.world_mut().hold_hands(l, true);
    let w = r.ask(1, l, set(&p, Val::Int(9), Guard::None));
    r.done(1, w, 40)?;
    r.e.world_mut().hold_hands(l, false);
    let hs = r.w().hand_session_of(l);
    r.until(20, "the hand-in judged", |w| w.notes().iter().any(|n| n.session == hs))?;
    let v = r.w().notes().iter().rev().find(|n| n.session == hs).map(|n| n.verdict);
    r.expect(matches!(v, Some(Verdict::Conflict(_))), "the late hand-in is refused conflict")?;
    let (code, _) = r.done(0, c, 60)?;
    r.expect(code == 0, "the call answers ok: its refused write was not awaited")?;
    r.finish()?;
    Ok(ScenarioReport { name: r.name, what: format!("the late hand-in: {v:?}") })
}

/// `read-between` (M6, a listener on): a row written and applied after
/// the stand-in's last take reads as of that take.
fn read_between<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let cfg = Config { listen: true, reads_per_take: 8, ..script_config("read-between") };
    let mut r = Run::<P>::with("read-between", plant, opt, cfg)?;
    for s in 0..SERVERS {
        r.e.world_mut().hold_takes(s, true);
    }
    let l = r.w().leader_of(0).expect("a leader");
    let a = key(0, "a");
    let v0 = r.seed_row(0, l, &a, obj())?;
    r.take(l);
    let w = r.ask(0, l, set(&a, Val::Int(7), Guard::None));
    r.done(0, w, 40)?;
    r.until(10, "the leader applied past its take", |w| w.applied_of(l, 0) > w.taken_of(l, 0))?;
    let got = r.e.world_mut().read_now(l, &a);
    r.expect(got.as_ref().is_some_and(|(v, _)| *v == v0), "the read shows the row as of the last take")?;
    r.finish()?;
    Ok(ScenarioReport { name: r.name, what: format!("read {:?} as of the take, after a write", got.map(|g| g.0)) })
}

/// `listen-window` (M7, a listener on): a window with records on two rows,
/// two of them on one row, which the kernel's path tells one notice a row
/// (spec/SURFACE.md 5.15) and the model's a notice a record.
fn listen_window<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let cfg = Config { listen: true, reads_per_take: 8, ..script_config("listen-window") };
    let mut r = Run::<P>::with("listen-window", plant, opt, cfg)?;
    for s in 0..SERVERS {
        r.e.world_mut().hold_takes(s, true);
    }
    let l = r.w().leader_of(0).expect("a leader");
    let (a, b) = (key(0, "a"), key(0, "b"));
    r.seed_row(0, l, &a, obj())?;
    r.seed_row(0, l, &b, obj())?;
    // The first take after the listener came: its first state.
    r.take(l);
    let mut last = 0;
    for (k, v) in [(&a, 1), (&b, 2), (&a, 3)] {
        last = r.ask(0, l, set(k, Val::Int(v), Guard::None));
    }
    r.done(0, last, 40)?;
    let to = r.w().last_of(l, 0);
    r.until(10, "the leader applied the writes", |w| w.applied_of(l, 0) >= to)?;
    r.take(l);
    let c = r.w().counters;
    r.expect(c.notices_listened >= 3 && c.windows_two >= 1, "the window held three records, two on one row")?;
    r.finish()?;
    Ok(ScenarioReport { name: r.name, what: format!("{} records told to a listener", c.notices_listened) })
}

/// `late-hand-in` (X4, s03): a run's hand-in held on its way down while its
/// server loses its leadership and wins one again in a later term.
fn late_hand_in<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("late-hand-in", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let p = key(0, "a");
    r.seed_row(0, l, &p, obj())?;
    let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(key(0, "c")), pick: 1 };
    let c = r.call(0, l, two);
    r.until(40, "the handler handed its first write in", |w| w.in_transit(l) >= 1)?;
    r.e.world_mut().hold_hands(l, true);
    let now = r.e.now();
    r.e.cut_peers_now(l, now + 1000);
    r.until(60, "another server leads", |w| (0..SERVERS).any(|s| s != l && w.leads(s, 0)) && !w.leads(l, 0))?;
    let now = r.e.now();
    r.e.cut_peers_now(l, now);
    r.e.world_mut().transfer(0, l);
    r.until(60, "the server leads again", |w| w.leads(l, 0) && (0..SERVERS).all(|s| s == l || !w.leads(s, 0)))?;
    r.e.world_mut().hold_hands(l, false);
    r.until(20, "the late hand-in dropped", |w| w.tally().hands_dropped >= 1)?;
    let (code, _) = r.done(0, c, 60)?;
    r.expect(code == crate::lead::UNKNOWN, "the call is told unknown")?;
    // The writer's next call runs to its end at the leader: under K-b its
    // number counts only there, in its end record (s03's K-b form).
    let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(key(0, "c")), pick: 1 };
    let c2 = r.call(0, l, two);
    let (code, _) = r.done(0, c2, 80)?;
    r.expect(code == 0, "the next call answers ok")?;
    r.finish()?;
    Ok(ScenarioReport { name: r.name, what: format!("{} late hand-ins dropped", r.w().tally().hands_dropped) })
}

/// `call-unknown` (s01, s02, s10): a repeat waits for an entry not yet
/// committed; then a call is told `unknown` while the write before it in
/// its stream is lost, and the writer's next ask follows the rechain.
fn call_unknown<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let cfg = Config {
        timeout_min: 3,
        timeout_span: 1,
        call_timeout_min: 6,
        call_timeout_span: 1,
        ..script_config("call-unknown")
    };
    let mut r = Run::<P>::with("call-unknown", plant, opt, cfg)?;
    // A repeat while its entry waits to commit: the followers are down.
    let l = r.w().leader_of(0).expect("a leader");
    let now = r.e.now();
    let fs: Vec<u32> = (0..SERVERS).filter(|s| *s != l).collect();
    for f in &fs {
        let _ = r.e.crash_now(*f, now + 1000);
    }
    let w0 = r.ask(1, l, set(&key(0, "b"), obj(), Guard::None));
    let s1 = r.session(1);
    r.until(20, "a late copy judged a repeat", |w| {
        w.notes().iter().any(|n| n.session == s1 && n.link_ask == w0 && n.copy > 0 && n.verdict == Verdict::Repeat)
    })?;
    for f in &fs {
        let _ = r.e.restart_now(*f);
    }
    r.done(1, w0, 80)?;
    r.until(60, "both groups lead", |w| (0..GROUPS).all(|g| w.leader_of(g).is_some()))?;
    // A write and a call, both lost on the client's link.
    let l = r.w().leader_of(0).expect("a leader");
    let p = key(0, "c");
    let q = crate::lead_client::call_on(Method::Two, &p, 3).other.expect("a row of the slot");
    r.e.set_chaos(Chaos { ticks: 0, client_loss_per_1000: 1000, ..Chaos::CALM });
    let w1 = r.ask(0, l, set(&p, obj(), Guard::None));
    let c = r.call(0, l, sell(&q, 2));
    let (code, _) = r.done(0, c, 20)?;
    r.expect(code == crate::lead::UNKNOWN, "the call is told unknown")?;
    r.e.set_chaos(Chaos { ticks: 0, ..Chaos::CALM });
    let w3 = r.ask(0, l, set(&p, Val::Int(3), Guard::None));
    // The heal waits for every ask's last answer: a writer the rechain
    // left behind never gets one.
    r.finish()?;
    let (c3, _) = r.done(0, w3, 0)?;
    let (c1, _) = r.done(0, w1, 0)?;
    r.expect(c1 == 0 && c3 == 0, "both writes land")?;
    Ok(ScenarioReport { name: r.name, what: String::from("a repeat waited; a call told unknown; the rechain held") })
}

/// What `call-behind` measures of one plain write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Behind {
    pub copies: u32,
    pub commits: u32,
    pub ticks: u32,
}

/// The `call-behind` path's counts: the write to `p` and the write to `q`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BehindCounts {
    pub p: Behind,
    pub q: Behind,
}

impl BehindCounts {
    /// The cost: the copies less 1 plus the commits less 1, summed over
    /// both writes.
    #[must_use]
    pub fn cost(&self) -> u32 {
        [self.p, self.q].iter().map(|b| b.copies.saturating_sub(1) + b.commits.saturating_sub(1)).sum()
    }

    /// The line `lead-path` prints.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "write-p copies {} commits {} ticks {}; write-q copies {} commits {} ticks {}; cost {}",
            self.p.copies,
            self.p.commits,
            self.p.ticks,
            self.q.copies,
            self.q.commits,
            self.q.ticks,
            self.cost()
        )
    }
}

/// `call-behind`, the stream pick's tie-break path, with the page's dials:
/// seed 1, no fault, no loss, 1 tick of delay each way, heartbeat 1, the
/// stand-in takes every tick and runs one handler step a take, a copy
/// refused `gap` or `retry` sent again after 1 tick, client timeouts off.
/// A handler's writes are handed in 1 tick after its turn (the page leaves
/// that dial open).
pub fn call_behind<P: Path + Plantable>(opt: StreamOption) -> Result<BehindCounts, String> {
    call_behind_run::<P>(Plant::None, opt).map(|(_, b)| b)
}

fn call_behind_run<P: Path + Plantable>(
    plant: Plant,
    opt: StreamOption,
) -> Result<(&'static str, BehindCounts), String> {
    let off = u32::MAX / 4;
    let cfg = Config {
        chaos: Chaos { ticks: 0, delay_min: 1, delay_span: 1, ..Chaos::CALM },
        take_min: 1,
        take_span: 1,
        hand_min: 1,
        hand_span: 1,
        timeout_min: off,
        timeout_span: 1,
        call_timeout_min: off,
        call_timeout_span: 1,
        ..script_config("call-behind")
    };
    let mut r = Run::<P>::with("call-behind", plant, opt, cfg)?;
    let l = r.w().leader_of(0).expect("a leader");
    let p = key(0, "a");
    let q = crate::lead_client::call_on(Method::Nest2, &p, 1).other.expect("another partition of the slot");
    // All made in one turn: `two` on p (write p, await its commit, write p
    // again), then a plain write to p, then one to q.
    let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(p.clone()), pick: 1 };
    let c = r.call(0, l, two);
    let wp = r.ask(0, l, set(&p, Val::Int(1), Guard::None));
    let wq = r.ask(0, l, set(&q, Val::Int(2), Guard::None));
    let (cc, _) = r.done(0, c, 80)?;
    let (cp, _) = r.done(0, wp, 80)?;
    let (cq, _) = r.done(0, wq, 80)?;
    r.expect(cc == 0 && cp == 0 && cq == 0, "the call and both writes answer ok")?;
    let w = r.w();
    let s = &w.clients()[0].session;
    let ticks = w.commit_ticks(0);
    let count = |i: u64| {
        let a = &s.asks[ix64(i)];
        let commits = ticks.iter().filter(|t| **t >= a.made && **t <= a.done_at).count();
        Behind { copies: a.copies, commits: u32::try_from(commits).expect("a count"), ticks: a.done_at - a.made }
    };
    let b = BehindCounts { p: count(wp), q: count(wq) };
    r.finish()?;
    Ok((r.name, b))
}

/// `nested`, `nest-pipe`, `nest-cross` and `chain`: models/call-stream's
/// scripts `Nest`, `NestPipe`, `NestCross` and `Chain`, by server code on
/// one server that leads both groups.
fn nested<P: Path + Plantable>(name: &str, plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let n = match name {
        "nested" => "nested",
        "nest-pipe" => "nest-pipe",
        "nest-cross" => "nest-cross",
        _ => "chain",
    };
    // Call timeouts off: a cycle of waits would otherwise end at a timeout,
    // as `unknown`, and the heal could not see it.
    let off = u32::MAX / 4;
    let cfg = Config { call_timeout_min: off, call_timeout_span: 1, ..script_config(n) };
    let mut r = Run::<P>::with(n, plant, opt, cfg)?;
    let l = r.w().leader_of(0).expect("a leader");
    r.lead_both(l)?;
    // Server code knows its own server leads both groups, so no relay's
    // `unknown` ends a wait either.
    for g in 0..GROUPS {
        r.e.world_mut().server_session(l).aim(g, l);
    }
    let p = key(0, "a");
    let q = crate::lead_client::call_on(Method::Nest2, &p, 1).other.expect("another partition of the slot");
    let rr = key(1, "a");
    let calls = match n {
        // Nest: a call on p whose handler calls `sell` on p and awaits it.
        "nested" => vec![Call { method: Method::Nest, path: Some(p.clone()), other: None, pick: 1 }],
        // NestPipe: two calls on p made together; the first's handler calls
        // on p again and awaits it.
        "nest-pipe" => vec![Call { method: Method::Nest, path: Some(p.clone()), other: None, pick: 1 }, sell(&p, 3)],
        // NestCross: calls on p and q made together; each handler calls on
        // the other's partition and awaits it.
        "nest-cross" => vec![
            Call { method: Method::Nest2, path: Some(p.clone()), other: Some(q.clone()), pick: 1 },
            Call { method: Method::Nest2, path: Some(q.clone()), other: Some(p.clone()), pick: 1 },
        ],
        // Chain: a call on p calls `back` on a row of the other group, which
        // calls `sell` on p again.
        _ => vec![Call { method: Method::Chain, path: Some(p.clone()), other: Some(rr), pick: 2 }],
    };
    let mut links = Vec::new();
    for c in calls {
        links.push(r.server_ask(l, AskBody::Call(c)));
    }
    // The heal waits for every ask's last answer and every handler's end:
    // a cycle of waits never gets there.
    r.finish()?;
    let mut codes = Vec::new();
    for (sid, link) in links {
        codes.push(r.session_done(sid, link, 0)?);
    }
    r.expect(codes.iter().all(|c| *c == 0), "every call answers ok")?;
    Ok(ScenarioReport { name: n, what: format!("{} calls by server code answered ok", codes.len()) })
}

/// `cross-trees`: two clients' calls on rows led by two servers; each
/// handler calls a row of the other server's group, whose handler calls
/// back through its own server's session.
fn cross_trees<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("cross-trees", plant, opt)?;
    let s1 = r.w().leader_of(0).expect("a leader");
    let s2 = (s1 + 1) % SERVERS;
    if !r.w().leads(s2, 1) {
        r.e.world_mut().transfer(1, s2);
    }
    r.until(60, "the second server leads group 1", |w| w.leads(s2, 1) && w.leads(s1, 0))?;
    let (p, rr) = (key(0, "a"), key(1, "a"));
    let x = r.call(0, s1, Call { method: Method::Chain, path: Some(p.clone()), other: Some(rr.clone()), pick: 2 });
    let y = r.call(1, s2, Call { method: Method::Chain, path: Some(rr), other: Some(p), pick: 2 });
    let (cx, _) = r.done(0, x, 150)?;
    let (cy, _) = r.done(1, y, 150)?;
    r.expect(cx == 0 && cy == 0, "both calls answer ok")?;
    r.finish()?;
    Ok(ScenarioReport { name: r.name, what: format!("X on server {s1}, Y on server {s2}: both ok") })
}

/// `leader-stream` (s14): hand-ins in two terms of a group; a gain builds
/// the slot leader's stream again.
fn leader_stream<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("leader-stream", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let p = key(0, "a");
    let two = |pick| Call { method: Method::Two, path: Some(p.clone()), other: Some(key(0, "c")), pick };
    let c1 = r.call(0, l, two(1));
    r.done(0, c1, 80)?;
    let m = (l + 1) % SERVERS;
    r.e.world_mut().transfer(0, m);
    r.until(60, "another server leads", |w| w.leads(m, 0) && (0..SERVERS).all(|s| s == m || !w.leads(s, 0)))?;
    let c2 = r.call(0, m, two(2));
    let (code, _) = r.done(0, c2, 80)?;
    r.expect(code == 0, "the second call answers ok")?;
    r.finish()?;
    Ok(ScenarioReport { name: r.name, what: format!("hand-ins at server {l}, then at server {m}") })
}

/// `lag-two-writes` (M1): two writes with the same guard while the first
/// waits to apply. The second must be refused conflict with the first's
/// version.
fn lag_two_writes<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("lag-two-writes", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let a = key(0, "a");
    let v0 = r.seed_row(0, l, &a, obj())?;
    r.hold(0);
    let w1 = r.ask(0, l, set(&a, Val::Int(2), Guard::Version(v0)));
    let first = r.judge(0, w1)?;
    r.ticks(2);
    let w2 = r.ask(1, l, set(&a, Val::Int(3), Guard::Version(v0)));
    let second = r.judge(1, w2)?;
    let Verdict::Taken(v1) = first else { return Err(format!("lag-two-writes: the first write was {first:?}")) };
    r.expect(second == Verdict::Conflict(v1), "the second write is refused with the first's version")?;
    r.release(0, u64::MAX);
    let (code, _) = r.done(1, w2, 40)?;
    r.expect(code == crate::lead::CONFLICT, "the second write's answer is conflict")?;
    Ok(ScenarioReport {
        name: r.name,
        what: format!("first {first:?}; second {second:?}, judged while the first waited to apply"),
    })
}

/// `new-key-tail` (M1o, X1, X2): a new key written, then written again with
/// its first version as the guard while the first waits to apply; then, once
/// the first applied and the second not, a third with the second's version.
fn new_key_tail<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("new-key-tail", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let n = key(0, "n0");
    r.hold(0);
    let w1 = r.ask(0, l, set(&n, obj(), Guard::None));
    let Verdict::Taken(v1) = r.judge(0, w1)? else { return Err("new-key-tail: the new key was not taken".into()) };
    r.ticks(1);
    let w2 = r.ask(0, l, set(&n, Val::Int(2), Guard::Version(v1)));
    let second = r.judge(0, w2)?;
    let Verdict::Taken(v2) = second else { return Err(format!("new-key-tail: the second write was {second:?}")) };
    // Apply the first write only: the new key takes its place.
    r.until(20, "both entries in the leader's log", |w| w.last_of(l, 0) >= 3)?;
    let (_, i1) = r.judged(0, w1).expect("judged");
    let (_, i2) = r.judged(0, w2).expect("judged");
    let (Some(i1), Some(i2)) = (i1, i2) else { return Err("new-key-tail: an entry has no index".into()) };
    r.expect(i1 < i2, "the two writes are in two entries")?;
    r.release(0, i1);
    r.until(20, "the leader applied the first write", |w| w.applied_of(l, 0) >= i1)?;
    let w3 = r.ask(0, l, set(&n, Val::Int(3), Guard::Version(v2)));
    let third = r.judge(0, w3)?;
    r.expect(matches!(third, Verdict::Taken(_)), "the third write, with the second's version, is taken")?;
    r.release(0, u64::MAX);
    r.until(30, "every copy applied the three", |w| (0..SERVERS).all(|s| w.applied_of(s, 0) > i2))?;
    Ok(ScenarioReport {
        name: r.name,
        what: format!(
            "new key taken at {v1:?}, again at {v2:?} from the overlay, then {third:?} once it had its place"
        ),
    })
}

/// `remove-tail` (M1p, G1, G2, G3): a row removed, then removed again and
/// written to by a field, all while the first remove waits to apply.
fn remove_tail<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("remove-tail", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let a = key(0, "a");
    r.seed_row(0, l, &a, obj())?;
    r.hold(0);
    let w1 = r.ask(0, l, remove(&a));
    let Verdict::Taken(v1) = r.judge(0, w1)? else { return Err("remove-tail: the remove was not taken".into()) };
    r.ticks(1);
    let w2 = r.ask(0, l, remove(&a));
    let second = r.judge(0, w2)?;
    r.expect(second == Verdict::Nothing(v1), "a second remove removes nothing, with the first's version")?;
    r.ticks(1);
    let w3 = r.ask(0, l, field(&a, "f", Val::Int(5)));
    let third = r.judge(0, w3)?;
    r.expect(third == Verdict::Refused(crate::lead::ABSENT_ROW), "a field write to the removed row is refused")?;
    r.release(0, u64::MAX);
    let (c2, v2) = r.done(0, w2, 40)?;
    r.expect(c2 == 0 && v2 == Some(v1), "the remove of nothing answers done with the row's version")?;
    let (c3, _) = r.done(0, w3, 40)?;
    r.expect(c3 == crate::lead::ABSENT_ROW, "the field write answers absent-row")?;
    Ok(ScenarioReport { name: r.name, what: format!("remove {v1:?}; again: {second:?}; field write: {third:?}") })
}

/// `gain-fold` (M2, M2c, M2t): the leader dies with three batches the
/// followers hold unapplied, the last not yet committed there; then a write
/// with the old guard at the new leader.
fn gain_fold<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("gain-fold", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let a = key(0, "a");
    let v0 = r.seed_row(0, l, &a, obj())?;
    r.hold(0);
    let mut last = 0;
    for i in 0..3 {
        let w = r.ask(0, l, set(&a, Val::Int(i), Guard::None));
        r.judge(0, w)?;
        r.until(5, "the batch is in the leader's log", |w2| {
            let s = w2.clients()[0].session.id;
            w2.notes().iter().any(|n| n.session == s && n.link_ask == w && n.index.is_some())
        })?;
        last = r.judged(0, w).expect("judged").1.expect("appended");
    }
    let f: Vec<u32> = (0..SERVERS).filter(|s| *s != l).collect();
    r.until(4, "the followers hold the last batch", |w| f.iter().all(|s| w.last_of(*s, 0) >= last))?;
    let behind = f.iter().any(|s| r.w().commit_of(*s, 0).is_some_and(|c| c < last));
    r.expect(behind, "a follower holds the last batch uncommitted")?;
    let now = r.e.now();
    r.e.crash_now(l, now + 1000);
    r.until(60, "a new leader", |w| (0..SERVERS).any(|s| s != l && w.leads(s, 0)))?;
    let n = r.leader(0, Some(l)).expect("a new leader");
    let w4 = r.ask(1, n, set(&a, Val::Int(9), Guard::Version(v0)));
    let fourth = r.judge(1, w4)?;
    r.expect(matches!(fourth, Verdict::Conflict(v) if v.seq > v0.seq), "the old guard is refused conflict")?;
    r.release(0, u64::MAX);
    let _ = r.e.restart_now(l);
    r.done(1, w4, 60)?;
    Ok(ScenarioReport {
        name: r.name,
        what: format!("server {n} gained with three batches unapplied; the old guard: {fourth:?}"),
    })
}

/// `cut-and-replace` (M2r, M3, X3): A leads and appends two batches while
/// its links to other servers are cut; B leads and writes as many; the links
/// heal, A's tail is cut and B's entries commit; then A leads again. While
/// A is cut, every client message is lost, so the writes in A's tail come
/// back only once A leads again: B's writes are server code on B.
fn cut_and_replace<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("cut-and-replace", plant, opt)?;
    let a_srv = r.w().leader_of(0).expect("a leader");
    let (b, c, d) = (key(0, "b"), key(0, "c"), key(0, "d"));
    r.seed_row(0, a_srv, &b, obj())?;
    r.seed_row(0, a_srv, &c, obj())?;
    let now = r.e.now();
    r.e.cut_peers_now(a_srv, now + 30);
    let w1 = r.ask(0, a_srv, set(&b, Val::Int(1), Guard::None));
    r.judge(0, w1)?;
    r.ticks(1);
    let w2 = r.ask(0, a_srv, set(&key(0, "n1"), obj(), Guard::None));
    r.judge(0, w2)?;
    r.e.set_chaos(Chaos { ticks: 0, client_loss_per_1000: 1000, ..Chaos::CALM });
    r.until(40, "another server leads", |w| (0..SERVERS).any(|s| s != a_srv && w.leads(s, 0)))?;
    let b_srv = r.leader(0, Some(a_srv)).expect("another leader");
    let (s3, w3) = r.server_ask(b_srv, set(&c, Val::Int(3), Guard::None));
    r.appended(s3, w3)?;
    r.ticks(1);
    let (s4, w4) = r.server_ask(b_srv, set(&d, obj(), Guard::None));
    let i4 = r.appended(s4, w4)?;
    r.until(80, "A applied B's entries", |w| w.applied_of(a_srv, 0) >= i4)?;
    let cuts = r.w().counters.cuts_own;
    r.expect(cuts >= 1, "A cut its own tail")?;
    // A leads again.
    if !r.w().leads(a_srv, 0) {
        r.e.world_mut().transfer(0, a_srv);
    }
    r.until(40, "A leads again", |w| w.leads(a_srv, 0) && (0..SERVERS).all(|s| s == a_srv || !w.leads(s, 0)))?;
    let regains = r.w().counters.regains;
    r.expect(regains >= 1, "A won a leadership again after cutting its tail")?;
    r.e.set_chaos(Chaos { ticks: 0, ..Chaos::CALM });
    let w5 = r.ask(1, a_srv, set(&b, Val::Int(5), Guard::None));
    let fifth = r.judge(1, w5)?;
    r.done(1, w5, 40)?;
    r.done(0, w2, 80)?;
    Ok(ScenarioReport {
        name: r.name,
        what: format!(
            "A (server {a_srv}) cut its tail, B (server {b_srv}) replaced it; A leads again and judged {fifth:?}"
        ),
    })
}

/// `answer-timing` (X5, X6): a write and a refusal judged by a leader whose
/// links to other servers are cut: nothing may answer before it commits, and
/// both answer `unknown` when the leader steps down.
fn answer_timing<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("answer-timing", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let a = key(0, "a");
    let v0 = r.seed_row(0, l, &a, obj())?;
    let now = r.e.now();
    r.e.cut_peers_now(l, now + 40);
    let w1 = r.ask(0, l, set(&a, Val::Int(2), Guard::None));
    r.judge(0, w1)?;
    let stale = Version { epoch: 0, seq: v0.seq + 50 };
    let w2 = r.ask(0, l, set(&a, Val::Int(3), Guard::Version(stale)));
    let second = r.judge(0, w2)?;
    r.expect(matches!(second, Verdict::Conflict(_)), "the second write is refused")?;
    r.until(40, "the cut leader steps down", |w| !w.leads(l, 0))?;
    let copies = r.w().clients()[0].session.asks[ix64(w1)].copies;
    let (c1, _) = r.done(0, w1, 80)?;
    let after = r.w().clients()[0].session.asks[ix64(w1)].copies;
    r.expect(c1 == 0 && after > copies.max(1), "the write, told unknown, was sent again and landed")?;
    Ok(ScenarioReport {
        name: r.name,
        what: format!("leader {l} cut; its write and its refusal both went unknown; {after} copies"),
    })
}

/// `field-97` (X7): 110 field writes to one row, which the followers apply
/// from the log's bytes.
fn field_97<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("field-97", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let a = key(0, "a");
    r.seed_row(0, l, &a, obj())?;
    let mut last = 0;
    for i in 0..110 {
        last = r.ask(0, l, field(&a, "f", Val::Int(i)));
        if i % 4 == 3 {
            r.ticks(1);
        }
    }
    r.done(0, last, 80)?;
    let to = r.w().last_of(l, 0);
    r.until(20, "every copy applied the field writes", |w| (0..SERVERS).all(|s| w.applied_of(s, 0) >= to))?;
    Ok(ScenarioReport { name: r.name, what: String::from("110 field writes applied by every copy") })
}

/// `transfer-drop` (D1): a leader transfer starts, then a write is proposed,
/// and Raft drops it. The write is refused `moved`, naming the transfer's
/// target (`writer-judging.11`), and lands once the transfer ends.
fn transfer_drop<P: Path + Plantable>(plant: Plant, opt: StreamOption) -> Result<ScenarioReport, String> {
    let mut r = Run::<P>::new("transfer-drop", plant, opt)?;
    let l = r.w().leader_of(0).expect("a leader");
    let a = key(0, "a");
    r.seed_row(0, l, &a, obj())?;
    let t = (l + 1) % SERVERS;
    let now = r.e.now();
    // The transferee is cut, so the transfer stays open until it times out.
    r.e.cut_now(t, now + 30);
    r.e.world_mut().transfer(0, t);
    let w1 = r.ask(0, l, set(&a, Val::Int(7), Guard::None));
    r.judge(0, w1)?;
    r.ticks(2);
    let dropped = r.w().counters.dropped;
    r.expect(dropped >= 1, "Raft dropped a proposal")?;
    let s = r.session(0);
    let mine = |a: &&AnswerOut| a.answer.session == s && a.answer.link_ask == w1;
    let first = r.w().drop_answers().iter().find(mine).map(|a| (a.answer.code, a.answer.leader));
    r.expect(first == Some((MOVED, Some(t))), "the dropped write was refused moved, naming the target")?;
    let (code, _) = r.done(0, w1, 80)?;
    r.expect(code == 0, "the write landed once the transfer ended")?;
    Ok(ScenarioReport {
        name: r.name,
        what: format!(
            "{dropped} proposals dropped during the transfer; the write was refused moved, naming server {t}, then landed"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lead_path::ModelPath;

    fn c1() -> StreamOption {
        StreamOption::parse("ka-c1").expect("a candidate")
    }

    #[test]
    fn each_plant_fails_its_scenarios_with_a_monitor_of_its_row() {
        extern crate std;
        use crate::lead::PLANTS;
        use alloc::string::ToString;
        let mut runs = 0;
        let kag = StreamOption::parse("kag-c0").expect("a candidate");
        let kbg = StreamOption::parse("kbg-c0").expect("a candidate");
        for opt in [StreamOption::CONTROL, c1(), kag, kbg] {
            for row in PLANTS.iter().filter(|r| Plant::BUILT.contains(&r.plant) && r.plant.applies(opt)) {
                for name in row.scenarios {
                    let got = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
                        scenario::<ModelPath>(name, row.plant, opt)
                    }));
                    let Err(p) = got else { panic!("{} on {name}: not caught", row.id) };
                    let msg = p.downcast_ref::<String>().cloned().unwrap_or_else(|| "?".to_string());
                    let m = msg.strip_prefix("monitor: ").and_then(|r| r.split(':').next()).unwrap_or("");
                    assert!(row.monitors.contains(&m), "{} on {name}: caught by {msg}, outside its row", row.id);
                    runs += 1;
                }
            }
        }
        assert_eq!(
            runs,
            28 + 33 + 33 + 29,
            "the built plants name 28 scenario runs for K-a with C0, 33 with C1, 33 for K-a-gap, 29 for K-b-gap"
        );
    }

    #[test]
    fn every_scenario_passes_with_no_plant() {
        let kag = StreamOption::parse("kag-c0").expect("a candidate");
        let kbg = StreamOption::parse("kbg-c0").expect("a candidate");
        for opt in [StreamOption::CONTROL, c1(), kag, kbg] {
            for name in SCENARIOS {
                let r = scenario::<ModelPath>(name, Plant::None, opt);
                assert!(r.is_ok(), "{name}: {r:?}");
            }
        }
    }

    #[test]
    fn the_call_behind_path_costs_nothing_under_the_control_and_waits_under_c1() {
        let a = call_behind::<ModelPath>(StreamOption::CONTROL).expect("the path runs");
        assert_eq!(a.cost(), 0, "{a:?}");
        let b = call_behind::<ModelPath>(c1()).expect("the path runs");
        assert!(b.p.commits > 1 && b.q.commits == 1, "the write to p waits for the call; q does not: {b:?}");
    }

    #[test]
    fn under_kbg_c0_the_call_counts_at_its_end_and_later_asks_wait_for_it() {
        // K-b-gap with C0: the take logs no record and moves no mark; the
        // asks behind the call name its number as their number before and
        // are refused `gap` until its end record is in the log end.
        let kbg = StreamOption::parse("kbg-c0").expect("a candidate");
        assert!(kbg.built());
        let mut r = Run::<ModelPath>::new("kbg", Plant::None, kbg).expect("a run");
        let l = r.w().leader_of(0).expect("a leader");
        let p = key(0, "a");
        let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(p.clone()), pick: 1 };
        let c = r.call(0, l, two);
        let w = r.ask(0, l, set(&p, Val::Int(1), Guard::None));
        assert_eq!(r.done(0, c, 80).expect("the call answers").0, 0, "the call answers ok");
        assert_eq!(r.done(0, w, 80).expect("the write answers").0, 0, "the write answers ok");
        let s = r.session(0);
        let verdicts: Vec<Verdict> =
            r.w().notes().iter().filter(|n| n.session == s && n.link_ask == w).map(|n| n.verdict).collect();
        assert!(verdicts.len() >= 2 && verdicts[0] == Verdict::Gap, "{verdicts:?}");
        assert!(matches!(verdicts.last(), Some(Verdict::Taken(_))), "{verdicts:?}");
        let ended = r.w().tally().calls_taken;
        assert_eq!(ended, 1, "one call taken");
        r.finish().expect("the run settles");
        // The order holds: the write's change comes after both of the call's.
        assert_eq!(r.w().order.after_definite, 0, "{:?}", r.w().order);
    }

    #[test]
    fn under_kbg_c0_s04_takes_a_hand_in_under_its_calls_number() {
        // Planted mistake s04's K-b form (models/call-stream's s04): the
        // hand-in carries its call's stream and number and meets the take
        // rule. Under K-b the call's number is not in the log until its end
        // record, so the first hand-in is taken under it and moves the mark.
        // The plain model puts it in the slot leader's stream, so `judge` or
        // `append` sees it at once (here `append`: the record's stream; on
        // seeded `calls`, `judge`). With only K-a's form (a repeat, dropped)
        // s04 changed nothing under K-b, and no seed of `calls` caught it.
        extern crate std;
        use alloc::string::ToString;
        let kbg = StreamOption::parse("kbg-c0").expect("a candidate");
        let got = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
            scenario::<ModelPath>("call-behind", Plant::S04, kbg)
        }));
        let Err(p) = got else { panic!("s04 changed nothing under kbg-c0") };
        let msg = p.downcast_ref::<String>().cloned().unwrap_or_else(|| "?".to_string());
        assert!(msg.starts_with("monitor: judge:") || msg.starts_with("monitor: append:"), "{msg}");
    }

    #[test]
    fn a_copy_of_a_call_that_ended_is_a_repeat_answered_from_its_kept_record() {
        // The schedule planted mistake s17 made on `links` (seed 4), by hand:
        // a copy of a call that ran to its end comes to the leader again
        // (there, a relay had answered `retry`), judged in a step whose batch
        // already holds a record. The call's end record has committed, so its
        // kept answer (`skipped`) goes at once: the `answers` monitor once
        // read every `skipped` as resting on the judged log end.
        let kbg = StreamOption::parse("kbg-c0").expect("a candidate");
        let mut r = Run::<ModelPath>::new("late-copy", Plant::None, kbg).expect("a run");
        let l = r.w().leader_of(0).expect("a leader");
        let (p, q) = (key(0, "a"), key(0, "b"));
        let empty = Call { method: Method::Empty, path: Some(p.clone()), other: None, pick: 0 };
        let c = r.call(1, l, empty);
        assert_eq!(r.done(1, c, 80).expect("the call answers").0, 0, "the call answers ok");
        r.ticks(5);
        let w = r.ask(0, l, set(&q, Val::Int(1), Guard::None));
        let now = r.e.now();
        r.e.world_mut().client_session(1).again(u32::try_from(c).expect("a link ask"), now);
        let s1 = r.session(1);
        let second = |w: &World<ModelPath>| {
            w.notes().iter().find(|n| n.session == s1 && n.link_ask == c && n.copy == 1).cloned()
        };
        r.until(20, "the second copy judged", |w| second(w).is_some()).expect("judged");
        let n = second(r.w()).expect("judged");
        assert_eq!(n.verdict, Verdict::Repeat, "{n:?}");
        let s0 = r.session(0);
        let first = r.w().notes().iter().position(|n| n.session == s0 && n.link_ask == w).expect("the write judged");
        let copy = r.w().notes().iter().position(|n| n.session == s1 && n.link_ask == c && n.copy == 1).expect("found");
        assert!(first < copy, "the write is judged first in that step");
        assert_eq!(r.done(0, w, 40).expect("the write answers").0, 0);
        r.finish().expect("the run settles");
        // The world counted that copy: a call ask judged a repeat, and a
        // copy of a call a leader took.
        assert_eq!((r.w().call_repeats, r.w().call_repeats_taken()), (1, 1));
    }

    #[test]
    fn a_copy_of_a_running_call_waits_and_the_run_keeps_what_it_was_taken_with() {
        // The schedule planted mistake s17 made on `links` (seed 3), by hand:
        // a second copy of a call comes while its run is live; it waits for
        // the run's answer (`new:call.table`, read under `stream-numbers.8`).
        // It names a later floor than the copy taken, since the write before
        // the call has answered since; the end record holds the floor of the
        // copy taken. The path once took the whole later copy, and the
        // `append` monitor fired.
        let kbg = StreamOption::parse("kbg-c0").expect("a candidate");
        let mut r = Run::<ModelPath>::new("copy-waits", Plant::None, kbg).expect("a run");
        let l = r.w().leader_of(0).expect("a leader");
        let p = key(0, "a");
        let w = r.ask(1, l, set(&p, Val::Int(1), Guard::None));
        let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(p.clone()), pick: 1 };
        let c = r.call(1, l, two);
        r.e.world_mut().hold_hands(l, true);
        assert_eq!(r.done(1, w, 40).expect("the write answers").0, 0);
        r.until(40, "the call runs", |w| w.runs_at(l) >= 1).expect("runs");
        let now = r.e.now();
        r.e.world_mut().client_session(1).again(u32::try_from(c).expect("a link ask"), now);
        let s1 = r.session(1);
        let second = |w: &World<ModelPath>| {
            w.notes().iter().find(|n| n.session == s1 && n.link_ask == c && n.copy == 1).cloned()
        };
        r.until(20, "the second copy judged", |w| second(w).is_some()).expect("judged");
        assert_eq!(second(r.w()).expect("judged").verdict, Verdict::Waits);
        // A copy that waits is counted with those judged a repeat: it is
        // at or below its stream's mark. Under `kbg-c0` a call's record is
        // logged at its end, so the world knows the take only then: the
        // second count is read at the run's end.
        assert_eq!((r.w().call_repeats, r.w().call_repeats_taken()), (1, 0));
        r.e.world_mut().hold_hands(l, false);
        assert_eq!(r.done(1, c, 80).expect("the call answers").0, 0, "the call answers ok, to its latest copy");
        r.finish().expect("the run settles");
        assert_eq!((r.w().call_repeats, r.w().call_repeats_taken()), (1, 1), "a copy of a call a leader took");
    }

    #[test]
    fn on_the_kernels_path_a_copy_of_a_call_a_leader_took_is_in_both_counts() {
        // The second count of the kernel's record (models/leader-path, the
        // frame's (m)) must be able to count. No seed of this world sends a
        // copy of a call a leader took, so the copy is sent by hand, as the
        // relay of planted mistake s17 would make a client send it. On the
        // kernel's path, under the pick: the leader takes a call, and a
        // second copy comes while its run is live. The kernel builds no
        // table of running calls, so the copy is a repeat. It is a call ask
        // judged a repeat, the first count, and a copy of a call a leader
        // took, the second.
        use crate::lead_kernel::KernelPath;
        let kag = StreamOption::parse("kag-c0").expect("the pick");
        let mut r = Run::<KernelPath>::new("copy-taken", Plant::None, kag).expect("a run");
        let l = r.w().leader_of(0).expect("a leader");
        let p = key(0, "a");
        let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(p.clone()), pick: 1 };
        let c = r.call(1, l, two);
        r.e.world_mut().hold_hands(l, true);
        r.until(40, "the call runs", |w| w.runs_at(l) >= 1).expect("runs");
        assert_eq!((r.w().call_repeats, r.w().call_repeats_taken()), (0, 0), "the take itself is no repeat");
        let now = r.e.now();
        r.e.world_mut().client_session(1).again(u32::try_from(c).expect("a link ask"), now);
        let s1 = r.session(1);
        let second = |w: &World<KernelPath>| {
            w.notes().iter().find(|n| n.session == s1 && n.link_ask == c && n.copy == 1).cloned()
        };
        r.until(20, "the second copy judged", |w| second(w).is_some()).expect("judged");
        assert_eq!(second(r.w()).expect("judged").verdict, Verdict::Repeat);
        assert_eq!((r.w().call_repeats, r.w().call_repeats_taken()), (1, 1));
        let _ = r.done(1, c, 40).expect("the copy is answered");
        r.e.world_mut().hold_hands(l, false);
        r.finish().expect("the run settles");
        assert_eq!((r.w().call_repeats, r.w().call_repeats_taken()), (1, 1), "read at the run's end");
    }

    #[test]
    fn with_the_table_dial_off_a_copy_of_a_running_call_is_a_repeat_in_the_path_and_the_plain_model_alike() {
        // The table dial (`Config::call_table`; the kernel's design, 5.3),
        // under the two options that log a take record, the pick and the
        // control. A second copy of a call comes while its run is live. With
        // the dial on, as every configuration has it, the copy waits for the
        // run's answer, which goes to it. With the dial off the path and the
        // plain model both skip that one check: the copy is a repeat, told
        // the take record's `skipped`. The world holds the two in lockstep
        // at each judgement and each answer, so a run that settles shows
        // them alike.
        let kag = StreamOption::parse("kag-c0").expect("the pick");
        for opt in [kag, StreamOption::CONTROL] {
            for table in [true, false] {
                let cfg = Config { call_table: table, ..script_config("copy-dial") };
                let mut r = Run::<ModelPath>::with("copy-dial", Plant::None, opt, cfg).expect("a run");
                assert_eq!(r.w().call_table(), table, "the world runs the dial its configuration gives");
                let l = r.w().leader_of(0).expect("a leader");
                let p = key(0, "a");
                let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(p.clone()), pick: 1 };
                let c = r.call(1, l, two);
                r.e.world_mut().hold_hands(l, true);
                r.until(40, "the call runs", |w| w.runs_at(l) >= 1).expect("runs");
                let now = r.e.now();
                r.e.world_mut().client_session(1).again(u32::try_from(c).expect("a link ask"), now);
                let s1 = r.session(1);
                let second = |w: &World<ModelPath>| {
                    w.notes().iter().find(|n| n.session == s1 && n.link_ask == c && n.copy == 1).cloned()
                };
                r.until(20, "the second copy judged", |w| second(w).is_some()).expect("judged");
                let verdict = second(r.w()).expect("judged").verdict;
                if table {
                    assert_eq!(verdict, Verdict::Waits, "{opt:?}");
                    r.e.world_mut().hold_hands(l, false);
                    assert_eq!(r.done(1, c, 80).expect("the call answers").0, 0, "{opt:?}: ok, to its latest copy");
                } else {
                    assert_eq!(verdict, Verdict::Repeat, "{opt:?}");
                    let _ = r.done(1, c, 40).expect("the copy is answered");
                    let st = r.w().clients()[ix(1)].session.asks[ix64(c)].status;
                    assert!(matches!(st, Status::Done { code: 0, skipped: true, .. }), "{opt:?}: {st:?}");
                    r.e.world_mut().hold_hands(l, false);
                }
                r.finish().expect("the run settles");
            }
        }
    }

    #[test]
    fn the_order_monitor_sees_a_break_that_applies_after_its_answer() {
        // Under the control a write made behind a call to its partition is
        // taken between the call's take record and its hand-ins. Every copy
        // holds its applies, so the call's `ok` reaches the client before
        // the plain fold has applied any of it: the break must still count.
        let mut r = Run::<ModelPath>::new("order-late", Plant::None, StreamOption::CONTROL).expect("a run");
        let l = r.w().leader_of(0).expect("a leader");
        let p = key(0, "a");
        r.hold(0);
        let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(p.clone()), pick: 1 };
        let c = r.call(0, l, two);
        let w = r.ask(0, l, set(&p, Val::Int(1), Guard::None));
        assert_eq!(r.done(0, c, 80).expect("the call answers").0, 0, "the call answers ok");
        assert_eq!(r.done(0, w, 80).expect("the write answers").0, 0, "the write answers ok");
        assert_eq!(r.w().order.after_definite, 0, "nothing applied yet, so nothing seen yet");
        r.finish().expect("the run settles");
        assert!(r.w().order.after_definite >= 1, "the break counts once applied: {:?}", r.w().order);
    }

    fn caught_by(name: &str, plant: Plant, opt: StreamOption) -> String {
        extern crate std;
        use alloc::string::ToString;
        let got = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| scenario::<ModelPath>(name, plant, opt)));
        let Err(p) = got else { panic!("{plant:?} on {name}: not caught: {got:?}") };
        let msg = p.downcast_ref::<String>().cloned().unwrap_or_else(|| "?".to_string());
        msg.strip_prefix("monitor: ").and_then(|r| r.split(':').next()).unwrap_or("").to_string()
    }

    #[test]
    fn s19_is_built_and_first_caught_by_a_monitor_of_its_row() {
        // Decision E8: the plain model holds `stream-numbers.16` (the page's
        // `call.busy`), so the s19 row is read with `judge`, by the page's
        // own rule for rows.
        let kag = StreamOption::parse("kag-c0").expect("a candidate");
        assert!(Plant::BUILT.contains(&Plant::S19), "s19 is built");
        let row = Plant::S19.row().expect("a row");
        let m = caught_by("call-behind", Plant::S19, kag);
        assert!(row.monitors.contains(&m.as_str()), "s19 on call-behind: caught by {m}, outside its row");
    }

    #[test]
    fn s09_under_kag_lets_an_ask_made_inside_the_running_call_pass_the_retry() {
        // Decision E10: the first form's exemption reads a field naming the
        // ask's call, in the path's retry check (`stream-numbers.16`) and the
        // plain model's alike. `nested`: a call on p whose handler calls
        // `sell` on p from inside it. The exemption lets that ask pass; with
        // no exemption (s13) it is refused `retry` for good.
        let kag = StreamOption::parse("kag-c0").expect("a candidate");
        let r = scenario::<ModelPath>("nested", Plant::S09, kag);
        assert!(r.is_ok(), "s09 on nested: {r:?}");
        assert_eq!(caught_by("nested", Plant::S13, kag), "finish");
        for name in ["chain", "nest-pipe", "nest-cross"] {
            assert_eq!(caught_by(name, Plant::S09, kag), "finish", "s09 on {name}");
        }
    }

    #[test]
    fn a_handler_program_awaits_what_the_page_says() {
        let p = key(0, "a");
        let mut none = |_: &Key| None;
        let two = Call { method: Method::Two, path: Some(p.clone()), other: Some(key(0, "c")), pick: 1 };
        assert!(handler_step(&two, &p, 0, &mut none).awaits);
        assert!(matches!(handler_step(&two, &p, 1, &mut none).acts.last(), Some(Act::End(_))));
        let s = sell(&p, 1);
        let v = Version { epoch: 0, seq: 7 };
        let step = handler_step(&s, &p, 0, &mut |_| Some((v, Vec::new())));
        let Act::Write(c) = &step.acts[0] else { panic!("sell writes first") };
        assert_eq!(c.guard, Guard::Version(v), "sell's guard is the version it read");
        let t = Call { method: Method::Throw, path: Some(p.clone()), other: None, pick: 1 };
        assert_eq!(handler_step(&t, &p, 0, &mut none).acts.last(), Some(&Act::Throw));
    }
}
