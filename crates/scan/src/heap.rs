//! The words by which code makes a heap block, or gives one back.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12). A
//! test that says "this code makes no heap call" stands in two checks for
//! one: the code names none of these words, and the room its buffers hold
//! stays the same through rounds of steady work. The first is read here.
//!
//! It matches words, so it has two limits: a heap call spelled in a way
//! these lists do not hold, or made through a type they do not name, and a
//! buffer let go with the item that holds it (a list of buffers cut short,
//! a field written over).

use std::path::Path;

use crate::{item, shipped, Line};

/// Words that make or may make a heap block of their own. A conversion
/// (`Vec::from`, `from_iter`, `.into()`) is here, since a slice made into a
/// vector is a new block whose type the line need not name; so is a vector
/// named with its type (`Vec::<u8>::from`), made by `Default::default`,
/// whose buffer a later push then grows, or made by repeating a slice
/// (`.repeat(`). The stable sorts make a buffer; `sort_unstable` sorts in
/// place.
pub const MAKES: &[&str] = &[
    "vec!",
    "Vec::new",
    "VecDeque::new",
    "Vec::<",
    "VecDeque::<",
    "Vec::default",
    "VecDeque::default",
    "Default::default",
    ".repeat(",
    "with_capacity",
    "Vec::from",
    "VecDeque::from",
    "from_iter",
    ".into()",
    "Into::into",
    "From::from",
    "Box",
    "into_boxed",
    "String",
    "collect(",
    "collect::",
    "to_vec",
    "to_owned",
    "to_string",
    "format!",
    "BTreeMap",
    "BTreeSet",
    "Rc<",
    "Arc<",
    ".clone()",
    "concat",
    ".join(",
    "mem::take",
    "mem::replace",
    ".sort(",
    "sort_by(",
    "sort_by_key(",
    "sort_by_cached_key(",
];

/// Words by which a buffer gives its block back, or is let go with it, so
/// that the next round makes a block anew. A check of the room held cannot
/// see them: such a buffer holds the same room after each round, and no
/// room when it is read empty. `mem::take`, `mem::replace` and `into_boxed`
/// do the same and are in [`MAKES`]. `shrink_to` stands beside
/// `shrink_to_fit`, though it is the start of that word, so each reads as
/// it is written in the code. `give_back_past` is `wire`'s
/// `Keys::give_back_past`, which gives the blocks an `equals` compare kept
/// back past a size.
pub const GIVES_BACK: &[&str] = &["shrink_to_fit", "shrink_to", "split_off", "drop(", "give_back_past"];

/// Words that may grow a buffer, and a conversion to a type the line need
/// not name. Code whose buffers keep their room may use them, and a check
/// of that room sees the growth; code that runs once a frame or a tick has
/// no reason to. Nor has it one to name a vector's own function or a
/// `collect` in any form (`.map(Vec::clone)`).
pub const GROWS: &[&str] = &["push", "insert(", "entry(", "extend", "resize", "from(", "Vec::", "collect"];

/// A number made of a number is no heap block, though it says `from(`.
const NUMBERS: &[&str] = &[
    "u16::from(",
    "u32::from(",
    "u64::from(",
    "u128::from(",
    "i64::from(",
    "u16::try_from(",
    "u32::try_from(",
    "u64::try_from(",
];

/// One source file, or an item of one, and the words its code may not name.
#[derive(Clone, Debug)]
pub struct Source {
    file: String,
    lines: Vec<Line>,
    words: Vec<&'static str>,
}

impl Source {
    /// A file under the `src/` of the crate at `root`, which is the calling
    /// test's `env!("CARGO_MANIFEST_DIR")`. A unit test module does not
    /// ship, so it is not read.
    ///
    /// # Panics
    /// When the file is not there, or cannot be read as Rust.
    #[must_use]
    pub fn of(root: &str, file: &str) -> Source {
        let path = Path::new(root).join("src").join(file);
        Source::read(file, &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
    }

    fn read(file: &str, text: &str) -> Source {
        let lines = shipped(text).unwrap_or_else(|n| panic!("{file}:{n}: a string or a comment that never closes"));
        Source { file: file.to_string(), lines, words: [MAKES, GIVES_BACK, GROWS].concat() }
    }

    /// The same, where a buffer that keeps its room may grow: without the
    /// words of [`GROWS`].
    #[must_use]
    pub fn may_grow(mut self) -> Source {
        self.words = [MAKES, GIVES_BACK].concat();
        self
    }

    /// The first item whose first line holds `head`, as one text.
    ///
    /// # Panics
    /// When no line holds it.
    #[must_use]
    pub fn item(&self, head: &str) -> String {
        let at = self.lines.iter().position(|l| l.bare.contains(head));
        let at = at.unwrap_or_else(|| panic!("no line of {} holds `{head}`", self.file));
        self.lines[at..item(&self.lines, at)].iter().map(|l| format!("{}\n", l.bare)).collect()
    }

    /// Holds that no line names a word, but in the items of `left_out`,
    /// each given by a text of its first line, and in the texts of `kept`;
    /// each with why it may. A text that is a whole statement, to its `;`,
    /// is kept once: a second one is read as any other line.
    ///
    /// # Panics
    /// When a line does, with each such line; and when one of `left_out` or
    /// `kept` hides no word, so it is out of date, or gives no reason.
    pub fn none_but(&self, left_out: &[(&str, &str)], kept: &[(&str, &str)]) {
        let faults = self.faults(left_out, kept);
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    fn faults(&self, left_out: &[(&str, &str)], kept: &[(&str, &str)]) -> Vec<String> {
        let mut found = Vec::new();
        let mut hides = vec![false; left_out.len() + kept.len()];
        let mut at = 0;
        while at < self.lines.len() {
            let line = &self.lines[at];
            if let Some(k) = left_out.iter().position(|(head, _)| line.bare.contains(head)) {
                let end = item(&self.lines, at);
                hides[k] |= self.lines[at..end].iter().any(|l| !self.named(&l.bare).is_empty());
                at = end;
                continue;
            }
            // An import makes nothing, and each use of it is read, but for a
            // name read only with its `mem::`.
            let mut code = line.bare.clone();
            if code.starts_with("use ") && !code.contains(" as ") && !code.contains("mem::") {
                code.clear();
            }
            for (k, (text, _)) in kept.iter().enumerate() {
                let hides = &mut hides[left_out.len() + k];
                if !(*hides && text.ends_with(';')) && code.contains(text) {
                    *hides = true;
                    code = code.replace(text, " ");
                }
            }
            for word in self.named(&code) {
                found.push(format!("{}:{}: `{word}`: {}", self.file, line.n, line.code.trim()));
            }
            at += 1;
        }
        for ((text, why), hides) in left_out.iter().chain(kept).zip(hides) {
            if !hides || why.is_empty() {
                found.push(format!("{}: `{text}` is passed over, and hides no word or gives no reason", self.file));
            }
        }
        found
    }

    /// The words a line's code names.
    fn named(&self, code: &str) -> Vec<&'static str> {
        let code = NUMBERS.iter().fold(code.to_string(), |code, number| code.replace(number, " "));
        self.words.iter().copied().filter(|w| code.contains(w)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with one function, `step`, that runs `line`, and another.
    fn step(line: &str) -> Source {
        Source::read("a.rs", &format!("fn step(&mut self) {{\n    {line}\n}}\nfn new() {{\n    vec![1];\n}}\n"))
    }
    const NEW: &[(&str, &str)] = &[("fn new(", "made once")];

    #[test]
    fn each_word_is_found_and_no_other_line() {
        for word in [MAKES, GIVES_BACK, GROWS].concat() {
            let found = step(&format!("let a = {word} b;")).faults(NEW, &[]);
            assert!(found.iter().any(|f| f.starts_with(&format!("a.rs:2: `{word}`"))), "missed `{word}`: {found:?}");
        }
        for line in [
            "let v: Vec<u8> = bytes.into();",
            "let v = Vec::<u8>::from_iter(bytes.iter().copied());",
            "let b = Box::from(u64::from(a));",
            "let q = Queue::from([1, 2]);",
            "fx.answers.extend(self.voters.iter().map(|v| v.peer));",
            "self.runs[0].keys = Vec::with_capacity(32);",
            "let v = Vec::clone(&self.seats);",
            "let v = parts.map(Iterator::collect);",
        ] {
            assert!(!step(line).faults(NEW, &[]).is_empty(), "missed `{line}`");
        }
        for line in
            ["// Vec::new() makes no block.\nuse alloc::boxed::Box;", "let n = u64::from(a) + 1;", "panic!(\"push\");"]
        {
            step(line).none_but(NEW, &[]);
        }
        step("self.held.push(1);").may_grow().none_but(NEW, &[]);
    }

    #[test]
    fn what_is_passed_over_hides_itself_alone() {
        let kept = &[("fx.sends.push(", "keeps its room")];
        step("fx.sends.push(1);").none_but(NEW, kept);
        for line in ["fx.sends.push(m.clone());", "self.sends.push(1);", "let n = 1;"] {
            assert!(!step(line).faults(NEW, kept).is_empty(), "passed `{line}`");
        }
        let import = Source::read("a.rs", "use core::mem::take;\n");
        assert_eq!(import.faults(&[], &[]).len(), 1, "a bare `take(` would pass, so its import is read");
        let twice = step("self.keys = Vec::new();\n    self.keys = Vec::new();").may_grow();
        assert_eq!(
            twice.faults(NEW, &[("self.keys = Vec::new();", "once")]).len(),
            1,
            "a whole statement is kept once"
        );
        let plain = step("let n = 1;");
        assert_eq!(plain.faults(&[], &[]).len(), 1, "an item no list leaves out is read");
        for stale in [("fn gone(", "made once"), ("fn step(", "names no word"), ("vec![1]", "")] {
            assert!(!plain.faults(&[NEW[0], stale], &[]).is_empty(), "passed `{}`", stale.0);
        }
        assert_eq!(plain.item("fn step("), "fn step(&mut self) {\n    let n = 1;\n}\n");
    }
}
