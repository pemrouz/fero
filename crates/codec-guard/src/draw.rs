//! The guard's draw (spec/SHELL.md 5.6, "The draw"): seeded asks over a
//! few rows, each drawn at the log end of the rows, with the tags that
//! class a split.

use wire::value::{Value, NAN};

/// How many rows a seed writes: keys `r0` to `r7`.
pub const ROWS: u64 = 8;
/// How many batches a seed seals.
pub const BATCHES: u64 = 50;
/// The most asks a batch takes; a batch takes 1 to this many, drawn evenly.
pub const MOST_ASKS: u64 = 12;

/// The names every JavaScript value but null and undefined inherits from
/// `Object.prototype` (NOTES 50; `wire::edit`'s list).
pub const OBJECT_NAMES: [&str; 12] = [
    "constructor",
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "__proto__",
    "toLocaleString",
];
/// Names of bytes' prototype, which are no index and not `length`.
pub const BYTES_NAMES: [&str; 3] = ["byteLength", "buffer", "subarray"];
/// Names a number's or a text's prototype adds.
pub const PRIMITIVE_NAMES: [&str; 2] = ["toFixed", "charAt"];
const INDEXES: [&str; 4] = ["0", "1", "2", "5"];
const NEW_NAMES: [&str; 5] = ["a", "b", "c", "x", "y"];
/// The keys a drawn object takes, some of them like array indexes.
const KEYS: [&str; 10] = ["a", "b", "c", "x", "y", "n", "name", "0", "1", "10"];
/// Texts: empty, ASCII, digits, not ASCII, one with a character past
/// U+FFFF, and one in a script past Latin.
const TEXTS: [&str; 7] = ["", "ab", "hello", "12", "h\u{e9}llo", "a\u{1f600}b", "\u{65e5}\u{672c}"];

/// splitmix64: the seed's one source of draws.
#[derive(Debug)]
pub struct Rng(u64);

impl Rng {
    /// The draws of `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x6a09_e667_f3bc_c908)
    }

    /// The next 64 bits.
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `n`, which is not 0.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// One of `items`, which is not empty.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let n = u64::try_from(items.len()).unwrap_or(u64::MAX);
        &items[usize::try_from(self.below(n)).unwrap_or(0)]
    }
}

/// What an ask does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A whole-row set.
    Set,
    /// A field write.
    Write,
    /// A field remove.
    Remove,
    /// A whole-row remove.
    Drop,
}

impl Kind {
    /// Its name in the guard's lines.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Set => "set",
            Kind::Write => "write",
            Kind::Remove => "remove",
            Kind::Drop => "drop",
        }
    }
}

/// One drawn ask: its row, what it does, its field path and the value it
/// writes.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub row: u64,
    pub kind: Kind,
    pub path: Vec<String>,
    pub value: Option<Value>,
}

/// The next ask, drawn at the log end: `rows` holds each row's value there,
/// or none for a row not there.
pub fn ask(r: &mut Rng, rows: &[Option<Value>]) -> Drawn {
    let row = r.below(ROWS);
    let held = rows.get(usize::try_from(row).unwrap_or(0)).and_then(Option::as_ref);
    let k = r.below(100);
    let (kind, path, value) = if k < 15 {
        (Kind::Set, Vec::new(), Some(value(r, 2)))
    } else if k < 70 {
        let path = path(r, held);
        let value = if r.below(5) == 0 { Value::Undefined } else { value(r, 1) };
        (Kind::Write, path, Some(value))
    } else if k < 93 {
        (Kind::Remove, path(r, held), None)
    } else {
        (Kind::Drop, Vec::new(), None)
    };
    Drawn { row, kind, path, value }
}

/// A value, nesting at most `room` more objects or arrays below its own.
/// Its kind: an object 45 %, an array 15 %, a text 15 %, bytes 10 %, and
/// the rest 15 %.
pub fn value(r: &mut Rng, room: u32) -> Value {
    let k = r.below(100);
    if k < 45 {
        let mut keys: Vec<&str> = KEYS.to_vec();
        let mut fields = Vec::new();
        for _ in 0..r.below(5) {
            let i = usize::try_from(r.below(u64::try_from(keys.len()).unwrap_or(1))).unwrap_or(0);
            let key = keys.remove(i);
            fields.push((key.to_string(), inner(r, room)));
        }
        Value::Object(fields)
    } else if k < 60 {
        Value::Array((0..r.below(5)).map(|_| inner(r, room)).collect())
    } else if k < 75 {
        Value::Text((*r.pick(&TEXTS)).to_string())
    } else if k < 85 {
        Value::Bytes((0..r.below(5)).map(|_| r.next().to_le_bytes()[0]).collect())
    } else {
        rest(r)
    }
}

/// A value inside an object or an array: a value with less room, or, with
/// none left, a text, bytes or one of the rest.
fn inner(r: &mut Rng, room: u32) -> Value {
    if room > 0 {
        return value(r, room - 1);
    }
    match r.below(3) {
        0 => Value::Text((*r.pick(&TEXTS)).to_string()),
        1 => Value::Bytes((0..r.below(3)).map(|_| r.next().to_le_bytes()[0]).collect()),
        _ => rest(r),
    }
}

/// One of the rest: null, undefined, the booleans, whole numbers small and
/// at both ends of `i32`, a fraction, a whole number past `i32`, -0, NaN
/// and the infinities.
fn rest(r: &mut Rng) -> Value {
    let all = [
        Value::Null,
        Value::Undefined,
        Value::Bool(true),
        Value::Bool(false),
        Value::Int(0),
        Value::Int(7),
        Value::Int(-1),
        Value::Int(i32::MAX),
        Value::Int(i32::MIN),
        Value::Float(0.5f64.to_bits()),
        Value::Float(2_147_483_648.0f64.to_bits()),
        Value::Float(1 << 63),
        Value::Float(NAN),
        Value::Float(f64::INFINITY.to_bits()),
        Value::Float(f64::NEG_INFINITY.to_bits()),
    ];
    r.pick(&all).clone()
}

/// A field path of 1 to 3 steps, each drawn at the log end of the path
/// before it: a name or an index the value there holds 45 %, an index
/// 12 %, `length` 5 %, a new name 20 %, one of `Object.prototype`'s names
/// 8 %, a name of bytes' prototype 5 %, a name a number's or a text's
/// prototype adds 5 %.
pub fn path(r: &mut Rng, row: Option<&Value>) -> Vec<String> {
    let steps = match r.below(10) {
        0..=5 => 1,
        6..=8 => 2,
        _ => 3,
    };
    let mut cur = row;
    let mut out = Vec::new();
    for _ in 0..steps {
        let k = r.below(100);
        let step = if k < 45 {
            held(r, cur).unwrap_or_else(|| (*r.pick(&NEW_NAMES)).to_string())
        } else if k < 57 {
            (*r.pick(&INDEXES)).to_string()
        } else if k < 62 {
            "length".to_string()
        } else if k < 82 {
            (*r.pick(&NEW_NAMES)).to_string()
        } else if k < 90 {
            (*r.pick(&OBJECT_NAMES)).to_string()
        } else if k < 95 {
            (*r.pick(&BYTES_NAMES)).to_string()
        } else {
            (*r.pick(&PRIMITIVE_NAMES)).to_string()
        };
        cur = child(cur, &step);
        out.push(step);
    }
    out
}

/// A name or an index `v` holds, if it holds one.
fn held(r: &mut Rng, v: Option<&Value>) -> Option<String> {
    let units = |s: &str| u64::try_from(s.encode_utf16().count()).unwrap_or(0);
    match v? {
        Value::Object(fields) if !fields.is_empty() => Some(r.pick(fields).0.clone()),
        Value::Array(items) if !items.is_empty() => Some(r.below(u64::try_from(items.len()).ok()?).to_string()),
        Value::Bytes(b) if !b.is_empty() => Some(r.below(u64::try_from(b.len()).ok()?).to_string()),
        Value::Text(s) if !s.is_empty() => Some(r.below(units(s)).to_string()),
        _ => None,
    }
}

/// What one step by `step` reads in `v`, as far as an object or an array
/// holds it.
#[must_use]
pub fn child<'a>(v: Option<&'a Value>, step: &str) -> Option<&'a Value> {
    match v? {
        Value::Object(fields) => fields.iter().find(|(k, _)| k == step).map(|(_, v)| v),
        Value::Array(items) => index(step).and_then(|i| items.get(i)),
        _ => None,
    }
}

/// The index a name gives an array: its digits, as JavaScript writes a
/// number.
fn index(step: &str) -> Option<usize> {
    if step.is_empty() || (step.len() > 1 && step.starts_with('0')) || !step.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    step.parse().ok()
}

/// What a step of a path reads at the log end, as JavaScript reads it:
/// a value the row holds, one character of a text, a number a value holds
/// only as a part (a byte, a `length`), or nothing.
#[derive(Clone, Copy, Debug)]
enum At<'a> {
    Value(&'a Value),
    Unit,
    Number,
    Nothing,
}

/// What one step by `step` reads in `at`.
fn step_at<'a>(at: At<'a>, step: &str) -> At<'a> {
    let units = |s: &str| s.encode_utf16().count();
    match at {
        At::Value(Value::Object(_) | Value::Array(_)) => child(Some(at_value(at)), step).map_or(At::Nothing, At::Value),
        At::Value(Value::Text(s)) => match index(step) {
            Some(i) if i < units(s) => At::Unit,
            _ if step == "length" => At::Number,
            _ => At::Nothing,
        },
        At::Value(Value::Bytes(b)) => match index(step) {
            Some(i) if i < b.len() => At::Number,
            _ if step == "length" => At::Number,
            _ => At::Nothing,
        },
        At::Unit if step == "0" => At::Unit,
        At::Unit if step == "length" => At::Number,
        _ => At::Nothing,
    }
}

fn at_value<'a>(at: At<'a>) -> &'a Value {
    match at {
        At::Value(v) => v,
        _ => &Value::Null,
    }
}

/// The tags of an ask, read at the log end before it: where its path
/// steps, and what it writes. The guard's lines carry them, and a split's
/// class is read from them (spec/SHELL.md 5.6, "A split and its class").
#[must_use]
pub fn tags(row: Option<&Value>, d: &Drawn) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut add = |t: &'static str| {
        if !out.contains(&t) {
            out.push(t);
        }
    };
    if row.is_none() {
        add("absent");
    }
    let mut at = row.map_or(At::Nothing, At::Value);
    for (i, step) in d.path.iter().enumerate() {
        match at {
            At::Value(Value::Array(_)) => add("array"),
            At::Value(Value::Bytes(_)) => {
                add("bytes");
                if BYTES_NAMES.contains(&step.as_str()) {
                    add("bytes-name");
                }
            }
            At::Value(Value::Text(_)) if i == 0 => add("text-root"),
            _ => {}
        }
        // Below a number or a text, as JavaScript reads them: a text's
        // character and a byte among them.
        let primitive =
            matches!(at, At::Value(Value::Int(_) | Value::Float(_) | Value::Text(_)) | At::Unit | At::Number);
        if primitive && PRIMITIVE_NAMES.contains(&step.as_str()) {
            add("proto");
        }
        if OBJECT_NAMES.contains(&step.as_str()) {
            add("inherited");
        }
        at = step_at(at, step);
    }
    if matches!(d.value, Some(Value::Undefined)) {
        add("undefined");
    }
    out
}
