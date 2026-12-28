//! The codec guard's Rust half (spec/SHELL.md 5.6, step HC; `fold-all.1`).
//!
//! A server applies a committed record in Rust, into bytes; a client folds
//! it through `data`'s lane, into objects. The two must give the same row
//! (NOTES 50). This binary is the server's side: for each seed it draws
//! asks (`draw.rs`), has a leader judge them and apply each sealed batch
//! from its tail rows, has a follower apply the same batch from its bytes,
//! and prints each batch's bytes and every row each copy holds after it.
//! `world/guard.ts` folds the same batches through the client's codec and
//! fold, and compares the rows.
//!
//! It checks two things itself, each a red line: the leader's rows and the
//! follower's are equal, key, version and bytes (check 1), and the
//! leader's rows are a plain fold's, each ask the judge took folded in
//! order with `wire::edit` on the copy of the rows the draw reads (check
//! 2).
//!
//!     codec-guard <first seed> <count> [--off <rule id>]
//!
//! One JSON line a seed's start, a batch, a red and the end. Test code,
//! never shipped.
//!
//!     codec-guard link
//!
//! reads link messages instead, and prints what each read says (`link.rs`).

mod draw;
mod link;

use std::io::{self, BufWriter, Write};
use std::process::ExitCode;

use draw::{Drawn, Kind, Rng, BATCHES, MOST_ASKS, ROWS};
use kernel::{Ask, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::change::{put_steps, Type};
use wire::edit::{remove_at, set_at, Edit, Step};
use wire::slot::slot_of;
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

/// One group holding every slot of its resource, as a group alone does.
const OPTS: GroupOpts =
    GroupOpts { resource: [0x6c; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// One copy of the group: the group, its chunks and its effects.
struct Replica {
    g: Group,
    c: Chunks,
    fx: Effects,
}

impl Replica {
    fn new() -> Replica {
        Replica { g: Group::new(&OPTS), c: Chunks::new(), fx: Effects::new() }
    }

    fn step(&mut self, input: Input<'_>) {
        self.g.step(&mut self.c, input, &mut self.fx);
    }

    /// Each row there: its key's bytes, its version as a number, its
    /// value's bytes.
    fn rows(&self) -> Vec<(Vec<u8>, u64, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.rows(&self.c, &mut |k, v, b| out.push((k.to_vec(), v.number(), b.to_vec())));
        out.sort();
        out
    }
}

/// What a run counted, for the end line.
#[derive(Default)]
struct Tally {
    asks: u64,
    taken: u64,
    refused: Vec<(u8, u64)>,
    kinds: Vec<(&'static str, u64)>,
    tags: Vec<(&'static str, u64)>,
    batches: u64,
    reds: u64,
}

fn count<K: PartialEq + Copy>(list: &mut Vec<(K, u64)>, k: K) {
    match list.iter_mut().find(|(x, _)| *x == k) {
        Some((_, n)) => *n += 1,
        None => list.push((k, 1)),
    }
}

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    s
}

/// A text as a JSON string; the guard's names are ASCII but for the
/// control characters JSON escapes.
fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 || !c.is_ascii() => {
                for u in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{u:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The key of row `i`: one text step, `r<i>`.
fn key(i: u64) -> String {
    format!("r{i}")
}

/// The bytes a place holds for row `i`'s key: its row-key list.
fn key_bytes(i: u64) -> Vec<u8> {
    let k = key(i);
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text(&k)]);
    out
}

/// The ask's write, as a client's first send writes it.
fn write_of(d: &Drawn) -> Vec<u8> {
    let k = key(d.row);
    let rows = [Step::Text(&k)];
    let path: Vec<Step<'_>> = d.path.iter().map(|s| Step::Text(s)).collect();
    let value = d.value.as_ref().map(enc);
    let ty = if d.value.is_some() { Type::Update } else { Type::Remove };
    let mut out = Vec::new();
    put_ask_write(&mut out, ty, &rows, &path, None, value.as_deref(), Guard::None);
    out
}

/// Folds a taken ask into the plain copy of the rows, with `wire`'s edits.
fn fold(rows: &mut [Option<Vec<u8>>], d: &Drawn) {
    let Some(slot) = rows.get_mut(usize::try_from(d.row).unwrap_or(usize::MAX)) else { return };
    let path: Vec<Step<'_>> = d.path.iter().map(|s| Step::Text(s)).collect();
    match (d.kind, slot.as_ref()) {
        (Kind::Set, _) => *slot = d.value.as_ref().map(enc),
        (Kind::Drop, _) => *slot = None,
        (_, None) => {}
        (Kind::Write, Some(row)) => {
            let mut out = Vec::new();
            let new = d.value.as_ref().map(enc).unwrap_or_default();
            if set_at(row, &path[..], &new, &mut out) == Ok(Edit::Changed) {
                *slot = Some(out);
            }
        }
        (Kind::Remove, Some(row)) => {
            let mut out = Vec::new();
            if remove_at(row, &path[..], &mut out) == Ok(Edit::Changed) {
                *slot = Some(out);
            }
        }
    }
}

/// The rows as the draw reads them: each value as a tree.
fn trees(rows: &[Option<Vec<u8>>]) -> Vec<Option<Value>> {
    rows.iter().map(|r| r.as_ref().and_then(|b| Reader::new(b).value_tree().ok())).collect()
}

/// Runs one seed, printing its lines.
fn seed(s: u64, out: &mut impl Write, t: &mut Tally) -> io::Result<()> {
    writeln!(out, "{{\"seed\":{s}}}")?;
    let mut r = Rng::new(s);
    let (mut lead, mut follow) = (Replica::new(), Replica::new());
    lead.step(Input::Gained { term: 1, tail: &[] });
    let mut plain: Vec<Option<Vec<u8>>> = vec![None; usize::try_from(ROWS).unwrap_or(0)];
    // The stream's mark in each slot: the judge keeps a stream's numbers
    // slot by slot, so an ask's number before is its slot's mark.
    let mut marks = [0u64; 2];
    let (mut number, mut index) = (0u64, 0u64);
    for b in 0..BATCHES {
        let mut asks = Vec::new();
        for _ in 0..=r.below(MOST_ASKS) {
            let held = trees(&plain);
            let d = draw::ask(&mut r, &held);
            let tags = draw::tags(held.get(usize::try_from(d.row).unwrap_or(0)).and_then(Option::as_ref), &d);
            number += 1;
            let w = write_of(&d);
            let mut keys = Keys::new();
            let Ok(write) = Reader::new(&w).ask_write(&mut keys) else {
                writeln!(
                    out,
                    "{{\"red\":{}}}",
                    json(&format!("seed {s}: a drawn write does not read strictly: {d:?}"))
                )?;
                t.reds += 1;
                continue;
            };
            let slot = usize::from(slot_of(key(d.row).as_bytes(), 1));
            let before = marks[slot];
            let parts = AskParts { stream: 1, number, floor: 0, copy: 0, before, count: 1, item: Item::Write(write) };
            let ask = Ask { reply: Reply { link: 1, tag: 0, ask: number, session: 1 }, parts };
            lead.step(Input::Asks(&[ask]));
            // A refusal goes at once, or rests on the open batch; a taken
            // ask waits on its record, answered done.
            let mut code = lead.fx.answers.iter().find(|a| a.reply.ask == number).map(|a| a.code);
            if code.is_none() {
                lead.g.waiting(&mut |a| {
                    if a.reply.ask == number {
                        code = Some(a.code);
                    }
                });
            }
            let code = code.unwrap_or(0);
            t.asks += 1;
            count(&mut t.kinds, d.kind.name());
            for &tag in &tags {
                count(&mut t.tags, tag);
            }
            if code == 0 {
                t.taken += 1;
                marks[slot] = number;
                fold(&mut plain, &d);
            } else {
                count(&mut t.refused, code);
            }
            let tag_list: Vec<String> = tags.iter().map(|x| json(x)).collect();
            asks.push(format!("[{number},{},{code},[{}]]", json(d.kind.name()), tag_list.join(",")));
        }
        lead.step(Input::Seal { clock: b + 1 });
        let data = core::mem::take(&mut lead.fx.batch);
        if !data.is_empty() {
            index += 1;
            lead.step(Input::Appended { index, term: 1 });
            lead.step(Input::Committed { index });
            lead.step(Input::Apply(Entry { index, term: 1, data: &data }));
            follow.step(Input::Apply(Entry { index, term: 1, data: &data }));
            t.batches += 1;
        }
        lead.step(Input::Take);
        follow.step(Input::Take);
        let (lr, fr) = (lead.rows(), follow.rows());
        if lr != fr {
            t.reds += 1;
            writeln!(
                out,
                "{{\"red\":{}}}",
                json(&format!("seed {s} batch {b}: check 1, the leader's rows and the follower's differ"))
            )?;
        }
        for i in 0..ROWS {
            let held = lr.iter().find(|(k, _, _)| *k == key_bytes(i)).map(|(_, _, v)| v);
            let want = plain.get(usize::try_from(i).unwrap_or(0)).and_then(Option::as_ref);
            if held != want {
                t.reds += 1;
                let line = format!(
                    "seed {s} batch {b}: check 2, row {} is {:?} in the kernel and {:?} in the plain fold",
                    key(i),
                    held.map(|v| hex(v)),
                    want.map(|v| hex(v))
                );
                writeln!(out, "{{\"red\":{}}}", json(&line))?;
            }
        }
        let rows: Vec<String> = lr
            .iter()
            .map(|(k, v, b)| {
                let name = (0..ROWS).find(|&i| key_bytes(i) == *k).map_or_else(|| hex(k), key);
                format!("[{},{v},\"{}\"]", json(&name), hex(b))
            })
            .collect();
        writeln!(
            out,
            "{{\"b\":{b},\"entry\":\"{}\",\"asks\":[{}],\"rows\":[{}]}}",
            hex(&data),
            asks.join(","),
            rows.join(",")
        )?;
    }
    Ok(())
}

fn list<K: core::fmt::Display>(l: &[(K, u64)]) -> String {
    let items: Vec<String> = l.iter().map(|(k, n)| format!("{}:{n}", json(&k.to_string()))).collect();
    format!("{{{}}}", items.join(","))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "link") {
        return if link::names().is_ok() { ExitCode::SUCCESS } else { ExitCode::from(1) };
    }
    let num = |i: usize| args.get(i).and_then(|a| a.parse::<u64>().ok());
    let (Some(first), Some(n)) = (num(0), num(1)) else {
        let _ = writeln!(io::stderr(), "usage: codec-guard <first seed> <count> [--off <rule id>]");
        return ExitCode::from(2);
    };
    rule::switch_all_on();
    match (args.get(2).map(String::as_str), args.get(3)) {
        (Some("--off"), Some(id)) => rule::switch_off(id),
        (None, _) => {}
        _ => {
            let _ = writeln!(io::stderr(), "usage: codec-guard <first seed> <count> [--off <rule id>]");
            return ExitCode::from(2);
        }
    }
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let mut t = Tally::default();
    for s in first..first.saturating_add(n) {
        if seed(s, &mut out, &mut t).is_err() {
            return ExitCode::from(1);
        }
    }
    let end = writeln!(
        out,
        "{{\"end\":{{\"seeds\":{n},\"asks\":{},\"taken\":{},\"batches\":{},\"reds\":{},\"refused\":{},\"kinds\":{},\"tags\":{}}}}}",
        t.asks,
        t.taken,
        t.batches,
        t.reds,
        list(&t.refused),
        list(&t.kinds),
        list(&t.tags)
    );
    if end.is_err() || out.flush().is_err() {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{seed, Tally};
    use crate::draw::{self, Rng, ROWS};

    /// A seed's lines are the same on every run: the draw has no other
    /// source than its seed.
    #[test]
    fn a_seed_prints_the_same_lines_twice() {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        seed(7, &mut a, &mut Tally::default()).unwrap();
        seed(7, &mut b, &mut Tally::default()).unwrap();
        assert_eq!(a, b);
        let mut c = Vec::new();
        seed(8, &mut c, &mut Tally::default()).unwrap();
        assert_ne!(a, c);
    }

    /// The frame's whole draw holds every kind it names (spec/SHELL.md
    /// 5.6, "The draw"), and its checks 1 and 2 hold on it.
    #[test]
    fn the_whole_draw_holds_every_kind_the_frame_names() {
        let mut t = Tally::default();
        for s in 1..=200 {
            seed(s, &mut std::io::sink(), &mut t).unwrap();
        }
        assert_eq!(t.reds, 0, "checks 1 and 2");
        for want in ["array", "text-root", "bytes", "bytes-name", "undefined", "inherited", "proto", "absent"] {
            let n = t.tags.iter().find(|(k, _)| *k == want).map_or(0, |(_, n)| *n);
            assert!(n > 0, "no ask tagged {want}");
        }
        for want in ["set", "write", "remove", "drop"] {
            assert!(t.kinds.iter().any(|(k, n)| *k == want && *n > 0), "no ask of kind {want}");
        }
        // Each of the twelve names, at least once.
        let mut r = Rng::new(1);
        let mut seen = [false; 12];
        for _ in 0..20_000 {
            for step in draw::path(&mut r, None) {
                if let Some(i) = draw::OBJECT_NAMES.iter().position(|n| *n == step) {
                    seen[i] = true;
                }
            }
        }
        assert!(seen.iter().all(|&x| x), "every inherited name is drawn");
        assert_eq!(ROWS, 8);
    }
}
