//! The `after-lapse` monitor's Node half (server/DESIGN.md 2.12, as built
//! at S5b2, item 10): what a server proposes once its life has applied a
//! session's lapse in `#sessions`. The world's TypeScript half
//! (`world/lapse.ts`) reads each group's committed log at a seed's end;
//! this half reads each batch a server proposes, as Node seals it.
//!
//! - **Ended at the next attempt** (`client-sessions.5`). Node feeds a lapse
//!   to every other group once it applies its remove. A group judges a
//!   batch from its last proposal in the life, or from its gain, so a batch
//!   whose judging began after the apply holds no record of the session but
//!   its end, a refusal `lapsed`. Each apply, gain and proposal is a moment
//!   of its own, in the order Node took them: under `Outside` a step's input
//!   comes before its proposals; under `Inside` Node gives the order within
//!   a step (`kernel::Done`; spec/SHELL.md 5.1, "Finishing H4c").
//! - **Ended only once applied** (`client-sessions.9`). Each end in a batch
//!   a server proposes names a session whose remove this life applied.
//!
//! Each red fails the seed with `monitor: after-lapse: ...`, at the step
//! that proposed the batch.

use crate::full_monitor::{LogEntry, Seen};
use alloc::collections::BTreeMap;
use kernel::NodeOut;
use wire::answer::LAPSED;
use wire::batch::read;
use wire::change::{Step, Steps, Type};
use wire::record::{Body, Outcome, MARK_STREAM};
use wire::Keys;

/// What one server life applied of lapses, and where each group's judging
/// of its next batch began.
#[derive(Debug, Default)]
pub struct Lapses {
    /// The life's moments so far: each apply, gain and proposal is one.
    at: u64,
    /// Each session whose lease remove this life applied, by the moment.
    applied: BTreeMap<u64, u64>,
    /// Each group's last proposal in this life, or its gain, by the moment.
    since: BTreeMap<([u8; 16], u16), u64>,
}

impl Lapses {
    /// One Node step of `server`, its input and what it handed out;
    /// `sessions` is the id of the resource opened as `#sessions`. Under
    /// `Inside` the step's input is never an apply or a gain and it hands
    /// out no proposal: the world gives what Node did, in its order, by
    /// [`Lapses::done`].
    ///
    /// # Panics
    /// `monitor: after-lapse: ...` when a proposal breaks either rule.
    pub fn step(&mut self, server: u32, sessions: [u8; 16], input: &Seen<'_>, out: &NodeOut, keys: &mut Keys) {
        match *input {
            Seen::Apply { resource, data, .. } if resource == sessions => self.applied(server, data, keys),
            Seen::Gained { resource, group, .. } => self.gained((resource, group)),
            _ => {}
        }
        for (resource, group, batch) in &out.proposals {
            if *resource != sessions {
                self.proposed(server, (*resource, *group), batch, keys);
            }
        }
    }

    /// Under `Inside`, what a step of `server` did, in Node's order
    /// (`kernel::Node::take_done`): each entry of `#sessions` applied, read
    /// by `entry` (the server's log as written: an index's term and batch), each
    /// gain, and each batch sealed of a group not `#sessions`.
    ///
    /// # Panics
    /// `monitor: after-lapse: ...` when a batch breaks either rule, or an
    /// index applied of `#sessions` is not in the log.
    pub fn done<'a>(
        &mut self,
        server: u32,
        sessions: [u8; 16],
        done: &[kernel::Done],
        entry: &LogEntry<'a>,
        keys: &mut Keys,
    ) {
        for d in done {
            match d {
                kernel::Done::Applied { group, index } if group.0 == sessions => {
                    let (_, data) = entry(*group, *index).unwrap_or_else(|| {
                        panic!(
                            "monitor: after-lapse: server {server} applied index {index} of `#sessions` group {}, which its log does not hold",
                            group.1
                        )
                    });
                    self.applied(server, data, keys);
                }
                kernel::Done::Gained { group, .. } => self.gained(*group),
                kernel::Done::Sealed { group, batch } if group.0 != sessions => {
                    self.proposed(server, *group, batch, keys);
                }
                _ => {}
            }
        }
    }

    /// The life applied an entry of `#sessions` holding `data`, empty for
    /// Raft's own: each lease remove in it is a lapse applied at this
    /// moment.
    ///
    /// # Panics
    /// `monitor: after-lapse: ...` when the batch does not read.
    pub fn applied(&mut self, server: u32, data: &[u8], keys: &mut Keys) {
        self.at += 1;
        if data.is_empty() {
            return;
        }
        let now = self.at;
        let batch = read(data, keys).unwrap_or_else(|e| {
            panic!("monitor: after-lapse: server {server}: an entry of `#sessions` it applied does not read: {e:?}")
        });
        for rec in batch.records() {
            let Body::Change { change, .. } = rec.body else { continue };
            if change.ty() == Type::Remove && change.path().left() == 0 {
                if let Some(session) = session_of(change.rows()) {
                    self.applied.entry(session).or_insert(now);
                }
            }
        }
    }

    /// A group gained the lead: its judging begins at this moment.
    pub fn gained(&mut self, group: ([u8; 16], u16)) {
        self.at += 1;
        self.since.insert(group, self.at);
    }

    /// A batch of a group not `#sessions` was proposed; its judging began
    /// at the group's proposal before it, or its gain.
    ///
    /// # Panics
    /// `monitor: after-lapse: ...` when it breaks either rule.
    pub fn proposed(&mut self, server: u32, (resource, group): ([u8; 16], u16), batch: &[u8], keys: &mut Keys) {
        self.at += 1;
        let since = self.since.insert((resource, group), self.at);
        let b = read(batch, keys).unwrap_or_else(|e| {
            panic!("monitor: after-lapse: server {server}: a batch it proposed does not read: {e:?}")
        });
        for rec in b.records() {
            let (stream, end) = match rec.body {
                Body::Change { numbers, .. } => (numbers.stream, false),
                Body::Outcome { numbers, outcome, .. } => (numbers.stream, outcome == Outcome::Refusal(LAPSED)),
                _ => continue,
            };
            if stream & MARK_STREAM != 0 {
                continue;
            }
            let applied = self.applied.get(&stream).copied();
            if end {
                assert!(
                    applied.is_some(),
                    "monitor: after-lapse: server {server} group {group}: proposed an end of session {stream:#x}, whose lapse this life has not applied (`client-sessions.9`)"
                );
            } else if let (Some(a), Some(s)) = (applied, since) {
                assert!(
                    a > s,
                    "monitor: after-lapse: server {server} group {group}: proposed a record of session {stream:#x}, judged after this life applied its lapse, at its moment {a} (`client-sessions.5`)"
                );
            }
        }
    }
}

/// The session a lease row's key names: one text step of 16 lower-case hex
/// digits, not 0, bit 63 clear, as Node reads it (`kernel::sessions`).
fn session_of(steps: Steps<'_>) -> Option<u64> {
    if steps.left() != 1 {
        return None;
    }
    let mut s = steps;
    let Some(Step::Text(t)) = s.next() else { return None };
    if t.len() != 16 || !t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    let id = u64::from_str_radix(t, 16).ok()?;
    (id != 0 && id & MARK_STREAM == 0).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;
    use kernel::resource_id;
    use wire::batch::{begin, seal, Head};
    use wire::change::{put_change, put_steps};
    use wire::record::{put_change_record, put_outcome_record, Numbers};
    use wire::Reader;

    /// The session the rows lapse.
    const S: u64 = 0x1234;

    /// One record: a remove of `S`'s lease row, a write of `S` (a remove of
    /// row `a`), or `S`'s end.
    #[derive(Clone, Copy)]
    enum R {
        Lapse,
        Write,
        End,
    }

    fn sessions() -> [u8; 16] {
        resource_id("shop", "#sessions")
    }

    fn orders() -> [u8; 16] {
        resource_id("shop", "orders")
    }

    fn batch(resource: [u8; 16], recs: &[R]) -> Vec<u8> {
        let mut out = Vec::new();
        begin(&mut out);
        for (seq, &r) in (1..).zip(recs) {
            let mut keys = Keys::new();
            let mut bytes = Vec::new();
            let n = Numbers { stream: S, number: seq, floor: 0 };
            match r {
                R::Lapse | R::Write => {
                    let row = if matches!(r, R::Lapse) { "0000000000001234" } else { "a" };
                    put_change(&mut bytes, &[Step::Text(row)], &[], None, None);
                    let c = Reader::new(&bytes).change(Type::Remove, false, &mut keys).unwrap();
                    let n = if matches!(r, R::Lapse) { Numbers { stream: 7, ..n } } else { n };
                    put_change_record(&mut out, seq, &n, &c);
                }
                R::End => {
                    put_steps(&mut bytes, &[Step::Text("a")]);
                    let row = Reader::new(&bytes).steps().unwrap();
                    put_outcome_record(&mut out, seq, &n, &row, Outcome::Refusal(LAPSED));
                }
            }
        }
        let count = u32::try_from(recs.len()).unwrap();
        seal(&mut out, &Head { resource, group: 0, term: 1, base: 1, time: 0 }, count).unwrap();
        out
    }

    /// Steps of server 0, each an input and what it proposed of `orders`:
    /// a gain of `orders`, the apply of `S`'s lapse, or another input.
    fn run(steps: &[(&str, &[R])]) {
        let mut l = Lapses::default();
        let mut keys = Keys::new();
        let none = NodeOut::default();
        for &(input, recs) in steps {
            let lapse = batch(sessions(), &[R::Lapse]);
            let seen = match input {
                "gain" => Seen::Gained { resource: orders(), group: 0, term: 1 },
                "apply" => Seen::Apply { resource: sessions(), group: 0, index: 1, term: 1, data: &lapse },
                _ => Seen::Other,
            };
            let out = (input != "gain" && !recs.is_empty())
                .then(|| NodeOut { proposals: vec![(orders(), 0, batch(orders(), recs))], ..NodeOut::default() });
            l.step(0, sessions(), &seen, out.as_ref().unwrap_or(&none), &mut keys);
        }
    }

    /// A batch judged before the apply may hold the session's writes; the
    /// next holds only its end.
    #[test]
    fn a_batch_judged_before_the_apply_may_write_and_the_next_ends() {
        run(&[("gain", &[]), ("apply", &[]), ("propose", &[R::Write]), ("propose", &[R::End])]);
    }

    #[test]
    #[should_panic(expected = "monitor: after-lapse: server 0 group 0: proposed a record of session 0x1234")]
    fn a_write_judged_after_the_apply_is_red() {
        run(&[("gain", &[]), ("apply", &[]), ("propose", &[R::Write]), ("propose", &[R::Write])]);
    }

    /// The batch sealed in the apply's own step was judged before its
    /// feed; the next was not.
    #[test]
    #[should_panic(expected = "monitor: after-lapse: server 0 group 0: proposed a record of session 0x1234")]
    fn a_batch_sealed_in_the_apply_s_step_may_write_and_the_next_not() {
        run(&[("gain", &[]), ("apply", &[R::Write]), ("propose", &[R::Write])]);
    }

    #[test]
    #[should_panic(expected = "monitor: after-lapse: server 0 group 0: proposed a record of session 0x1234")]
    fn a_write_after_a_gain_past_the_apply_is_red() {
        run(&[("apply", &[]), ("gain", &[]), ("propose", &[R::Write])]);
    }

    #[test]
    #[should_panic(expected = "monitor: after-lapse: server 0 group 0: proposed an end of session 0x1234")]
    fn an_end_with_no_lapse_applied_is_red() {
        run(&[("gain", &[]), ("propose", &[R::End])]);
    }

    /// Under `Inside`, what steps of server 0 did, in Node's order: a gain
    /// of `orders`, the apply of `S`'s lapse, or a batch of `orders` sealed,
    /// as `kernel::Node::take_done` gives them; `|` ends a step.
    fn run_done(done: &[&str], batches: &[&[R]]) {
        let mut l = Lapses::default();
        let mut keys = Keys::new();
        let lapse = batch(sessions(), &[R::Lapse]);
        let entry =
            |key: ([u8; 16], u16), index: u64| (key == (sessions(), 0) && index == 1).then_some((1, &lapse[..]));
        let mut batches = batches.iter();
        let mut step = Vec::new();
        for &d in done.iter().chain(&["|"]) {
            match d {
                "gain" => step.push(kernel::Done::Gained { group: (orders(), 0), term: 1 }),
                "apply" => step.push(kernel::Done::Applied { group: (sessions(), 0), index: 1 }),
                "seal" => {
                    let recs = batches.next().expect("a batch for each seal");
                    step.push(kernel::Done::Sealed { group: (orders(), 0), batch: batch(orders(), recs) });
                }
                _ => {
                    l.step(0, sessions(), &Seen::Other, &NodeOut::default(), &mut keys);
                    l.done(0, sessions(), &step, &entry, &mut keys);
                    step.clear();
                }
            }
        }
    }

    /// Under `Inside`, a batch whose judging began before the apply, in
    /// the apply's own step, may hold the session's write; the next holds
    /// only its end.
    #[test]
    fn inside_a_batch_judged_from_before_the_apply_in_its_step_may_write() {
        run_done(&["gain", "|", "seal", "apply", "seal", "seal"], &[&[R::Write], &[R::Write], &[R::End]]);
    }

    /// Under `Inside`, the batch judged from a seal after the apply, in the
    /// apply's own step, is judged (spec/SHELL.md 5.1, "Finishing H4c"):
    /// the step-by-step form left it out.
    #[test]
    #[should_panic(expected = "monitor: after-lapse: server 0 group 0: proposed a record of session 0x1234")]
    fn inside_a_write_judged_after_the_apply_in_its_step_is_red() {
        run_done(&["gain", "|", "apply", "seal", "seal"], &[&[R::Write], &[R::Write]]);
    }

    /// Under `Inside`, a write judged a step after the apply is red.
    #[test]
    #[should_panic(expected = "monitor: after-lapse: server 0 group 0: proposed a record of session 0x1234")]
    fn inside_a_write_judged_a_step_after_the_apply_is_red() {
        run_done(&["gain", "|", "apply", "seal", "|", "seal"], &[&[R::Write], &[R::Write]]);
    }

    /// Under `Inside`, a gain after the apply, in its step, begins a
    /// judging the lapse binds.
    #[test]
    #[should_panic(expected = "monitor: after-lapse: server 0 group 0: proposed a record of session 0x1234")]
    fn inside_a_write_after_a_later_gain_is_red() {
        run_done(&["apply", "gain", "seal"], &[&[R::Write]]);
    }

    /// Under `Inside`, an apply of `#sessions` its log does not hold.
    #[test]
    #[should_panic(
        expected = "monitor: after-lapse: server 0 applied index 1 of `#sessions` group 0, which its log does not hold"
    )]
    fn inside_an_apply_not_in_the_log_is_red() {
        let mut l = Lapses::default();
        let done = [kernel::Done::Applied { group: (sessions(), 0), index: 1 }];
        l.done(0, sessions(), &done, &|_, _| None, &mut Keys::new());
    }
}
