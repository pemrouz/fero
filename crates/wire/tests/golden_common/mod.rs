//! What the golden tests share: the reader of a golden file's lines, the
//! folder, which files hold the link messages, and the parts of a meaning
//! line both tests print. `tests/golden.rs` checks the files of SHAPES 1 to
//! 5 and an ask's write; `tests/golden_link.rs` checks the link messages'
//! files and the frame (SHAPES 7.1 to 7.6). A cursor's text is the client's
//! alone to read, so its files are its tests'.

#![allow(dead_code)]

use std::path::Path;

/// The names of the link messages' files, past a `bad-` for a refused one:
/// a frame, a message, and a Raft message or frame.
pub const LINK: &[&str] = &["frame-", "msg-", "raft-"];

/// Whether the file named `name` holds a link message, a frame or a Raft
/// message, which `tests/golden_link.rs` checks.
pub fn is_link(name: &str) -> bool {
    let name = name.strip_prefix("bad-").unwrap_or(name);
    LINK.iter().any(|p| name.starts_with(p))
}

/// The bytes of a golden file. Every line is one or more bytes, each two
/// lowercase hex digits, then `#` and the SHAPES field they hold; a line
/// that is not panics, naming the file and the line. The first line, the
/// case's meaning, is left out (see [`meaning_of`]).
pub fn bytes_of(name: &str, text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate().skip(1) {
        let at = format!("{name}.txt:{}", n + 1);
        let (hex, field) = line.split_once('#').unwrap_or_else(|| panic!("{at}: no `#` and SHAPES field"));
        assert!(field.trim_start().starts_with("SHAPES "), "{at}: the field does not name SHAPES");
        let tokens: Vec<&str> = hex.split_whitespace().collect();
        assert!(!tokens.is_empty(), "{at}: no bytes");
        for t in tokens {
            let hex_digit = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
            assert!(t.len() == 2 && t.bytes().all(hex_digit), "{at}: `{t}` is not two lowercase hex digits");
            out.push(u8::from_str_radix(t, 16).unwrap());
        }
    }
    out
}

/// A golden file's first line: `= `, then the case's meaning as one line
/// of JSON ([`json::case`]).
pub fn meaning_of<'t>(name: &str, text: &'t str) -> &'t str {
    let first = text.lines().next().unwrap_or_default();
    first.strip_prefix("= ").unwrap_or_else(|| panic!("{name}.txt:1: the first line is not `= ` and the meaning"))
}

pub fn golden_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("golden")
}

/// The parts of a meaning line: every whole number a decimal string, bytes
/// lowercase hex; a value, a step, a guard and an outcome are each an array
/// whose first item names the kind.
pub mod json {
    use wire::ask::Guard;
    use wire::change::Step;
    use wire::op::Op;
    use wire::record::{Outcome, Reason};
    use wire::value::Value;
    use wire::{Reader, Version};

    pub fn text(s: &str) -> String {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                ' '..='~' => out.push(c),
                // Past ASCII, and below a space, as UTF-16 units, so the line
                // is ASCII alone.
                c => {
                    for unit in c.encode_utf16(&mut [0; 2]) {
                        out.push_str(&format!("\\u{unit:04x}"));
                    }
                }
            }
        }
        out.push('"');
        out
    }

    pub fn num(n: impl core::fmt::Display) -> String {
        format!("\"{n}\"")
    }

    pub fn hex(b: &[u8]) -> String {
        format!("\"{}\"", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
    }

    pub fn list(items: impl IntoIterator<Item = String>) -> String {
        format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
    }

    pub fn step(s: Step<'_>) -> String {
        match s {
            Step::Text(t) => format!("[\"text\",{}]", text(t)),
            Step::Number(n) => format!("[\"number\",{}]", num(n)),
        }
    }

    pub fn steps(s: &[Step<'_>]) -> String {
        list(s.iter().map(|&x| step(x)))
    }

    pub fn value(v: &Value) -> String {
        match v {
            Value::Null => "[\"null\"]".into(),
            Value::Undefined => "[\"undefined\"]".into(),
            Value::Bool(b) => format!("[\"bool\",{b}]"),
            Value::Int(n) => format!("[\"int\",{}]", num(n)),
            Value::Float(bits) => format!("[\"float\",\"{bits:016x}\"]"),
            Value::Text(t) => format!("[\"text\",{}]", text(t)),
            Value::Object(f) => format!("[\"object\",{}]", list(f.iter().map(|(k, v)| list([text(k), value(v)])))),
            Value::Array(items) => format!("[\"array\",{}]", list(items.iter().map(value))),
            Value::Bytes(b) => format!("[\"bytes\",{}]", hex(b)),
        }
    }

    pub fn version(v: Version) -> String {
        format!("{{\"epoch\":{},\"seq\":{}}}", num(v.epoch()), num(v.seq()))
    }

    pub fn guard(g: Guard<'_>) -> String {
        match g {
            Guard::None => "[\"none\"]".into(),
            Guard::Version(v) => format!("[\"version\",{}]", version(v)),
            Guard::Equals(b) => format!("[\"equals\",{}]", value(&Reader::new(b).value_tree().unwrap())),
            Guard::Absent => "[\"absent\"]".into(),
            Guard::Present => "[\"present\"]".into(),
            Guard::Lock(name, v) => format!("[\"lock\",{},{}]", text(name), version(v)),
            Guard::Expired => "[\"expired\"]".into(),
        }
    }

    /// An op (SHAPES 7.5 field 16): its kind, and for the bounded add its
    /// bounds. A write with no op prints no `op` key, so a file of before
    /// ops reads as it did.
    pub fn op(o: Op<'_>) -> String {
        let bound = |b: Option<&[u8]>| b.map_or("null".into(), |v| value(&Reader::new(v).value_tree().unwrap()));
        match o {
            Op::Add => "[\"add\"]".into(),
            Op::Max => "[\"max\"]".into(),
            Op::Min => "[\"min\"]".into(),
            Op::Merge => "[\"merge\"]".into(),
            Op::Now => "[\"now\"]".into(),
            Op::Push => "[\"push\"]".into(),
            Op::Touch => "[\"touch\"]".into(),
            Op::Bounded { min, max } => format!("[\"bounded\",{{\"min\":{},\"max\":{}}}]", bound(min), bound(max)),
        }
    }

    pub fn outcome(o: Outcome) -> String {
        match o {
            Outcome::Refusal(code) => format!("[\"refusal\",{}]", num(code)),
            Outcome::Nothing => "[\"nothing\"]".into(),
            Outcome::CallTaken => "[\"call-taken\"]".into(),
            Outcome::RoomNothing => "[\"room-nothing\"]".into(),
        }
    }

    /// An expiry's reason, by its word.
    pub fn reason(r: Reason) -> String {
        text(match r {
            Reason::Ttl => "ttl",
            Reason::Max => "max",
            Reason::Where => "where",
            Reason::Session => "session",
        })
    }
}
