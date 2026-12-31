//! The stand-in main thread, for `bare` and the tests: its wait for a wake,
//! its turn of takes, and the end it gives each call taken (spec/SHELL.md
//! 2.2). Under Node the main thread is JavaScript.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::PoisonError;
use std::thread;
use std::time::Duration;

use wire::ask::{put_ask_write, Guard};
use wire::change::{Step, Type};
use wire::line::item;
use wire::slot::{slot_group, SLOT_MASK};
use wire::step::{flag, put_question, put_root_end, End};
use wire::value::{put_value, Value};

use super::Server;
use crate::clock;
use crate::kthread::Call;
use crate::room::Room;

impl Server {
    /// Whether a wake came since the last look: the wake count, read and
    /// kept. The main thread looks before it parks, so an unpark is never
    /// taken for a wake (a line call's answer unparks its caller too, and
    /// that unpark may still be unused).
    #[must_use]
    pub fn woke(&self) -> bool {
        let now = self.stats.wakes.load(Ordering::Acquire);
        self.seen.swap(now, Ordering::Relaxed) != now
    }

    /// The main thread's wait for a wake, `most` at the longest: true once
    /// one came, false when `most` ran out. Parks between looks; an unpark
    /// that is no wake (a line call's, a stop's) costs one look, never a
    /// turn. Called on the thread the server wakes ([`super::Opts::wake`]).
    #[must_use]
    pub fn wait_wake(&self, most: Duration) -> bool {
        let end = clock::steady_ns().saturating_add(u64::try_from(most.as_nanos()).unwrap_or(u64::MAX));
        loop {
            if self.woke() {
                return true;
            }
            let now = clock::steady_ns();
            if now >= end {
                return false;
            }
            thread::park_timeout(Duration::from_nanos(end - now));
        }
    }

    /// Whether resource `number`'s open answered: its kind 10 came in a
    /// turn, once its id was held (spec/HEAL.md 2.3, "The wait").
    #[must_use]
    pub fn is_open(&self, number: u64) -> bool {
        self.opened.lock().unwrap_or_else(PoisonError::into_inner).came.contains(&number)
    }

    /// The id the kind 10 of `name`'s last open named, once it came.
    #[must_use]
    pub fn opened_id(&self, name: &str) -> Option<[u8; 16]> {
        self.opened.lock().unwrap_or_else(PoisonError::into_inner).ids.get(name).copied()
    }

    /// The stand-in main thread's turn after a wake (SHELL 2.2): takes
    /// into `room`, lent whole with each take and given back (2.8), until
    /// a take ends without kind 13, ends each call taken (kind 2), a step
    /// with one write, keeps each kind 10's id, and drops every other item.
    ///
    /// # Panics
    /// When the kernel thread has stopped, or a take does not read as
    /// SHAPES 10.3's items.
    pub fn turn(&self, room: &mut Room) -> Turn {
        let mut t = Turn::default();
        loop {
            let a = self.call(Call::Take(std::mem::take(room)));
            *room = a.room.expect("io: a take's answer gives its room back");
            let buf = room.filled(a.line);
            let n = buf.len();
            t.takes += 1;
            let mut ends = Ends::default();
            let mut more = false;
            let mut at = 0;
            while at < n {
                let kind = buf[at];
                let len = u32::from_le_bytes([buf[at + 1], buf[at + 2], buf[at + 3], buf[at + 4]]);
                let end = at + 5 + usize::try_from(len).expect("io: an item's length");
                t.items += 1;
                t.kinds |= 1u32.checked_shl(u32::from(kind)).unwrap_or(0);
                more = kind == item::MORE;
                let body = &buf[at + 5..end];
                if kind == item::OPENED {
                    self.opened.lock().unwrap_or_else(PoisonError::into_inner).came(body);
                }
                if kind == item::CALL {
                    t.calls += 1;
                    let opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
                    ends.end(body, &opened);
                }
                at = end;
            }
            if !ends.roots.is_empty() {
                t.hands += 1;
                let _ = self.call(Call::HandIn(ends.roots));
            }
            for ((resource, group), asks) in ends.steps {
                t.hands += 1;
                let a = self.call(Call::Step { resource, group, asks, room: std::mem::take(room) });
                *room = a.room.expect("io: a step's answer gives its room back");
            }
            if !more {
                return t;
            }
        }
    }
}

/// What the stand-in knows of the opens: each call 8's name by the number
/// it gave, until its close, and each name's id once its kind 10 came, so a
/// call that names its resource by its id is ended by its number.
#[derive(Debug, Default)]
pub(super) struct Opened {
    pub(super) names: BTreeMap<u64, String>,
    ids: BTreeMap<String, [u8; 16]>,
    /// The numbers whose kind 10 came.
    came: std::collections::BTreeSet<u64>,
}

impl Opened {
    /// A kind 10 item's body: its number, then its id.
    fn came(&mut self, body: &[u8]) {
        let mut r = wire::Reader::new(body);
        let (Ok(number), Ok(id)) = (r.varint(), r.take(16)) else { return };
        self.came.insert(number);
        if let (Some(name), Ok(id)) = (self.names.get(&number), <[u8; 16]>::try_from(id)) {
            self.ids.insert(name.clone(), id);
        }
    }
}

impl Opened {
    /// The number of the last open of `name` not closed.
    fn number(&self, name: &str) -> Option<u64> {
        self.names.iter().rev().find(|(_, n)| *n == name).map(|(n, _)| *n)
    }
}

/// What one turn of the stand-in main thread took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// Takes made.
    pub takes: u64,
    /// Items taken, kind 13 among them.
    pub items: u64,
    /// Calls taken, each ended.
    pub calls: u64,
    /// Line calls that ended them: for each take, one for its root calls
    /// and one for each group's steps.
    pub hands: u64,
    /// The kinds of the items taken, a bit each, for kinds below 32.
    pub kinds: u32,
}

/// The ends of the calls of one take: its root calls' as call 1 takes them,
/// and its steps' as call 10 does, by their resource's number and group.
#[derive(Debug, Default)]
struct Ends {
    roots: Vec<u8>,
    steps: BTreeMap<(u64, u16), Vec<u8>>,
}

impl Ends {
    /// Ends a call taken (kind 2's body: the link, then the whole `ASK`)
    /// with an undefined value: a root call with no write, and a step with
    /// one, of `[partition, "called"]` to the call's number. A call of a
    /// resource closed since is let go.
    fn end(&mut self, item: &[u8], opened: &Opened) {
        let bad = "io: a call taken that does not read (SHAPES 10.3 kind 2)";
        let mut r = wire::Reader::new(item);
        let link = r.u32().expect(bad);
        let _verb = r.u8().expect(bad);
        let flags = r.u8().expect(bad);
        let len = r.u32().expect(bad);
        let body = r.take(u64::from(len)).expect(bad);
        let mut keys = wire::Keys::new();
        let a = wire::ask::ask(flags, body, &mut keys).expect(bad);
        let mut undefined = Vec::new();
        put_value(&mut undefined, &Value::Undefined);
        let end = End { code: 0, value: &undefined };
        let (Some(slot), Some(part)) = (a.rows.slot(SLOT_MASK), a.rows.clone().next()) else {
            let mut e = Vec::new();
            put_root_end(&mut e, (link, a.ask), &end, None);
            self.roots.extend_from_slice(&[0; 6]);
            self.roots.extend_from_slice(&u32::try_from(e.len()).expect(bad).to_le_bytes());
            self.roots.extend_from_slice(&e);
            return;
        };
        let by_id = || opened.ids.iter().find(|(_, id)| **id == a.resource).map(|(name, _)| name.as_str());
        let Some(number) = a.check.map(|c| c.name).or_else(by_id).and_then(|n| opened.number(n)) else { return };
        let out = self.steps.entry((number, slot_group(slot))).or_default();
        put_question(out, (link, a.ask), flag::FIRST, Some(&end), 1);
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(i32::try_from(a.number).unwrap_or(i32::MAX)));
        put_ask_write(out, Type::Update, &[part, Step::Text("called")], &[], None, Some(&v), Guard::None);
    }
}
