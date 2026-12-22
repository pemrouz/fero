//! The meter (spec/SHELL.md 5.5, "PERF-09's look"): where a server's time
//! goes, counted. A test's switch, `bare`'s `FERO_BARE_METER=1`, off in the
//! product.
//!
//! The kernel thread counts, by input (the split's seven), its steps,
//! their time inside Node's step and the time of their effects; its passes,
//! its spin's time, its parks and their time; the client frames and the
//! asks in them; the rows it hands the journal, their entries and the
//! entries' bytes, and the buffers they go in; the frames it hands the
//! link threads and their bytes; the tape's bytes; and the entries its
//! groups applied, with the steps that applied some. The journal thread
//! counts its rounds, flushes, rows and bytes, and the time of its writes
//! and of its flushes. Each count has one writer thread, so a count is a
//! relaxed load and store, never a locked add; a reader reads each count
//! alone, so two counts read at once may be a step apart.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::split::{Input, INPUTS, NAMES};

/// The counts. Each is written by one thread: the kernel thread's by it,
/// the journal's by the journal thread.
#[derive(Debug, Default)]
pub struct Meter {
    /// Steps, by input.
    pub steps: [AtomicU64; INPUTS],
    /// Time inside Node's step, by input, in nanoseconds.
    pub step_ns: [AtomicU64; INPUTS],
    /// Time of the steps' effects (SHELL 2.2's step 5), by input.
    pub effect_ns: [AtomicU64; INPUTS],
    /// The loop's passes.
    pub passes: AtomicU64,
    /// Time in the spin before a park.
    pub spin_ns: AtomicU64,
    /// Parks.
    pub parks: AtomicU64,
    /// Time in parks.
    pub park_ns: AtomicU64,
    /// Client frames stepped.
    pub frames: AtomicU64,
    /// Asks in them.
    pub asks: AtomicU64,
    /// Rows handed the journal.
    pub rows: AtomicU64,
    /// Entry rows among them.
    pub entries: AtomicU64,
    /// The entries' batches' bytes.
    pub entry_bytes: AtomicU64,
    /// Buffers handed the journal.
    pub buffers: AtomicU64,
    /// Steps whose rows asked a flush.
    pub flush_asks: AtomicU64,
    /// Frames handed the link threads.
    pub sent: AtomicU64,
    /// Their bytes.
    pub sent_bytes: AtomicU64,
    /// Bytes put on the tape.
    pub tape: AtomicU64,
    /// Entries the first resource's groups applied.
    pub applied: AtomicU64,
    /// Steps in which they applied some.
    pub applying: AtomicU64,
    /// The journal's rounds.
    pub rounds: AtomicU64,
    /// Its flushes.
    pub flushes: AtomicU64,
    /// Rows it wrote.
    pub jrows: AtomicU64,
    /// Their bytes.
    pub jbytes: AtomicU64,
    /// Time in its writes.
    pub write_ns: AtomicU64,
    /// Time in its flushes.
    pub flush_ns: AtomicU64,
}

/// Adds `n` to a count its one writer holds.
pub fn add(c: &AtomicU64, n: u64) {
    c.store(c.load(Ordering::Relaxed).wrapping_add(n), Ordering::Relaxed);
}

impl Meter {
    /// One step of `input`: its time in Node's step and in its effects.
    pub fn stepped(&self, input: Input, step_ns: u64, effect_ns: u64) {
        let i = input as usize;
        add(&self.steps[i], 1);
        add(&self.step_ns[i], step_ns);
        add(&self.effect_ns[i], effect_ns);
    }

    /// The counts as one line, `meter at=<ns> <name>=<value> ...`, the
    /// three counts by input as `<name>.<input>=<value>`.
    #[must_use]
    pub fn line(&self, at_ns: u64) -> String {
        self.line_of(None, at_ns)
    }

    /// One kernel thread's line under `group` (spec/SHELL.md 2.15, as
    /// built at HT4, pick 15), `meter thread=<k> group=<g> at=<ns> ...`:
    /// the journal's counts only on the front's, thread 0's. With no
    /// thread, the line of [`Meter::line`].
    #[must_use]
    pub fn line_of(&self, thread: Option<(u64, &str)>, at_ns: u64) -> String {
        let r = |c: &AtomicU64| c.load(Ordering::Relaxed);
        let mut s = match thread {
            Some((k, g)) => format!("meter thread={k} group={g} at={at_ns}"),
            None => format!("meter at={at_ns}"),
        };
        let journal = thread.is_none_or(|(k, _)| k == 0);
        for (name, by) in [("steps", &self.steps), ("step_ns", &self.step_ns), ("effect_ns", &self.effect_ns)] {
            for (input, c) in NAMES.iter().zip(by.iter()) {
                s.push_str(&format!(" {name}.{input}={}", r(c)));
            }
        }
        for (name, c) in [
            ("passes", &self.passes),
            ("spin_ns", &self.spin_ns),
            ("parks", &self.parks),
            ("park_ns", &self.park_ns),
            ("frames", &self.frames),
            ("asks", &self.asks),
            ("rows", &self.rows),
            ("entries", &self.entries),
            ("entry_bytes", &self.entry_bytes),
            ("buffers", &self.buffers),
            ("flush_asks", &self.flush_asks),
            ("sent", &self.sent),
            ("sent_bytes", &self.sent_bytes),
            ("tape", &self.tape),
            ("applied", &self.applied),
            ("applying", &self.applying),
        ] {
            s.push_str(&format!(" {name}={}", r(c)));
        }
        if journal {
            for (name, c) in [
                ("rounds", &self.rounds),
                ("flushes", &self.flushes),
                ("jrows", &self.jrows),
                ("jbytes", &self.jbytes),
                ("write_ns", &self.write_ns),
                ("flush_ns", &self.flush_ns),
            ] {
                s.push_str(&format!(" {name}={}", r(c)));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::{add, Meter};
    use crate::split::Input;

    #[test]
    fn a_step_is_counted_by_its_input_and_the_line_names_each_count() {
        let m = Meter::default();
        m.stepped(Input::Client, 700, 300);
        m.stepped(Input::Client, 100, 50);
        m.stepped(Input::Mark, 20, 5);
        add(&m.asks, 64);
        let line = m.line(9);
        for want in [
            "meter at=9 ",
            " steps.client=2 ",
            " steps.mark=1 ",
            " steps.line=0 ",
            " step_ns.client=800 ",
            " effect_ns.client=350 ",
            " effect_ns.mark=5 ",
            " asks=64 ",
        ] {
            assert!(line.contains(want), "{want:?} not in {line}");
        }
        assert!(line.ends_with(" flush_ns=0"), "{line}");
    }

    /// Pick 15: a group thread's line names its thread and group and has
    /// no journal counts; the front's has them.
    #[test]
    fn a_thread_s_line_names_it_and_only_the_front_s_has_the_journal() {
        let m = Meter::default();
        let g = m.line_of(Some((2, "0f0f:1")), 9);
        assert!(g.starts_with("meter thread=2 group=0f0f:1 at=9 "), "{g}");
        assert!(!g.contains(" rounds=") && !g.contains(" flush_ns="), "{g}");
        let f = m.line_of(Some((0, "none")), 9);
        assert!(f.starts_with("meter thread=0 group=none at=9 ") && f.ends_with(" flush_ns=0"), "{f}");
    }
}
