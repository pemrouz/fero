//! The watchdog's kernel half (spec/HEAL.md 2.8, step G12's kernel half):
//! the front's judge of the main thread's health ([`Watch`], one a
//! process), and each kernel thread's verdict as it was last told it
//! ([`Told`], one a thread), which every record reads.
//!
//! The main thread **answers** by a take, a line call (SHAPES 10.1 call 2);
//! it is **needed** while something it must answer is there for it: a call
//! or a slice-4 app-rule write handed up (kind 2), or notices (kinds 7 and
//! 8). A main thread that has not taken for the watchdog's wait W since it
//! was first needed after its last take is **stalled**; its first take
//! after that makes it healthy again. W is 2,000 ms (HEAL 2.8, "As built in
//! the kernel"), a dial Node passes.
//!
//! The front judges once a process, since the line is one a process: Node
//! hands it each line call's record (kind 24), each wait `io` gives it and
//! each tick's time, and hands each verdict change to every kernel thread
//! as kind 23's form 20, a draft owed after HT. Each thread keeps what the
//! last one said in a [`Told`], and every record is one field read of it:
//! - `watchdog.1`: a stalled server's leaders hand their groups away
//!   ([`Told::hands_away`], which Node gives each copy's
//!   [`crate::heal::Heal::stalled`]), and keep them awake until then
//!   ([`Told::keeps_awake`], quiet's busy fact);
//! - `watchdog.2`: it stands for no group ([`Told::stands`]), takes no
//!   transfer and asks for no hand-back (`heal.rs`'s `Pull`, given
//!   [`Told::stalled`]); it still votes;
//! - `watchdog.3`: its answers say so ([`Told::unhealthy`], `APPENDED`'s
//!   bit 5);
//! - `error-shape.4`, the kernel's half: a call or an app-rule write it
//!   would hand up is answered `busy` ([`Told::busy`]).
//!
//! It is pure state: each input is a method and time comes in as a number
//! (Node's steady clock, in milliseconds). A take's record is a field write
//! or two, a healthy main thread's tick one compare, and a thread's check
//! one field read; nothing touches the heap.
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).

use rule::rule;

/// A time that never comes: a main thread that is not needed has no wait
/// to run out.
pub const NEVER: u64 = u64::MAX;

/// The judge's `due` while stalled: a time no tick reaches, so a stalled
/// judge's tick is the same one compare as a healthy one's.
const STALLED: u64 = u64::MAX - 1;

/// SHAPES 10.1's take, the one line call that answers.
pub const TAKE: u8 = 2;

/// A verdict on the main thread, as the front gives it and each thread is
/// told it (kind 23's form 20, `u8` 1 stalled or 0 healthy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It answers.
    Healthy,
    /// It has not taken for W since it was needed.
    Stalled,
}

/// The front's judge of the main thread: one a process, on the front
/// thread (on the one kernel thread under `one`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watch {
    /// W, in milliseconds.
    wait_ms: u64,
    /// When the wait runs out: W after the first wait since the last take;
    /// [`NEVER`] while nothing waits, and `STALLED` once stalled, which
    /// holds the verdict too.
    due: u64,
    /// When the main thread last took; [`NEVER`] before its first take.
    took: u64,
    /// How many times the verdict changed, either way.
    flips: u64,
}

impl Watch {
    /// A judge that waits `wait_ms`, W, healthy and waiting on nothing.
    #[must_use]
    pub fn new(wait_ms: u64) -> Watch {
        Watch { wait_ms, due: NEVER, took: NEVER, flips: 0 }
    }

    /// A line call's record (kind 24): its number `call` (SHAPES 10.1) at
    /// `now`. A take answers: it ends the wait, and a stalled main thread
    /// is healthy again, which it gives. Any other call moves nothing.
    #[inline]
    pub fn called(&mut self, call: u8, now: u64) -> Option<Verdict> {
        if call != TAKE {
            return None;
        }
        let stalled = self.due == STALLED;
        self.took = now;
        self.due = NEVER;
        if stalled {
            self.flips += 1;
            return Some(Verdict::Healthy);
        }
        None
    }

    /// A wait at `now`: a call, an app-rule write or notices are there for
    /// the main thread to take. The first since the last take starts W;
    /// the rest move nothing.
    #[inline]
    pub fn woke(&mut self, now: u64) {
        if self.due == NEVER {
            self.due = now.saturating_add(self.wait_ms).min(STALLED - 1);
        }
    }

    /// The front's tick at `now`: stalled, once the wait has run out with
    /// no take. A tick is one compare, but the one that gives the stall.
    #[inline]
    pub fn tick(&mut self, now: u64) -> Option<Verdict> {
        if now < self.due {
            return None;
        }
        self.due = STALLED;
        self.flips += 1;
        Some(Verdict::Stalled)
    }

    /// Whether the last verdict said stalled.
    #[inline]
    #[must_use]
    pub fn stalled(&self) -> bool {
        self.due == STALLED
    }

    /// When the main thread last took (health); none before its first.
    #[must_use]
    pub fn took(&self) -> Option<u64> {
        (self.took != NEVER).then_some(self.took)
    }

    /// When the wait runs out, the front's next look; [`NEVER`] while
    /// nothing waits, and while stalled, which only a take ends.
    #[must_use]
    pub fn due(&self) -> u64 {
        if self.due == STALLED {
            NEVER
        } else {
            self.due
        }
    }

    /// How many times the verdict changed, either way, each a form 20 to
    /// every kernel thread (HEAL 2.8, "Health"): a main thread that takes
    /// just past W with work always waiting flips it at every turn. For
    /// health later; its name there is the owner's.
    #[must_use]
    pub fn flips(&self) -> u64 {
        self.flips
    }

    /// W, in milliseconds.
    #[must_use]
    pub fn wait_ms(&self) -> u64 {
        self.wait_ms
    }
}

/// A kernel thread's verdict, as the last form 20 told it: one a thread,
/// healthy until told otherwise. Each read is one field read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told {
    stalled: bool,
}

impl Told {
    /// A thread told nothing yet: healthy.
    #[must_use]
    pub fn new() -> Told {
        Told { stalled: false }
    }

    /// Form 20: the front's verdict `v`. Whether it changed what this
    /// thread was told; at a change Node tells each copy's `Heal`.
    pub fn told(&mut self, v: Verdict) -> bool {
        let stalled = v == Verdict::Stalled;
        let changed = stalled != self.stalled;
        self.stalled = stalled;
        changed
    }

    /// Whether this thread was told stalled, the verdict as it is: what
    /// Node gives `PullFacts::stalled` and `Pull::takes`, whose own markers
    /// read it (`watchdog.2`).
    #[inline]
    #[must_use]
    pub fn stalled(&self) -> bool {
        self.stalled
    }

    /// `watchdog.2`: whether a copy this thread follows may stand. Node
    /// ticks it with Raft's `tick` if so, else with `tick_quiesced`.
    #[inline]
    #[must_use]
    pub fn stands(&self) -> bool {
        // `watchdog.2`: a stalled server stands for no group. Off, its
        // copies stand as a healthy server's do.
        !rule!("watchdog.2", self.stalled, off = false)
    }

    /// `watchdog.1`: whether each group a copy of this thread leads is
    /// handed away, what Node gives `Heal::stalled`.
    #[inline]
    #[must_use]
    pub fn hands_away(&self) -> bool {
        // `watchdog.1`: a stalled server hands away each group it leads.
        // Off, it leads on.
        rule!("watchdog.1", self.stalled, off = false)
    }

    /// `watchdog.1`, a line of it: whether each group a copy of this
    /// thread leads is kept awake, what Node gives as quiet's busy fact
    /// (`quiet::Facts::busy`, HEAL 2.9) for each copy it leads, beside
    /// its Raft's own. A group to be handed away never goes quiet, so its
    /// Raft ticks, its followers answer and its heal steps until one can
    /// take it. It reads `hands_away`, so it turns off with it.
    #[inline]
    #[must_use]
    pub fn keeps_awake(&self) -> bool {
        self.hands_away()
    }

    /// `watchdog.3`: `APPENDED`'s bit 5 on each answer this thread's
    /// copies send, as `wire::raft_heal::put_appended` takes it.
    #[inline]
    #[must_use]
    pub fn unhealthy(&self) -> bool {
        // `watchdog.3`: its answers say its main thread is stalled. Off,
        // they say healthy.
        rule!("watchdog.3", self.stalled, off = false)
    }

    /// `error-shape.4`, the kernel's half: whether a call or an app-rule
    /// write that Node would hand up to the main thread is answered `busy`
    /// (SHAPES 11.7, code 75) in place of being held.
    #[inline]
    #[must_use]
    pub fn busy(&self) -> bool {
        // `error-shape.4`: a call or an app-rule write is answered `busy`
        // while the main thread is stalled. Off, it is handed up to wait.
        rule!("error-shape.4", self.stalled, off = false)
    }
}
