//! The runner of a crate's plants: every row green with every rule on,
//! then each marker switched off in turn and the rows named for it red.
//!
//! A row is one named check of a table a test file keeps. A plant pairs a
//! rule's id with a row that must go red once the rule is off; an id paired
//! with two rows must turn both red. Red is a check that failed, not a
//! panic, which may be the test's own world giving way. Every id the source
//! marks must have a plant, and every planted id a marker, so a marker
//! added without a row that sees it fails here.
//!
//! The switch is one number for the whole process, so the test binary that
//! calls [`Plants::check`] holds that one test and no other. Without the
//! `switch` feature the markers are not there to switch off, and the check
//! is the green rows alone.
//!
//! With `PLANTS_SHOW=<id>` set it runs every row with that one rule off and
//! prints which go red (`cargo test ... -- --nocapture`).

use core::fmt::Debug;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

#[cfg(feature = "switch")]
use {
    alloc::collections::BTreeSet,
    std::panic::{set_hook, take_hook},
    std::{fs, path::Path},
};

#[cfg(feature = "switch")]
extern crate alloc;

/// A row's check: `Ok`, or what it found instead.
pub type Check = fn() -> Result<(), String>;

/// A table of rows, each a name and its check.
pub type Table = &'static [(&'static str, Check)];

/// What a check finds: `Err(what)` when false.
pub fn hold(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(what.to_string())
    }
}

/// What a check finds: `Err` with both sides when they differ.
pub fn same<X: Debug + PartialEq>(what: &str, got: X, want: X) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what}: got {got:?}, want {want:?}"))
    }
}

/// A crate's or a file's plants. The fields a check has no use for come
/// from [`Plants::NONE`].
#[derive(Debug)]
pub struct Plants {
    /// The source whose markers they cover: a file, or a folder and all
    /// under it.
    pub src: &'static str,
    /// Each marked id and a row its off form must turn red.
    pub plants: &'static [(&'static str, &'static str)],
    /// Plants of a marker in another crate, which needs this crate's rows
    /// to bite.
    pub elsewhere: &'static [(&'static str, &'static str)],
    /// The tables that hold the rows.
    pub tables: &'static [Table],
    /// The ways the rows run, each set before them: a row is red if it is red
    /// in any.
    pub ways: &'static [fn()],
}

/// How a row ended.
#[derive(PartialEq, Eq, Debug)]
enum End {
    Green,
    Failed(String),
    Panicked,
}

fn end(check: Check) -> End {
    match catch_unwind(AssertUnwindSafe(check)) {
        Ok(Ok(())) => End::Green,
        Ok(Err(why)) => End::Failed(why),
        Err(_) => End::Panicked,
    }
}

/// The rows that are not green, each with why.
pub fn red(rows: impl IntoIterator<Item = (&'static str, Check)>) -> Vec<String> {
    let mut red = Vec::new();
    for (name, check) in rows {
        match end(check) {
            End::Green => {}
            End::Failed(why) => red.push(format!("{name}: {why}")),
            End::Panicked => red.push(format!("{name}: panicked, as told above")),
        }
    }
    red
}

/// Every id marked in `path`, a file or a folder.
#[cfg(feature = "switch")]
fn marked(path: &Path, ids: &mut BTreeSet<String>) {
    if path.is_dir() {
        for f in fs::read_dir(path).expect("a folder of the source") {
            marked(&f.expect("a file of the source").path(), ids);
        }
        return;
    }
    let text = fs::read_to_string(path).expect("a file of the source");
    for part in text.split("rule!(").skip(1) {
        let id = part.trim_start().strip_prefix('"').expect("a marker starts with its id");
        ids.insert(id.split('"').next().expect("an id ends").into());
    }
}

impl Plants {
    /// No plant and no row.
    pub const NONE: Plants = Plants { src: "", plants: &[], elsewhere: &[], tables: &[], ways: &[|| ()] };

    fn rows(&self) -> impl Iterator<Item = (&'static str, Check)> + '_ {
        self.tables.iter().copied().flatten().copied()
    }

    /// Runs the check this file's head describes; panics with what is
    /// wrong.
    pub fn check(&self) {
        let mut red = Vec::new();
        for way in self.ways {
            way();
            red.extend(self::red(self.rows()));
        }
        assert!(red.is_empty(), "red with every rule on:\n{}", red.join("\n"));
        #[cfg(feature = "switch")]
        self.bite();
    }

    #[cfg(feature = "switch")]
    #[allow(clippy::print_stdout)]
    fn bite(&self) {
        let mut ids = BTreeSet::new();
        marked(Path::new(self.src), &mut ids);
        let planted: BTreeSet<String> = self.plants.iter().map(|(id, _)| (*id).into()).collect();
        assert_eq!(ids, planted, "the ids {} marks, and the ids with a plant", self.src);
        if let Ok(id) = std::env::var("PLANTS_SHOW") {
            for (name, check) in self.rows() {
                let end = self.off(&id, check);
                if end != End::Green {
                    println!("{id} off: {name} {end:?}");
                }
            }
            return;
        }
        let mut missed: Vec<String> = Vec::new();
        for &(id, row) in self.plants.iter().chain(self.elsewhere) {
            let (_, check) = self.rows().find(|(name, _)| *name == row).unwrap_or_else(|| panic!("{id}: no row {row}"));
            let end = self.off(id, check);
            if !matches!(end, End::Failed(_)) {
                missed.push(format!("{id}: {row} {end:?}"));
            }
        }
        assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
    }

    /// How a row ends with one rule off: in the first way it is not green.
    #[cfg(feature = "switch")]
    fn off(&self, id: &str, check: Check) -> End {
        crate::switch_off(id);
        let hook = take_hook();
        set_hook(Box::new(|_| {}));
        let mut ends = self.ways.iter().map(|way| {
            way();
            end(check)
        });
        let end = ends.find(|end| *end != End::Green).unwrap_or(End::Green);
        set_hook(hook);
        crate::switch_all_on();
        end
    }
}
