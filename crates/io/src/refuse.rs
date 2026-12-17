//! A named refusal: one of SHAPES 11.7's names, its code and a plain
//! sentence that says what happened (spec/SHELL.md 1.1, "As built at H1").
//! A process that stops on one writes the sentence on its error stream and
//! exits with the code as its status.

use std::error::Error;
use std::fmt;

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
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.name, self.code, self.why)
    }
}

impl Error for Refused {}
