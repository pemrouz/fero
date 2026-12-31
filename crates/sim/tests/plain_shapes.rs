//! The plain model's codec (`beside::shapes`) against the golden files
//! of `crates/wire/golden`: the second reader of those files.
//!
//! Each file is one case. Its first line is `= ` and the case's meaning as
//! one line of JSON; each line after is hex bytes, then `#` and the SHAPES
//! field they hold. The files are made by hand from SHAPES's tables. This
//! test reads them with a JSON reader and a hex reader of its own, and takes
//! nothing from the `wire` crate (`tests/rules.rs` checks), so a mistake in
//! wire's readers cannot pass through here.
//!
//! For a case with a meaning, the plain codec must write the meaning as the
//! file's bytes, and read the bytes back as the meaning, with no byte left.
//! For a case the page makes illegal (`"refused"`), the plain codec must
//! refuse the bytes with that name. Every file in the folder is read, so a
//! new golden file is checked here the day it lands, but for the forms the
//! plain model has no codec for (`ELSEWHERE`): the recorder's tape, the
//! journal's segments and rows, and the link messages, the Raft verbs
//! among them.

use std::fs;
use std::path::{Path, PathBuf};

use sim::beside::codes::{code_name, CODES};
use sim::beside::shapes::{
    ask_write_fault, crc32, hand_in_fault, put_ask_mark, put_ask_write, put_batch, put_bytes, put_change, put_hand_in,
    put_int, put_outcome, put_position, put_record, put_u16, put_u32, put_u64, put_value, put_varint, read_batch,
    read_hand_in, slot, AskWrite, Body, Change, Guard, HandIn, Head, Numbers, Op, Outcome, Position, Reader, Reason,
    Record, Refused, Step, Turn, Type, Value,
};

/// JSON, as the golden files use it: strings, arrays, objects (their keys
/// kept in order), `true`, `false` and `null`. Numbers are always strings
/// there, so a bare number is refused.
#[derive(Clone, Debug, PartialEq)]
enum J {
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
    Bool(bool),
    Null,
}

struct Json<'a> {
    s: &'a [u8],
    at: usize,
}

impl Json<'_> {
    fn parse(text: &str) -> J {
        let mut p = Json { s: text.as_bytes(), at: 0 };
        let j = p.value();
        p.space();
        assert_eq!(p.at, p.s.len(), "JSON: text after the value");
        j
    }

    fn space(&mut self) {
        while self.at < self.s.len() && matches!(self.s[self.at], b' ' | b'\n' | b'\t' | b'\r') {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) {
        self.space();
        assert_eq!(self.s.get(self.at), Some(&c), "JSON: `{}` wanted at {}", c as char, self.at);
        self.at += 1;
    }

    fn word(&mut self, w: &str) -> bool {
        if self.s[self.at..].starts_with(w.as_bytes()) {
            self.at += w.len();
            return true;
        }
        false
    }

    fn value(&mut self) -> J {
        self.space();
        match self.s.get(self.at) {
            Some(b'"') => J::Str(self.string()),
            Some(b'[') => {
                self.at += 1;
                let mut items = Vec::new();
                self.space();
                if self.s[self.at] == b']' {
                    self.at += 1;
                    return J::Arr(items);
                }
                loop {
                    items.push(self.value());
                    self.space();
                    match self.s[self.at] {
                        b',' => self.at += 1,
                        b']' => {
                            self.at += 1;
                            return J::Arr(items);
                        }
                        c => panic!("JSON: `{}` in an array", c as char),
                    }
                }
            }
            Some(b'{') => {
                self.at += 1;
                let mut fields = Vec::new();
                self.space();
                if self.s[self.at] == b'}' {
                    self.at += 1;
                    return J::Obj(fields);
                }
                loop {
                    self.space();
                    let k = self.string();
                    self.eat(b':');
                    fields.push((k, self.value()));
                    self.space();
                    match self.s[self.at] {
                        b',' => self.at += 1,
                        b'}' => {
                            self.at += 1;
                            return J::Obj(fields);
                        }
                        c => panic!("JSON: `{}` in an object", c as char),
                    }
                }
            }
            _ if self.word("true") => J::Bool(true),
            _ if self.word("false") => J::Bool(false),
            _ if self.word("null") => J::Null,
            other => panic!("JSON: no value at {} ({other:?})", self.at),
        }
    }

    /// A string. Its text is gathered as UTF-16 units, as `\u` escapes
    /// name them (a pair for a character past U+FFFF), then made one
    /// string, which must be whole.
    fn string(&mut self) -> String {
        self.eat(b'"');
        let mut units: Vec<u16> = Vec::new();
        loop {
            let c = self.s[self.at];
            self.at += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = self.s[self.at];
                    self.at += 1;
                    match e {
                        b'"' => units.push(u16::from(b'"')),
                        b'\\' => units.push(u16::from(b'\\')),
                        b'/' => units.push(u16::from(b'/')),
                        b'n' => units.push(u16::from(b'\n')),
                        b't' => units.push(u16::from(b'\t')),
                        b'r' => units.push(u16::from(b'\r')),
                        b'u' => {
                            let hex = core::str::from_utf8(&self.s[self.at..self.at + 4]).unwrap();
                            units.push(u16::from_str_radix(hex, 16).unwrap());
                            self.at += 4;
                        }
                        _ => panic!("JSON: the escape `\\{}`", e as char),
                    }
                }
                _ => {
                    assert!(c.is_ascii() && c >= 0x20, "JSON: a raw byte {c:#04x} in a string");
                    units.push(u16::from(c));
                }
            }
        }
        String::from_utf16(&units).expect("JSON: a string that is not whole UTF-16")
    }
}

/// An object's fields, which must be exactly `names`, in that order.
fn fields<'j>(j: &'j J, names: &[&str]) -> Vec<&'j J> {
    let J::Obj(fs) = j else { panic!("an object wanted: {j:?}") };
    let got: Vec<&str> = fs.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(got, names, "the object's fields");
    fs.iter().map(|(_, v)| v).collect()
}

fn s(j: &J) -> &str {
    let J::Str(s) = j else { panic!("a string wanted: {j:?}") };
    s
}

fn arr(j: &J) -> &[J] {
    let J::Arr(a) = j else { panic!("an array wanted: {j:?}") };
    a
}

fn num(j: &J) -> u64 {
    s(j).parse().unwrap()
}

fn text(j: &J) -> Vec<u8> {
    s(j).as_bytes().to_vec()
}

fn hex(j: &J) -> Vec<u8> {
    let h = s(j);
    assert!(h.len().is_multiple_of(2), "hex of odd length: {h}");
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
}

/// A tagged array: its tag and the rest.
fn tagged(j: &J) -> (&str, &[J]) {
    let a = arr(j);
    (s(&a[0]), &a[1..])
}

fn step(j: &J) -> Step {
    match tagged(j) {
        ("text", [t]) => Step::Text(text(t)),
        ("number", [n]) => Step::Number(num(n)),
        other => panic!("a step: {other:?}"),
    }
}

fn steps(j: &J) -> Vec<Step> {
    arr(j).iter().map(step).collect()
}

fn value(j: &J) -> Value {
    match tagged(j) {
        ("null", []) => Value::Null,
        ("undefined", []) => Value::Undefined,
        ("bool", [J::Bool(b)]) => Value::Bool(*b),
        ("int", [n]) => Value::Int(s(n).parse().unwrap()),
        ("float", [b]) => Value::Float(u64::from_str_radix(s(b), 16).unwrap()),
        ("text", [t]) => Value::Text(text(t)),
        ("object", [f]) => Value::Object(
            arr(f)
                .iter()
                .map(|kv| match arr(kv) {
                    [k, v] => (text(k), value(v)),
                    other => panic!("an object's field: {other:?}"),
                })
                .collect(),
        ),
        ("array", [items]) => Value::Array(arr(items).iter().map(value).collect()),
        ("bytes", [b]) => Value::Bytes(hex(b)),
        other => panic!("a value: {other:?}"),
    }
}

fn opt<T>(j: &J, f: impl Fn(&J) -> T) -> Option<T> {
    match j {
        J::Null => None,
        _ => Some(f(j)),
    }
}

/// A change from its five fields, in the order the files give them.
fn change_of(fs: &[&J]) -> Change {
    let ty = match s(fs[0]) {
        "update" => Type::Update,
        "insert" => Type::Insert,
        "remove" => Type::Remove,
        other => panic!("a change's type: {other}"),
    };
    Change { ty, rows: steps(fs[1]), path: steps(fs[2]), at: opt(fs[3], step), value: opt(fs[4], value) }
}

const CHANGE: [&str; 5] = ["type", "rows", "path", "at", "value"];

fn change(j: &J) -> Change {
    change_of(&fields(j, &CHANGE))
}

fn outcome(j: &J) -> Outcome {
    match tagged(j) {
        ("refusal", [code]) => Outcome::Refusal(u8::try_from(num(code)).unwrap()),
        ("nothing", []) => Outcome::Nothing,
        ("call-taken", []) => Outcome::CallTaken,
        ("room-nothing", []) => Outcome::RoomNothing,
        other => panic!("an outcome: {other:?}"),
    }
}

/// Why a row was removed by fero, by the page's word (SHAPES 5.2 field 11).
fn reason(word: &str) -> Reason {
    match word {
        "ttl" => Reason::Ttl,
        "max" => Reason::Max,
        "where" => Reason::Where,
        "session" => Reason::Session,
        other => panic!("an expiry's reason: {other}"),
    }
}

fn position(j: &J) -> Position {
    let f = fields(j, &["epoch", "seq"]);
    Position { epoch: num(f[0]), seq: num(f[1]) }
}

/// Bit 6 of a kind byte, a deriver's mark: a JSON bool.
fn mark(j: &J) -> bool {
    match j {
        J::Bool(b) => *b,
        other => panic!("a mark is a bool: {other:?}"),
    }
}

/// A record from its JSON. An expiry (record kind 3) has a `reason` field
/// after `tail`, and no other record has one; its body is the change it
/// reads as, a remove of the whole row.
fn record(j: &J) -> Record {
    let names = ["seq", "more", "numbers", "mark", "body", "tail", "reason"];
    let expiry = matches!(j, J::Obj(top) if top.iter().any(|(k, _)| k == "reason"));
    let f = fields(j, if expiry { &names } else { &names[..6] });
    let numbers = opt(f[2], |n| {
        let n = fields(n, &["stream", "number", "floor"]);
        Numbers { stream: num(n[0]), number: num(n[1]), floor: num(n[2]) }
    });
    let body = match tagged(f[4]) {
        ("change", [c]) if expiry => {
            let c = change(c);
            assert_eq!(c, Change { ty: Type::Remove, rows: c.rows.clone(), path: vec![], at: None, value: None });
            Body::Expiry(c.rows, reason(s(f[6])))
        }
        ("change", [c]) => Body::Change(change(c)),
        ("outcome", [rows, o]) if !expiry => Body::Outcome(steps(rows), outcome(o)),
        ("mark", [slot]) if !expiry => Body::Mark(u16::try_from(num(slot)).unwrap()),
        ("skipped", [k]) if !expiry => Body::Skipped(u8::try_from(num(k)).unwrap()),
        other => panic!("a record's body: {other:?}"),
    };
    Record { seq: num(f[0]), more: hex(f[1]), numbers, mark: mark(f[3]), body, tail: hex(f[5]) }
}

fn head(j: &J) -> Head {
    let f = fields(j, &["resource", "group", "term", "base", "time"]);
    let resource: [u8; 16] = hex(f[0]).try_into().unwrap();
    Head { resource, group: u16::try_from(num(f[1])).unwrap(), term: num(f[2]), base: num(f[3]), time: num(f[4]) }
}

fn guard(j: &J) -> Guard {
    match tagged(j) {
        ("none", []) => Guard::None,
        ("version", [p]) => Guard::Version(position(p)),
        ("equals", [v]) => Guard::Equals(value(v)),
        ("absent", []) => Guard::Absent,
        ("present", []) => Guard::Present,
        ("lock", [name, p]) => Guard::Lock(text(name), position(p)),
        ("expired", []) => Guard::Expired,
        other => panic!("a guard: {other:?}"),
    }
}

/// A write's op from its JSON (SHAPES 7.5 field 16): its name, and for an
/// add with bounds both, each a value or `null`.
fn op(j: &J) -> Op {
    match tagged(j) {
        ("add", []) => Op::Add,
        ("max", []) => Op::Max,
        ("min", []) => Op::Min,
        ("bounded", [b]) => {
            let b = fields(b, &["min", "max"]);
            Op::Bounded(opt(b[0], value), opt(b[1], value))
        }
        ("merge", []) => Op::Merge,
        ("touch", []) => Op::Touch,
        other => panic!("an op: {other:?}"),
    }
}

/// One write of an ask from its JSON: `first`, its change, its guard and,
/// with `marks`, its `mark`; then what its more flags say, in this order and
/// each only when it is there: `ttl`, `op`, and `room`, always `true`. Gives
/// the fields of `first` too.
fn ask_write_of<'j>(j: &'j J, first: &[&str], marks: bool) -> (Vec<&'j J>, AskWrite) {
    let J::Obj(top) = j else { panic!("an object wanted: {j:?}") };
    let field = |name: &str| top.iter().find(|(k, _)| k == name).map(|(_, v)| v);
    let mut names = first.to_vec();
    names.extend(["change", "guard"]);
    if marks {
        names.push("mark");
    }
    names.extend(["ttl", "op", "room"].into_iter().filter(|name| field(name).is_some()));
    // Exactly these fields, in this order.
    let mut own = fields(j, &names);
    own.truncate(first.len());
    let room = field("room");
    assert!(matches!(room, None | Some(J::Bool(true))), "a write's `room` is true: {room:?}");
    let write = AskWrite {
        change: change(field("change").unwrap()),
        guard: guard(field("guard").unwrap()),
        mark: marks && mark(field("mark").unwrap()),
        ttl: field("ttl").map(num),
        op: field("op").map(op),
        room: room.is_some(),
    };
    (own, write)
}

/// What a case means, in the plain codec's types.
#[derive(Clone, Debug, PartialEq)]
enum Meaning {
    Varint(u64),
    Int(i64),
    U16(u16),
    U32(u32),
    U64(u64),
    Bytes(Vec<u8>),
    Text(Vec<u8>),
    Crc(Vec<u8>, u32),
    Position(Position),
    SlotText(Vec<u8>, u16),
    SlotNumber(u64, u16),
    Value(Value),
    Change(Change),
    Outcome(Vec<Step>, Outcome),
    Record(Record),
    Batch(Head, Vec<Record>),
    AskWrite(AskWrite),
    AskMark(u16),
    HandIn(HandIn),
}

/// A hand-in from its JSON (SHAPES 10.2). Field 1 is the resource id and
/// then the group number as a `u16`, least significant byte first. A
/// hand-in taken whole (field 3's bit 7, since slice 4's batches) has a
/// `whole` field after `ask`, always `true`, as `wire`'s golden test writes
/// it; any other has none. So has one whose end names places (field 3's
/// bit 6, spec/METHODS.md pick 20) a `places` field after `outcome`. A
/// change there has no `mark` field: a hand-in holds no mark.
fn hand_in(j: &J) -> HandIn {
    let J::Obj(top) = j else { panic!("an object wanted: {j:?}") };
    let has = |name: &str| top.iter().any(|(k, _)| k == name);
    let (whole, placed) = (has("whole"), has("places"));
    let mut names = vec!["form", "resource", "group", "link", "ask", "whole", "outcome", "places", "changes"];
    names.retain(|n| (*n != "whole" || whole) && (*n != "places" || placed));
    let mut f = fields(j, &names);
    let places = placed.then(|| {
        let at = |p: &J| {
            let p = fields(p, &["slot", "at"]);
            (u16::try_from(num(p[0])).unwrap(), position(p[1]))
        };
        arr(f.remove(names.len() - 2)).iter().map(at).collect()
    });
    if whole {
        let said = f.remove(5);
        assert!(matches!(said, J::Bool(true)), "a hand-in's `whole` is true: {said:?}");
    }
    let mut group = hex(f[1]);
    assert_eq!(group.len(), 16, "a resource id is 16 bytes");
    group.extend_from_slice(&u16::try_from(num(f[2])).unwrap().to_le_bytes());
    let turn = match tagged(f[5]) {
        ("goes", []) => Turn::Goes,
        ("ended", [result]) => Turn::Ended(value(result)),
        ("refused", [code, reason]) => Turn::Refused(u8::try_from(num(code)).unwrap(), value(reason)),
        other => panic!("a hand-in's outcome: {other:?}"),
    };
    let changes = arr(f[6])
        .iter()
        .map(|c| {
            let (number, write) = ask_write_of(c, &["number"], false);
            (num(number[0]), write)
        })
        .collect();
    let (link, ask) = (u32::try_from(num(f[3])).unwrap(), num(f[4]));
    HandIn { group: group.try_into().unwrap(), link, ask, whole, turn, places, changes }
}

/// A case's meaning from its JSON: the form, then the form's fields.
fn meaning(form: &str, j: &J) -> Meaning {
    let one = |name: &str| fields(j, &["form", name])[1];
    match form {
        "varint" => Meaning::Varint(num(one("value"))),
        "int" => Meaning::Int(s(one("value")).parse().unwrap()),
        "u16" => Meaning::U16(u16::try_from(num(one("value"))).unwrap()),
        "u32" => Meaning::U32(u32::try_from(num(one("value"))).unwrap()),
        "u64" => Meaning::U64(num(one("value"))),
        "bytes" => Meaning::Bytes(hex(one("value"))),
        "text" => Meaning::Text(text(one("value"))),
        "crc" => {
            let f = fields(j, &["form", "covered", "crc"]);
            Meaning::Crc(hex(f[1]), u32::try_from(num(f[2])).unwrap())
        }
        "position" => {
            let f = fields(j, &["form", "epoch", "seq"]);
            Meaning::Position(Position { epoch: num(f[1]), seq: num(f[2]) })
        }
        "slot-text" | "slot-number" => {
            let f = fields(j, &["form", "payload", "slot"]);
            let slot = u16::try_from(num(f[2])).unwrap();
            if form == "slot-text" {
                Meaning::SlotText(text(f[1]), slot)
            } else {
                Meaning::SlotNumber(num(f[1]), slot)
            }
        }
        "value" => Meaning::Value(value(one("value"))),
        "change" => {
            let mut names = vec!["form"];
            names.extend(CHANGE);
            Meaning::Change(change_of(&fields(j, &names)[1..]))
        }
        "outcome" => {
            let f = fields(j, &["form", "rows", "outcome"]);
            Meaning::Outcome(steps(f[1]), outcome(f[2]))
        }
        "record" => Meaning::Record(record(one("record"))),
        "batch" => {
            let f = fields(j, &["form", "head", "records"]);
            Meaning::Batch(head(f[1]), arr(f[2]).iter().map(record).collect())
        }
        "ask-write" => Meaning::AskWrite(ask_write_of(j, &["form"], true).1),
        "ask-mark" => Meaning::AskMark(u16::try_from(num(one("slot"))).unwrap()),
        "hand-in" => Meaning::HandIn(hand_in(j)),
        other => panic!("the form `{other}`"),
    }
}

/// The plain codec's bytes for a meaning.
fn write(m: &Meaning) -> Vec<u8> {
    let mut out = Vec::new();
    match m {
        Meaning::Varint(v) => put_varint(&mut out, *v),
        Meaning::Int(n) => put_int(&mut out, *n),
        Meaning::U16(v) => put_u16(&mut out, *v),
        Meaning::U32(v) => put_u32(&mut out, *v),
        Meaning::U64(v) => put_u64(&mut out, *v),
        Meaning::Bytes(b) | Meaning::Text(b) => put_bytes(&mut out, b),
        Meaning::Crc(covered, _) => {
            out.extend_from_slice(covered);
            put_u32(&mut out, crc32(covered));
        }
        Meaning::Position(p) => put_position(&mut out, *p),
        Meaning::SlotText(payload, _) => {
            out.extend_from_slice(payload);
            put_u16(&mut out, slot(payload));
        }
        Meaning::SlotNumber(n, _) => {
            put_varint(&mut out, *n);
            let payload = out.clone();
            put_u16(&mut out, slot(&payload));
        }
        Meaning::Value(v) => put_value(&mut out, v),
        Meaning::Change(c) => put_change(&mut out, c),
        Meaning::Outcome(rows, o) => put_outcome(&mut out, rows, *o),
        Meaning::Record(r) => put_record(&mut out, r),
        Meaning::Batch(h, rs) => out = put_batch(h, rs),
        Meaning::AskWrite(w) => put_ask_write(&mut out, w),
        Meaning::AskMark(slot) => put_ask_mark(&mut out, *slot),
        Meaning::HandIn(h) => put_hand_in(&mut out, h),
    }
    out
}

/// The plain codec's reading of all of `bytes` as `form`. A form read
/// whole that leaves bytes is a failure of the test, not a refusal.
fn read(form: &str, bytes: &[u8]) -> Result<Meaning, Refused> {
    if form == "batch" {
        let (h, rs) = read_batch(bytes)?;
        return Ok(Meaning::Batch(h, rs));
    }
    if form == "hand-in" {
        // A hand-in is all the bytes: one left over is a refusal of its own.
        return Ok(Meaning::HandIn(read_hand_in(bytes)?));
    }
    let mut r = Reader::new(bytes);
    let m = match form {
        "varint" => Meaning::Varint(r.varint()?),
        "int" => Meaning::Int(r.int()?),
        "u16" => Meaning::U16(r.u16()?),
        "u32" => Meaning::U32(r.u32()?),
        "u64" => Meaning::U64(r.u64()?),
        "bytes" => Meaning::Bytes(r.bytes()?),
        "text" => Meaning::Text(r.text()?),
        "crc" => {
            let (covered, sum) = bytes.split_at(bytes.len() - 4);
            let crc = Reader::new(sum).u32()?;
            assert_eq!(crc32(covered), crc, "the checksum is not the CRC of what it covers");
            return Ok(Meaning::Crc(covered.to_vec(), crc));
        }
        "position" => Meaning::Position(r.position()?),
        "slot-text" | "slot-number" => {
            let (payload, at) = bytes.split_at(bytes.len() - 2);
            let got = Reader::new(at).u16()?;
            assert_eq!(slot(payload), got, "the slot is not the payload's");
            if form == "slot-text" {
                assert!(core::str::from_utf8(payload).is_ok(), "the payload is not UTF-8");
                return Ok(Meaning::SlotText(payload.to_vec(), got));
            }
            let mut p = Reader::new(payload);
            let n = p.varint()?;
            assert_eq!(p.left(), 0, "bytes after the number's varint");
            return Ok(Meaning::SlotNumber(n, got));
        }
        "value" => Meaning::Value(r.value()?),
        "change" => Meaning::Change(r.change()?),
        "outcome" => {
            let (rows, o) = r.outcome()?;
            Meaning::Outcome(rows, o)
        }
        "record" => Meaning::Record(r.record()?),
        "ask-write" => Meaning::AskWrite(r.ask_write()?),
        "ask-mark" => Meaning::AskMark(r.ask_mark()?),
        other => panic!("the form `{other}`"),
    };
    assert_eq!(r.left(), 0, "bytes are left after the {form}");
    Ok(m)
}

/// A golden file's bytes: every line after the first is bytes, each two
/// lowercase hex digits, then `#` and the SHAPES field they hold.
fn bytes_of(name: &str, text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate().skip(1) {
        let at = format!("{name}:{}", n + 1);
        let (hex, field) = line.split_once('#').unwrap_or_else(|| panic!("{at}: no `#`"));
        assert!(field.trim_start().starts_with("SHAPES "), "{at}: the field does not name SHAPES");
        let tokens: Vec<&str> = hex.split_whitespace().collect();
        assert!(!tokens.is_empty(), "{at}: no bytes");
        for t in tokens {
            let ok = t.len() == 2 && t.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
            assert!(ok, "{at}: `{t}` is not two lowercase hex digits");
            out.push(u8::from_str_radix(t, 16).unwrap());
        }
    }
    out
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("wire").join("golden")
}

/// Every form the files hold; each must have a case.
const FORMS: [&str; 19] = [
    "varint",
    "int",
    "u16",
    "u32",
    "u64",
    "bytes",
    "text",
    "crc",
    "position",
    "slot-text",
    "slot-number",
    "value",
    "change",
    "outcome",
    "record",
    "batch",
    "ask-write",
    "ask-mark",
    "hand-in",
];

/// Forms of golden files the plain codec leaves to other readers, each
/// with its reader. The plain model has no codec for them: the simulator
/// writes no tape, its links carry no frame, and its journal is no file.
const ELSEWHERE: [&str; 22] = [
    "tape-header",     // the recorder's tape: crates/wire/tests/tape.rs
    "tape-event",      // crates/wire/tests/tape.rs
    "tape",            // crates/wire/tests/tape.rs
    "journal-segment", // a journal segment and its rows (SHAPES 6.3, 6.6): crates/wire/tests/journal.rs
    "journal-row",     // crates/wire/tests/journal.rs
    "journal",         // crates/wire/tests/journal.rs
    "frame",           // the link messages (SHAPES 3.3, 7.1 to 7.6): crates/wire/tests/golden_link.rs,
    "cursor",          // and the client's codec is their second reader
    "hello",
    "ping",
    "ask",
    "answer",
    "sub",
    "snap",
    "delta",
    "end",
    "credit",
    "raft",        // the Raft verbs (SHAPES 7.4): crates/wire/tests/golden_link.rs
    "raft-frame",  // a frame of them, its checksum leaving out the batches
    "again",       // the read that encodes again: crates/wire/tests/again.rs
    "question",    // a step's (SHAPES 10.2): crates/wire/tests/step.rs, and server/test/asks.ts reads it again
    "boot-record", // the dir's boot record (SHAPES 6.2): crates/wire/tests/boot.rs
];

#[test]
fn the_plain_codec_writes_and_reads_every_golden_case() {
    let mut files: Vec<PathBuf> = fs::read_dir(golden_dir()).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    assert!(files.len() >= 104, "found only {} golden files", files.len());
    let (mut good, mut bad, mut elsewhere) = (0, 0, 0);
    let mut seen: Vec<&str> = Vec::new();
    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.ends_with(".txt"), "{name}: not a golden file");
        let text = fs::read_to_string(file).unwrap();
        let first = text.lines().next().unwrap_or_default();
        let j = Json::parse(first.strip_prefix("= ").unwrap_or_else(|| panic!("{name}:1: no `= ` and meaning")));
        let J::Obj(top) = &j else { panic!("{name}:1: the meaning is not an object") };
        assert_eq!(top.first().map(|(k, _)| k.as_str()), Some("form"), "{name}:1: the first field is not `form`");
        let form = s(&top[0].1).to_string();
        if ELSEWHERE.contains(&form.as_str()) {
            elsewhere += 1;
            continue;
        }
        let bytes = bytes_of(&name, &text);
        if let Some((_, why)) = top.iter().find(|(k, _)| k == "refused") {
            let _ = fields(&j, &["form", "refused"]);
            let got = read(&form, &bytes).map_err(|e| format!("{e:?}"));
            assert_eq!(got, Err(s(why).to_string()), "{name}: the bytes are not refused by that name");
            bad += 1;
        } else {
            let m = meaning(&form, &j);
            assert_eq!(write(&m), bytes, "{name}: the meaning is written as other bytes");
            assert_eq!(read(&form, &bytes), Ok(m), "{name}: the bytes are read as another meaning");
            good += 1;
        }
        let f = FORMS.iter().find(|f| **f == form).unwrap_or_else(|| panic!("{name}: the form `{form}`"));
        if !seen.contains(f) {
            seen.push(f);
        }
    }
    assert_eq!(seen.len(), FORMS.len(), "a form has no golden file");
    assert!(good > 0 && bad > 0, "{good} good and {bad} bad cases");
    // A floor, at what the codec read when the file of a room write's
    // outcome with a row's key was added: 115 good cases and 136 bad. A file
    // that leaves, or a form the codec stops reading, falls under it.
    assert!(good + bad >= 251, "only {} of the files are the plain codec's", good + bad);
    assert!(elsewhere < files.len(), "{elsewhere} files left to other readers");
}

#[test]
fn the_json_reader_reads_what_the_files_hold() {
    let j = Json::parse(r#"{"a":["text","caf\u00e9\ud83d\ude00"],"b":[true,false,null],"c":{}}"#);
    let f = fields(&j, &["a", "b", "c"]);
    assert_eq!(text(&arr(f[0])[1]), "caf\u{e9}\u{1f600}".as_bytes());
    assert_eq!(f[1], &J::Arr(vec![J::Bool(true), J::Bool(false), J::Null]));
    assert_eq!(f[2], &J::Obj(Vec::new()));
    for bad in ["{\"a\":1}", "[\"\\ud83d\"]", "[1 2]", "{\"a\" \"b\"}", "[\"a\"] x"] {
        assert!(std::panic::catch_unwind(|| Json::parse(bad)).is_err(), "`{bad}` was read");
    }
}

#[test]
fn the_check_can_fail() {
    // A meaning one bit off, or a refusal by another name, is seen.
    let text = fs::read_to_string(golden_dir().join("batch-one.txt")).unwrap();
    let bytes = bytes_of("batch-one.txt", &text);
    let Ok(Meaning::Batch(mut h, rs)) = read("batch", &bytes) else { panic!("batch-one is not read") };
    h.term += 1;
    assert_ne!(write(&Meaning::Batch(h, rs)), bytes);
    let mut b = bytes.clone();
    b[4] ^= 1;
    assert_eq!(read("batch", &b), Err(Refused::BadCrc));
    let text = fs::read_to_string(golden_dir().join("bad-value-deep-61.txt")).unwrap();
    let bytes = bytes_of("bad-value-deep-61.txt", &text);
    assert_eq!(read("value", &bytes[2..]), Ok(Meaning::Value(deep(60))));
}

/// An expiry has one kind byte (SHAPES 5.2): a remove, record kind 3, no
/// other bit. The file's expiry is read under each of the 256 kind bytes:
/// none but its own gives an expiry, and a record kind or a change type that
/// must be understood and is not (SHAPES 11.11) is refused by that name.
#[test]
fn an_expiry_has_one_kind_byte() {
    let text = fs::read_to_string(golden_dir().join("record-expiry.txt")).unwrap();
    let mut bytes = bytes_of("record-expiry.txt", &text);
    let own = bytes[1];
    for kind in 0..=u8::MAX {
        bytes[1] = kind;
        let got = Reader::new(&bytes).record();
        let expiry = matches!(&got, Ok(Record { body: Body::Expiry(..), .. }));
        assert_eq!(expiry, kind == own, "kind byte {kind:#04x}: {got:?}");
        if kind & 3 == 3 || matches!((kind >> 2) & 7, 4 | 7) {
            assert_eq!(got, Err(Refused::MustUnderstand), "kind byte {kind:#04x}");
        }
    }
}

/// An expiry of each reason and an outcome of each kind come back whole:
/// with a tail, which a reader keeps (SHAPES 5.2 field 15), and for an
/// outcome on a deriver's stream too, whose bit 6 says nothing of the
/// outcome. An expiry takes the whole row, so a field path of any length is
/// refused. A room write's outcome names its room, one step, so a key of more
/// is refused too, where every other outcome names a row.
#[test]
fn an_expiry_and_an_outcome_come_back_whole() {
    let rows = || vec![Step::Text(b"eu".to_vec()), Step::Text(b"u1".to_vec())];
    let written = |r: &Record| {
        let mut out = Vec::new();
        put_record(&mut out, r);
        out
    };
    let expiries = [Reason::Ttl, Reason::Max, Reason::Where, Reason::Session].map(|why| Body::Expiry(rows(), why));
    let outcomes = [Outcome::Refusal(1), Outcome::Nothing, Outcome::CallTaken, Outcome::RoomNothing]
        .map(|o| (1..=3).map(move |steps| Body::Outcome([rows(), rows()].concat()[..steps].to_vec(), o)));
    for body in expiries.into_iter().chain(outcomes.into_iter().flatten()) {
        let expiry = matches!(body, Body::Expiry(..));
        let row_as_room = matches!(&body, Body::Outcome(key, Outcome::RoomNothing) if key.len() > 1);
        for mark in [false, true] {
            for tail in [vec![], vec![0], vec![7, 8, 9]] {
                let numbers = Some(Numbers { stream: u64::from(mark) << 63, number: 300, floor: 300 });
                let r = Record { seq: 300, more: vec![], numbers, mark, body: body.clone(), tail };
                let wanted = match () {
                    () if expiry && mark => Err(Refused::BadKind),
                    () if row_as_room => Err(Refused::BadOutcome),
                    () => Ok(r.clone()),
                };
                assert_eq!(Reader::new(&written(&r)).record(), wanted, "{r:?}");
            }
        }
        if !expiry {
            continue;
        }
        let numbers = Some(Numbers { stream: 0, number: 300, floor: 300 });
        let bytes = written(&Record { seq: 300, more: vec![], numbers, mark: false, body, tail: vec![] });
        // The last two bytes are the field path's count, 0, and the reason.
        let (before, end) = bytes.split_at(bytes.len() - 2);
        for steps in 1..=3u8 {
            let path = [&[steps][..], &[1, 1, b'n'].repeat(usize::from(steps)), &end[1..]].concat();
            let mut bent = [before, &path].concat();
            bent[0] = u8::try_from(bent.len() - 1).unwrap();
            assert_eq!(Reader::new(&bent).record(), Err(Refused::BadOutcome), "a path of {steps}");
        }
    }
}

/// A value of every tag (SHAPES 4).
fn a_value_of_each_kind() -> Vec<Value> {
    let one = || Value::Int(1);
    vec![
        Value::Null,
        Value::Undefined,
        Value::Bool(true),
        one(),
        Value::Float(1.5f64.to_bits()),
        Value::Text(b"a".to_vec()),
        Value::Object(vec![(b"u1".to_vec(), one())]),
        Value::Array(vec![one()]),
        Value::Bytes(vec![7]),
    ]
}

/// A guard of every kind (SHAPES 7.5 field 15).
fn a_guard_of_each_kind() -> Vec<Guard> {
    let at = Position { epoch: 1, seq: 300 };
    vec![
        Guard::None,
        Guard::Version(at),
        Guard::Equals(Value::Null),
        Guard::Absent,
        Guard::Present,
        Guard::Lock(b"l".to_vec(), at),
        Guard::Expired,
    ]
}

/// Holds `w`, written by the plain writer, to what the page says of it:
/// `why` it is refused, or `None`, read back whole as itself.
fn hold(w: &AskWrite, why: Option<Refused>) {
    let mut bytes = Vec::new();
    put_ask_write(&mut bytes, w);
    let mut r = Reader::new(&bytes);
    let got = r.ask_write();
    match why {
        Some(why) => assert_eq!(got, Err(why), "{w:?}"),
        None => assert_eq!((got.as_ref(), r.left()), (Ok(w), 0), "{w:?}"),
    }
    assert_eq!(ask_write_fault(w), why, "{w:?}: the law says another thing than the read");
}

/// The laws of a write's ttl and op (SHAPES 7.5 fields 16 and 20), each
/// over what it says nothing of too: every guard, every value, a mark. The
/// golden files hold one case of each law, and a hand-in's fuzz never sees a
/// touch read.
#[test]
fn a_ttl_and_an_op_are_on_an_update_with_no_at() {
    let changes = |value: &Value| {
        let mut all = Vec::new();
        for ty in [Type::Update, Type::Insert, Type::Remove] {
            for at in [None, Some(Step::Number(2))] {
                for path in [vec![], vec![Step::Text(b"n".to_vec())]] {
                    let value = (ty != Type::Remove).then(|| value.clone());
                    all.push(Change { ty, rows: vec![Step::Number(7)], path, at: at.clone(), value });
                }
            }
        }
        all
    };
    let bounds = |lowest: bool, highest: bool| {
        Op::Bounded(lowest.then_some(Value::Int(0)), highest.then_some(Value::Bool(true)))
    };
    let ops = [Op::Add, Op::Max, Op::Min, Op::Merge, bounds(true, false), bounds(false, true), bounds(true, true)];
    let most = (1 << 53) - 1;
    for (value, guard) in
        a_value_of_each_kind().iter().flat_map(|v| a_guard_of_each_kind().into_iter().map(move |g| (v, g)))
    {
        for change in changes(value) {
            let sets = change.ty == Type::Update && change.at.is_none();
            let whole = change.path.is_empty();
            for mark in [false, true] {
                let plain = AskWrite { mark, ..AskWrite::plain(change.clone(), guard.clone()) };
                hold(&plain, None);
                for ms in [1, 1000, most] {
                    hold(&AskWrite { ttl: Some(ms), ..plain.clone() }, (!sets).then_some(Refused::BadTtl));
                }
                for ms in [0, most + 1, u64::MAX] {
                    hold(&AskWrite { ttl: Some(ms), ..plain.clone() }, Some(Refused::BadTtl));
                }
                for op in &ops {
                    let alone = AskWrite { op: Some(op.clone()), ..plain.clone() };
                    hold(&alone, (!sets).then_some(Refused::BadOp));
                    if sets {
                        hold(&AskWrite { ttl: Some(1000), ..alone }, None);
                    }
                }
                // A touch: a whole row, the value `undefined`.
                let touch = AskWrite { op: Some(Op::Touch), ..plain };
                let touches = sets && whole && *value == Value::Undefined;
                hold(&touch, (!touches).then_some(Refused::BadOp));
                if sets {
                    hold(&AskWrite { ttl: Some(1000), ..touch }, (!touches).then_some(Refused::BadOp));
                }
            }
        }
    }
}

/// A room write has one form (spec/SURFACE.md 5.9): a set of the room's one
/// step to an object of its rows, or a remove of it, with no mark and
/// nothing else. Each is bent one way at a time.
#[test]
fn a_room_write_has_one_form() {
    let step = |s: &str| Step::Text(s.as_bytes().to_vec());
    let rows = a_value_of_each_kind().into_iter().find(|v| matches!(v, Value::Object(_)));
    for (ty, value) in [(Type::Update, rows.clone()), (Type::Update, Some(Value::Object(vec![]))), (Type::Remove, None)]
    {
        let change = Change { ty, rows: vec![step("g1")], path: vec![], at: None, value };
        let good = AskWrite { room: true, ..AskWrite::plain(change.clone(), Guard::None) };
        hold(&good, None);
        hold(&AskWrite { mark: true, ..good.clone() }, Some(Refused::BadMark));
        for guard in a_guard_of_each_kind().into_iter().filter(|g| *g != Guard::None) {
            hold(&AskWrite { guard, ..good.clone() }, Some(Refused::BadRoom));
        }
        let mut bent = vec![
            Change { rows: vec![step("g1"), step("u1")], ..change.clone() },
            Change { rows: vec![step("g1"), step("u1"), step("a")], ..change.clone() },
            Change { path: vec![step("n")], ..change.clone() },
            Change { at: Some(Step::Number(0)), ..change.clone() },
        ];
        if ty == Type::Update {
            bent.push(Change { ty: Type::Insert, ..change.clone() });
            let others = a_value_of_each_kind().into_iter().filter(|v| !matches!(v, Value::Object(_)));
            bent.extend(others.map(|v| Change { value: Some(v), ..change.clone() }));
        }
        for change in bent {
            hold(&AskWrite { change, ..good.clone() }, Some(Refused::BadRoom));
        }
    }
}

/// Each byte of a write's own with few legal values, over all 256: its kind
/// byte's record kind, its more flags, its op's kind and its op's bounds.
#[test]
fn a_write_s_bytes_have_no_other_values() {
    let read = |bytes: &[u8]| Reader::new(bytes).ask_write();
    for b in 0..=u8::MAX {
        // The kind byte, over an update of row 7 to null: an ask's write is
        // record kind 0.
        let got = read(&[b, 1, 2, 7, 0, 1, 0]);
        if b & 3 == 3 {
            assert_eq!(got, Err(Refused::MustUnderstand), "kind byte {b:#04x}");
        } else if (b >> 2) & 7 != 0 {
            assert_eq!(got, Err(Refused::BadKind), "kind byte {b:#04x}");
        } else {
            assert_ne!(got, Err(Refused::BadKind), "kind byte {b:#04x}");
        }
        // The more flags, over a touch of row 7 with a ttl: a ttl, an op,
        // both, or a room write.
        let got = read(&[0x80, b, 1, 2, 7, 0, 2, 0, 9, 6]);
        assert_eq!(
            got == Err(Refused::BadKind),
            ![0x01, 0x20, 0x21, 0x40].contains(&b),
            "more flags {b:#04x}: {got:?}"
        );
        // The op, over a change every op takes, a bound after it.
        let got = read(&[0x80, 0x20, 1, 2, 7, 0, 2, 0, b, 1, 1]);
        assert_eq!(got == Err(Refused::BadOp), !(1..=6).contains(&b), "op kind {b}: {got:?}");
        // The bounds of an add with bounds, two values after them.
        let got = read(&[0x80, 0x20, 1, 2, 7, 0, 2, 0, 4, b, 1, 1]);
        assert_eq!(got == Err(Refused::BadOp), !(1..=3).contains(&b), "bounds {b:#04x}: {got:?}");
        assert_eq!(got.is_ok(), (1..=3).contains(&b), "bounds {b:#04x}: {got:?}");
    }
}

/// SHAPES 10.2's laws bite on the plain codec's own bytes too. Each good
/// hand-in file's meaning is bent past one law at a time, written by the
/// plain writer, and must be refused by the plain reader, by name.
#[test]
fn a_hand_in_bent_past_one_law_is_refused_by_name() {
    let refused = |h: &HandIn, why: Refused, what: &str| {
        let mut bytes = Vec::new();
        put_hand_in(&mut bytes, h);
        assert_eq!(hand_in_fault(h), Some(why), "{what}: the law does not name it");
        assert_eq!(read_hand_in(&bytes), Err(why), "{what}: the bytes are read");
    };
    let (mut files, mut bent) = (0, 0);
    for file in fs::read_dir(golden_dir()).unwrap().map(|e| e.unwrap().path()) {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(&file).unwrap();
        let j = Json::parse(text.lines().next().unwrap().strip_prefix("= ").unwrap());
        let J::Obj(top) = &j else { panic!("{name}:1: the meaning is not an object") };
        if s(&top[0].1) != "hand-in" || top.iter().any(|(k, _)| k == "refused") {
            continue;
        }
        let h = hand_in(&j);
        assert_eq!(hand_in_fault(&h), None, "{name}: a good file breaks a law");
        files += 1;
        // Places with the handler going on, and with a refusal.
        if h.places.is_some() {
            for turn in [Turn::Goes, Turn::Refused(56, Value::Null)] {
                refused(&HandIn { turn, ..h.clone() }, Refused::BadHand, &name);
            }
        }
        let h = HandIn { places: None, ..h };
        // A refusal with code 0.
        refused(&HandIn { turn: Turn::Refused(0, Value::Null), ..h.clone() }, Refused::BadHand, &name);
        bent += 1;
        // A refusal with a code SHAPES 11.7 does not name, and no change:
        // past a block's last name, and past every block.
        for code in [27, 61, 147, 255] {
            let b = HandIn { turn: Turn::Refused(code, Value::Null), changes: Vec::new(), ..h.clone() };
            refused(&b, Refused::BadHand, &name);
        }
        bent += 4;
        // The two laws on the code refuse no more than the page does: any
        // code it names with no change, and `threw` with the file's changes.
        for (code, _) in CODES {
            let b = HandIn { turn: Turn::Refused(code, Value::Null), changes: Vec::new(), ..h.clone() };
            assert_eq!(hand_in_fault(&b), None, "{name}: code {code} with no change breaks a law");
        }
        let threw = HandIn { turn: Turn::Refused(56, Value::Null), ..h.clone() };
        assert_eq!(hand_in_fault(&threw), None, "{name}: `threw` with the file's changes breaks a law");
        let mut bytes = Vec::new();
        put_hand_in(&mut bytes, &threw);
        assert_eq!(read_hand_in(&bytes), Ok(threw), "{name}: `threw` with the file's changes");
        // Group "none" that goes on, and group "none" with a change.
        refused(
            &HandIn { group: [0; 18], turn: Turn::Goes, changes: Vec::new(), ..h.clone() },
            Refused::BadHand,
            &name,
        );
        bent += 1;
        let Some((number, write)) = h.changes.last().cloned() else { continue };
        refused(&HandIn { group: [0; 18], turn: Turn::Ended(Value::Undefined), ..h.clone() }, Refused::BadHand, &name);
        // The last change again, under its own number and under a lower one.
        for again in [number, number - 1] {
            let mut b = h.clone();
            b.changes.push((again, write.clone()));
            refused(&b, Refused::BadHand, &name);
        }
        // A first number of 0.
        let mut b = h.clone();
        b.changes.truncate(1);
        b.changes[0].0 = 0;
        refused(&b, Refused::BadHand, &name);
        // A marked write.
        let mut b = h.clone();
        b.changes.last_mut().unwrap().1.mark = true;
        refused(&b, Refused::BadMark, &name);
        // A touch, and a room write: each legal in an ask of its own and in
        // a hand-in, but in none taken whole.
        let row =
            |ty: Type, value: Option<Value>| Change { ty, rows: vec![Step::Number(7)], path: vec![], at: None, value };
        let touch =
            AskWrite { op: Some(Op::Touch), ..AskWrite::plain(row(Type::Update, Some(Value::Undefined)), Guard::None) };
        let room = AskWrite { room: true, ..AskWrite::plain(row(Type::Remove, None), Guard::None) };
        for (own, why) in [(touch, Refused::BadOp), (room, Refused::BadRoom)] {
            assert_eq!(ask_write_fault(&own), None);
            let mut b = h.clone();
            b.changes.truncate(1);
            b.changes[0].1 = own;
            b.whole = false;
            assert_eq!(hand_in_fault(&b), None, "{name}");
            let mut bytes = Vec::new();
            put_hand_in(&mut bytes, &b);
            assert_eq!(read_hand_in(&bytes).as_ref(), Ok(&b), "{name}");
            b.whole = true;
            refused(&b, why, &name);
        }
        // The file's changes after a named code that is not `threw`.
        for code in [1, 19, 52, 146] {
            refused(&HandIn { turn: Turn::Refused(code, Value::Null), ..h.clone() }, Refused::BadHand, &name);
        }
        bent += 11;
    }
    assert!(files >= 16 && bent > 200, "{files} good hand-in files, bent {bent} ways");
}

/// The plain codec's list of refusal codes is SHAPES 11.7's table, name by
/// name and number by number. The table is read from the page here, so the
/// list takes nothing from any other reader of the codes.
#[test]
fn the_refusal_codes_are_the_ones_shapes_11_7_names() {
    let page = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/SHAPES.md")).unwrap();
    let section = page.split("\n### 11.7 Refusal codes\n").nth(1).expect("SHAPES 11.7");
    let section = section.split("\n### ").next().unwrap();
    // Each row of the table: a block, what to do, then the codes in number
    // order, each a number and its name in backticks.
    let mut named: Vec<(u8, String)> = Vec::new();
    let mut blocks = 0;
    for row in section.lines().filter(|l| l.starts_with("| ")) {
        let cells: Vec<&str> = row.trim_matches('|').split('|').map(str::trim).collect();
        assert_eq!(cells.len(), 3, "a row of SHAPES 11.7's table: {row}");
        // A block's row starts with its numbers, `1 to 49`; the table's
        // head does not.
        let block = cells[0].split_once(" to ").map(|(first, last)| (first.parse::<u8>(), last.parse::<u8>()));
        let Some((Ok(first), Ok(last))) = block else {
            assert_eq!(cells[0], "Block", "a row of SHAPES 11.7's table that is no block: {row}");
            continue;
        };
        for item in cells[2].split(", ") {
            let (number, name) = item.split_once(' ').unwrap_or_else(|| panic!("a code of SHAPES 11.7: {item}"));
            let number: u8 = number.parse().unwrap_or_else(|_| panic!("a code's number: {item}"));
            let name = name.strip_prefix('`').and_then(|n| n.strip_suffix('`')).expect("a code's name in backticks");
            assert!((first..=last).contains(&number), "{item} is outside its block, {}", cells[0]);
            named.push((number, name.to_string()));
        }
        blocks += 1;
    }
    assert_eq!(blocks, 7, "SHAPES 11.7 has seven blocks");
    assert!(section.contains("77 names. 0 means \"done\"."), "SHAPES 11.7's count of names");
    let list: Vec<(u8, String)> = CODES.iter().map(|(number, name)| (*number, (*name).to_string())).collect();
    assert_eq!(list, named, "the plain codec's codes are not SHAPES 11.7's");
    // The numbers rise, so no code is there twice, and 0 is no refusal.
    assert!(CODES.windows(2).all(|pair| pair[0].0 < pair[1].0));
    assert_eq!(code_name(0), None);
    assert_eq!((code_name(56), code_name(52), code_name(200)), (Some("threw"), Some("rule"), None));
}

/// Field 6's count is a `varint`, and so is each number: a hand-in of 300
/// changes has a count of two bytes, and numbers of two bytes from 128 on.
/// No golden file is that long, so the plain codec's own bytes are checked
/// here against the page.
#[test]
fn a_hand_in_of_300_changes_has_a_count_of_two_bytes() {
    let text = fs::read_to_string(golden_dir().join("hand-goes-one.txt")).unwrap();
    let mut h = hand_in(&Json::parse(text.lines().next().unwrap().strip_prefix("= ").unwrap()));
    let one = bytes_of("hand-goes-one.txt", &text);
    // The file is 24 bytes of fields 1 to 3, a count of one byte, a number
    // of one byte, then the write.
    let (head, write) = (&one[..24], &one[26..]);
    let w = h.changes[0].1.clone();
    h.changes = (1..=300).map(|number| (number, w.clone())).collect();
    let mut bytes = Vec::new();
    put_hand_in(&mut bytes, &h);
    let mut want = head.to_vec();
    want.extend_from_slice(&[0xac, 0x02]);
    for number in 1..=300u16 {
        if number < 128 {
            want.push(u8::try_from(number).unwrap());
        } else {
            want.extend_from_slice(&[0x80 | u8::try_from(number % 128).unwrap(), u8::try_from(number / 128).unwrap()]);
        }
        want.extend_from_slice(write);
    }
    assert_eq!(bytes, want, "300 changes are written as other bytes");
    assert_eq!(read_hand_in(&bytes), Ok(h), "300 changes are read as another hand-in");
}

/// `n` arrays of one item, nested, around a null.
fn deep(n: u32) -> Value {
    (0..n).fold(Value::Null, |v, _| Value::Array(vec![v]))
}
