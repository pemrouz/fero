//! A change (SHAPES 5.1): its key as two lists of steps, `at` and the value,
//! written and read strictly. Each refusal is by name and leaves the reader
//! where it was, and seeded random changes, and bytes mutated from them,
//! are read strictly: refused by name, or read in their one legal form.

use wire::change::{put_change, put_key, put_step, put_steps, Change, Step, Type, STEP_MAX};
use wire::num::put_varint;
use wire::slot::{slot_of, SLOT_MASK};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused};

/// The bytes of a value.
fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// The bytes of a change.
fn change_bytes(rows: &[Step<'_>], path: &[Step<'_>], at: Option<Step<'_>>, value: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    put_change(&mut out, rows, path, at, value);
    out
}

/// The bytes a read change gives back when written again from its parts.
fn again(c: &Change<'_>) -> Vec<u8> {
    let rows: Vec<Step<'_>> = c.rows().collect();
    let path: Vec<Step<'_>> = c.path().collect();
    change_bytes(&rows, &path, c.at(), c.value())
}

/// A change's parts: its type, its key's two lists, `at` and the value.
type Parts<'a> = (Type, &'a [Step<'a>], &'a [Step<'a>], Option<Step<'a>>, Option<&'a [u8]>);

#[test]
fn a_change_round_trips_and_its_bytes_are_what_it_read() {
    let one = enc(&Value::Int(1));
    let cases: &[Parts<'_>] = &[
        (Type::Update, &[Step::Text("u1")], &[Step::Text("name")], None, Some(&one)),
        (Type::Update, &[Step::Text("eu"), Step::Text("u1")], &[], None, Some(&one)),
        (Type::Insert, &[Step::Text("l")], &[], Some(Step::Number(7)), Some(&one)),
        (Type::Remove, &[Step::Number(300), Step::Number(0)], &[Step::Text("x")], None, None),
        (Type::Update, &[Step::Number(STEP_MAX)], &[Step::Number(STEP_MAX)], None, Some(&one)),
    ];
    for &(ty, rows, path, at, value) in cases {
        let bytes = change_bytes(rows, path, at, value);
        let mut r = Reader::new(&bytes);
        let c = r.change(ty, at.is_some(), &mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!(c.ty(), ty);
        assert_eq!(c.rows().collect::<Vec<_>>(), rows);
        assert_eq!(c.path().collect::<Vec<_>>(), path);
        assert_eq!(c.rows().left(), wire::num::len64(rows));
        assert_eq!(c.at(), at);
        assert_eq!(c.value(), value);
        assert_eq!(c.bytes(), &bytes[..]);
        assert_eq!(again(&c), bytes);
    }
}

#[test]
fn equal_changes_read_from_different_bytes_are_equal() {
    // The same change in an ask, before a guard, and in a record, at the
    // end: the bytes after it differ, the change does not.
    let bytes = change_bytes(&[Step::Text("eu"), Step::Text("u1")], &[Step::Number(0)], None, Some(&[0x01]));
    let in_ask = [&bytes[..], &[0x01, 0x01, 0xac, 0x02]].concat();
    let a = Reader::new(&in_ask).change(Type::Update, false, &mut Keys::new()).unwrap();
    let b = Reader::new(&bytes).change(Type::Update, false, &mut Keys::new()).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.rows(), b.rows());
    // A walk part way along equals another at the same step, and not one
    // at another step.
    let (mut ra, mut rb) = (a.rows(), b.rows());
    ra.next();
    assert_ne!(ra, rb);
    rb.next();
    assert_eq!(ra, rb);
    // Another change is not equal.
    let other = change_bytes(&[Step::Text("eu"), Step::Text("u2")], &[Step::Number(0)], None, Some(&[0x01]));
    assert_ne!(Reader::new(&other).change(Type::Update, false, &mut Keys::new()).unwrap(), b);
}

#[test]
fn a_remove_reads_no_value() {
    let mut bytes = change_bytes(&[Step::Text("u1")], &[], None, None);
    bytes.extend_from_slice(&enc(&Value::Int(1)));
    let mut r = Reader::new(&bytes);
    let c = r.change(Type::Remove, false, &mut Keys::new()).unwrap();
    assert_eq!(c.value(), None);
    assert_eq!(r.rest(), enc(&Value::Int(1)));
}

#[test]
fn the_slot_is_the_partitions_as_shapes_2_works_it() {
    // SHAPES 2's check values: the text `café` is slot 3,465, the number
    // 300 is slot 2,187. The slot reads the first step's payload only.
    let v = enc(&Value::Null);
    let text = change_bytes(&[Step::Text("caf\u{e9}"), Step::Text("u1")], &[], None, Some(&v));
    let c = Reader::new(&text).change(Type::Update, false, &mut Keys::new()).unwrap();
    assert_eq!(c.slot(SLOT_MASK), 3465);
    assert_eq!(c.rows().payload(), Some("caf\u{e9}".as_bytes()));
    let number = change_bytes(&[Step::Number(300)], &[Step::Text("a")], None, Some(&v));
    let c = Reader::new(&number).change(Type::Update, false, &mut Keys::new()).unwrap();
    assert_eq!(c.slot(SLOT_MASK), 2187);
    assert_eq!(c.rows().payload(), Some(&[0xac, 0x02][..]));
    // The simulator's world takes the low bit of the same hash.
    assert_eq!(c.slot(1), slot_of(&[0xac, 0x02], 1));
}

#[test]
fn a_walk_over_steps_counts_down_and_ends() {
    let mut bytes = Vec::new();
    put_steps(&mut bytes, &[Step::Text("a"), Step::Number(2)]);
    let mut steps = Reader::new(&bytes).steps().unwrap();
    assert_eq!(steps.bytes(), &bytes[..]);
    assert_eq!(steps.left(), 2);
    assert_eq!(steps.payload(), Some(&b"a"[..]));
    assert_eq!(steps.next(), Some(Step::Text("a")));
    assert_eq!(steps.left(), 1);
    assert_eq!(steps.payload(), Some(&[2][..]));
    assert_eq!(steps.next(), Some(Step::Number(2)));
    assert_eq!((steps.left(), steps.payload(), steps.next()), (0, None, None));
}

#[test]
fn each_refusal_is_named_and_leaves_the_reader_where_it_was() {
    let v = enc(&Value::Int(1));
    let big = STEP_MAX + 1;
    let mut cases: Vec<(Vec<u8>, Type, bool, Refused)> = vec![
        // A step tag of 0 or 3.
        (vec![0x01, 0x00, 0x00, 0x05, 0x02], Type::Update, false, Refused::BadStep),
        (vec![0x01, 0x03, 0x00, 0x00, 0x05, 0x02], Type::Update, false, Refused::BadStep),
        // A row key with no step.
        (vec![0x00, 0x00, 0x05, 0x02], Type::Update, false, Refused::EmptyKey),
        // A count written long.
        (vec![0x81, 0x00, 0x01, 0x01, 0x61, 0x00, 0x05, 0x02], Type::Update, false, Refused::LongVarint),
        // A text step that is not UTF-8.
        (vec![0x01, 0x01, 0x01, 0xff, 0x00, 0x05, 0x02], Type::Update, false, Refused::NotUtf8),
        // A count past the steps there are.
        (vec![0x02, 0x01, 0x01, 0x61], Type::Update, false, Refused::PastEnd),
        // An update with no value, and a value SHAPES 4 refuses.
        (vec![0x01, 0x01, 0x01, 0x61, 0x00], Type::Update, false, Refused::PastEnd),
        (
            vec![0x01, 0x01, 0x01, 0x61, 0x00, 0x06, 0, 0, 0, 0, 0, 0, 0xf8, 0xff],
            Type::Update,
            false,
            Refused::OtherNan,
        ),
        // `at` said, and not there.
        (vec![0x01, 0x01, 0x01, 0x61, 0x00], Type::Insert, true, Refused::PastEnd),
    ];
    // A number step at 2^53, in the row key, the field path and `at`.
    cases.push((change_bytes(&[Step::Number(big)], &[], None, Some(&v)), Type::Update, false, Refused::StepTooBig));
    let rows = [Step::Text("a"), Step::Number(big)];
    cases.push((change_bytes(&rows, &[], None, Some(&v)), Type::Update, false, Refused::StepTooBig));
    let a = [Step::Text("a")];
    cases.push((change_bytes(&a, &[Step::Number(big)], None, Some(&v)), Type::Update, false, Refused::StepTooBig));
    cases.push((change_bytes(&a, &[], Some(Step::Number(big)), Some(&v)), Type::Insert, true, Refused::StepTooBig));
    cases.push((
        change_bytes(&a, &[], Some(Step::Number(u64::MAX)), Some(&v)),
        Type::Insert,
        true,
        Refused::StepTooBig,
    ));
    for (bytes, ty, at, why) in cases {
        let mut r = Reader::new(&bytes);
        assert_eq!(r.change(ty, at, &mut Keys::new()), Err(why), "{bytes:02x?}");
        assert_eq!(r.rest(), &bytes[..], "{bytes:02x?}: a refused read moved the reader");
    }
    // The one free type code must be understood, and no reader knows it.
    assert_eq!(Type::from_code(3), Err(Refused::MustUnderstand));
    assert_eq!(Type::from_code(0x23), Err(Refused::MustUnderstand));
    assert_eq!(Type::from_code(0x41), Ok(Type::Insert));
}

#[test]
fn the_largest_step_is_read_and_the_next_is_not() {
    let mut ok = Vec::new();
    put_step(&mut ok, Step::Number(STEP_MAX));
    assert_eq!(ok, [0x02, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0f]);
    assert_eq!(Reader::new(&ok).step(), Ok(Step::Number((1 << 53) - 1)));
    let mut bad = vec![0x02];
    put_varint(&mut bad, 1 << 53);
    assert_eq!(bad, [0x02, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10]);
    assert_eq!(Reader::new(&bad).step(), Err(Refused::StepTooBig));
}

#[test]
fn a_key_is_two_lists() {
    let mut bytes = Vec::new();
    put_key(&mut bytes, &[Step::Text("eu"), Step::Text("u1")], &[Step::Number(0)]);
    assert_eq!(bytes, [0x02, 0x01, 0x02, 0x65, 0x75, 0x01, 0x02, 0x75, 0x31, 0x01, 0x02, 0x00]);
    let (rows, path) = Reader::new(&bytes).key().unwrap();
    assert_eq!(rows.collect::<Vec<_>>(), [Step::Text("eu"), Step::Text("u1")]);
    assert_eq!(path.collect::<Vec<_>>(), [Step::Number(0)]);
}

/// A fixed xorshift, so every run reads the same bytes.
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

    fn step(&mut self) -> Step<'static> {
        if self.below(2) == 0 {
            Step::Text(self.pick(&["", "a", "u1", "caf\u{e9}", "name", "\u{1f600}"]))
        } else {
            Step::Number(*self.pick(&[0, 1, 127, 128, 300, STEP_MAX, 1 << 40]))
        }
    }

    fn steps(&mut self, at_least: u64) -> Vec<Step<'static>> {
        let n = at_least + self.below(3);
        (0..n).map(|_| self.step()).collect()
    }

    fn value(&mut self) -> Value {
        match self.below(4) {
            0 => Value::Null,
            1 => Value::Int(*self.pick(&[0, -1, 300, i32::MAX])),
            2 => Value::Text("fero".into()),
            _ => Value::Object(vec![("a".into(), Value::Bool(true))]),
        }
    }
}

#[test]
fn random_changes_round_trip_and_mutated_bytes_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut accepted, mut refused) = (0u32, 0u32);
    for _ in 0..30_000 {
        let ty = *rng.pick(&[Type::Update, Type::Insert, Type::Remove]);
        let rows = rng.steps(1);
        let path = rng.steps(0);
        let at = (ty == Type::Insert && rng.below(2) == 0).then(|| rng.step());
        let value = (ty != Type::Remove).then(|| enc(&rng.value()));
        let bytes = change_bytes(&rows, &path, at, value.as_deref());
        let c = Reader::new(&bytes).change(ty, at.is_some(), &mut Keys::new()).unwrap();
        assert_eq!(again(&c), bytes);
        // A byte changed, cut or added: refused by name, or read in its one
        // legal form, taking exactly the bytes the writer gives for it.
        let mut bad = bytes.clone();
        let i = usize::try_from(rng.below(u64::try_from(bad.len()).unwrap())).unwrap();
        match rng.below(3) {
            0 => bad[i] = u8::try_from(rng.below(256)).unwrap(),
            1 => bad.truncate(i),
            _ => bad.insert(i, *rng.pick(&[0x00, 0x01, 0x02, 0x03, 0x05, 0x10, 0x80, 0xff])),
        }
        let mut r = Reader::new(&bad);
        match r.change(ty, at.is_some(), &mut Keys::new()) {
            Ok(c) => {
                let took = bad.len() - r.rest().len();
                assert_eq!(c.bytes(), &bad[..took]);
                assert_eq!(again(&c), bad[..took], "took {:02x?}", &bad[..took]);
                assert!(c.rows().left() > 0);
                accepted += 1;
            }
            Err(_) => {
                assert_eq!(r.rest(), &bad[..], "a refused read moved the reader");
                refused += 1;
            }
        }
    }
    // Both ways were taken often enough for the check to mean something.
    assert!(accepted > 3_000 && refused > 3_000, "{accepted} accepted, {refused} refused");
}

#[test]
fn random_bytes_are_read_strictly_as_a_change() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut accepted = 0u32;
    for _ in 0..200_000 {
        // A count of one step, then runs of bytes drawn from pieces a
        // change is made of, and stray bytes, so a fair share of the reads
        // get far.
        let pieces: &[&[u8]] = &[
            &[0x00],
            &[0x01],
            &[0x01, 0x01, 0x61],
            &[0x02, 0xac, 0x02],
            &[0x05, 0x02],
            &[0x00, 0x05, 0x02],
            &[0x03],
            &[0x80],
            &[0xff],
        ];
        let mut bytes = vec![0x01];
        for _ in 0..rng.below(5) {
            bytes.extend_from_slice(rng.pick(pieces));
        }
        if rng.below(4) == 0 {
            bytes[0] = *rng.pick(&[0x00, 0x02, 0x80]);
        }
        let ty = *rng.pick(&[Type::Update, Type::Insert, Type::Remove]);
        let at = rng.below(2) == 0;
        let mut r = Reader::new(&bytes);
        match r.change(ty, at, &mut Keys::new()) {
            Ok(c) => {
                let took = bytes.len() - r.rest().len();
                assert_eq!(again(&c), bytes[..took]);
                accepted += 1;
            }
            Err(_) => assert_eq!(r.rest(), &bytes[..], "a refused read moved the reader"),
        }
    }
    assert!(accepted > 1_000, "{accepted} accepted");
}

/// A change says which value tags its value holds, at any depth, from the
/// read's own walk: the kernel reads it to know whether a value holds
/// bytes. A remove holds none.
#[test]
fn a_change_says_which_tags_its_value_holds() {
    let u1 = [Step::Text("u1")];
    let inner =
        Value::Object(vec![("b".into(), Value::Bytes(vec![1])), ("f".into(), Value::Float(0x8000_0000_0000_0000))]);
    let deep = Value::Array(vec![Value::Int(1), inner]);
    let cases: [(Value, &[u8]); 4] = [
        (Value::Int(1), &[5]),
        (Value::Text("t".into()), &[7]),
        (Value::Object(vec![("a".into(), Value::Null)]), &[8, 1]),
        (deep, &[9, 5, 8, 10, 6]),
    ];
    for (v, tags) in cases {
        let bytes = change_bytes(&u1, &[], None, Some(&enc(&v)));
        let c = Reader::new(&bytes).change(Type::Update, false, &mut Keys::new()).unwrap();
        for tag in 0..=20u8 {
            assert_eq!(c.holds(tag), tags.contains(&tag), "{v:?} tag {tag}");
        }
    }
    let bytes = change_bytes(&u1, &[Step::Text("x")], None, None);
    let c = Reader::new(&bytes).change(Type::Remove, false, &mut Keys::new()).unwrap();
    assert!((0..=20).all(|tag| !c.holds(tag)));
}
