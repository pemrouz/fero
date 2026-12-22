//! A value (SHAPES 4): every tag written and read back, each refusal by
//! name, the walk one level at a time, `equals` (E1 to E4 since it was made
//! fast, spec/SURFACE.md 5.11), and seeded random values read strictly, in
//! their one legal form.

use wire::num::put_varint;
use wire::value::{by_value, depth, equals, equals_in, part, put_value, Part, Value, DEPTH_MAX, NAN};
use wire::{Keys, Reader, Refused};

mod equals_common;

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

/// `n` arrays one inside another, each holding one item, around null.
fn nested(n: u32) -> Value {
    (0..n).fold(Value::Null, |inner, _| Value::Array(vec![inner]))
}

/// Every tag, as one value of each kind and some mixed.
fn samples() -> Vec<Value> {
    vec![
        Value::Null,
        Value::Undefined,
        Value::Bool(false),
        Value::Bool(true),
        Value::Int(0),
        Value::Int(-1),
        Value::Int(i32::MIN),
        Value::Int(i32::MAX),
        text(""),
        text("caf\u{e9} \u{1f600}"),
        text("\u{feff}"),
        Value::Bytes(vec![]),
        Value::Bytes((0..=255).collect()),
        Value::Array(vec![]),
        Value::Array(vec![Value::Int(1), text("a"), Value::Undefined, Value::Array(vec![])]),
        obj(&[]),
        obj(&[("b", Value::Int(1)), ("a", Value::Undefined), ("", Value::Null)]),
        obj(&[("x", obj(&[("y", Value::Array(vec![Value::Bytes(vec![7])]))]))]),
        nested(DEPTH_MAX),
    ]
}

#[test]
fn every_tag_round_trips_and_a_read_takes_its_bytes() {
    for v in samples() {
        let mut bytes = enc(&v);
        bytes.push(0xee); // a byte past the value, left unread
        let mut r = Reader::new(&bytes);
        assert_eq!(r.value(&mut Keys::new()), Ok(&bytes[..bytes.len() - 1]), "{v:?}");
        assert_eq!(r.rest(), [0xee]);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.value_tree(), Ok(v.clone()));
        assert_eq!(r.rest(), [0xee]);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.skip_value(), Ok(&bytes[..bytes.len() - 1]));
        assert_eq!(depth(&bytes[..bytes.len() - 1]), depth(&enc(&v)));
    }
}

#[test]
fn each_illegal_value_is_refused_by_name_and_moves_nothing() {
    let cases: &[(&[u8], Refused, Option<Refused>)] = &[
        // The third column is what a read by structure says, when it
        // differs: it does not check UTF-8 or keys that repeat.
        (&[], Refused::PastEnd, None),
        (&[0x00], Refused::BadTag, None),
        // A tag past the base set: its body's length fits, so it must be
        // understood; it does not fit, and it is bytes that end too soon.
        (&[0x0b, 0x00], Refused::MustUnderstand, None),
        (&[0x0c, 0x02, 0xaa, 0xbb], Refused::MustUnderstand, None),
        (&[0x0d, 0x00], Refused::MustUnderstand, None),
        (&[0xff, 0x00], Refused::MustUnderstand, None),
        (&[0xff], Refused::PastEnd, None),
        (&[0x0b, 0x02, 0xaa], Refused::PastEnd, None),
        (&[0x0b, 0x80, 0x00], Refused::LongVarint, None),
        (&[0x09, 0x02, 0x05, 0x02, 0x0d, 0x00], Refused::MustUnderstand, None),
        (&[0x08, 0x01, 0x01, 0x61, 0x0b, 0x01, 0x00], Refused::MustUnderstand, None),
        // The first fault met is the one named.
        (&[0x09, 0x02, 0x0b, 0x00, 0x00], Refused::MustUnderstand, None),
        (&[0x09, 0x02, 0x00, 0x0b, 0x00], Refused::BadTag, None),
        (&[0x06, 0, 0, 0, 0, 0, 0, 0xf8, 0xff], Refused::OtherNan, None),
        (&[0x06, 1, 0, 0, 0, 0, 0, 0xf0, 0x7f], Refused::OtherNan, None),
        (&[0x06, 0, 0, 0, 0, 0, 0, 0xf0, 0x3f], Refused::IntAsFloat, None),
        (&[0x06, 0, 0, 0, 0, 0, 0, 0xf8], Refused::PastEnd, None),
        (&[0x05], Refused::PastEnd, None),
        (&[0x05, 0x80, 0x80, 0x80, 0x80, 0x10], Refused::IntTooBig, None),
        (&[0x05, 0x81, 0x00], Refused::LongVarint, None),
        (&[0x07, 0x02, 0x61], Refused::PastEnd, None),
        (&[0x07, 0x01, 0xff], Refused::NotUtf8, Some(Refused::PastEnd)),
        (&[0x08, 0x01, 0x01, 0xff, 0x01], Refused::NotUtf8, Some(Refused::PastEnd)),
        (&[0x08, 0x02, 0x01, 0x61, 0x01, 0x01, 0x61, 0x02], Refused::DuplicateKey, Some(Refused::PastEnd)),
        (&[0x08, 0x01, 0x01, 0x61], Refused::PastEnd, None),
        (&[0x09, 0x02, 0x01], Refused::PastEnd, None),
        (&[0x09, 0x01, 0x06, 0, 0, 0, 0, 0, 0, 0, 0], Refused::IntAsFloat, None),
        (&[0x0a, 0x03, 0x01, 0x02], Refused::PastEnd, None),
    ];
    for (bytes, strict, structure) in cases {
        let mut r = Reader::new(bytes);
        assert_eq!(r.value(&mut Keys::new()), Err(*strict), "{bytes:02x?}");
        assert_eq!(r.rest(), *bytes, "a refused read moved the reader");
        assert_eq!(Reader::new(bytes).value_tree(), Err(*strict));
        let mut r = Reader::new(bytes);
        match structure {
            // The structure is whole but for what only the strict read
            // checks; a byte past the end is what this case lacks, so a
            // read by structure that takes it is checked apart below.
            Some(_) => {}
            None => {
                assert_eq!(r.skip_value(), Err(*strict), "{bytes:02x?}");
                assert_eq!(r.rest(), *bytes);
            }
        }
    }
    // What only the strict read refuses, a read by structure takes.
    assert_eq!(Reader::new(&[0x07, 0x01, 0xff]).skip_value(), Ok(&[0x07, 0x01, 0xff][..]));
    let dup = [0x08, 0x02, 0x01, 0x61, 0x01, 0x01, 0x61, 0x02];
    assert_eq!(Reader::new(&dup).skip_value(), Ok(&dup[..]));
}

#[test]
fn a_key_twice_is_refused_wherever_it_sits() {
    let keys: Vec<String> = (0..40).map(|i| format!("k{i}")).collect();
    let fields = |names: &[&str]| Value::Object(names.iter().map(|k| (k.to_string(), Value::Null)).collect());
    let all: Vec<&str> = keys.iter().map(String::as_str).collect();
    // 40 keys, all different: past the few compared in pairs, sorted.
    assert!(Reader::new(&enc(&fields(&all))).value(&mut Keys::new()).is_ok());
    // The same key twice among the first few, across the edge, and past it.
    for (a, b) in [(0, 1), (3, 15), (15, 16), (2, 30), (20, 39)] {
        let mut names = all.clone();
        names[b] = names[a];
        assert_eq!(
            Reader::new(&enc(&fields(&names))).value(&mut Keys::new()),
            Err(Refused::DuplicateKey),
            "keys {a} and {b}"
        );
    }
    // Two objects may hold the same key, one inside the other.
    let inner = obj(&[("a", obj(&[("a", Value::Null)]))]);
    assert!(Reader::new(&enc(&inner)).value(&mut Keys::new()).is_ok());
}

#[test]
fn past_sixteen_keys_a_key_is_told_by_all_its_bytes() {
    // Past 16 keys the read sorts them by their first 16 bytes, then by all
    // of them: keys that share those bytes, or that differ only by a zero
    // byte at the end, are still told apart, and a long key twice is found.
    let long = "a key that runs well past sixteen bytes";
    let mut names: Vec<String> = (0..20).map(|i| format!("{long} {i}")).collect();
    names.push("short".into());
    names.push("short\0".into());
    names.push("short\0\0".into());
    names.push(String::new());
    names.push("\0".into());
    let fields = |names: &[String]| Value::Object(names.iter().map(|k| (k.clone(), Value::Null)).collect());
    let mut keys = Keys::new();
    assert!(Reader::new(&enc(&fields(&names))).value(&mut keys).is_ok());
    for (a, b) in [(0, 19), (5, 6), (20, 21), (23, 24)] {
        let mut twice = names.clone();
        twice[b] = twice[a].clone();
        assert_eq!(Reader::new(&enc(&fields(&twice))).value(&mut keys), Err(Refused::DuplicateKey), "keys {a} and {b}");
    }
}

#[test]
fn past_sixteen_keys_a_key_twice_is_found_whatever_its_two_values() {
    // Past 16 keys the read keeps where each key sits and reads it back
    // from there. Each key twice here holds two values of different tags,
    // so a key read back from the wrong place, with a byte of its value,
    // is told apart from its twin, and the read would pass the object.
    let values = [Value::Null, Value::Int(7), text("seven"), Value::Bool(true), Value::Bytes(vec![7]), obj(&[])];
    let mut keys = Keys::new();
    for n in [17u32, 18, 40, 300] {
        let last = usize::try_from(n - 1).unwrap();
        let names: Vec<String> = (0..n).map(|i| format!("k{i}")).collect();
        for (a, b) in [(0, 16), (3, 18.min(last)), (15, last), (16, last), (last - 1, last), (0, last)] {
            if a == b {
                continue;
            }
            for (i, va) in values.iter().enumerate() {
                let vb = &values[(i + 1) % values.len()];
                let mut fields: Vec<(String, Value)> = names.iter().map(|k| (k.clone(), Value::Null)).collect();
                fields[a].1 = va.clone();
                fields[b] = (names[a].clone(), vb.clone());
                let bytes = enc(&Value::Object(fields));
                let got = Reader::new(&bytes).value(&mut keys);
                assert_eq!(got, Err(Refused::DuplicateKey), "{n} keys: {a} and {b}, {va:?} and {vb:?}");
            }
        }
    }
}

/// Whether some object in `v`, at any depth, names a key twice.
fn names_a_key_twice(v: &Value) -> bool {
    match v {
        Value::Object(fields) => {
            let mut names: Vec<&String> = fields.iter().map(|(k, _)| k).collect();
            names.sort();
            names.windows(2).any(|w| w[0] == w[1]) || fields.iter().any(|(_, v)| names_a_key_twice(v))
        }
        Value::Array(items) => items.iter().any(names_a_key_twice),
        _ => false,
    }
}

/// An object of 17 to 60 keys from `pool`, each named once, but for one key
/// named twice in half of them; each value drawn, and `inner` in one of
/// them when given.
fn wide_object(rng: &mut Rng, pool: &[String], inner: Option<Value>) -> Value {
    let mut names = pool.to_vec();
    for i in (1..names.len()).rev() {
        let j = usize::try_from(rng.below(u64::try_from(i + 1).unwrap())).unwrap();
        names.swap(i, j);
    }
    let n = usize::try_from(17 + rng.below(44)).unwrap();
    names.truncate(n);
    if rng.below(2) == 0 {
        let (a, b) = (usize::try_from(rng.below(44)).unwrap() % n, usize::try_from(rng.below(60)).unwrap() % n);
        names[b] = names[a].clone();
    }
    let mut fields: Vec<(String, Value)> = names.into_iter().map(|k| (k, rng.value(2))).collect();
    if let Some(inner) = inner {
        let at = usize::try_from(rng.below(u64::try_from(n).unwrap())).unwrap();
        fields[at].1 = inner;
    }
    Value::Object(fields)
}

#[test]
fn a_strict_read_of_wide_objects_agrees_with_a_sorted_list_of_their_keys() {
    // Seeded objects of 17 to 60 keys, drawn from a pool small enough that
    // a key is often named twice: short keys, keys that share 16 bytes or
    // more, keys that end in zero bytes. Values of every tag, and now and
    // then a wide object inside a wide one. The strict read refuses exactly
    // those in which a plain sorted list of each object's keys finds a key
    // twice, with one room kept warm across all of them.
    let long = "a key that runs well past sixteen bytes";
    let mut pool: Vec<String> = (0..40).map(|i| format!("k{i}")).collect();
    pool.extend((0..20).map(|i| format!("{long} {i}")));
    pool.extend(["", "\0", "short", "short\0", "short\0\0"].map(String::from));
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut twice, mut once) = (0u32, 0u32);
    let mut keys = Keys::new();
    for _ in 0..4_000 {
        let inner = (rng.below(3) == 0).then(|| wide_object(&mut rng, &pool, None));
        let v = wide_object(&mut rng, &pool, inner);
        let bytes = enc(&v);
        let got = Reader::new(&bytes).value(&mut keys);
        if names_a_key_twice(&v) {
            assert_eq!(got, Err(Refused::DuplicateKey), "{v:?}");
            twice += 1;
        } else {
            assert!(got.is_ok(), "{got:?} for {v:?}");
            once += 1;
        }
    }
    // Both ways were taken often enough for the check to mean something.
    assert!(twice > 400 && once > 400, "{twice} with a key twice, {once} without");
}

#[test]
fn depth_counts_objects_and_arrays_one_inside_another() {
    let cases = [
        (Value::Null, 0),
        (text("deep"), 0),
        (obj(&[]), 1),
        (Value::Array(vec![Value::Int(1)]), 1),
        (obj(&[("a", Value::Array(vec![]))]), 2),
        (obj(&[("a", Value::Int(1)), ("b", obj(&[("c", obj(&[]))])), ("d", Value::Null)]), 3),
        (nested(DEPTH_MAX), DEPTH_MAX),
    ];
    for (v, want) in cases {
        assert_eq!(depth(&enc(&v)), Ok(want), "{v:?}");
    }
    let too_deep = enc(&nested(DEPTH_MAX + 1));
    assert_eq!(depth(&too_deep), Err(Refused::TooDeep));
    assert_eq!(Reader::new(&too_deep).value(&mut Keys::new()), Err(Refused::TooDeep));
    // 60 objects deep, the last one empty, is as deep as may be.
    let objects = (0..DEPTH_MAX - 1).fold(obj(&[]), |inner, _| obj(&[("o", inner)]));
    assert_eq!(depth(&enc(&objects)), Ok(DEPTH_MAX));
    assert_eq!(depth(&enc(&obj(&[("o", objects)]))), Err(Refused::TooDeep));
    // A depth is of one value: bytes after it are refused by name.
    assert_eq!(depth(&[0x01, 0x01]), Err(Refused::Trailing));
}

#[test]
fn an_int_holds_i32_and_no_more() {
    for n in [i32::MIN, -1, 0, 1, i32::MAX] {
        assert_eq!(Reader::new(&enc(&Value::Int(n))).value_tree(), Ok(Value::Int(n)));
    }
    // Through zigzag, i32::MAX is 2^32 - 2 and i32::MIN 2^32 - 1; one past
    // either is 2^32 or 2^32 + 1.
    for z in [1u64 << 32, (1 << 32) + 1, u64::MAX] {
        let mut bytes = vec![0x05];
        put_varint(&mut bytes, z);
        assert_eq!(Reader::new(&bytes).value(&mut Keys::new()), Err(Refused::IntTooBig), "{z}");
        assert!(matches!(part(&bytes), Err(Refused::IntTooBig)));
    }
}

#[test]
fn a_walk_reads_one_level_at_a_time() {
    let v = obj(&[("a", Value::Int(1)), ("b", Value::Array(vec![text("x"), Value::Bytes(vec![9])]))]);
    let bytes = enc(&v);
    let Ok(Part::Object(fields)) = part(&bytes) else { panic!("not an object") };
    assert_eq!(fields.left(), 2);
    let got: Vec<(&str, Vec<u8>)> = fields.map(|f| f.map(|(k, v)| (k, v.to_vec())).unwrap()).collect();
    assert_eq!(got, [("a", enc(&Value::Int(1))), ("b", enc(&Value::Array(vec![text("x"), Value::Bytes(vec![9])])))]);
    assert_eq!(fields.find(b"b"), Ok(Some(&got[1].1[..])));
    assert_eq!(fields.find(b"c"), Ok(None));
    let Ok(Part::Array(items)) = part(&got[1].1) else { panic!("not an array") };
    let items: Vec<&[u8]> = items.map(Result::unwrap).collect();
    assert!(matches!(part(items[0]), Ok(Part::Text("x"))));
    assert!(matches!(part(items[1]), Ok(Part::Bytes([9]))));
    assert!(matches!(part(&[0x01]), Ok(Part::Null)));
    assert!(matches!(part(&[0x02]), Ok(Part::Undefined)));
    assert!(matches!(part(&[0x04]), Ok(Part::Bool(true))));
    assert!(matches!(part(&enc(&Value::Int(-7))), Ok(Part::Int(-7))));
    assert!(matches!(part(&[0x06]), Err(Refused::PastEnd)));
    assert!(matches!(part(&[0x06, 0, 0, 0, 0, 0, 0, 0, 0x80]), Ok(Part::Float(0x8000_0000_0000_0000))));
    assert!(matches!(part(&[0x06, 0, 0, 0, 0, 0, 0, 0, 0]), Err(Refused::IntAsFloat)));
    assert!(matches!(part(&[0x06, 0, 0, 0, 0, 0, 0, 0xf8, 0xff]), Err(Refused::OtherNan)));
    assert!(matches!(part(&[0x00]), Err(Refused::BadTag)));
    assert!(matches!(part(&[0x0b, 0x00]), Err(Refused::MustUnderstand)));
    assert!(matches!(part(&[0xff, 0x01, 0xaa]), Err(Refused::MustUnderstand)));
    assert!(matches!(part(&[0x0b]), Err(Refused::PastEnd)));
    // A walk over bytes cut short gives the refusal once, then ends.
    let cut = &bytes[..bytes.len() - 2];
    let Ok(Part::Object(fields)) = part(cut) else { panic!("not an object") };
    let got: Vec<_> = fields.collect();
    assert_eq!(got.len(), 2);
    assert!(got[0].is_ok());
    assert_eq!(got[1], Err(Refused::PastEnd));
}

#[test]
fn equals_compares_deeply_with_keys_in_any_order() {
    let ab = obj(&[("a", Value::Int(1)), ("b", obj(&[("x", Value::Null), ("y", text("t"))]))]);
    let ba = obj(&[("b", obj(&[("y", text("t")), ("x", Value::Null)])), ("a", Value::Int(1))]);
    assert!(equals(&enc(&ab), &enc(&ba)));
    assert!(equals(&enc(&ba), &enc(&ab)));
    let unequal = [
        // Another value, inside, out of step.
        obj(&[("b", obj(&[("y", text("u")), ("x", Value::Null)])), ("a", Value::Int(1))]),
        // A field that holds undefined is a field.
        obj(&[("a", Value::Int(1)), ("b", obj(&[("x", Value::Null), ("y", text("t")), ("z", Value::Undefined)]))]),
        // Another key of the same length.
        obj(&[("a", Value::Int(1)), ("c", obj(&[("x", Value::Null), ("y", text("t"))]))]),
        obj(&[("a", Value::Int(2)), ("b", obj(&[("x", Value::Null), ("y", text("t"))]))]),
    ];
    for other in &unequal {
        assert!(!equals(&enc(&ab), &enc(other)), "{other:?}");
        assert!(!equals(&enc(other), &enc(&ab)), "{other:?}");
    }
    // An array keeps its order; a text and bytes of the same bytes differ.
    let one_two = Value::Array(vec![Value::Int(1), Value::Int(2)]);
    let two_one = Value::Array(vec![Value::Int(2), Value::Int(1)]);
    assert!(!equals(&enc(&one_two), &enc(&two_one)));
    assert!(equals(&enc(&one_two), &enc(&one_two)));
    assert!(!equals(&enc(&text("ab")), &enc(&Value::Bytes(b"ab".to_vec()))));
    assert!(!equals(&enc(&Value::Null), &enc(&Value::Undefined)));
    // Bytes that do not parse equal only the same bytes.
    assert!(equals(&[0x00], &[0x00]));
    assert!(!equals(&[0x08, 0x01, 0x01, 0x61, 0x00], &[0x08, 0x01, 0x01, 0x62, 0x00]));
}

#[test]
fn by_value_is_what_object_is_compares_by_value() {
    let by = [
        Value::Null,
        Value::Undefined,
        Value::Bool(false),
        Value::Bool(true),
        Value::Int(3),
        Value::Float(NAN),
        text("t"),
    ];
    for v in by {
        assert!(by_value(&enc(&v)), "{v:?}");
    }
    let not = [obj(&[]), Value::Array(vec![]), Value::Bytes(vec![])];
    for v in not {
        assert!(!by_value(&enc(&v)), "{v:?}");
    }
    assert!(!by_value(&[]));
    assert!(!by_value(&[0x00]));
}

/// The float's one legal form makes a compare of bytes `Object.is`: each
/// float the strict read takes is compared with each other one, by its
/// bytes and as JavaScript compares two numbers, and the two agree. A NaN
/// in other bits never reads, so two NaNs that read have the same bytes;
/// -0 is a float and 0 an int, so they never do.
#[test]
fn floats_read_strictly_are_the_same_by_bytes_exactly_as_by_object_is() {
    let bits: [u64; 16] = [
        NAN,
        0x7ff8_0000_0000_0001,
        0xfff8_0000_0000_0000,
        0x7ff0_0000_0000_0001,
        0x8000_0000_0000_0000,
        0,
        0x3ff0_0000_0000_0000,
        0x3ff8_0000_0000_0000,
        0x7ff0_0000_0000_0000,
        0xfff0_0000_0000_0000,
        0x7fef_ffff_ffff_ffff,
        1,
        0x41e0_0000_0000_0000,
        0xc1e0_0000_0000_0000,
        0x41df_ffff_ffc0_0000,
        0xc1e0_0000_0020_0000,
    ];
    let as_js = |b: u64| {
        let x = f64::from_bits(b);
        // JavaScript's encoder: a whole number of i32 but -0 is an int.
        let int = x.fract() == 0.0 && (-2_147_483_648.0..=2_147_483_647.0).contains(&x) && b != 0x8000_0000_0000_0000;
        (x, int)
    };
    let mut taken = Vec::new();
    for b in bits {
        let v = enc(&Value::Float(b));
        let read = Reader::new(&v).value(&mut Keys::new()).map(<[u8]>::to_vec);
        let (x, int) = as_js(b);
        let want = if x.is_nan() && b != NAN {
            Err(Refused::OtherNan)
        } else if int {
            Err(Refused::IntAsFloat)
        } else {
            Ok(v.clone())
        };
        assert_eq!(read, want, "{b:016x}");
        if let Ok(v) = read {
            taken.push((x, v));
        }
    }
    // Each int that a float's form refused, as its one legal form.
    for n in [0, 1, i32::MAX, i32::MIN] {
        taken.push((f64::from(n), enc(&Value::Int(n))));
    }
    for (x, a) in &taken {
        for (y, b) in &taken {
            let object_is = (x.is_nan() && y.is_nan()) || (x == y && x.is_sign_negative() == y.is_sign_negative());
            assert_eq!(a == b, object_is, "{a:02x?} {b:02x?}");
            assert_eq!(equals(a, b), a == b, "{a:02x?} {b:02x?}");
        }
    }
}

/// A fixed xorshift, so every run draws the same values.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[usize::try_from(self.below(u64::try_from(from.len()).unwrap())).unwrap()]
    }

    /// A value up to `deep` objects and arrays deep.
    fn value(&mut self, deep: u32) -> Value {
        let kinds = if deep == 0 { 7 } else { 10 };
        match self.below(kinds) {
            0 => Value::Null,
            1 => Value::Undefined,
            2 => Value::Bool(self.below(2) == 1),
            3 => Value::Int(*self.pick(&[0, 1, -1, 63, -64, 64, 300, i32::MIN, i32::MAX])),
            4 => text(self.pick(&["", "a", "fero", "caf\u{e9}", "\u{1f600}x"])),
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

/// The value with each object's fields in another order.
fn shuffled(v: &Value, rng: &mut Rng) -> Value {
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

#[test]
fn random_values_round_trip_and_mutated_bytes_are_read_strictly() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut accepted, mut refused) = (0u32, 0u32);
    for _ in 0..20_000 {
        let v = rng.value(4);
        let bytes = enc(&v);
        assert_eq!(Reader::new(&bytes).value_tree(), Ok(v.clone()));
        // The same value with its keys in another order is equal, and is
        // another form only when the order moved.
        let other = enc(&shuffled(&v, &mut rng));
        assert!(equals(&bytes, &other), "{v:?}");
        // A byte changed, cut or added: refused by name, or read in its one
        // legal form, taking exactly the bytes the writer gives for it.
        let mut bad = bytes.clone();
        let at = usize::try_from(rng.below(u64::try_from(bad.len()).unwrap())).unwrap();
        match rng.below(3) {
            0 => bad[at] = u8::try_from(rng.below(256)).unwrap(),
            1 => bad.truncate(at),
            _ => bad.insert(at, *rng.pick(&[0x00, 0x01, 0x05, 0x07, 0x08, 0x09, 0x0a, 0x80, 0xff])),
        }
        let mut r = Reader::new(&bad);
        match r.value_tree() {
            Ok(tree) => {
                let took = bad.len() - r.rest().len();
                assert_eq!(enc(&tree), bad[..took], "took {:02x?} as {tree:?}", &bad[..took]);
                assert_eq!(Reader::new(&bad).skip_value(), Ok(&bad[..took]));
                assert_eq!(equals(&bad[..took], &bytes), tree == v || equals(&enc(&tree), &bytes));
                accepted += 1;
            }
            Err(_) => {
                assert_eq!(r.rest(), &bad[..], "a refused read moved the reader");
                refused += 1;
            }
        }
    }
    // Both ways were taken often enough for the check to mean something.
    assert!(accepted > 2_000 && refused > 2_000, "{accepted} accepted, {refused} refused");
}

/// The value with each object's fields sorted by key, so two values equal
/// as the `equals` guard compares them are equal as trees: the reference
/// `equals` is checked against.
fn sorted(v: &Value) -> Value {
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

/// An object of `n` keys `k0`, `k1`, ..., each holding its number.
fn wide(n: u32) -> Vec<(String, Value)> {
    (0..n).map(|i| (format!("k{i}"), Value::Int(i32::try_from(i).unwrap()))).collect()
}

#[test]
fn equals_past_sixteen_keys_looks_them_up_sorted() {
    // Each side of the switch from one by one to sorted, and well past it.
    for n in [15, 16, 17, 40, 300] {
        let fields = wide(n);
        let back: Vec<_> = fields.iter().rev().cloned().collect();
        let (a, b) = (enc(&Value::Object(fields.clone())), enc(&Value::Object(back.clone())));
        assert!(equals(&a, &b) && equals(&b, &a), "{n}");
        // In step for half the keys, then out of step.
        let mut half = fields.clone();
        half[usize::try_from(n / 2).unwrap()..].reverse();
        assert!(equals(&a, &enc(&Value::Object(half))), "{n}");
        // Another value, another key of the same length, a key twice.
        let mut other = back.clone();
        other[1].1 = Value::Int(-1);
        assert!(!equals(&a, &enc(&Value::Object(other))), "{n}");
        let mut renamed = back.clone();
        renamed[1].0 = renamed[1].0.replace('k', "j");
        assert!(!equals(&a, &enc(&Value::Object(renamed.clone()))), "{n}");
        assert!(!equals(&enc(&Value::Object(renamed)), &a), "{n}");
        // Every value the same, one key renamed: only the key tells them
        // apart, so a lookup must check the key it lands on.
        let ones: Vec<_> = fields.iter().map(|(k, _)| (k.clone(), Value::Int(1))).collect();
        let mut moved: Vec<_> = ones.iter().rev().cloned().collect();
        moved[1].0 = moved[1].0.replace('k', "j");
        assert!(!equals(&enc(&Value::Object(ones.clone())), &enc(&Value::Object(moved.clone()))), "{n}");
        assert!(!equals(&enc(&Value::Object(moved)), &enc(&Value::Object(ones))), "{n}");
        // Nested inside another wide object, shuffled at both levels.
        let outer = |inner: Vec<(String, Value)>| {
            let mut f = wide(n);
            f[3].1 = Value::Object(inner);
            f
        };
        let x = enc(&Value::Object(outer(fields.clone())));
        let mut y = outer(back.clone());
        y.reverse();
        assert!(equals(&x, &enc(&Value::Object(y.clone()))), "{n}");
        let mut z =
            outer(back.iter().cloned().map(|(k, v)| (k, if v == Value::Int(0) { Value::Null } else { v })).collect());
        z.reverse();
        assert!(!equals(&x, &enc(&Value::Object(z))), "{n}");
    }
}

#[test]
fn equals_agrees_with_a_reference_on_wide_shuffled_values() {
    let mut rng = Rng(0x3c6e_f372_fe94_f82b);
    let (mut equal, mut unequal) = (0u32, 0u32);
    for _ in 0..2_000 {
        let n = u32::try_from(rng.below(48)).unwrap();
        let mut fields = wide(n);
        for f in &mut fields {
            if rng.below(4) == 0 {
                f.1 = rng.value(2);
            }
        }
        let v = Value::Object(fields);
        let mut w = shuffled(&v, &mut rng);
        if rng.below(2) == 0 {
            // One change somewhere at the top: a value or a key.
            if let Value::Object(f) = &mut w {
                if !f.is_empty() {
                    let at = usize::try_from(rng.below(u64::try_from(f.len()).unwrap())).unwrap();
                    if rng.below(2) == 0 {
                        f[at].1 = rng.value(1);
                    } else {
                        f[at].0.push('x');
                    }
                }
            }
        }
        let (a, b) = (enc(&v), enc(&w));
        let want = sorted(&v) == sorted(&w);
        assert_eq!(equals(&a, &b), want, "{v:?} {w:?}");
        assert_eq!(equals(&b, &a), want, "{v:?} {w:?}");
        if want {
            equal += 1;
        } else {
            unequal += 1;
        }
    }
    assert!(equal > 800 && unequal > 500, "{equal} equal, {unequal} unequal");
}

/// The review of steps A2 and A3 timed `equals` at 3.08 s for one row of
/// 30,000 keys in reversed order, where the strict read of it took 2.6 ms:
/// each key out of step was looked up one by one. A relative pin: rounds
/// of each, in turn, the best of each taken; a bar that bites on any
/// machine, with room for a busy one. Since step B3 it runs at each width
/// from 17 keys, the first that `equals` looks up sorted, to 10,000, with
/// enough calls in each timed block that the clock's step does not count.
/// The bench `perf/kernel-vs-best` reads the same widths round by round,
/// the strict read with a warm room.
#[test]
fn equals_costs_about_what_a_strict_read_does_on_a_wide_row() {
    use core::time::Duration;
    use std::time::Instant;
    for n in [17, 64, 300, 10_000] {
        let fields = wide(n);
        let back: Vec<_> = fields.iter().rev().cloned().collect();
        let (a, b) = (enc(&Value::Object(fields)), enc(&Value::Object(back)));
        let calls = (20_000 / n).max(1);
        let (mut compare, mut read) = (Duration::MAX, Duration::MAX);
        for _ in 0..5 {
            let at = Instant::now();
            for _ in 0..calls {
                assert!(equals(&a, &b));
            }
            compare = compare.min(at.elapsed());
            let at = Instant::now();
            for _ in 0..calls {
                assert!(Reader::new(&b).value(&mut Keys::new()).is_ok());
            }
            read = read.min(at.elapsed());
        }
        // Measured: 4 to 12 times sorted at 10,000 keys, in a release and a
        // debug build; about 500 times looked up one by one. At step B3, 2
        // to 6 times from 17 keys to 10,000 in the bench's release build.
        assert!(compare < read * 50, "{n} keys: equals {compare:?}, the strict read {read:?}");
    }
}

// `equals` made fast (spec/SURFACE.md 5.11, the speed work's frame, item 7):
// E1 to E4, written before its code.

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
/// to 2 deep, so the whole stays within `DEPTH_MAX`.
fn spine(rng: &mut Rng, keys: &[String], d: u32, at: u32) -> Value {
    if d == 0 {
        return rng.value(0);
    }
    let side = 2.min(DEPTH_MAX - at - 1);
    if rng.below(4) == 0 {
        let n = 1 + rng.below(4);
        let below = rng.below(n);
        return Value::Array(
            (0..n).map(|i| if i == below { spine(rng, keys, d - 1, at + 1) } else { rng.value(side) }).collect(),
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
        f.1 = if i == below { spine(rng, keys, d - 1, at + 1) } else { rng.value(side) };
    }
    Value::Object(fields)
}

/// `v` changed at one place, at any depth: a value, a key or an item.
fn changed(v: &mut Value, rng: &mut Rng, keys: &[String]) {
    let here = rng.below(3) == 0;
    match v {
        Value::Object(fields) if !fields.is_empty() => {
            let at = usize::try_from(rng.below(u64::try_from(fields.len()).unwrap())).unwrap();
            if !here {
                return changed(&mut fields[at].1, rng, keys);
            }
            if rng.below(2) == 0 {
                fields[at].1 = rng.value(0);
            } else {
                let key = rng.pick(keys).clone();
                if fields.iter().all(|(k, _)| *k != key) {
                    fields[at].0 = key;
                }
            }
        }
        Value::Array(items) if !items.is_empty() => {
            let at = usize::try_from(rng.below(u64::try_from(items.len()).unwrap())).unwrap();
            if !here {
                return changed(&mut items[at], rng, keys);
            }
            let len = items.len();
            if len > 1 && rng.below(2) == 0 {
                items.swap(at, (at + 1) % len);
            } else {
                items[at] = rng.value(0);
            }
        }
        other => *other = rng.value(0),
    }
}

/// E1's and E3's seeded pairs: a deep value, the same with its keys in
/// another order at every level, and half the time changed at one place.
fn deep_pairs(n: u32) -> Vec<(Value, Value)> {
    let keys = e_keys();
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    (0..n)
        .map(|_| {
            let d = u32::try_from(rng.below(u64::from(DEPTH_MAX) + 1)).unwrap();
            let v = spine(&mut rng, &keys, d, 0);
            let mut w = shuffled(&v, &mut rng);
            if rng.below(2) == 0 {
                changed(&mut w, &mut rng, &keys);
            }
            (v, w)
        })
        .collect()
}

/// E1: on seeded deep values, `equals` and `equals_in` with one room kept
/// across every pair agree with each other and with the reference, both
/// ways round. Each of these turns it red: a lookup that compares only a
/// key's first 16 bytes (`a` and `a` with a zero byte after it, or two
/// long keys that share their first 16); an array's items compared in
/// another order; a member's mark that a key found it, left from one
/// compare and read by the next.
#[test]
fn e1_equals_agrees_with_the_reference_on_deep_values() {
    let mut room = Keys::new();
    let (mut equal, mut unequal, mut deep, mut same_length) = (0u32, 0u32, 0u32, 0u32);
    for (v, w) in deep_pairs(1_500) {
        let (a, b) = (enc(&v), enc(&w));
        assert_eq!(Reader::new(&a).value_tree(), Ok(v.clone()), "a legal value");
        assert_eq!(Reader::new(&b).value_tree(), Ok(w.clone()), "a legal value");
        let want = sorted(&v) == sorted(&w);
        for (x, y) in [(&a, &b), (&b, &a)] {
            assert_eq!(equals(x, y), want, "{v:?}\n{w:?}");
            assert_eq!(equals_in(x, y, &mut room), want, "{v:?}\n{w:?}");
        }
        if want {
            equal += 1;
        } else {
            unequal += 1;
            same_length += u32::from(a.len() == b.len());
        }
        deep += u32::from(depth(&a).unwrap() > 40);
    }
    assert!(equal > 600 && unequal > 400 && deep > 200 && same_length > 100, "{equal} {unequal} {deep} {same_length}");
}

/// E2: a room warmed on one round of the cases keeps its block through a
/// second round: no compare in it grows the room, so none makes a heap
/// call. The members made fresh each compare turn it red.
#[test]
fn e2_a_warm_room_keeps_its_block() {
    let cases = equals_common::cases();
    let mut room = Keys::new();
    for c in &cases {
        assert!(equals_in(&c.a, &c.b, &mut room) && !equals_in(&c.a, &c.changed, &mut room));
    }
    let warm = room.room();
    assert!(warm > 0);
    for c in &cases {
        assert!(equals_in(&c.a, &c.b, &mut room), "{}", c.name);
        assert_eq!(room.room(), warm, "{}", c.name);
        assert!(!equals_in(&c.a, &c.changed, &mut room), "{}", c.name);
        assert_eq!(room.room(), warm, "{}", c.name);
    }
}

/// E3: `equals_in` reads each value of either side at most once: the count
/// of the values it reads is at most the values the two hold, on every
/// case of the bar, both pairs, and on E1's deep values. Each of these
/// turns it red: the members made again at each object below the first out
/// of step, as the old form looked up level by level; a lookup that steps
/// past `b`'s values by reading them.
#[test]
fn e3_each_value_is_read_at_most_once() {
    let values = |bytes: &[u8]| equals_common::values(&Reader::new(bytes).value_tree().unwrap());
    let mut room = Keys::new();
    for c in equals_common::cases() {
        for (pair, b) in [("equal", &c.b), ("unequal", &c.changed)] {
            let held = values(&c.a) + values(b);
            assert_eq!(equals_in(&c.a, b, &mut room), pair == "equal");
            assert!(room.visits() <= held, "{} {pair}: {} values read of {held}", c.name, room.visits());
            if pair == "equal" {
                // Equal: every value of both is read, each once.
                assert_eq!(room.visits(), held, "{} {pair}", c.name);
            }
        }
    }
    for (v, w) in deep_pairs(300) {
        let (a, b) = (enc(&v), enc(&w));
        let held = equals_common::values(&v) + equals_common::values(&w);
        let same = equals_in(&a, &b, &mut room);
        assert!(room.visits() <= held, "{} values read of {held}: {v:?}\n{w:?}", room.visits());
        if same && a != b {
            assert_eq!(room.visits(), held);
        }
    }
}

/// E4: bytes that do not parse, on either side, deep values among them,
/// never panic, and equal only a value they still read as strictly:
/// `equals` and `equals_in` give the reference's answer, and the same as
/// each other.
#[test]
fn e4_bytes_that_do_not_parse_equal_nothing() {
    let mut rng = Rng(0x6a09_e667_f3bc_c908);
    let mut room = Keys::new();
    let (mut read, mut refused, mut equal) = (0u32, 0u32, 0u32);
    for (i, (v, w)) in deep_pairs(400).into_iter().enumerate() {
        let (a, b) = (enc(&v), enc(&w));
        for _ in 0..12 {
            let mut bad = if i % 2 == 0 { a.clone() } else { b.clone() };
            let at = usize::try_from(rng.below(u64::try_from(bad.len()).unwrap())).unwrap();
            match rng.below(4) {
                0 | 1 => bad[at] = u8::try_from(rng.below(256)).unwrap(),
                2 => bad.truncate(at),
                _ => bad.insert(at, *rng.pick(&[0x00, 0x01, 0x05, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x80, 0xff])),
            }
            // What the bytes still read as, strictly and whole.
            let mut r = Reader::new(&bad);
            let tree = r.value_tree().ok().filter(|_| r.is_done());
            if tree.is_some() {
                read += 1;
            } else {
                refused += 1;
            }
            for other in [&v, &w] {
                let x = enc(other);
                let want = tree.as_ref().is_some_and(|t| sorted(t) == sorted(other));
                equal += u32::from(want);
                assert_eq!(equals(&bad, &x), want, "{bad:02x?}");
                assert_eq!(equals(&x, &bad), want, "{bad:02x?}");
                assert_eq!(equals_in(&bad, &x, &mut room), want, "{bad:02x?}");
                assert_eq!(equals_in(&x, &bad, &mut room), want, "{bad:02x?}");
            }
        }
    }
    assert!(read > 500 && refused > 1_500 && equal > 10, "{read} read, {refused} refused, {equal} equal");
}
