//! The take-over of a box's directory host (spec/HEAL.md 2.13, "The
//! take-over"; `soft-directory.6`). Each server whose settings name the
//! box's `rendezvous` address keeps one [`Takeover`]: each time its link
//! there ends or its dial there fails, it waits the drawn delay, then
//! tries to bind the address, and whoever binds hosts. The delays are
//! drawn, so two servers of one box do not try in step, and the range
//! doubles while the failures go on, so a box of many servers does not
//! spin. `io`'s directory host and the world draw them by this one code.

use rule::rule;

/// The shortest wait after a failure, in ms.
pub const TAKEOVER_FROM: u64 = 50;
/// The range drawn from after the first failure, in ms: 50 to 249.
pub const TAKEOVER_SPAN: u64 = 200;
/// The longest wait, in ms.
pub const TAKEOVER_MOST: u64 = 5_000;

/// Doublings past which the range is wider than [`TAKEOVER_MOST`].
const DOUBLINGS: u32 = 5;

/// One server's take-over: its failures since a link there was last up,
/// and its draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Takeover {
    fails: u32,
    draw: u64,
}

impl Takeover {
    /// A server's take-over; `seed` picks its draws.
    #[must_use]
    pub const fn new(seed: u64) -> Takeover {
        Takeover { fails: 0, draw: seed }
    }

    /// Its link to the host ended or its dial there failed: the ms to wait
    /// before it tries to bind the address. The range is 50 to 249 ms after
    /// the first failure since a link was up and twice as wide after each
    /// further one, at most 5 s (`soft-directory.6`).
    pub fn failed(&mut self) -> Option<u64> {
        let span = TAKEOVER_SPAN << self.fails.min(DOUBLINGS);
        self.fails = self.fails.saturating_add(1);
        let wait = (TAKEOVER_FROM + self.next() % span).min(TAKEOVER_MOST);
        rule!("soft-directory.6", Some(wait), off = None)
    }

    /// A link to the host is up: the next failure's range is the first's.
    pub fn up(&mut self) {
        self.fails = 0;
    }

    /// splitmix64's step.
    fn next(&mut self) -> u64 {
        self.draw = self.draw.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.draw;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}
