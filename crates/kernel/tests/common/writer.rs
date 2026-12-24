//! One client's writes in a timed reading: one stream, each write numbered
//! in turn, its floor at the first not yet answered, and the steps that
//! take a sealed batch to its rows. A reading keeps its own clock and says
//! which of these run on it.

use kernel::{Ask, Chunks, Effects, Entry, Group, Input, Reply};
use wire::ask::{AskParts, Item};
use wire::{Keys, Reader};

/// The stream's next number and its floor.
pub struct Writer {
    next: u64,
    floor: u64,
}

impl Writer {
    pub fn new() -> Writer {
        Writer { next: 1, floor: 1 }
    }

    /// The writes whose bytes `bytes` holds, each read by `wire`, numbered
    /// in turn.
    pub fn asks<'a>(&mut self, bytes: &'a [Vec<u8>], keys: &mut Keys) -> Vec<Ask<'a>> {
        bytes
            .iter()
            .map(|b| {
                let w = Reader::new(b).ask_write(keys).expect("a reading's write reads strictly");
                let number = self.next;
                self.next += 1;
                let parts = AskParts {
                    stream: 1,
                    number,
                    floor: self.floor,
                    copy: 0,
                    before: number - 1,
                    count: 1,
                    item: Item::Write(w),
                };
                Ask { reply: Reply { link: 1, tag: 0, ask: number, session: 1 }, parts }
            })
            .collect()
    }

    /// The lowest `n` writes out are answered.
    pub fn answered(&mut self, n: u64) {
        self.floor += n;
    }

    /// Every write out was refused, which leaves the stream's mark where it
    /// was: the next writes take their numbers again.
    pub fn refused(&mut self) {
        self.next = self.floor;
    }
}

/// How many of the step's answers are `done`.
pub fn done(fx: &Effects) -> u64 {
    u64::try_from(fx.answers.iter().filter(|a| a.code == 0).count()).unwrap()
}

/// A seal at `clock`: its batch, empty when it held no record.
pub fn seal(g: &mut Group, c: &mut Chunks, clock: u64, fx: &mut Effects) -> Vec<u8> {
    g.step(c, Input::Seal { clock }, fx);
    core::mem::take(&mut fx.batch)
}

/// The batch `data` at `index` committed, applied and taken: how many asks
/// its commit answered, each `done`.
pub fn settle(g: &mut Group, c: &mut Chunks, index: u64, data: &[u8], fx: &mut Effects) -> u64 {
    g.step(c, Input::Committed { index }, fx);
    let taken = done(fx);
    assert_eq!(taken, u64::try_from(fx.answers.len()).unwrap(), "a commit answers done alone");
    g.step(c, Input::Apply(Entry { index, term: 1, data }), fx);
    g.step(c, Input::Take, fx);
    taken
}
