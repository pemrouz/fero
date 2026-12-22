//! Slice 2's new shapes, the ones slice 1 never writes (spec/HEAL.md 6,
//! step GW's first half): their golden files, `golden/heal-*.txt` and
//! `golden/bad-heal-*.txt`.
//!
//! Each file is in `tests/golden.rs`'s form: the first line is `= ` and the
//! case's meaning as one line of JSON; each line after is hex bytes, then
//! `#` and the SHAPES field they hold. The files are made by hand from the
//! page's tables, their checksums worked out apart from this crate, never by
//! its writer, so a mistake the writer and the reader share still shows.
//!
//! A meaning starts with a `form`, then a `shape` naming the new shape. The
//! form is one the readers of slice 1's files already know to leave alone
//! (a Raft message, a journal row, a journal file), so a new file does not
//! trip them; the shape is what this test reads the bytes as. A good file
//! reads as its meaning and is written back as the same bytes; a `bad-` file
//! is refused by the name its meaning gives, and a refused read leaves the
//! reader where it was. Every such file has a case here, and every case a
//! file.

mod golden_common;

use std::fs;

use golden_common::json::{hex, num};
use golden_common::{bytes_of, golden_dir, meaning_of};
use wire::journal::Row;
use wire::rows::{put_any_row, Body, Change};
use wire::tape::Group;
use wire::Reader;

/// Every `heal-` and `bad-heal-` file, by name.
const CASES: &[&str] = &[
    "heal-row-repair",
    "heal-row-install-kept",
    "heal-row-install-whole",
    "heal-row-member-voter",
    "heal-row-member-remove",
    "heal-row-member-learner",
    "bad-heal-row-kind-6",
    "bad-heal-row-install-kept-2",
    "bad-heal-row-install-length",
    "bad-heal-row-repair-no-batch",
    "bad-heal-row-repair-crc",
    "bad-heal-row-reserved",
    "bad-heal-row-member-kind-2",
    "bad-heal-row-member-kind-4",
    "bad-heal-row-member-length",
    "bad-heal-row-member-crc",
    "bad-heal-row-entry-type-3",
];

fn group(g: &Group) -> String {
    format!("{{\"resource\":{},\"group\":{}}}", hex(&g.resource), num(g.group))
}

fn change(c: Change) -> &'static str {
    match c {
        Change::Voter => "voter",
        Change::Remove => "remove",
        Change::Learner => "learner",
    }
}

fn body(b: &Body<'_>) -> String {
    match b {
        Body::Entry(e) => format!(
            "[\"entry\",{{\"index\":{},\"term\":{},\"batch\":{}}}]",
            num(e.index),
            num(e.term),
            e.batch.map_or("null".into(), hex)
        ),
        Body::Member { index, term, change: c } => format!(
            "[\"member\",{{\"index\":{},\"term\":{},\"change\":\"{}\",\"peer\":{}}}]",
            num(index),
            num(term),
            change(c.change),
            num(c.peer)
        ),
        Body::HardState { term, vote, commit } => {
            format!("[\"hard-state\",{{\"term\":{},\"vote\":{},\"commit\":{}}}]", num(term), num(vote), num(commit))
        }
        Body::Cut { offset, index } => format!("[\"cut\",{{\"offset\":{},\"index\":{}}}]", num(offset), num(index)),
        Body::Repair { index, term, batch } => {
            format!("[\"repair\",{{\"index\":{},\"term\":{},\"batch\":{}}}]", num(index), num(term), hex(batch))
        }
        Body::Install { index, term, kept } => {
            format!("[\"install\",{{\"index\":{},\"term\":{},\"kept\":{kept}}}]", num(index), num(term))
        }
    }
}

fn row(r: &Row<'_>) -> (String, Vec<u8>) {
    let b = r.any_body().expect("a row read has a body");
    let mut out = Vec::new();
    put_any_row(&mut out, r.chain, &r.group, &b);
    let line = format!(
        "{{\"form\":\"journal-row\",\"shape\":\"row\",\"row\":{{\"kind\":{},\"chain\":{},\"group\":{},\"body\":{}}}}}",
        num(r.kind),
        num(r.chain),
        group(&r.group),
        body(&b)
    );
    (line, out)
}

/// A file's bytes read as `shape`: its meaning line and its bytes written
/// again from what the read gave, or the refusal's name. A refused read
/// must leave the reader where it was.
fn read(shape: &str, bytes: &[u8]) -> Result<Result<(String, Vec<u8>), String>, String> {
    let mut r = Reader::new(bytes);
    let got = match shape {
        "row" => r.any_journal_row().map(|x| row(&x)).map_err(|e| format!("{e:?}")),
        _ => return Err(format!("the shape `{shape}`")),
    };
    match got {
        Ok(x) if r.is_done() => Ok(Ok(x)),
        Ok(_) => Ok(Err("Trailing".into())),
        Err(e) if r.rest() == bytes => Ok(Err(e)),
        Err(e) => Err(format!("a read refused as {e} moved the reader")),
    }
}

/// A meaning line's form, its shape, and the refusal it names for a bad
/// file.
fn shape_of(line: &str) -> (&str, &str, Option<&str>) {
    let rest = line.strip_prefix("{\"form\":\"").expect("the meaning's first field is its form");
    let (form, rest) = rest.split_once('"').unwrap();
    let rest = rest.strip_prefix(",\"shape\":\"").expect("the meaning's second field is its shape");
    let (shape, rest) = rest.split_once('"').unwrap();
    let refused = rest.strip_prefix(",\"refused\":\"").map(|r| r.strip_suffix("\"}").expect("a refusal line"));
    (form, shape, refused)
}

/// The forms a new file may give: ones the readers of slice 1's files leave
/// alone, by its shape.
fn form_for(shape: &str) -> &'static str {
    match shape {
        "row" => "journal-row",
        _ => "",
    }
}

/// The check of one file. Gives whether the file is a good one, or what is
/// wrong with it.
fn check(name: &str, line: &str, bytes: &[u8]) -> Result<bool, String> {
    let (form, shape, refused) = shape_of(line);
    if form != form_for(shape) {
        return Err(format!("{name}: the form `{form}` for the shape `{shape}`"));
    }
    let got = read(shape, bytes).map_err(|e| format!("{name}: {e}"))?;
    match (refused, got) {
        (None, Ok((read_line, back))) => {
            if name.starts_with("bad-") {
                return Err(format!("{name}: a bad file with a meaning"));
            }
            if read_line != line {
                return Err(format!("{name}: the bytes are read as another meaning:\n{read_line}\n{line}"));
            }
            if back != bytes {
                return Err(format!("{name}: what was read is written as other bytes"));
            }
            Ok(true)
        }
        (None, Err(e)) => Err(format!("{name}: refused as {e}")),
        (Some(why), got) => {
            if !name.starts_with("bad-") {
                return Err(format!("{name}: a refusal in a good file"));
            }
            match got {
                Err(e) if e == why => Ok(false),
                got => Err(format!("{name}: the bytes are not refused as {why}, but {:?}", got.map(|x| x.0))),
            }
        }
    }
}

#[test]
fn every_heal_file_reads_as_its_meaning_and_writes_back_or_is_refused_by_name() {
    let (mut good, mut bad) = (0, 0);
    for name in CASES {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        match check(name, meaning_of(name, &text), &bytes_of(name, &text)) {
            Ok(true) => good += 1,
            Ok(false) => bad += 1,
            Err(e) => panic!("{e}"),
        }
    }
    assert!(good >= 6 && bad >= 11, "{good} good and {bad} bad files");
}

#[test]
fn every_heal_file_has_a_case_and_every_case_a_file() {
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("heal-") || name.starts_with("bad-heal-"))
        .collect();
    files.sort();
    let mut cases: Vec<String> = CASES.iter().map(|name| format!("{name}.txt")).collect();
    cases.sort();
    assert_eq!(files, cases);
}

#[test]
fn the_check_can_fail() {
    // The check passes the file as it stands, then fails it for a meaning
    // line one field off, for each byte one bit off, for a good file named
    // as a bad one, and for a bad file given another refusal's name.
    let name = "heal-row-member-voter";
    let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
    let (line, bytes) = (meaning_of(name, &text), bytes_of(name, &text));
    assert_eq!(check(name, line, &bytes), Ok(true));
    let off = line.replace("\"voter\"", "\"learner\"");
    assert_ne!(off, line);
    assert!(check(name, &off, &bytes).is_err());
    for i in 0..bytes.len() {
        let mut b = bytes.clone();
        b[i] ^= 1;
        assert!(check(name, line, &b).is_err(), "byte {i}");
    }
    assert!(check("bad-heal-row-member-voter", line, &bytes).is_err());
    let name = "bad-heal-row-install-kept-2";
    let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
    let (line, bytes) = (meaning_of(name, &text), bytes_of(name, &text));
    assert_eq!(check(name, line, &bytes), Ok(false));
    assert!(check(name, &line.replace("LogKept", "BodyLength"), &bytes).is_err());
    assert!(check("heal-row-install-kept-2", line, &bytes).is_err());
    assert!(check(name, &line.replace("journal-row", "raft"), &bytes).is_err());
}

#[test]
fn the_any_row_reader_reads_slice_1s_rows_as_slice_1_does() {
    // Every slice 1 row file reads the same through the reader of a row of
    // any kind, but the two that slice 1 refuses for being slice 2's: a
    // kind 4 row and an entry of type 2.
    let names: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("journal-row-") || n.starts_with("bad-journal-row-"))
        .collect();
    assert!(names.len() >= 17, "{names:?}");
    let slice_2 = ["bad-journal-row-kind-4.txt", "bad-journal-row-entry-type-2.txt"];
    for n in &names {
        let text = fs::read_to_string(golden_dir().join(n)).unwrap();
        let bytes = bytes_of(n, &text);
        let (mut a, mut b) = (Reader::new(&bytes), Reader::new(&bytes));
        let (old, new) = (a.journal_row(), b.any_journal_row());
        if slice_2.contains(&n.as_str()) {
            assert!(old.is_err(), "{n}");
            continue;
        }
        assert_eq!(old, new, "{n}");
        assert_eq!(a.rest(), b.rest(), "{n}");
        if let Ok(r) = new {
            let (_, back) = row(&r);
            assert_eq!(back, bytes, "{n}");
        }
    }
}

/// A fixed xorshift, so the loop below always draws the same rounds.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }

    /// A place in `0..=len`.
    fn place(&mut self, len: usize) -> usize {
        let n = u64::try_from(len).unwrap() + 1;
        usize::try_from(self.below(n)).unwrap()
    }
}

/// `b` changed once: a bit flipped, a byte set, cut short, a byte put in
/// or taken out, or a run of random bytes.
fn mutate(rng: &mut Rng, b: &[u8]) -> Vec<u8> {
    let mut out = b.to_vec();
    let at = rng.place(b.len());
    match rng.below(6) {
        0 if at < out.len() => out[at] ^= 1 << rng.below(8),
        1 if at < out.len() => out[at] = rng.byte(),
        2 => out.truncate(at),
        3 => out.insert(at, rng.byte()),
        4 if at < out.len() => {
            out.remove(at);
        }
        _ => {
            let n = rng.below(48);
            out = (0..n).map(|_| rng.byte()).collect();
        }
    }
    out
}

#[test]
fn every_change_to_a_heal_file_is_refused_where_it_was_or_read_in_its_one_form() {
    // Each good file's bytes, changed at random, through the reader of its
    // shape: nothing panics, a refused read leaves the reader where it was,
    // and bytes it takes are written back as the same bytes.
    let mut rng = Rng(0x5eed_9a7e);
    let mut taken = 0;
    for name in CASES.iter().filter(|n| !n.starts_with("bad-")) {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let (line, bytes) = (meaning_of(name, &text), bytes_of(name, &text));
        let (_, shape, _) = shape_of(line);
        for round in 0..2_000 {
            let b = mutate(&mut rng, &bytes);
            let got = std::panic::catch_unwind(|| read(shape, &b))
                .unwrap_or_else(|_| panic!("{name} round {round}: a panic on {}", hex(&b)));
            match got {
                Err(e) => panic!("{name} round {round}: {e} on {}", hex(&b)),
                Ok(Ok((_, back))) => {
                    assert_eq!(back, b, "{name} round {round}: read but not in its one form");
                    taken += 1;
                }
                Ok(Err(_)) => {}
            }
        }
    }
    assert!(taken > 0, "no changed bytes were taken");
}
