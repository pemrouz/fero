// The items `mod.rs` names, in a file of their own so that `wire`'s own
// unit test, E3 in `src/value.rs`, takes them too, by `include!`. So they
// have no `use` line or inner attribute of their own: the file that
// includes them brings in `Value`, `put_value` and `DEPTH_MAX`, and the
// unit test, which builds with no `std`, also `Vec`, `String`, `ToString`,
// `vec!` and `format!` from `alloc`.

/// One case: its name, the two values, the changed one, and how many keys
/// all of a value's objects hold.
#[derive(Debug)]
pub struct Case {
    pub name: String,
    pub a: Vec<u8>,
    pub b: Vec<u8>,
    pub changed: Vec<u8>,
    pub keys: u32,
}

/// `v`'s bytes.
pub fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

fn int(i: u32) -> Value {
    Value::Int(i32::try_from(i).unwrap())
}

/// `v` with every object's keys in reverse order, at every level.
pub fn reversed(v: &Value) -> Value {
    match v {
        Value::Object(fields) => Value::Object(fields.iter().rev().map(|(k, v)| (k.clone(), reversed(v))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

/// F: an object of `n` keys `k0` to `k{n-1}`, each holding its number;
/// the bench's rows.
fn flat(n: u32) -> Case {
    let fields = |last: u32| -> Vec<(String, Value)> {
        (0..n).map(|i| (format!("k{i}"), int(if i + 1 == n { last } else { i }))).collect()
    };
    let a = Value::Object(fields(n - 1));
    let changed = reversed(&Value::Object(fields(n - 2)));
    Case { name: format!("F{n}"), a: enc(&a), b: enc(&reversed(&a)), changed: enc(&changed), keys: n }
}

/// One level of a row nested deep, the `level`th from the outside, over
/// `below`: four keys a level when `wide` is false (`n`, `s`, `t` and
/// `next`), else 64 (`k0` to `k62` and `next`).
fn level(level: u32, wide: bool, below: Value) -> Value {
    let mut fields: Vec<(String, Value)> = if wide {
        (0..63).map(|i| (format!("k{i}"), int(i))).collect()
    } else {
        vec![("n".into(), int(level)), ("s".into(), Value::Text("abcdefgh".into())), ("t".into(), Value::Bool(true))]
    };
    fields.push(("next".into(), below));
    Value::Object(fields)
}

/// A row nested `d` deep: `d` objects one inside another, `next` holding
/// the number `last` at the innermost level.
fn nested(d: u32, wide: bool, last: u32) -> Value {
    let mut v = int(last);
    for l in (1..=d).rev() {
        v = level(l, wide, v);
    }
    v
}

/// D: a row nested `d` deep with four keys a level; W: with 64.
fn deep(d: u32, wide: bool) -> Case {
    let a = nested(d, wide, d);
    let changed = reversed(&nested(d, wide, d - 1));
    let name = if wide { format!("W{d}") } else { format!("D{d}") };
    let keys = d * if wide { 64 } else { 4 };
    Case { name, a: enc(&a), b: enc(&reversed(&a)), changed: enc(&changed), keys }
}

/// Every case, in the frame's order: F17, F64, F300, F10000, D2, D8, D30,
/// D60 and W8.
pub fn cases() -> Vec<Case> {
    let mut out: Vec<Case> = [17, 64, 300, 10_000].into_iter().map(flat).collect();
    out.extend([2, 8, 30, 60].into_iter().map(|d| deep(d, false)));
    out.push(deep(8, true));
    out
}

/// How many values the value `v` holds, itself among them: each object,
/// array and scalar once, at any depth.
pub fn values(v: &Value) -> u64 {
    1 + match v {
        Value::Object(fields) => fields.iter().map(|(_, v)| values(v)).sum(),
        Value::Array(items) => items.iter().map(values).sum(),
        _ => 0,
    }
}

/// A fixed xorshift, so every run draws the same values.
#[derive(Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[usize::try_from(self.below(u64::try_from(from.len()).unwrap())).unwrap()]
    }

    /// A value up to `deep` objects and arrays deep. It draws no float:
    /// E1 puts floats in with a picker of its own ([`Floats`]), so the
    /// seeded tests that draw here keep their draws.
    pub fn value(&mut self, deep: u32) -> Value {
        let kinds = if deep == 0 { 7 } else { 10 };
        match self.below(kinds) {
            0 => Value::Null,
            1 => Value::Undefined,
            2 => Value::Bool(self.below(2) == 1),
            3 => Value::Int(*self.pick(&[0, 1, -1, 63, -64, 64, 300, i32::MIN, i32::MAX])),
            4 => Value::Text(self.pick(&["", "a", "fero", "caf\u{e9}", "\u{1f600}x"]).to_string()),
            5 => Value::Bytes(self.pick::<&[u8]>(&[&[], &[0], &[1, 2, 255]]).to_vec()),
            6 => Value::Int(i32::try_from(self.next() >> 33).unwrap() - (1 << 30)),
            7 | 8 => {
                let mut fields: Vec<(String, Value)> = Vec::new();
                for _ in 0..self.below(5) {
                    let key = self.pick(&["a", "b", "c", "0", "1", "length", "", "k\u{e9}"]).to_string();
                    if fields.iter().all(|(k, _)| *k != key) {
                        let v = self.value(deep - 1);
                        fields.push((key, v));
                    }
                }
                Value::Object(fields)
            }
            _ => Value::Array((0..self.below(4)).map(|_| self.value(deep - 1)).collect()),
        }
    }
}

/// The floats E1's leaves draw from, each by its bits, each in its one
/// legal form (SHAPES 4: a float that is a whole `i32` is an int): NaN,
/// -0, +Infinity, -Infinity, 1.5, -1.5, 0.1 and the smallest denormal.
/// Six of them end in the same four zero bytes, so a compare that reads a
/// float's low bytes alone takes NaN for Infinity.
pub const FLOATS: [u64; 8] = [
    0x7ff8_0000_0000_0000,
    0x8000_0000_0000_0000,
    0x7ff0_0000_0000_0000,
    0xfff0_0000_0000_0000,
    0x3ff8_0000_0000_0000,
    0xbff8_0000_0000_0000,
    0x3fb9_9999_9999_999a,
    0x0000_0000_0000_0001,
];

/// E1's picker of floats: a stream of its own, so the draws of the main
/// stream stay as they were with or without it. With none, no float is
/// drawn.
#[derive(Debug)]
pub struct Floats(pub Option<Rng>);

impl Floats {
    /// `v` with each scalar at any depth, one time in four, a float.
    fn put_in(&mut self, v: Value) -> Value {
        let Some(rng) = &mut self.0 else { return v };
        match v {
            Value::Object(fields) => Value::Object(fields.into_iter().map(|(k, v)| (k, self.put_in(v))).collect()),
            Value::Array(items) => Value::Array(items.into_iter().map(|v| self.put_in(v)).collect()),
            _ if rng.below(4) == 0 => Value::Float(*rng.pick(&FLOATS)),
            scalar => scalar,
        }
    }

    /// For a leaf that `changed` changes, which was `was`: half the time,
    /// when `was` is a float, another float; else `new`.
    fn other(&mut self, was: &Value, new: Value) -> (Value, bool) {
        let Some(rng) = &mut self.0 else { return (new, false) };
        if let Value::Float(x) = was {
            if rng.below(2) == 0 {
                let at = usize::try_from(rng.below(7)).unwrap();
                let others: Vec<u64> = FLOATS.iter().copied().filter(|y| y != x).collect();
                return (Value::Float(others[at % others.len()]), true);
            }
        }
        (self.put_in(new), false)
    }
}

/// The value with each object's fields in another order.
pub fn shuffled(v: &Value, rng: &mut Rng) -> Value {
    match v {
        Value::Object(fields) => {
            let mut fields: Vec<(String, Value)> = fields.iter().map(|(k, v)| (k.clone(), shuffled(v, rng))).collect();
            for i in (1..fields.len()).rev() {
                let j = usize::try_from(rng.below(u64::try_from(i + 1).unwrap())).unwrap();
                fields.swap(i, j);
            }
            Value::Object(fields)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| shuffled(v, rng)).collect()),
        other => other.clone(),
    }
}

/// The value with each object's fields sorted by key, so two values equal
/// as the `equals` guard compares them are equal as trees: the reference
/// `equals` is checked against.
pub fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(fields) => {
            let mut fields: Vec<(String, Value)> = fields.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
            fields.sort_by(|x, y| x.0.cmp(&y.0));
            Value::Object(fields)
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

/// The keys E1's objects draw from: short ones; ones that differ only past
/// a zero byte, which share their first 16 bytes as a number; and ones
/// longer than 16 bytes that share their first 16.
fn e_keys() -> Vec<String> {
    let mut keys: Vec<String> =
        ["a", "a\0", "a\0\0", "b", "n", "next", "", "k\u{e9}", "length"].iter().map(|k| k.to_string()).collect();
    for tail in ["", "A", "B", "\0", "AB", "BA"] {
        keys.push(format!("abcdefghijklmnop{tail}"));
    }
    keys.extend((0..30).map(|i| format!("k{i}")));
    keys.extend((0..10).map(|i| format!("abcdefghijklmnop{i}")));
    keys
}

/// A value whose spine nests `d` objects and arrays deep, inside `at`
/// others: each level an object of 1 to 40 keys (mostly few) or an array of
/// 1 to 4 items, one of its members the level below, the others values up
/// to 2 deep, so the whole stays within `DEPTH_MAX`. With floats on, its
/// scalars are now and then floats.
fn spine(rng: &mut Rng, floats: &mut Floats, keys: &[String], d: u32, at: u32) -> Value {
    if d == 0 {
        let leaf = rng.value(0);
        return floats.put_in(leaf);
    }
    let side = 2.min(DEPTH_MAX - at - 1);
    if rng.below(4) == 0 {
        let n = 1 + rng.below(4);
        let below = rng.below(n);
        return Value::Array(
            (0..n)
                .map(|i| {
                    if i == below {
                        spine(rng, floats, keys, d - 1, at + 1)
                    } else {
                        let v = rng.value(side);
                        floats.put_in(v)
                    }
                })
                .collect(),
        );
    }
    let n = if rng.below(4) == 0 { 1 + rng.below(40) } else { 1 + rng.below(6) };
    let mut fields: Vec<(String, Value)> = Vec::new();
    while u64::try_from(fields.len()).unwrap() < n {
        let key = rng.pick(keys).clone();
        if fields.iter().all(|(k, _)| *k != key) {
            fields.push((key, Value::Null));
        }
    }
    let below = usize::try_from(rng.below(n)).unwrap();
    for (i, f) in fields.iter_mut().enumerate() {
        f.1 = if i == below {
            spine(rng, floats, keys, d - 1, at + 1)
        } else {
            let v = rng.value(side);
            floats.put_in(v)
        };
    }
    Value::Object(fields)
}

/// `v` changed at one place, at any depth: a value, a key or an item.
/// True when the place was a float that became another float.
fn changed(v: &mut Value, rng: &mut Rng, floats: &mut Floats, keys: &[String]) -> bool {
    let here = rng.below(3) == 0;
    match v {
        Value::Object(fields) if !fields.is_empty() => {
            let at = usize::try_from(rng.below(u64::try_from(fields.len()).unwrap())).unwrap();
            if !here {
                return changed(&mut fields[at].1, rng, floats, keys);
            }
            if rng.below(2) == 0 {
                let new = rng.value(0);
                let (new, float) = floats.other(&fields[at].1, new);
                fields[at].1 = new;
                return float;
            }
            let key = rng.pick(keys).clone();
            if fields.iter().all(|(k, _)| *k != key) {
                fields[at].0 = key;
            }
            false
        }
        Value::Array(items) if !items.is_empty() => {
            let at = usize::try_from(rng.below(u64::try_from(items.len()).unwrap())).unwrap();
            if !here {
                return changed(&mut items[at], rng, floats, keys);
            }
            let len = items.len();
            if len > 1 && rng.below(2) == 0 {
                items.swap(at, (at + 1) % len);
                return false;
            }
            let new = rng.value(0);
            let (new, float) = floats.other(&items[at], new);
            items[at] = new;
            float
        }
        other => {
            let new = rng.value(0);
            let (new, float) = floats.other(other, new);
            *other = new;
            float
        }
    }
}

/// One of the seeded pairs: a deep value, the same with its keys in
/// another order at every level, half the time changed at one place, and
/// whether that change made a float another float.
#[derive(Debug)]
pub struct Pair {
    pub v: Value,
    pub w: Value,
    pub float_changed: bool,
}

/// E1's, E3's and E4's seeded pairs. With `floats`, their scalars are now
/// and then floats, drawn from a stream of their own, so the pairs' other
/// draws are the same with or without them (E1 asks for floats; E3 and E4
/// do not).
pub fn deep_pairs(n: u32, floats: bool) -> Vec<Pair> {
    let keys = e_keys();
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut floats = Floats(floats.then_some(Rng(0x1f83_d9ab_fb41_bd6b)));
    (0..n)
        .map(|_| {
            let d = u32::try_from(rng.below(u64::from(DEPTH_MAX) + 1)).unwrap();
            let v = spine(&mut rng, &mut floats, &keys, d, 0);
            let mut w = shuffled(&v, &mut rng);
            let float_changed = rng.below(2) == 0 && changed(&mut w, &mut rng, &mut floats, &keys);
            Pair { v, w, float_changed }
        })
        .collect()
}
