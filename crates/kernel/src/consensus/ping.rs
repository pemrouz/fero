//! Pings between members (`link-pings.1`; spec/SHELL.md 2.6).
//!
//! A `PING` carries its sender's wall clock (SHAPES 7.3), the reading a
//! leader's writer time is made from (`kernel/src/time.rs`). Node sends a
//! member it shares a group with a `PING` when nothing went on that
//! member's link for `ping_ms`, which it knows from its own frames out;
//! and at least one every `ping_most_ms` whatever else went, since a
//! follower answers each heartbeat and would otherwise never ping its
//! leader, whose reading of it would then grow old for ever. A member
//! link's first frame after `HELLO` is a `PING`, so a reading exists
//! before the first write, and the pings keep only member links, each
//! forgotten when it goes down. Under `Threads::Group` the front alone
//! pings, that first `PING` and then every `ping_ms` (spec/SHELL.md 2.15),
//! so no `PING` says a level but the front's (spec/HEAL.md 2.11).

use alloc::collections::BTreeMap;

use rule::rule;

/// What went on each member link, and when.
#[derive(Debug, Default)]
pub(crate) struct Pings {
    /// By link: the steady time of the last frame out, and of the last
    /// `PING` out.
    links: BTreeMap<u32, (u64, u64)>,
}

impl Pings {
    /// A frame went out on `link` at `now`.
    pub(crate) fn went(&mut self, link: u32, now: u64) {
        self.links.entry(link).or_insert((now, now)).0 = now;
    }

    /// A `PING` went out on `link` at `now`.
    pub(crate) fn went_ping(&mut self, link: u32, now: u64) {
        self.links.insert(link, (now, now));
    }

    /// A link is gone: it starts again from its next frame.
    pub(crate) fn gone(&mut self, link: u32) {
        self.links.remove(&link);
    }

    /// Member link `link` came up at `now`: whether it gets a `PING` at
    /// once, its first frame after `HELLO`. Off, none.
    pub(crate) fn up(&mut self, link: u32, now: u64) -> bool {
        rule!(
            "link-pings.1",
            {
                self.links.insert(link, (now, now));
                true
            },
            off = false
        )
    }

    /// The links kept, in order: a view for tests.
    pub(crate) fn kept(&self) -> impl Iterator<Item = u32> + '_ {
        self.links.keys().copied()
    }

    /// When member link `link` is next due a `PING` ([`Pings::due`]), for a
    /// park's end (spec/HEAL.md 2.9): `now` for a link with no frame out
    /// yet.
    pub(crate) fn next(&self, link: u32, now: u64, ping_ms: u64, most_ms: u64) -> u64 {
        self.links.get(&link).map_or(now, |&(any, ping)| any.saturating_add(ping_ms).min(ping.saturating_add(most_ms)))
    }

    /// Whether member link `link` is due a `PING` at `now`: nothing went
    /// on it for `ping_ms`, or no `PING` for `most_ms`. A link with no
    /// frame out yet counts from `now`. Off, none is ever due.
    pub(crate) fn due(&mut self, link: u32, now: u64, ping_ms: u64, most_ms: u64) -> bool {
        let (any, ping) = *self.links.entry(link).or_insert((now, now));
        let due = rule!(
            "link-pings.1",
            now.saturating_sub(any) >= ping_ms || now.saturating_sub(ping) >= most_ms,
            off = false
        );
        if due {
            self.links.insert(link, (now, now));
        }
        due
    }
}
