//! How a kernel thread ends: a fault, a halt by a named refusal, another
//! thread's halt under `group`, and the tape at a clean stop
//! (spec/SHELL.md 2.2, 2.9, 2.15). Its waits are parks of a millisecond
//! between looks, each bounded by the tape's dial.

use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use rule::rule;

use super::{Lined, Run};
use crate::clock;
use crate::journal::{Said, Stop};
use crate::Refused;

/// The process's halt under `group`: 0 while running, then [`HALT_KEEP`]
/// when every thread hands its tape before the process stops (a fault), or
/// [`HALT_DROP`] when each drops its tail (any other halt); and how many
/// threads have done so.
#[derive(Debug, Default)]
pub struct Halting {
    /// The state.
    pub state: AtomicU64,
    /// Threads that handed or dropped their tape, or closed it at a stop.
    pub handed: AtomicU64,
}

/// A halt that writes every thread's tape.
pub const HALT_KEEP: u64 = 1;
/// A halt that drops every thread's tail.
pub const HALT_DROP: u64 = 2;

/// Why the loop stopped the process (SHELL 2.2).
#[derive(Debug)]
pub enum Halt {
    /// A named refusal: `disk-full`, `dir-held`, and since V5-59
    /// `dir-condemned` (the journal's stop after a failed write or flush)
    /// and `journal-unreadable` (a read the journal could not answer).
    Refused(Refused),
    /// A thread of the process gone, a fault with no name (SHELL 2.14):
    /// its sentence.
    Unnamed(String),
    /// A kernel fault (SHELL 2.9): a panic in Node's step, its text. The
    /// tape holds the faulting input, unless `input-recorder.5` is off.
    Fault(String),
}

/// The refusal a journal's stop halts the process with.
pub(super) fn stopped(stop: Stop) -> Refused {
    match stop {
        Stop::Full(r) | Stop::Held(r) => r,
        Stop::Condemned(why) => Refused::dir_condemned(why),
    }
}

/// A panic's text.
pub(crate) fn panic_text(p: &(dyn Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no text".into())
}

impl Run {
    /// A kernel fault (`input-recorder.5`): the buffer that holds the
    /// faulting input handed after every one before it, and the writer
    /// given up to the dial's time to write them all, a park of a
    /// millisecond between looks; then the halt, with the panic's text.
    /// Off, the halt at once, and the tape on disk ends before the fault.
    pub(super) fn fault(&mut self, p: &(dyn Any + Send)) {
        self.faulted = true;
        let text = panic_text(p);
        rule!("input-recorder.5", {
            if self.k.writer.give(&mut self.k.tape.buf).is_ok() {
                self.wait_writer();
            }
        });
        self.halt(Halt::Fault(text));
    }

    /// The tape's outbox tried until it is empty and the writer has
    /// written every buffer handed, a park of a millisecond between looks,
    /// for at most the dial's time: a writer that died or a disk that hangs
    /// cannot hold a stop for ever.
    fn wait_writer(&mut self) {
        let until = clock::steady_ns().saturating_add(self.k.writer.dials().wait_ns);
        loop {
            match self.k.writer.flush() {
                Ok(true) if self.k.writer.written() => return,
                Ok(_) => {}
                Err(_) => return,
            }
            if clock::steady_ns() >= until {
                return;
            }
            thread::park_timeout(Duration::from_millis(1));
        }
    }

    /// The journal's outbox tried until it is empty, a park of a
    /// millisecond between looks, for at most the tape's dial: a clean
    /// stop's tape names no row that never reached the journal (spec/
    /// SHELL.md 2.15).
    fn wait_journal(&mut self) {
        let until = clock::steady_ns().saturating_add(self.k.writer.dials().wait_ns);
        while let Ok(false) = self.k.journal.flush() {
            if clock::steady_ns() >= until {
                return;
            }
            thread::park_timeout(Duration::from_millis(1));
        }
    }

    /// A clean stop's tape (SHELL 2.9): the last digest on, the rest
    /// handed, and the writer waited for, as a fault's is. The server
    /// stops the writer after this thread, and the writer writes every
    /// buffer it was given.
    pub(super) fn close_tape(&mut self) {
        self.wait_journal();
        self.k.tape.stop();
        if self.k.writer.give(&mut self.k.tape.buf).is_ok() {
            self.wait_writer();
        }
        self.k.stats.tape_closed.store(true, Ordering::Release);
    }

    /// Stops the process for `h`, or follows the halt of the thread that did
    /// first.
    pub(super) fn halt(&mut self, h: Halt) {
        // A queue found gone: the journal gives its stop to every thread
        // before it ends, so a stop on the returns names the halt (spec/
        // SHELL.md 2.15). With none there and the stop asked, the thread
        // at the queue's other end stopped for it: no halt, and this
        // thread ends as at a clean stop, its tape handed whole.
        let h = match h {
            Halt::Unnamed(why) => match self.stop_said() {
                Some(r) => Halt::Refused(r),
                None if self.k.stop.load(Ordering::Acquire) => {
                    self.ending = true;
                    return;
                }
                None => Halt::Unnamed(why),
            },
            h => h,
        };
        if !self.done {
            if let Some(g) = &self.k.group {
                // Under `group` the first thread to halt halts them all; a
                // later one follows it.
                let state = if matches!(h, Halt::Fault(_)) { HALT_KEEP } else { HALT_DROP };
                if g.halting.state.compare_exchange(0, state, Ordering::AcqRel, Ordering::Acquire).is_err() {
                    self.follow_halt();
                    return;
                }
            }
            self.done = true;
            // A fault wrote its tape; any other halt that is no clean stop
            // drops the tail, counted (SHELL 2.9).
            if !matches!(h, Halt::Fault(_)) {
                self.k.writer.drop_tail(&mut self.k.tape.buf);
            }
            (self.k.halt)(h);
        }
    }

    /// At a fault, the records of line calls left on the front's queue
    /// stepped before its tape goes, so the call that faulted another
    /// thread is on it (spec/SHELL.md 2.15).
    fn records(&mut self) {
        while self.k.thread == kernel::hub::FRONT {
            match self.next_lined() {
                Some(r @ Lined::Records(_)) => self.lined(r),
                Some(_) => {}
                None => return,
            }
        }
    }

    /// A stop the journal gave, waiting on the returns: its refusal. The
    /// marks before it are dropped, since the thread halts.
    fn stop_said(&mut self) -> Option<Refused> {
        while let Ok(Some(s)) = self.k.said.try_recv() {
            if let Said::Stop(stop) = s {
                return Some(stopped(stop));
            }
        }
        None
    }

    /// Another kernel thread halted the process: this one hands its tape's
    /// buffer and waits for the writer, as a fault does, or drops its tail
    /// as the halt says; then it ends and is counted.
    pub(super) fn follow_halt(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        let Some(g) = &self.k.group else { return };
        let halting = Arc::clone(&g.halting);
        if halting.state.load(Ordering::Acquire) == HALT_KEEP {
            rule!("input-recorder.5", {
                self.records();
                if self.k.writer.give(&mut self.k.tape.buf).is_ok() {
                    self.wait_writer();
                }
            });
        } else {
            self.k.writer.drop_tail(&mut self.k.tape.buf);
        }
        halting.handed.fetch_add(1, Ordering::AcqRel);
    }
}
