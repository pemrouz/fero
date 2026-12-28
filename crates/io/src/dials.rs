//! The dials' test switch (spec/SHELL.md 5.5, "The dials"): `<name>=<value>`
//! pairs, commas between, each name at most once. `bare` reads it from
//! `FERO_BARE_DIALS`, and the addon's test build (the cargo feature `pins`)
//! from `FERO_PINS_DIALS`. A dial the switch does not name keeps the shell's
//! value, and with no switch every one does.
//!
//! - `threads=<n>`: the link threads, 1, 2 or 4;
//! - `ready=<bytes>`: the most bytes of committed entries one Raft `Ready`
//!   hands out, above 0;
//! - `spin=<µs>`: the kernel thread's spin before a park, 0 for none;
//! - `wake=<µs>`: the wake's window, after a wake, before the kernel thread
//!   may park, 0 for none;
//! - `hold=<n>`: the most inputs in a row whose seal the kernel thread
//!   holds, up to 4,096, 0 for none;
//! - `wait=<µs>`: how long a client link's deliveries may wait after its
//!   last write, 0 for none (client DESIGN 2.10, "The wait before a frame");
//! - `written=<n>`: the journal's spares kept with their blocks written, up
//!   to 256, 0 for none (SHELL 2.3; probes/disk/README.md);
//! - `first=<n>`: the spares written once, before the start, up to 256.
//!
//! The spin, the window and the wait are at most a second each.

use crate::kthread::Loop;
use crate::{journal, links};

/// The most a spin or a window may be, in µs: a second.
const MOST_US: u64 = 1_000_000;

/// The most inputs in a row a seal may be held for: a pass's inputs.
const MOST_HOLD: u32 = 4096;

/// The most spares kept written: 16 GiB of the shell's segments.
const MOST_WRITTEN: u32 = 256;

/// The dials the switch sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// The link threads.
    pub threads: u32,
    /// The most bytes of committed entries one Raft `Ready` hands out.
    pub ready: u64,
    /// The kernel thread's spin before a park, in nanoseconds.
    pub spin_ns: u64,
    /// The wake's window, in nanoseconds.
    pub wake_ns: u64,
    /// The most inputs in a row whose seal is held.
    pub hold: u32,
    /// The wait before a client link's deliveries, in nanoseconds.
    pub wait_ns: u64,
    /// The journal's spares kept with their blocks written.
    pub written: u32,
    /// The spares written once, before the start.
    pub first: u32,
}

impl Dials {
    /// The values a server's options hold.
    #[must_use]
    pub fn of(journal: &journal::Dials, links: &links::Dials, raft: &kernel::Dials, run: &Loop) -> Dials {
        Dials {
            threads: links.threads,
            ready: raft.committed_per_ready,
            spin_ns: run.spin_ns,
            wake_ns: run.after_wake_ns,
            hold: run.hold,
            wait_ns: links.wait_ns,
            written: journal.written,
            first: journal.first,
        }
    }

    /// The shell's values.
    #[must_use]
    pub fn shell() -> Dials {
        Dials::of(&journal::Dials::SHELL, &links::Dials::default(), &kernel::Dials::default(), &Loop::SHELL)
    }

    /// The switch's text read over the shell's values.
    ///
    /// # Errors
    /// The refusal's text: a part that is not `<name>=<value>`, a name
    /// that is no dial or is named twice, or a value out of its range.
    pub fn read(v: &str) -> Result<Dials, String> {
        let mut d = Dials::shell();
        let mut seen: [bool; 8] = [false; 8];
        for part in v.split(',') {
            let Some((name, value)) = part.split_once('=') else {
                return Err(format!("`{part}` is not <name>=<value>"));
            };
            let at = match name {
                "threads" => 0,
                "ready" => 1,
                "spin" => 2,
                "wake" => 3,
                "hold" => 4,
                "wait" => 5,
                "written" => 6,
                "first" => 7,
                _ => return Err(format!("no dial `{name}`: threads, ready, spin, wake, hold, wait, written or first")),
            };
            if seen[at] {
                return Err(format!("{name} is named twice"));
            }
            seen[at] = true;
            let us = || match value.parse::<u64>() {
                Ok(n) if n <= MOST_US => Ok(n * 1_000),
                _ => Err(format!("{name} is a count of µs up to {MOST_US}, not `{value}`")),
            };
            match at {
                0 => {
                    d.threads = match value {
                        "1" => 1,
                        "2" => 2,
                        "4" => 4,
                        _ => return Err(format!("threads is 1, 2 or 4, not `{value}`")),
                    };
                }
                1 => {
                    d.ready = match value.parse::<u64>() {
                        Ok(n) if n > 0 => n,
                        _ => return Err(format!("ready is a count of bytes above 0, not `{value}`")),
                    };
                }
                2 => d.spin_ns = us()?,
                3 => d.wake_ns = us()?,
                5 => d.wait_ns = us()?,
                6 | 7 => {
                    let n = match value.parse::<u32>() {
                        Ok(n) if n <= MOST_WRITTEN => n,
                        _ => return Err(format!("{name} is a count of spares up to {MOST_WRITTEN}, not `{value}`")),
                    };
                    if at == 6 {
                        d.written = n;
                    } else {
                        d.first = n;
                    }
                }
                _ => {
                    d.hold = match value.parse::<u32>() {
                        Ok(n) if n <= MOST_HOLD => n,
                        _ => return Err(format!("hold is a count of inputs up to {MOST_HOLD}, not `{value}`")),
                    };
                }
            }
        }
        Ok(d)
    }

    /// These values put into a server's options.
    pub fn set(self, journal: &mut journal::Dials, links: &mut links::Dials, raft: &mut kernel::Dials, run: &mut Loop) {
        journal.written = self.written;
        journal.first = self.first;
        links.threads = self.threads;
        raft.committed_per_ready = self.ready;
        run.spin_ns = self.spin_ns;
        run.after_wake_ns = self.wake_ns;
        run.hold = self.hold;
        links.wait_ns = self.wait_ns;
    }

    /// The line a server says them in, which the dials' runs read back:
    /// `dials threads <n> ready <bytes> spin <µs> wake <µs> hold <n> wait <µs>`,
    /// and ` written <n> first <n>` when spares are written.
    #[must_use]
    pub fn said(&self) -> String {
        let mut line = format!(
            "dials threads {} ready {} spin {} wake {} hold {} wait {}",
            self.threads,
            self.ready,
            self.spin_ns / 1_000,
            self.wake_ns / 1_000,
            self.hold,
            self.wait_ns / 1_000
        );
        if self.written > 0 || self.first > 0 {
            line.push_str(&format!(" written {} first {}", self.written, self.first));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::{Dials, Loop};
    use crate::{journal, links};

    #[test]
    fn the_switch_sets_only_what_it_names() {
        let shell = Dials::shell();
        assert_eq!(Dials::read("threads=4"), Ok(Dials { threads: 4, ..shell }));
        assert_eq!(Dials::read("ready=16384"), Ok(Dials { ready: 16384, ..shell }));
        assert_eq!(Dials::read("spin=0,wake=0"), Ok(Dials { spin_ns: 0, wake_ns: 0, ..shell }));
        assert_eq!(Dials::read("wake=500,spin=500"), Ok(Dials { spin_ns: 500_000, wake_ns: 500_000, ..shell }));
        assert_eq!(Dials::read("threads=1,ready=1048576"), Ok(Dials { threads: 1, ready: 1 << 20, ..shell }));
        assert_eq!(Dials::read("hold=0"), Ok(Dials { hold: 0, ..shell }));
        assert_eq!(Dials::read("spin=0,hold=4096"), Ok(Dials { spin_ns: 0, hold: 4096, ..shell }));
        assert_eq!(Dials::read("wait=2000"), Ok(Dials { wait_ns: 2_000_000, ..shell }));
    }

    #[test]
    fn the_switch_refuses_what_it_does_not_know() {
        for bad in [
            "threads=3",
            "threads=0",
            "ready=0",
            "ready=x",
            "spin=x",
            "spin=-1",
            "spin=1000001",
            "wake=",
            "tick=5",
            "threads",
            "threads=2,threads=4",
            "spin=5,spin=5",
            "hold=4097",
            "hold=-1",
            "hold=x",
            "wait=x",
            "wait=1000001",
            "wait=5,wait=5",
            "written=257",
            "written=x",
            "written=1,written=1",
            "first=257",
            "first=",
            "",
        ] {
            assert!(Dials::read(bad).is_err(), "{bad} was taken");
        }
    }

    #[test]
    fn with_no_switch_a_server_s_options_stay_the_shell_s() {
        let mut j = journal::Dials::SHELL;
        let (mut l, mut r, mut run) = (links::Dials::default(), kernel::Dials::default(), Loop::SHELL);
        Dials::shell().set(&mut j, &mut l, &mut r, &mut run);
        assert_eq!(
            (j, l, r, run),
            (journal::Dials::SHELL, links::Dials::default(), kernel::Dials::default(), Loop::SHELL)
        );
        assert_eq!(Dials::shell().said(), "dials threads 2 ready 65536 spin 50 wake 500 hold 16 wait 5000");
    }

    /// The journal's written spares go into its dials, and the line says
    /// them only when there are some, so a run with none says the line of the other dials alone.
    #[test]
    fn written_spares_reach_the_journal_and_are_said() {
        let d = Dials::read("written=8,first=2").unwrap();
        assert_eq!(d, Dials { written: 8, first: 2, ..Dials::shell() });
        let mut j = journal::Dials::SHELL;
        d.set(&mut j, &mut links::Dials::default(), &mut kernel::Dials::default(), &mut Loop::SHELL.clone());
        assert_eq!(j, journal::Dials { written: 8, first: 2, ..journal::Dials::SHELL });
        assert!(d.said().ends_with(" wait 5000 written 8 first 2"), "{}", d.said());
        assert!(Dials::read("first=3").unwrap().said().ends_with(" wait 5000 written 0 first 3"));
    }
}
