//! A named refusal: one of SHAPES 11.7's names, its code and a plain
//! sentence that says what happened (spec/SHELL.md 1.1, "As built at H1").
//! A process that stops on one writes the sentence on its error stream and
//! exits with the code as its status.

use std::error::Error;
use std::fmt;
use std::io::Write;

/// What the shell refused, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The name, as SHAPES 11.7 spells it.
    pub name: &'static str,
    /// Its code in SHAPES 11.7.
    pub code: u8,
    /// One plain sentence for the person who reads it.
    pub why: String,
}

impl Refused {
    /// `no-server-here` (126): a server cannot run on this platform.
    #[must_use]
    pub fn no_server_here(why: String) -> Self {
        Refused { name: "no-server-here", code: 126, why }
    }

    /// `dir-held` (122): another process holds the dir, or took it over.
    #[must_use]
    pub fn dir_held(why: String) -> Self {
        Refused { name: "dir-held", code: 122, why }
    }

    /// `disk-full` (71): the disk has no room for the next journal segment
    /// (`journal.18`, SHELL 2.3).
    #[must_use]
    pub fn disk_full(why: String) -> Self {
        Refused { name: "disk-full", code: 71, why }
    }

    /// `config` (120): the start's settings do not hold together, such as
    /// a member list that names one member twice, or an address to listen
    /// on that `links.6` does not allow (SHELL 2.7).
    #[must_use]
    pub fn config(why: String) -> Self {
        Refused { name: "config", code: 120, why }
    }

    /// Stops the process on this refusal: its sentence on the error stream,
    /// and its code as the exit status.
    pub fn stop(&self) -> ! {
        // The process stops either way; a sentence it cannot write is lost.
        let _ = writeln!(std::io::stderr(), "{self}");
        std::process::exit(i32::from(self.code))
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.name, self.code, self.why)
    }
}

impl Error for Refused {}
