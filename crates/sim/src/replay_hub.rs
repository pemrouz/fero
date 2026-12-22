//! The line of a server of several kernel threads, replayed (spec/SHELL.md
//! 2.15, as built at HT3, pick 11): the hub's calls ([`kernel::hub::Line`])
//! run again over the front's record of them (tape kind 24), each part's
//! result taken in order from the replay of the thread it went to. So what
//! the main thread was handed is worked out again from the tapes alone, and
//! a part no replay made, or one left over, is a fault.
//!
//! Each thread's tape is first replayed alone, as [`crate::replay`] does.
//! What its steps gave the hub ([`Stepped`]) is kept: the line's own events
//! and the hand-offs only the hub makes, in the tape's order. The front's
//! replay also gives its record of the calls, with the links it saw end
//! before each ([`Front`]), which the hub forgets as the world's did.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use kernel::hub::{Ask, Door, Got, Line, Part};
use kernel::NodeOut;
use wire::tape::{self, Event, Hand};

use crate::full::PROJECT;
use crate::full_threads::{body_of, hand};
use crate::num::{ix, ix64, len32, len64};
use crate::replay::{line_record, read_segments, replay_life, rows_of, said, At, Opts, View};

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
            Event::Listen { resource, on, fields } => {
                Ask::Listen { resource: *resource, on: *on, fields: fields.to_vec() }
            }
            Event::Hand(
                Hand::Lapses { .. } | Hand::Open { .. } | Hand::Close { .. } | Hand::Fresh { .. } | Hand::Gather,
            ) => Ask::Hand(body_of(raw).to_vec()),
            _ => return,
        };
        let got = Got { line: out.line, filled: filled.to_vec(), items: out.items.clone(), cuts: out.cuts.clone() };
        self.0.push_back((ask, got));
    }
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
            }),
            Event::LinkDown { link } => self.downs.push(*link),
            _ => {}
        }
        self.downs.extend(out.closed.iter().map(|c| c.0));
    }
}

/// The threads as the hub's calls ask them, each answered from its replay.
struct Replayed {
    threads: Vec<Stepped>,
    /// The call under way, and the threads its record says it gathered.
    call: u8,
    gathered: Vec<u64>,
}

impl Replayed {
    /// The body of the next hand-off waiting at thread `t`.
    fn next_hand(&self, t: u32, past: u32) -> Option<Hand<'_>> {
        match self.threads.get(ix(t))?.0.get(ix(past))? {
            (Ask::Hand(body), _) => Some(hand(body)),
            _ => None,
        }
    }
}

impl Door for Replayed {
    /// The front's own replay held the record to its tape.
    fn record(&mut self, call: u8, _input: &[u8], threads: &[u64]) {
        assert!(
            call == self.call && threads == self.gathered,
            "replay: the hub records call {call} of threads {threads:?}, and the tape call {} of {:?}",
            self.call,
            self.gathered
        );
    }

    fn step(&mut self, parts: Vec<Part>) -> Vec<Got> {
        parts
            .into_iter()
            .map(|p| {
                let of = self.threads.iter_mut().zip(0u64..).find(|(_, t)| *t == p.thread).map(|(t, _)| t);
                let Some((ask, got)) = of.and_then(|t| t.0.pop_front()) else {
                    panic!("replay: call {}: thread {}'s tape holds no part for {:?}", self.call, p.thread, p.ask)
                };
                assert!(
                    ask == p.ask,
                    "replay: call {}: thread {} was asked {ask:?}, and the hub asks it {:?}",
                    self.call,
                    p.thread,
                    p.ask
                );
                got
            })
            .collect()
    }

    fn woken(&mut self) -> Vec<u64> {
        self.gathered.clone()
    }

    fn threads(&mut self) -> Vec<u64> {
        (0u64..).zip(&self.threads).map(|(t, _)| t).collect()
    }

    /// The threads whose next part is an open of the resource's groups.
    fn place(&mut self, number: u64, name: &str) -> [u64; 2] {
        [0u16, 1].map(|g| {
            let opens = |t: &u32| {
                matches!(self.next_hand(*t, 0), Some(Hand::Open { resource, group, .. }) if resource == number && group == g)
            };
            let t = (0..len32(&self.threads)).find(opens);
            u64::from(t.unwrap_or_else(|| panic!("replay: no thread's next part opens group {g} of {name}")))
        })
    }

    /// What form 4 told the thread that opens next; nothing when no thread
    /// is told, as when each holds an open group already (spec/SHARED.md
    /// pick 7). A thread told of something else is not what the hub asks.
    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>) {
        let told = (0..len32(&self.threads)).find_map(|t| match (self.next_hand(t, 0), self.next_hand(t, 1)) {
            (Some(Hand::Open { .. }), Some(Hand::Lapses { lapsed, waiting })) => {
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

/// Replays each thread's tape of life `life`, thread 0's first, as
/// [`crate::replay::replay_server`] does, then the line's calls over them,
/// and puts the life's line view into `view`, laid out as
/// [`crate::replay::replay_lines`] lays it, each input's number the one of
/// the front's record. Gives the inputs replayed when every thread replays
/// the same.
///
/// # Errors
/// As [`crate::replay::replay_server`]'s, for this life; and a part the
/// threads took that no call asked for.
///
/// # Panics
/// Where Node panics: a fault; `at` then says where. And where the hub asks
/// a thread what its tape does not hold.
pub fn replay_line(
    o: &Opts,
    life: u32,
    threads: &[&[u8]],
    journal: &[u8],
    at: &mut At,
    view: &mut Vec<u8>,
) -> Result<u64, String> {
    assert!(o.every > 0 && life > 0, "replay: every is 1 or more, and lives count from 1");
    let rows = rows_of(&read_segments(journal)?, life).map_err(|e| format!("life {life}: {e}"))?;
    view.clear();
    let (mut inputs, mut front, mut gone) = (0, Front::default(), Front::default());
    let mut steps = Vec::new();
    for (thread, t) in (0u32..).zip(threads) {
        let mut s = Stepped::default();
        let f = if thread == 0 { &mut front } else { &mut gone };
        inputs += replay_life(o, (life, thread), t, (&rows.0, rows.1), at, Some(View::Hub(&mut s, f)))
            .map_err(|e| said(life, thread, &e))?;
        steps.push(s);
    }
    let mut line = Line::new(PROJECT);
    let mut door = Replayed { threads: steps, call: 0, gathered: Vec::new() };
    let mut room = Vec::new();
    for c in front.calls {
        for link in c.downs {
            line.router.down(link);
        }
        (door.call, door.gathered) = (c.call, c.threads);
        let e = tape::called(c.call, &c.input).map_err(|b| format!("life {life}: input {}: {b:?}", c.n))?;
        let size = match e {
            Event::Take { room } | Event::Read { room, .. } | Event::Health { room } => room,
            _ => 0,
        };
        if len64(&room) < size {
            room.resize(ix64(size), 0);
        }
        let given = line.call(c.call, &c.input, &mut room[..ix64(size)], &mut door);
        line_record(view, tape::call_kind(c.call).unwrap_or(0), c.n, given, &room);
    }
    for (t, s) in (0u32..).zip(&door.threads) {
        if let Some((ask, _)) = s.0.front() {
            return Err(format!(
                "life {life} thread {t}: {} parts no line call asked for, the first {ask:?}",
                s.0.len()
            ));
        }
    }
    Ok(inputs)
}

#[cfg(test)]
mod tests {
    use super::replay_line;
    use crate::exec::Exec;
    use crate::full::{FullConfig, FullWorld, Setting};
    use crate::full_client::{run_full_seed, Driver};
    use crate::full_threads::groups_of;
    use crate::full_trace::read_server;
    use crate::replay::{replay_server, Opts};
    use alloc::vec::Vec;
    use wire::tape::{kind, Event};

    fn world(cfg: FullConfig, setting: Setting) -> (Exec<FullWorld>, Driver) {
        let mut w = FullWorld::new(cfg);
        w.set_threads(setting);
        (Exec::new(w), Driver::new(cfg))
    }

    fn opts(cfg: FullConfig, setting: Setting, seed: u64, server: u32) -> Opts {
        Opts { servers: cfg.servers, seed, server, every: 1, dials: cfg.dials(setting), plant: None, setting }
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
    /// (spec/SHARED.md 4, S6): two resources on two threads, a group of each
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
                    let (lives, journal) = (w.trace(s), w.journal(s).bytes());
                    read_server(s, (1, setting), &lives, journal)
                        .unwrap_or_else(|why| panic!("{name} seed {seed} server {s}: {why}"));
                    let (o, mut at) = (opts(cfg, setting, seed, s), [0; 4]);
                    inputs += replay_server(&o, 1, &lives, journal, &mut at)
                        .unwrap_or_else(|why| panic!("{name} seed {seed} server {s}: {why}"));
                    for (life, threads) in (1u32..).zip(&lives) {
                        for (t, tape) in (0u32..).zip(threads) {
                            let held = groups_of(tape);
                            assert_eq!(held, w.groups(s, life, t), "{name} seed {seed} server {s}");
                            most = most.max(held.len());
                        }
                        let mut view = Vec::new();
                        replay_line(&o, life, threads, journal, &mut at, &mut view)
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

    /// A group's thread whose tape ends before its last part, or that took a
    /// part no call asked for, is no replay of the line.
    #[test]
    #[should_panic(expected = "holds no part for")]
    fn a_part_a_tape_lacks_is_red() {
        let cfg = FullConfig::SOLO;
        let (mut e, mut d) = world(cfg, Setting::Group);
        run_full_seed(&mut e, &mut d, 1);
        let w = e.world();
        let lives = w.trace(0);
        let mut threads = lives[0].clone();
        // The tape of a group's thread, cut before its last gather.
        let t = threads[1];
        let read = wire::tape::read(t).expect("a tape reads");
        let (mut at, mut cut) = (t.len() - read.events.len(), 0);
        while at < t.len() {
            let mut r = wire::Reader::new(&t[at..]);
            let e = r.tape_event().expect("an event reads");
            if matches!(e, Event::Hand(wire::tape::Hand::Gather)) {
                cut = at;
            }
            at = t.len() - crate::num::ix64(r.left());
        }
        assert!(cut > 0 && t[cut] == kind::HAND, "a gather on the tape");
        threads[1] = &t[..cut];
        let o = opts(cfg, Setting::Group, 1, 0);
        let _ = replay_line(&o, 1, &threads, w.journal(0).bytes(), &mut [0; 4], &mut Vec::new());
    }
}
