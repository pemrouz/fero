//! The line of a server of several kernel threads, replayed (spec/SHELL.md
//! 2.15): the hub's calls ([`kernel::hub::Line`]) run again over the
//! front's record of them (tape kind 24), each part's result taken in order
//! from the replay of the thread it went to. So what the main thread was
//! handed is worked out again from the tapes alone, and a part no replay
//! made, or one left over, is a fault.
//!
//! Each thread's tape is first replayed alone, as [`crate::replay`] does.
//! What its steps gave the hub ([`Stepped`]) is kept: the line's own events
//! and the hand-offs only the hub makes, in the tape's order. The front's
//! replay also gives its record of the calls, with the links it saw end
//! before each ([`Front`]), which the hub forgets as the world's did.
//!
//! A real life's line view is made the same way (spec/SHELL.md 2.15;
//! [`line_view`]). A hard kill loses the last buffer of each thread's
//! tape, so a part a thread's own cut tape held is missing: the life's line
//! view then ends at that call, and says so. A part missing from a tape
//! that lost nothing is a fault, and so is a part that is not what the hub
//! asks for.
//!
//! Which thread an open's groups go to is worked out again too, by the
//! hub's own rule ([`Seats`]) over the opens and closes of the front's
//! record: a part of an open is looked for on that thread alone.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use kernel::hub::{Ask, Door, Got, Line, Part, Seats};
use kernel::{Known, NodeOut};
use wire::line::call;
use wire::tape::{self, Event, Hand};

use crate::full::Setting;
use crate::full_threads::{body_of, hand};
use crate::num::{ix, ix64, len64};
use crate::replay::{line_record, read_segments, replay_life, rows_of, said, At, Calls, Opts, Viewed, Views};

/// The parts a thread's steps took of the line's calls, in order: what each
/// was asked and what it gave.
#[derive(Debug, Default)]
pub(crate) struct Stepped(VecDeque<(Ask, Got)>);

impl Stepped {
    /// One step of the thread, its event `e`, whole in `raw`: kept when it
    /// was a part of a line call.
    pub(crate) fn stepped(&mut self, e: &Event<'_>, raw: &[u8], out: &NodeOut, room: &[u8]) {
        // None when `line` is the bytes a read needs past its room.
        let of = |size: u64| if out.line <= size { &room[..ix64(out.line)] } else { &[][..] };
        let mut filled: &[u8] = &[];
        let ask = match e {
            Event::HandIn(entries) => Ask::HandIn(entries.to_vec()),
            Event::Sub { message, .. } => Ask::Sub(message.to_vec()),
            Event::Health { room: size } => {
                filled = of(*size);
                Ask::Health { room: *size }
            }
            Event::Read { resource, form, operands, room: size } => {
                filled = of(*size);
                Ask::Read { resource: *resource, form: *form, operands: operands.to_vec(), room: *size }
            }
            Event::Step { resource, group, asks, room: size } => {
                filled = of(*size);
                Ask::Step { resource: *resource, group: *group, asks: asks.to_vec(), room: *size }
            }
            Event::Listen { resource, on, fields } => {
                Ask::Listen { resource: *resource, on: *on, fields: fields.to_vec() }
            }
            Event::Hand(
                Hand::Lapses { .. }
                | Hand::Open { .. }
                | Hand::Close { .. }
                | Hand::Fresh { .. }
                | Hand::Gather
                | Hand::Taken,
            ) => Ask::Hand(body_of(raw).to_vec()),
            _ => return,
        };
        let got = Got { line: out.line, filled: filled.to_vec(), items: out.items.clone(), cuts: out.cuts.clone() };
        self.0.push_back((ask, got));
    }
}

/// Whether a part is a gather (form 12).
fn gathers(ask: &Ask) -> bool {
    matches!(ask, Ask::Hand(body) if hand(body) == Hand::Gather)
}

/// A part in words, by its kind and not its bytes.
fn words(ask: &Ask) -> String {
    let what = match ask {
        Ask::HandIn(_) => "a hand-in",
        Ask::Sub(_) => "a call 3's message",
        Ask::Health { .. } => "a read of its health",
        Ask::Read { form, .. } => return format!("a read in form {form}"),
        Ask::Step { .. } => "a step's questions",
        Ask::Listen { .. } => "a listen",
        Ask::Hand(body) => match hand(body) {
            Hand::Gather => "a gather",
            Hand::Taken => "a take's form 25",
            Hand::Open { .. } => "an open",
            Hand::Close { .. } => "a close",
            Hand::Fresh { .. } => "a fresh point",
            Hand::Lapses { .. } => "an open's lapses",
            _ => "a hand-off no line call makes",
        },
    };
    String::from(what)
}

/// One line call as the front's tape records it: its input's number in the
/// life, its number in SHAPES 10.1, its input, the threads a take gathered,
/// and the links the front had seen end since the call before.
#[derive(Debug)]
struct Call {
    n: u64,
    call: u8,
    input: Vec<u8>,
    threads: Vec<u64>,
    downs: Vec<u32>,
    /// What the tape says it gave: whether its bytes are there, and the
    /// event.
    gave: Option<(bool, Vec<u8>)>,
}

/// The front's record of the line's calls, in order.
#[derive(Debug, Default)]
pub(crate) struct Front {
    calls: Vec<Call>,
    downs: Vec<u32>,
}

impl Front {
    /// One step of the front, its input's number `n`.
    pub(crate) fn stepped(&mut self, e: &Event<'_>, n: u64, out: &NodeOut) {
        match e {
            Event::Called { call, input, threads } => self.calls.push(Call {
                n,
                call: *call,
                input: input.to_vec(),
                threads: tape::rising(threads).collect(),
                downs: core::mem::take(&mut self.downs),
                gave: None,
            }),
            Event::LinkDown { link } => self.downs.push(*link),
            _ => {}
        }
        self.downs.extend(out.closed.iter().map(|c| c.0));
    }
}

/// How a thread's tape ends (RECORDER 2.4): a clean stop puts a digest
/// last, so a tape without one lost its end to a hard kill.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum End {
    /// No digest last.
    #[default]
    Cut,
    /// A digest the steps put there at their spacing: a clean stop's when
    /// no tape of the life is cut, and else a kill's by chance, since a
    /// kill cuts them all.
    Spaced,
    /// The same, on a tape that names a row its journal lacks
    /// ([`Viewed::ahead`]): a kill's when another tape of the life is cut,
    /// and else a fault, since a clean stop writes every row first.
    Ahead,
    /// A clean stop's own.
    Stopped,
}

/// What one thread's replay gave the hub: its parts of the line's calls,
/// the front's record of them (every other thread's is empty), and how its
/// tape ends.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    steps: Stepped,
    front: Front,
    pub(crate) end: End,
}

impl Parts {
    /// One step of the thread: its event `e`, whole in `raw`, its number
    /// `n` in the life, and what it gave, a read's bytes in `room`.
    pub(crate) fn stepped(&mut self, e: &Event<'_>, raw: &[u8], n: u64, out: &NodeOut, room: &[u8]) {
        self.steps.stepped(e, raw, out, room);
        self.front.stepped(e, n, out);
    }

    /// What the front's tape says the line call before gave, `event`, with
    /// its bytes or without.
    pub(crate) fn gave(&mut self, bytes: bool, event: &[u8]) {
        if let Some(c) = self.front.calls.last_mut() {
            c.gave = Some((bytes, event.to_vec()));
        }
    }
}

/// Whether the tape says of call `c` what the hub's replay `given` in
/// `room`: nothing for a call that gave nothing, and on a tape that says
/// it of no call, as a world's. The `last` may have lost it.
fn said_so(c: &Call, given: u64, room: &[u8], (told, last): (bool, bool)) -> bool {
    let says = given > 0 && call::said(c.call);
    let Some((whole, event)) = &c.gave else { return !says || !told || last };
    let bytes = (*whole && c.call != call::OPEN).then(|| &room[..ix64(given)]);
    let mut again = Vec::new();
    tape::put_event(&mut again, &Event::Gave { call: c.call, gave: given, bytes });
    says && again == *event
}

/// Why the line's calls cannot be replayed past one.
enum Stop {
    /// The hub and the tapes do not agree.
    Wrong(String),
    /// A tape of the life lost its end, and this call's part with it.
    Lost(String),
}

/// The threads as the hub's calls ask them, each answered from its replay.
/// Once a call cannot be answered (`stop`), the rest of it is given
/// nothing, and no call is made after it.
struct Replayed {
    threads: Vec<Stepped>,
    /// Whether each thread's tape lost its end.
    lost: Vec<bool>,
    /// The call under way, and the threads its record says it gathered.
    call: u8,
    gathered: Vec<u64>,
    /// Where the life's groups sit.
    seats: Seats,
    /// The threads of the open under way whose next part it is, and whether
    /// the call under way is the last on the front's tape.
    opening: Vec<u64>,
    last: bool,
    stop: Option<Stop>,
}

impl Replayed {
    /// The body of the hand-off waiting at thread `t`, `past` parts from its
    /// next, when that part is one; past a take made ahead, as [`part`]
    /// reads it.
    ///
    /// [`part`]: Replayed::part
    fn next_hand(&self, t: u64, past: u32) -> Option<Hand<'_>> {
        let parts = &self.of(t)?.0;
        let ahead = u32::from(parts.front().is_some_and(|(a, _)| gathers(a)));
        match parts.get(ix(past + ahead))? {
            (Ask::Hand(body), _) => Some(hand(body)),
            _ => None,
        }
    }

    /// Thread `t`'s parts; none for a number no thread of the life has,
    /// which may not fit a machine's word.
    fn of(&self, t: u64) -> Option<&Stepped> {
        self.threads.iter().zip(0u64..).find(|(_, k)| *k == t).map(|(s, _)| s)
    }

    /// The call under way stops at its first trouble.
    fn wrong(&mut self, why: String) {
        self.stop.get_or_insert(Stop::Wrong(why));
    }

    /// A part no tape holds: lost with a tape's end, or a fault.
    fn missing(&mut self, lost: bool, why: String) {
        self.stop.get_or_insert(if lost { Stop::Lost(why) } else { Stop::Wrong(why) });
    }

    /// One part's answer, from the replay of its thread.
    fn part(&mut self, p: &Part) -> Got {
        if self.stop.is_some() {
            return Got::default();
        }
        // A number past the threads' may not fit a machine's word.
        let of = self.threads.iter_mut().zip(0u64..).find(|(_, t)| *t == p.thread).map(|(t, _)| t);
        // A take made ahead sits on its thread's tape before the parts of
        // the calls before its take (spec/ROWSTORE.md part 2): another part
        // is the one behind it.
        let next = of.map(|t| {
            let ahead = !gathers(&p.ask) && t.0.front().is_some_and(|(a, _)| gathers(a));
            if ahead {
                t.0.remove(1)
            } else {
                t.0.pop_front()
            }
        });
        match next {
            Some(Some((ask, got))) if ask == p.ask => got,
            Some(Some((ask, _))) => {
                let (was, now) = (words(&ask), words(&p.ask));
                let other = if was == now { " of other bytes" } else { "" };
                self.wrong(format!("thread {} was asked {was}, and the hub asks it {now}{other}", p.thread));
                Got::default()
            }
            _ => {
                let lost = (0u64..).zip(&self.lost).any(|(t, lost)| t == p.thread && *lost);
                self.missing(lost, format!("thread {}'s tape holds no part for it, {}", p.thread, words(&p.ask)));
                Got::default()
            }
        }
    }
}

impl Door for Replayed {
    /// The front's own replay held the record to its tape.
    fn record(&mut self, call: u8, _input: &[u8], threads: &[u64]) {
        if call != self.call || threads != self.gathered {
            let (tape, of) = (self.call, self.gathered.clone());
            self.wrong(format!(
                "the hub records call {call} of threads {threads:?}, and the tape call {tape} of {of:?}"
            ));
        }
    }

    fn step(&mut self, parts: Vec<Part>) -> Vec<Got> {
        parts.iter().map(|p| self.part(p)).collect()
    }

    fn woken(&mut self) -> Vec<u64> {
        self.gathered.clone()
    }

    fn threads(&mut self) -> Vec<u64> {
        (0..=self.seats.made()).collect()
    }

    /// The threads the hub's rule gives the resource's groups, each held to
    /// its tape: the open is its next part. Lost when that thread's tape
    /// lost its end with no part left before it; or when the life has no
    /// such thread, the call that places it (the open, or the take that
    /// took the front's kind 14) is the last of a front's tape that lost
    /// its end, and so the kill came before the thread was made.
    fn place(&mut self, number: u64, name: &str, id: [u8; 16]) -> [u64; 2] {
        let threads = self.seats.open(number, name).threads;
        self.opening.clear();
        for (g, t) in (0u16..).zip(threads) {
            let hand = self.next_hand(t, 0);
            if matches!(hand, Some(Hand::Open { resource, group, id: i, .. }) if resource == number && group == g && i == id)
            {
                self.opening.push(t);
                continue;
            }
            let lost = match self.of(t) {
                Some(s) => s.0.is_empty() && (0u64..).zip(&self.lost).any(|(k, lost)| k == t && *lost),
                None => self.last && self.lost.first() == Some(&true),
            };
            self.missing(lost, format!("thread {t}'s next part does not open group {g} of {name}"));
        }
        threads
    }

    fn unplace(&mut self, number: u64) {
        self.seats.close(number);
    }

    /// What form 4 told the threads this open goes to, behind its open. With
    /// none, empty lists: no thread was told, as when each holds an open
    /// group already (spec/SHELL.md 2.15), or the parts then say what is
    /// missing.
    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>) {
        let told = self.opening.iter().find_map(|t| match self.next_hand(*t, 1) {
            Some(Hand::Lapses { lapsed, waiting }) => {
                Some((tape::sessions(lapsed).collect(), tape::sessions(waiting).collect()))
            }
            _ => None,
        });
        told.unwrap_or_default()
    }

    /// The journal thread's, which no tape holds: call 4's answer is not
    /// replayed.
    fn durable(&mut self) -> u64 {
        0
    }
}

/// The line's calls of a life of several threads run again over the front's
/// record of them, `threads[t]` what thread `t`'s replay gave: the life's
/// line view, laid out as [`replay_views`] lays it, put after what `view`
/// holds. `ids` are the life's front's (`NodeOpts.ids`), which the hub
/// opens with at once. `most` is the most threads that hold groups, none
/// under `group`.
/// When it ends before the front's record does, or when parts are left
/// over, because a tape of the life lost its end: why.
fn hub(
    ids: &[Known<'_>],
    most: Option<u64>,
    threads: Vec<Parts>,
    view: &mut Vec<u8>,
) -> Result<Option<String>, String> {
    let cut = threads.iter().any(|t| t.end == End::Cut);
    if let Some(t) = threads.iter().position(|t| !cut && t.end == End::Ahead) {
        return Err(format!("thread {t}'s tape names a row its journal lacks, and no tape of the life lost its end"));
    }
    let lost: Vec<bool> = threads.iter().map(|t| cut && t.end != End::Stopped).collect();
    let (mut steps, mut calls) = (Vec::with_capacity(threads.len()), Vec::new());
    for (t, p) in (0u32..).zip(threads) {
        steps.push(p.steps);
        if t == 0 {
            calls = p.front.calls;
        }
    }
    let mut line = Line::new(ids);
    let (gathered, opening, seats) = (Vec::new(), Vec::new(), Seats::new(most));
    let mut door = Replayed { threads: steps, lost, call: 0, gathered, seats, opening, last: false, stop: None };
    let mut room = Vec::new();
    let told = calls.iter().any(|c| c.gave.is_some());
    let mut calls = calls.into_iter().peekable();
    while let Some(c) = calls.next() {
        door.last = calls.peek().is_none();
        for link in &c.downs {
            line.router.down(*link);
        }
        (door.call, door.gathered) = (c.call, c.threads.clone());
        let e = tape::called(c.call, &c.input).map_err(|b| format!("input {}: {b:?}", c.n))?;
        let size = e.room().unwrap_or(0);
        if len64(&room) < size {
            room.resize(ix64(size), 0);
        }
        let given = line.call(c.call, &c.input, &mut room[..ix64(size)], &mut door);
        match door.stop {
            None => {}
            Some(Stop::Wrong(why)) => return Err(format!("input {}, call {}: {why}", c.n, c.call)),
            Some(Stop::Lost(why)) => {
                return Ok(Some(format!(
                    "a tape of the life lost its end: the line view ends before input {}, call {}: {why}",
                    c.n, c.call
                )))
            }
        }
        if !said_so(&c, given, &room, (told, door.last)) {
            return Err(format!("input {}, call {}: it gives {given}, and the tape says otherwise", c.n, c.call));
        }
        line_record(view, tape::call_kind(c.call).unwrap_or(0), c.n, given, &room);
    }
    // A take made ahead that no take took is no part left over.
    let left = (0u32..).zip(&door.threads).find_map(|(t, s)| {
        let first = &s.0.front()?.0;
        (s.0.len() > 1 || !gathers(first)).then(|| (t, s.0.len(), words(first)))
    });
    match left {
        // A thread is made for an open alone.
        None => match (door.seats.made() + 1..len64(&door.threads)).next() {
            None => Ok(None),
            Some(t) if door.lost.first() == Some(&true) => {
                Ok(Some(format!("the front's tape lost its end: thread {t} was made past it")))
            }
            Some(t) => Err(format!("thread {t} was made, and no open puts a group on it")),
        },
        Some((t, n, first)) if door.lost.first() == Some(&true) => {
            Ok(Some(format!("the front's tape lost its end: thread {t} took {n} parts past it, the first {first}")))
        }
        Some((t, n, first)) => Err(format!("thread {t}: {n} parts no line call asked for, the first {first}")),
    }
}

/// A real life's line view, from its threads' replays, `threads[t]` thread
/// `t`'s ([`crate::replay::replay_made_views`]), and why it ends early or
/// leaves parts over, when a hard kill lost a tape's end (spec/SHELL.md
/// 2.15). `ids` are the life's front's (`NodeOpts.ids`); `most` is the most
/// threads that groups of the life shared, none under `group`. A life of
/// one thread's is its replay's.
///
/// # Errors
/// What the hub and the tapes do not agree on.
///
/// # Panics
/// Where the hub panics: a call no Node of one thread would take; and a
/// `most` under 2.
pub fn line_view(
    ids: &[Known<'_>],
    most: Option<u64>,
    mut threads: Vec<Viewed>,
) -> Result<(Vec<u8>, Option<String>), String> {
    let mut view = threads.first_mut().map(|t| core::mem::take(&mut t.line)).unwrap_or_default();
    let parts = threads.into_iter().map(|t| t.parts).collect();
    let end = hub(ids, most, parts, &mut view)?;
    Ok((view, end))
}

/// The most threads that groups share under `setting`; none when they do
/// not.
fn most(setting: Setting) -> Option<u64> {
    match setting {
        Setting::Shared(n) => Some(u64::from(n)),
        Setting::One | Setting::Group => None,
    }
}

/// Replays each thread's tape of life `life`, thread 0's first, as
/// [`crate::replay::replay_server`] does, then the line's calls over them,
/// and puts the life's line view into `view`: for each line call, in the
/// order of the tape that holds them, a `u8` the event's kind, a `u32` the
/// input's number in the life (from 1, as a digest counts them; of several
/// threads, the one of the front's record), a `u64` what the call gave
/// (`NodeOut::line`), and for a take, a read or a step's questions that
/// many bytes of its buffer, what Node put there. Puts each thread's sent view, in order,
/// into `sent` when given ([`crate::replay::replay_sent`]). Gives the
/// inputs replayed when every thread replays the same.
///
/// # Errors
/// As [`crate::replay::replay_server`]'s, for this life; and what the hub
/// and the tapes do not agree on: no tape of the world loses its end.
///
/// # Panics
/// Where Node panics: a fault; `at` then says where.
pub fn replay_views(
    o: &Opts,
    life: u32,
    (threads, ids): (&[&[u8]], &str),
    journal: &[u8],
    at: &mut At,
    mut sent: Option<&mut Vec<Vec<u8>>>,
    view: &mut Vec<u8>,
) -> Result<u64, String> {
    assert!(o.every > 0 && life > 0, "replay: every is 1 or more, and lives count from 1");
    let rows = rows_of(&read_segments(journal)?, life).map_err(|e| format!("life {life}: {e}"))?;
    view.clear();
    if let Some(s) = sent.as_mut() {
        s.clear();
        s.resize_with(threads.len(), Vec::new);
    }
    let mut inputs = 0;
    let mut all = Vec::new();
    for (thread, t) in (0u32..).zip(threads) {
        let mut parts = Parts::default();
        let line = if o.setting == Setting::One { Calls::View(view) } else { Calls::Parts(&mut parts) };
        let views = Views { sent: sent.as_mut().and_then(|s| s.get_mut(ix(thread))), line: Some(line), ahead: None };
        inputs += replay_life(o, (life, thread), (t, ids), (&rows.0, rows.1), at, views)
            .map_err(|e| said(life, thread, &e))?;
        parts.end = End::Stopped;
        all.push(parts);
    }
    let ids = crate::full_found::read_ids(ids)?;
    hub(&crate::full_found::known(&ids), most(o.setting), all, view).map_err(|e| format!("life {life}: {e}"))?;
    Ok(inputs)
}

#[cfg(test)]
mod tests {
    use kernel::hub::Ask;

    use super::{hub, replay_views, End, Parts};
    use crate::exec::Exec;
    use crate::full::{member_id, FullConfig, FullWorld, Setting};
    use crate::full_client::{run_full_seed, Driver};
    use crate::full_threads::groups_of;
    use crate::full_trace::read_server;
    use crate::num::ix64;
    use crate::replay::{
        read_segments, replay_life, replay_sent, replay_server, rows_of, Calls, Opts, Views, SENT_APPENDED, SENT_APPLY,
        SENT_BATCH, SENT_COMMITTED, SENT_FRAME, SENT_HAND,
    };
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use wire::tape::{put_event, Event, Hand};

    fn world(cfg: FullConfig, setting: Setting) -> (Exec<FullWorld>, Driver) {
        let mut w = FullWorld::new(cfg);
        w.set_threads(setting);
        (Exec::new(w), Driver::new(cfg))
    }

    fn opts(cfg: FullConfig, setting: Setting, seed: u64, server: u32) -> Opts {
        let dials = cfg.dials();
        Opts { names: cfg.names(), seed, server, every: 1, dials, plant: None, setting, ping_ms: cfg.ping_ms }
    }

    /// Under `group`, every thread's tape of every life reads, names the
    /// groups the world opened on it and replays the same, and the line's
    /// calls replay over them with no part missing or left over, one record
    /// a call the driver made.
    #[test]
    fn a_line_of_several_threads_replays_from_their_tapes() {
        assert_eq!(lines_replay(Setting::Group), 1, "a thread's most groups");
    }

    /// The same on threads that groups of several resources share
    /// (spec/SHELL.md 2.15): two resources on two threads, a group of each
    /// on either, and on three, where one thread holds two.
    #[test]
    fn a_line_of_shared_threads_replays_from_their_tapes() {
        assert_eq!(lines_replay(Setting::Shared(2)), 2, "a thread's most groups");
        assert_eq!(lines_replay(Setting::Shared(3)), 2, "a thread's most groups");
    }

    /// Seeds of three worlds under `setting`, each tape and line replayed;
    /// gives the most groups a thread held.
    fn lines_replay(setting: Setting) -> usize {
        let (mut lines, mut most) = (0, 0);
        for (cfg, seeds) in [(FullConfig::BASE, 6), (FullConfig::SOLO, 6), (FullConfig::METHODS, 4)] {
            let (mut e, mut d) = world(cfg, setting);
            for seed in 1..=seeds {
                run_full_seed(&mut e, &mut d, seed);
                let (w, name) = (e.world(), cfg.name);
                let mut inputs = 0;
                for s in 0..cfg.servers {
                    let (lives, ids, journal) = (w.trace(s), w.ids(s), w.journal(s).bytes());
                    read_server(member_id(s), (1, setting, false), &lives, journal)
                        .unwrap_or_else(|why| panic!("{name} seed {seed} server {s}: {why}"));
                    let (o, mut at) = (opts(cfg, setting, seed, s), [0; 4]);
                    inputs += replay_server(&o, 1, (&lives, &ids), journal, &mut at)
                        .unwrap_or_else(|why| panic!("{name} seed {seed} server {s}: {why}"));
                    for ((life, threads), ids) in (1u32..).zip(&lives).zip(&ids) {
                        for (t, tape) in (0u32..).zip(threads) {
                            let held = groups_of(tape);
                            assert_eq!(held, w.groups(s, life, t), "{name} seed {seed} server {s}");
                            most = most.max(held.len());
                        }
                        let mut view = Vec::new();
                        replay_views(&o, life, (threads, ids), journal, &mut at, None, &mut view)
                            .unwrap_or_else(|why| panic!("{name} seed {seed} server {s}: {why}"));
                        lines += usize::from(!view.is_empty());
                    }
                }
                assert_eq!(inputs, w.counters.node_steps, "{name} seed {seed}: every step replayed");
            }
        }
        assert!(lines > 100, "{lines} lives whose main thread made calls");
        most
    }

    /// A tape's events, each its end and its bytes' start.
    fn ends(t: &[u8]) -> Vec<(usize, usize)> {
        let read = wire::tape::read(t).expect("a tape reads");
        let (mut at, mut out) = (t.len() - read.events.len(), Vec::new());
        while at < t.len() {
            let mut r = wire::Reader::new(&t[at..]);
            r.tape_event().expect("an event reads");
            let from = at;
            at = t.len() - ix64(r.left());
            out.push((from, at));
        }
        out
    }

    /// Each thread's replay of life 1 as a real life's gives it: its front
    /// holds no id file.
    fn parts(o: &Opts, threads: &[&[u8]], journal: &[u8]) -> Vec<Parts> {
        let segs = read_segments(journal).expect("the journal reads");
        let (rows, first) = rows_of(&segs, 1).expect("life 1's rows");
        (0u32..)
            .zip(threads)
            .map(|(k, t)| {
                let mut p = Parts::default();
                let views = Views { line: Some(Calls::Parts(&mut p)), ..Views::default() };
                replay_life(o, (1, k), (t, "-"), (&rows, first), &mut [0; 4], views).expect("the same");
                p
            })
            .collect()
    }

    /// A real life's tape whose journal lacks the last rows it names ends
    /// before the first event that names one, under every setting, when
    /// nothing after it says the journal had them; a world's differs there,
    /// and so does one with a durable mark past the row, or a clean stop's
    /// digest last. One the steps put there at their spacing leaves it to
    /// the life's other tapes, and a life of one thread has none.
    #[test]
    fn a_tape_ahead_of_its_journal_ends_before_the_row_it_lacks() {
        let (far, base, two) = (1 << 20, FullConfig::BASE, FullConfig::METHODS);
        for (setting, every, cfg) in [
            (Setting::Group, far, base),
            (Setting::One, far, base),
            (Setting::Group, 1, base),
            (Setting::One, 1, base),
            // Two resources, so a thread holds the groups of both.
            (Setting::Shared(2), far, two),
            (Setting::Shared(3), far, two),
            (Setting::Shared(2), 1, two),
        ] {
            let (mut e, mut d) = world(cfg, setting);
            e.world_mut().set_every(Some(every));
            run_full_seed(&mut e, &mut d, 1);
            let (w, mut tried) = (e.world(), 0);
            for s in 0..cfg.servers {
                let (lives, ids, journal) = (w.trace(s), w.ids(s), w.journal(s).bytes());
                let o = Opts { setting, dials: cfg.dials(), every, ..opts(cfg, setting, 1, s) };
                let segs = read_segments(journal).expect("the journal reads");
                for ((life, threads), ids) in (1u32..).zip(&lives).zip(&ids) {
                    let (rows, first) = rows_of(&segs, life).expect("the life's rows");
                    for (t, tape) in (0u32..).zip(threads) {
                        tried += ahead_of(&o, (life, t), (tape, ids), (&rows, first));
                    }
                }
            }
            assert!(tried > 10, "{setting:?} every {every}: {tried} tapes cut from their journals");
        }
    }

    /// The row above for one thread's tape: its journal cut before the first
    /// row a frame in its pointer form names, for the last such frame and
    /// for the one in the middle, and its tape cut before the mark that
    /// says that row is durable, and left whole. Gives how many it tried.
    fn ahead_of(o: &Opts, who: (u32, u32), (tape, ids): (&[u8], &str), (rows, first): (&[&[u8]], u64)) -> usize {
        let groups = groups_of(tape);
        // The thread's own rows, each its place in the life's view.
        let own: Vec<usize> = (0..rows.len())
            .filter(|&c| {
                let row = wire::Reader::new(rows[c]).log_row().expect("a row reads");
                o.setting == Setting::One || (c + 1 >= ix64(first) && groups.contains(&row.group))
            })
            .collect();
        // Each such frame: its place, the inputs before it and its first
        // row; and each durable mark, its place and its row.
        let (mut inputs, mut named, mut marks) = (0, Vec::new(), Vec::new());
        for (from, _) in ends(tape) {
            match wire::Reader::new(&tape[from..]).tape_event().expect("an event reads") {
                Event::Digest { .. } | Event::Held => continue,
                Event::Pointed { rows, .. } | Event::PartPointed { rows, .. } => {
                    named.extend(wire::tape::chains(rows).next().map(|n| (from, inputs, n)));
                }
                Event::Fsync { durable } => marks.push((from, durable)),
                _ => {}
            }
            inputs += 1;
        }
        let picked: Vec<_> = [named.last(), named.get(named.len() / 2)].into_iter().flatten().collect();
        for &&(from, before, n) in &picked {
            let short = &rows[..own[ix64(n) - 1]].to_vec();
            let real = |tape: &[u8]| {
                let (mut ahead, mut view, mut p) = (None, Vec::new(), Parts::default());
                let line = if o.setting == Setting::One { Calls::View(&mut view) } else { Calls::Parts(&mut p) };
                let views = Views { ahead: Some(&mut ahead), line: Some(line), ..Views::default() };
                (replay_life(o, who, (tape, ids), (short, first), &mut [0; 4], views), ahead, p.end)
            };
            let red = |r: Result<u64, String>| r.is_err_and(|why| why.contains("does not put back whole"));
            let mark = marks.iter().find(|m| m.1 >= n).map(|m| m.0);
            let cut = &tape[..mark.unwrap_or(tape.len())];
            let early = |end: End| (Ok(before), Some(from as u64), end);
            match (o.every, o.setting) {
                (1, Setting::One) => {
                    let (cut, at, _) = real(cut);
                    assert!(red(cut) && at.is_none(), "{who:?}: a digest last");
                }
                (1, _) => assert_eq!(real(cut), early(End::Ahead), "{who:?}: a digest at its spacing last"),
                _ => {
                    assert_eq!(real(cut), early(End::Cut), "{who:?}: where it ends");
                    let mut stopped = cut.to_vec();
                    put_event(&mut stopped, &Event::Digest { inputs: before + 1, digest: 0 });
                    let (stopped, at, _) = real(&stopped);
                    assert!(red(stopped) && at.is_none(), "{who:?}: a clean stop's digest last");
                }
            }
            if mark.is_some() {
                let (whole, at, _) = real(tape);
                assert!(red(whole) && at.is_none(), "{who:?}: the row was durable");
            }
            let world = replay_life(o, who, (tape, ids), (short, first), &mut [0; 4], Views::default());
            assert!(red(world), "{who:?}: a world's tape");
        }
        picked.len()
    }

    /// One pass gives each thread's sent view and the life's line view, each
    /// as a replay for it alone gives it; the hand-offs among the sent
    /// records; and under `one` too.
    #[test]
    fn one_pass_gives_every_view() {
        let mut hands = 0;
        for setting in [Setting::Group, Setting::One, Setting::Shared(2), Setting::Shared(3)] {
            let cfg = FullConfig::BASE;
            let (mut e, mut d) = world(cfg, setting);
            for seed in 1..=2 {
                run_full_seed(&mut e, &mut d, seed);
                let w = e.world();
                for s in 0..cfg.servers {
                    let (lives, ids, journal) = (w.trace(s), w.ids(s), w.journal(s).bytes());
                    let o = Opts { setting, dials: cfg.dials(), ..opts(cfg, setting, seed, s) };
                    for ((life, threads), ids) in (1u32..).zip(&lives).zip(&ids) {
                        let (mut sent, mut both, mut line, mut at) = (Vec::new(), Vec::new(), Vec::new(), [0; 4]);
                        let n = replay_views(&o, life, (threads, ids), journal, &mut at, Some(&mut sent), &mut both)
                            .unwrap_or_else(|why| panic!("seed {seed} server {s}: {why}"));
                        assert_eq!(replay_views(&o, life, (threads, ids), journal, &mut at, None, &mut line), Ok(n));
                        assert_eq!(both, line, "seed {seed} server {s} life {life}: the line view");
                        assert_eq!(sent.len(), threads.len());
                        for (t, (tape, view)) in (0u32..).zip(threads.iter().zip(&sent)) {
                            let mut alone = Vec::new();
                            replay_sent(&o, (life, t), (tape, ids), journal, &mut at, &mut alone).expect("the same");
                            assert_eq!(*view, alone, "seed {seed} server {s} life {life} thread {t}: the sent view");
                            hands += handed(view);
                        }
                    }
                }
            }
        }
        assert!(hands > 0, "no hand-off among the sent records");
    }

    /// The hand-offs of a sent view, its records read one by one.
    fn handed(view: &[u8]) -> usize {
        let word = |i: usize| ix64(u64::from(u32::from_le_bytes(view[i..i + 4].try_into().expect("4"))));
        let (mut i, mut n) = (0, 0);
        while i < view.len() {
            i += match view[i] {
                SENT_FRAME => 13 + word(i + 9),
                SENT_BATCH => 27 + word(i + 23),
                SENT_APPENDED | SENT_COMMITTED => 31,
                SENT_APPLY => 35 + word(i + 31),
                SENT_HAND => {
                    n += 1;
                    let form = view[i + 20];
                    let known = (1..=12).contains(&form) || form == wire::tape::hand::RECORDS;
                    assert!(view[i + 5] < 3 && known, "a hand-off's record");
                    20 + word(i + 16)
                }
                k => panic!("a record of kind {k}"),
            };
        }
        assert_eq!(i, view.len());
        n
    }

    /// A group's thread whose tape ends before its last part: on tapes that
    /// all end with a digest no replay of the line, and on tapes that lost
    /// their ends a line view that ends at that call and says so; and parts
    /// left over when the front's tape lost its end are said too.
    #[test]
    fn a_part_a_tape_lacks_ends_the_line_or_is_red() {
        let cfg = FullConfig::SOLO;
        for every in [1, 1 << 20] {
            let (mut e, mut d) = world(cfg, Setting::Group);
            e.world_mut().set_every(Some(every));
            run_full_seed(&mut e, &mut d, 1);
            let w = e.world();
            let (lives, journal) = (w.trace(0), w.journal(0).bytes());
            let o = Opts { every, ..opts(cfg, Setting::Group, 1, 0) };
            let mut whole = Vec::new();
            replay_views(&o, 1, (&lives[0], "-"), journal, &mut [0; 4], None, &mut whole).expect("the same");
            // A group's thread, cut before its last gather, after an input
            // and the digest behind it.
            let t = lives[0][1];
            let gather = |at: &(usize, usize)| {
                matches!(wire::Reader::new(&t[at.0..]).tape_event(), Ok(Event::Hand(Hand::Gather)))
            };
            let cut = ends(t).into_iter().rfind(gather).expect("a gather on the tape").0;
            let mut threads = lives[0].clone();
            threads[1] = &t[..cut];
            let made = parts(&o, &threads, journal);
            assert!(made.iter().all(|p| (p.end == End::Cut) == (every != 1)), "every {every}: a digest ends each tape");
            let mut view = Vec::new();
            let said = hub(&[], None, made, &mut view);
            if every == 1 {
                let why = said.expect_err("a part missing on whole tapes");
                assert!(why.contains("call 2: thread 1's tape holds no part for"), "{why}");
                let why = replay_views(&o, 1, (&threads, "-"), journal, &mut [0; 4], None, &mut view)
                    .expect_err("the world's tapes");
                assert!(why.contains("holds no part for"), "{why}");
            } else {
                let why = said.expect("a tape lost its end").expect("why it ends early");
                let start = "a tape of the life lost its end: the line view ends before input ";
                assert!(why.starts_with(start), "{why}");
                assert!(why.ends_with("thread 1's tape holds no part for it, a gather"), "{why}");
                assert!(!view.is_empty() && view.len() < whole.len() && whole.starts_with(&view), "a part of the view");
            }
            // The front's, cut before its last call that gathered.
            let t = lives[0][0];
            let called = |at: &(usize, usize)| match wire::Reader::new(&t[at.0..]).tape_event() {
                Ok(Event::Called { call: 2, threads, .. }) => !threads.is_empty(),
                _ => false,
            };
            let cut = ends(t).into_iter().rfind(called).expect("a take on the tape").0;
            let mut threads = lives[0].clone();
            threads[0] = &t[..cut];
            let said = hub(&[], None, parts(&o, &threads, journal), &mut Vec::new());
            let why = if every == 1 { said.expect_err("parts left over") } else { said.expect("lost").expect("why") };
            let past = if every == 1 { "parts no line call asked for" } else { "parts past it" };
            assert!(why.ends_with(&format!("{past}, the first a gather")), "{why}");
        }
    }

    /// A lost end excuses its own thread alone, and only a part that is
    /// missing: with another thread's tape cut, a part missing from one
    /// that stopped cleanly is a fault; one missing from a tape that ends
    /// at a spaced digest is not, since the kill cut them all; and a part
    /// that is not what the hub asks for, or a record of a call that names
    /// threads the hub did not gather, is a fault in a killed life too.
    #[test]
    fn a_lost_end_excuses_its_own_thread_alone() {
        let cfg = FullConfig::SOLO;
        let (mut e, mut d) = world(cfg, Setting::Group);
        run_full_seed(&mut e, &mut d, 1);
        let w = e.world();
        let (lives, journal) = (w.trace(0), w.journal(0).bytes());
        let o = opts(cfg, Setting::Group, 1, 0);
        // The life's line with the ends of the front, of thread 1 and of the
        // others as told, and `change` made to what they gave.
        let line = |ends: [End; 3], change: &dyn Fn(&mut Vec<Parts>)| {
            let mut made = parts(&o, &lives[0], journal);
            for (t, p) in made.iter_mut().enumerate() {
                p.end = ends[t.min(2)];
            }
            change(&mut made);
            hub(&[], None, made, &mut Vec::new())
        };
        let (cut, spaced, stopped) = (End::Cut, End::Spaced, End::Stopped);
        let nothing: &dyn Fn(&mut Vec<Parts>) = &|_| {};
        assert_eq!(line([stopped, stopped, stopped], nothing), Ok(None), "nothing missing");
        let missing: &dyn Fn(&mut Vec<Parts>) = &|m| drop(m[1].steps.0.pop_back());
        for (ends, lost) in [
            ([stopped, cut, stopped], true),
            ([cut, spaced, cut], true),
            ([cut, stopped, cut], false),
            ([spaced, spaced, spaced], false),
        ] {
            let said = line(ends, missing);
            assert_eq!(matches!(said, Ok(Some(_))), lost, "{ends:?}: {said:?}");
            assert_eq!(said.is_err(), !lost, "{ends:?}: {said:?}");
        }
        let opens = "thread 1's next part does not open group 0 of orders";
        // The open of group 0 itself: lost with its thread's end, and a fault with another's.
        let none: &dyn Fn(&mut Vec<Parts>) = &|m| m[1].steps.0.clear();
        assert!(matches!(line([cut, cut, cut], none), Ok(Some(why)) if why.contains(opens)));
        assert!(line([cut, stopped, cut], none).is_err_and(|why| why.contains(opens)));
        // The same open where the kill came before its thread was made, so
        // the life's dir has no such thread: lost with the front's end while
        // the take that places it, the first after the open to gather the
        // front, whose kind 14 names its id, is the front's last call; and
        // else a fault, as past no end.
        let gone: &dyn Fn(&mut Vec<Parts>) = &|m| m.truncate(1);
        let killed: &dyn Fn(&mut Vec<Parts>) = &|m| {
            m.truncate(1);
            let calls = &m[0].front.calls;
            let open = calls.iter().position(|c| c.call == 8).expect("an open");
            let placed = (open..calls.len()).find(|&k| calls[k].call == 2 && calls[k].threads.contains(&0));
            m[0].front.calls.truncate(placed.expect("the take that places it") + 1);
        };
        assert!(matches!(line([cut, cut, cut], killed), Ok(Some(why)) if why.contains(opens)));
        assert!(line([stopped, cut, cut], killed).is_err_and(|why| why.contains(opens)));
        assert!(line([cut, cut, cut], gone).is_err_and(|why| why.contains(opens)));
        // A thread the front's record opens nothing on: made past its end, or by no open.
        let more: &dyn Fn(&mut Vec<Parts>) = &|m| m.push(Parts { end: stopped, ..Parts::default() });
        assert!(
            matches!(line([cut, stopped, stopped], more), Ok(Some(why)) if why.ends_with("thread 3 was made past it"))
        );
        let why = line([stopped, stopped, stopped], more).expect_err("a thread no open made");
        assert_eq!(why, "thread 3 was made, and no open puts a group on it");
        // A tape ahead of its journal with a digest at its spacing last: a kill's when another tape lost its end.
        let ahead = End::Ahead;
        assert!(matches!(line([cut, ahead, stopped], missing), Ok(Some(_))));
        for ends in [[stopped, ahead, stopped], [spaced, ahead, spaced]] {
            let why = line(ends, nothing).expect_err("a clean stop writes every row first");
            assert!(why.starts_with("thread 1's tape names a row its journal lacks"), "{why}");
        }
        // Parts left over past the front's end, and past no end.
        let short: &dyn Fn(&mut Vec<Parts>) = &|m| {
            let last = m[0].front.calls.iter().rposition(|c| !c.threads.is_empty()).expect("a take that gathered");
            m[0].front.calls.truncate(last);
        };
        assert!(matches!(line([cut, cut, cut], short), Ok(Some(why)) if why.contains("the front's tape lost its end")));
        assert!(line([stopped, cut, cut], short).is_err_and(|why| why.contains("parts no line call asked for")));
        // Another part than the hub's, and threads a call but a take names.
        let other: &dyn Fn(&mut Vec<Parts>) = &|m| m[1].steps.0.back_mut().expect("a part").0 = Ask::Sub(Vec::new());
        assert!(line([cut, cut, cut], other).is_err_and(|why| why.contains("thread 1 was asked a call 3's message")));
        let named: &dyn Fn(&mut Vec<Parts>) = &|m| {
            m[0].front.calls.iter_mut().find(|c| c.call != 2).expect("a call but a take").threads = alloc::vec![1];
        };
        assert!(line([cut, cut, cut], named).is_err_and(|why| why.contains("of threads [], and the tape call")));
    }

    /// Where thread `t`'s parts open a group, each part's place.
    fn opens(p: &Parts) -> Vec<usize> {
        let open = |a: &Ask| matches!(a, Ask::Hand(b) if matches!(super::hand(b), Hand::Open { .. }));
        p.steps.0.iter().enumerate().filter(|(_, s)| open(&s.0)).map(|(k, _)| k).collect()
    }

    /// Each open goes to the threads the hub's own rule gives, and only
    /// that thread's lost end excuses it: an open that a running thread
    /// never took is a fault in a killed life too, whatever its other
    /// threads lost, and so is one on another thread than the rule's.
    #[test]
    fn an_open_is_looked_for_on_the_thread_its_seat_names() {
        let cfg = FullConfig::METHODS;
        let every = |made: &mut Vec<Parts>, end: End| made.iter_mut().for_each(|p| p.end = end);
        for (setting, most) in [
            (Setting::Group, None),
            (Setting::Shared(2), Some(2)),
            (Setting::Shared(3), Some(3)),
            (Setting::Shared(4), Some(4)),
        ] {
            let (mut e, mut d) = world(cfg, setting);
            run_full_seed(&mut e, &mut d, 1);
            let w = e.world();
            let (lives, journal) = (w.trace(0), w.journal(0).bytes());
            let o = opts(cfg, setting, 1, 0);
            let made = || parts(&o, &lives[0], journal);
            let (mut seen, mut ran_on) = (0, 0);
            for t in 1..lives[0].len() {
                for at in opens(&made()[t]) {
                    // The open gone from a thread that runs on past it.
                    let mut m = made();
                    every(&mut m, End::Cut);
                    drop(m[t].steps.0.remove(at));
                    if at < m[t].steps.0.len() {
                        let why = hub(&[], most, m, &mut Vec::new()).expect_err("a fault in a killed life");
                        let opens = format!("thread {t}'s next part does not open group");
                        assert!(why.contains(&opens), "{setting:?}: {why}");
                        ran_on += 1;
                    }
                    // The thread's tape ends before it: lost with its own end alone.
                    for (mine, others) in [(End::Cut, End::Stopped), (End::Stopped, End::Cut)] {
                        let mut m = made();
                        every(&mut m, others);
                        (m[t].end, _) = (mine, m[t].steps.0.truncate(at));
                        let said = hub(&[], most, m, &mut Vec::new());
                        assert_eq!(matches!(said, Ok(Some(_))), mine == End::Cut, "{setting:?} thread {t}: {said:?}");
                    }
                    seen += 1;
                }
            }
            assert_eq!(seen, 2 * cfg.resources.len(), "{setting:?}: every group's open");
            assert!(ran_on > 0, "{setting:?}: an open its thread runs on past");
            // Two threads that traded their groups, and a life on more threads than its setting has.
            let mut m = made();
            m.swap(1, 2);
            assert!(hub(&[], most, m, &mut Vec::new()).is_err(), "{setting:?}: traded");
            if let Some(t) = most.filter(|t| *t > 2) {
                assert!(hub(&[], Some(t - 1), made(), &mut Vec::new()).is_err(), "{setting:?}: a thread too many");
            }
            assert_eq!(hub(&[], most, made(), &mut Vec::new()), Ok(None), "{setting:?}");
        }
    }
}
