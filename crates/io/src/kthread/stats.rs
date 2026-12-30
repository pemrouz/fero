//! What a kernel thread counts: the loop's own numbers and the first
//! resource's copies, for tests, `bare`'s lines and the pin's sheet, and
//! with the meter on what each step hands out (spec/SHELL.md 5.5).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use kernel::RowBody;

use super::Run;
use crate::meter;

/// What the loop counts, for tests, `bare`'s lines and the pin's sheet.
#[derive(Debug, Default)]
pub struct Stats {
    /// Steps taken.
    pub steps: AtomicU64,
    /// The loop's passes.
    pub passes: AtomicU64,
    /// Items taken from the ask inbox.
    pub asks: AtomicU64,
    /// Whether the ask inbox is paused now.
    pub paused: AtomicBool,
    /// Parks begun.
    pub parks: AtomicU64,
    /// Blocks: parks in which an item came whose wake came 10 ms or more
    /// after its count, a late wake (the pin: 0).
    pub blocks: AtomicU64,
    /// Parks that ran out while an item came whose wake had not come yet:
    /// a block, or a wake that came within its 10 ms.
    pub lates: AtomicU64,
    /// Pauses of the ask inbox, by cause: the journal's outbox, a link
    /// thread's, the reader's, the tape writer's.
    pub pauses: [AtomicU64; 4],
    /// A clean stop's wait for the tape writer is over (SHELL 2.9).
    pub tape_closed: AtomicBool,
    /// A test's plant (SHELL 2.9): while set, the next tick's look at Node
    /// panics on the kernel thread, outside any step. Never set in the
    /// product.
    pub plant: AtomicBool,
    /// A test's plant (spec/SHELL.md 2.15): set to 1, the next pass holds
    /// between its line read and its inbox take, the switch at 2, until
    /// the test sets it to 0 (at most 10 s) or the stop comes. Set to 3,
    /// the hold (the switch at 4) lasts through a stop. Never set in the
    /// product.
    pub gap: AtomicU64,
    /// The buffers waiting in the tape's outbox, as the last tick saw them
    /// (SHELL 2.9).
    pub tape_out: AtomicU64,
    /// The pauses' total time, in nanoseconds.
    pub paused_ns: AtomicU64,
    /// The durable mark.
    pub mark: AtomicU64,
    /// Wakes given.
    pub wakes: AtomicU64,
    /// Restores and read-backs asked of the reader.
    pub restores: AtomicU64,
    /// Restores held until the durable mark reaches their last row.
    pub held: AtomicU64,
    /// The most pieces of restores stepped one after another with something
    /// else waiting (spec/SHELL.md 2.15, the pin under `shared`: 1).
    pub pieces: AtomicU64,
    /// Parks with a piece of a restore still to step (the pin: 0).
    pub owed: AtomicU64,
    /// The most steps a line call can have waited: from the loop's last
    /// look that found none to the call's own step.
    pub call_wait: AtomicU64,
    /// Read-backs asked.
    pub backs: AtomicU64,
    /// For each group of the first resource opened, as its copy here
    /// knows it: whether it leads, its term, its commit and its applied
    /// index.
    pub leads: [AtomicBool; 2],
    /// Each group's term.
    pub term: [AtomicU64; 2],
    /// Each group's commit.
    pub commit: [AtomicU64; 2],
    /// Each group's applied index.
    pub applied: [AtomicU64; 2],
    /// With the meter on, the change records this thread's open groups
    /// applied, as the last tick saw them (`Group::records`; spec/SHELL.md
    /// 2.15).
    pub records: AtomicU64,
    /// Ticks stepped.
    pub ticks: AtomicU64,
    /// Under `group`, the resources in this thread's table (spec/SHELL.md
    /// 2.15).
    pub routes: AtomicU64,
    /// `flow`'s counts as the last tick saw them: batches that joined a
    /// ring, records parts built, and walks again (`flow::Counts`; PERF-11's
    /// "encoded once", spec/SHELL.md 5.5).
    pub flow: [AtomicU64; 3],
}

impl Run {
    /// Each copy of the first resource, as `bare` and the tests read it.
    pub(super) fn publish(&mut self) {
        if self.faulted {
            return;
        }
        let s = &self.k.stats;
        assert!(!s.plant.load(Ordering::Acquire), "a planted panic on the kernel thread, outside a step");
        s.tape_out.store(u64::try_from(self.k.writer.waiting()).unwrap_or(u64::MAX), Ordering::Release);
        let c = self.node.flow().counts();
        #[cfg(feature = "peaks")]
        crate::links::PEAK[1].fetch_max(c.peak, Ordering::Relaxed);
        for (at, n) in s.flow.iter().zip([c.batches, c.parts, c.walks]) {
            at.store(n, Ordering::Release);
        }
        let me = self.k.thread;
        let on_one = self.routes.get(&self.first).copied();
        // Under `group` the groups of the first resource publish on the front's
        // stats, where the one thread's publish.
        let s = match &self.k.group {
            Some(g) if on_one.is_some_and(|t| t.contains(&me)) => &g.front,
            Some(_) => s,
            None => s,
        };
        let publish = |group: u16, v: &kernel::CopyView| {
            let g = usize::from(group);
            s.leads[g].store(v.leads, Ordering::Release);
            s.term[g].store(v.term, Ordering::Release);
            s.commit[g].store(v.commit, Ordering::Release);
            s.applied[g].store(v.applied, Ordering::Release);
        };
        if self.k.group.as_ref().is_some_and(|g| g.shared) {
            // A shared thread holds groups of many resources, of which
            // the first one's alone are published (spec/SHELL.md 2.15).
            for g in (0..2u16).filter(|&g| on_one.is_some_and(|t| t[usize::from(g)] == me)) {
                if let Some(v) = self.node.copy(self.first, g) {
                    publish(g, &v);
                }
            }
        } else {
            let mut first = None;
            for ((resource, group), v) in self.node.copies() {
                if first.is_none_or(|f| f == resource) && group < 2 {
                    first = Some(resource);
                    publish(group, &v);
                }
            }
        }
        // Read by the meter's line alone: with the meter off, not summed
        // (spec/SHELL.md 2.15). Each group this thread holds, walked in
        // place: no allocation at a tick.
        if self.k.meter.is_none() {
            return;
        }
        let node = &self.node;
        let records = |held: &mut dyn Iterator<Item = (u64, u16)>| -> u64 {
            held.filter_map(|(r, g)| node.group(r, g)).map(|(group, _)| group.records()).sum()
        };
        let records = if self.k.group.is_some() {
            records(
                &mut self
                    .routes
                    .iter()
                    .flat_map(|(&r, t)| (0..2u16).filter(move |&g| t[usize::from(g)] == me).map(move |g| (r, g))),
            )
        } else {
            records(&mut self.opened.iter().flat_map(|&r| [(r, 0), (r, 1)]))
        };
        self.k.stats.records.store(records, Ordering::Release);
    }

    /// The copies here of `resource` closed, its table lost: none leads. The
    /// next [`Run::publish`] says what the copies left do.
    pub(super) fn unled(&self, resource: u64) {
        let Some(group) = &self.k.group else {
            return self.k.stats.leads.iter().for_each(|l| l.store(false, Ordering::Release));
        };
        let threads = self.routes.get(&self.first).filter(|_| resource == self.first);
        for (led, _) in
            group.front.leads.iter().zip(threads.into_iter().flatten()).filter(|(_, t)| **t == self.k.thread)
        {
            led.store(false, Ordering::Release);
        }
    }

    /// With the meter on: what a step hands out, counted before its
    /// effects take it.
    pub(super) fn count_out(&self, len: usize) {
        let Some(m) = &self.k.meter else { return };
        let o = &self.out;
        meter::add(&m.tape, u64::try_from(self.k.tape.buf.len().saturating_sub(len)).unwrap_or(0));
        if !o.rows.is_empty() || o.flush {
            meter::add(&m.buffers, 1);
            meter::add(&m.flush_asks, u64::from(o.flush));
            meter::add(&m.rows, o.rows.len() as u64);
            for r in &o.rows {
                if let RowBody::Entry { batch, .. } = &r.body {
                    meter::add(&m.entries, 1);
                    meter::add(&m.entry_bytes, batch.len() as u64);
                }
            }
        }
        meter::add(&m.sent, o.frames.len() as u64);
        meter::add(&m.sent_bytes, o.frames.iter().map(|(_, f)| f.len() as u64).sum());
    }
}
