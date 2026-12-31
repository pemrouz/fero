//! A named refusal: one of SHAPES 11.7's names, its code and a plain
//! sentence that says what happened (spec/SHELL.md 1.1). A process that
//! stops on one writes the sentence on its error stream, which begins with
//! the name and the code, and exits with status 1 (V5-61; SHELL 7.3 item
//! 19).

use std::error::Error;
use std::fmt;
use std::io::Write;

use wire::code;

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
        Refused { name: "no-server-here", code: code::NO_SERVER_HERE, why }
    }

    /// `dir-held` (122): another process holds the dir, or took it over.
    #[must_use]
    pub fn dir_held(why: String) -> Self {
        Refused { name: "dir-held", code: code::DIR_HELD, why }
    }

    /// `disk-full` (71): the disk has no room for the next journal segment
    /// (`journal.18`, SHELL 2.3).
    #[must_use]
    pub fn disk_full(why: String) -> Self {
        Refused { name: "disk-full", code: code::DISK_FULL, why }
    }

    /// `dir-condemned` (129): a dir marked condemned after a write or a
    /// flush failed (`journal.12`), or one holding a file of another dir
    /// (SHAPES 6.2 field 6). Healed only in slice 2 (SHELL 2.14).
    #[must_use]
    pub fn dir_condemned(why: String) -> Self {
        Refused { name: "dir-condemned", code: code::DIR_CONDEMNED, why }
    }

    /// `group-tainted` (130): a group whose journal has a row that cannot
    /// be read with rows after it (`journal.16`). Repaired only in slice 2.
    #[must_use]
    pub fn group_tainted(why: String) -> Self {
        Refused { name: "group-tainted", code: code::GROUP_TAINTED, why }
    }

    /// `dir-version` (131): a file whose kind or version boot cannot read
    /// (`journal.17`).
    #[must_use]
    pub fn dir_version(why: String) -> Self {
        Refused { name: "dir-version", code: code::DIR_VERSION, why }
    }

    /// `journal-unreadable` (132): a restore or a read-back the journal
    /// reader cannot read, which would hold its copy for ever.
    #[must_use]
    pub fn journal_unreadable(why: String) -> Self {
        Refused { name: "journal-unreadable", code: code::JOURNAL_UNREADABLE, why }
    }

    /// `config` (120): the start's settings do not hold together, such as
    /// a member list that names one member twice, or an address to listen
    /// on that `links.6` does not allow (SHELL 2.7); and, since V5-61, a
    /// start that fails on the system, such as a dir that does not exist,
    /// with the system's words in the sentence (SHELL 1.1).
    #[must_use]
    pub fn config(why: String) -> Self {
        Refused { name: "config", code: code::CONFIG, why }
    }

    /// Stops the process on this refusal: its sentence on the error stream,
    /// name and code first, and exit status 1 for every name, so a status
    /// from 129 up is never read as a signal.
    pub fn stop(&self) -> ! {
        // The process stops either way; a sentence it cannot write is lost.
        let _ = writeln!(std::io::stderr(), "{self}");
        std::process::exit(1)
    }
}

/// A start that failed on the system (a dir that does not exist, a disk or
/// an operating system call that fails before the server is up): `config`,
/// or `disk-full` for a disk with no room, with the system's words in its
/// sentence (SHELL 1.1).
impl From<std::io::Error> for Refused {
    fn from(e: std::io::Error) -> Refused {
        let named = if crate::segment::full(&e) { Refused::disk_full } else { Refused::config };
        named(format!("the server did not start: {e}"))
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.name, self.code, self.why)
    }
}

impl Error for Refused {}
