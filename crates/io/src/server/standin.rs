//! The stand-in main thread, for `bare` and the tests: its wait for a wake,
//! its turn of takes, and the end it gives each call taken (spec/SHELL.md
//! 2.2). Under Node the main thread is JavaScript.

use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use super::Server;
use crate::clock;
use crate::kthread::Call;
use crate::room::Room;

/// SHAPES 10.3's item kinds the stand-in reads: a call taken, and "more".
const CALL: u8 = 2;
const MORE: u8 = 13;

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

    /// The stand-in main thread's turn after a wake (SHELL 2.2): takes
    /// into `room`, lent whole with each take and given back (2.8), until
    /// a take ends without kind 13, hands in one write for each call taken
    /// (kind 2), as its handler's end, and drops every other item.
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
            let mut hands = Vec::new();
            let mut more = false;
            let mut at = 0;
            while at < n {
                let kind = buf[at];
                let len = u32::from_le_bytes([buf[at + 1], buf[at + 2], buf[at + 3], buf[at + 4]]);
                let end = at + 5 + usize::try_from(len).expect("io: an item's length");
                t.items += 1;
                t.kinds |= 1u32.checked_shl(u32::from(kind)).unwrap_or(0);
                more = kind == MORE;
                if kind == CALL {
                    t.calls += 1;
                    hand_call(&buf[at + 5..end], &mut hands);
                }
                at = end;
            }
            if !hands.is_empty() {
                t.hands += 1;
                let _ = self.call(Call::HandIn(hands));
            }
            if !more {
                return t;
            }
        }
    }
}

/// What one turn of the stand-in main thread took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// Takes made.
    pub takes: u64,
    /// Items taken, kind 13 among them.
    pub items: u64,
    /// Calls taken, each answered by a hand-in.
    pub calls: u64,
    /// Hand-ins made: one for each take that held a call.
    pub hands: u64,
    /// The kinds of the items taken, a bit each, for kinds below 32.
    pub kinds: u32,
}

/// Appends to `out` call 1's entry for a call taken (kind 2's body: the
/// link, then the whole `ASK`): its end with an undefined value, and one
/// write, of `[partition, "called"]` to the call's number, in the group its
/// partition's slot names; a root call ends with group "none" and no write.
pub fn hand_call(item: &[u8], out: &mut Vec<u8>) {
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
    wire::value::put_value(&mut undefined, &wire::value::Value::Undefined);
    let mut h = Vec::new();
    match (a.rows.slot(4095), a.rows.clone().next()) {
        (Some(slot), Some(part)) => {
            let group = u16::from(slot >= 2048);
            let head = wire::hand::Head { resource: a.resource, group, link, ask: a.ask };
            wire::hand::put_hand_in(&mut h, &head, wire::hand::Outcome::Ended(&undefined), 1);
            wire::hand::put_number(&mut h, 1);
            let mut v = Vec::new();
            let number = i32::try_from(a.number).unwrap_or(i32::MAX);
            wire::value::put_value(&mut v, &wire::value::Value::Int(number));
            let rows = [part, wire::change::Step::Text("called")];
            wire::ask::put_ask_write(
                &mut h,
                wire::change::Type::Update,
                &rows,
                &[],
                None,
                Some(&v),
                wire::ask::Guard::None,
            );
        }
        _ => {
            let head = wire::hand::Head::of_no_group(link, a.ask);
            wire::hand::put_hand_in(&mut h, &head, wire::hand::Outcome::Ended(&undefined), 0);
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&u32::try_from(h.len()).expect(bad).to_le_bytes());
    out.extend_from_slice(&h);
}
