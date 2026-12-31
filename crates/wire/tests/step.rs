//! A question of a method that acts alone (SHAPES 10.2; spec/STEPS.md 1):
//! seeded random questions, back to back as call 10 takes them, read back to
//! what they were made of; bytes mutated from them are refused by name, the
//! reader where it was, or read in their one legal form; and each code
//! reads only as SHAPES 11.7 names it. The golden `step-` files hold the
//! bytes themselves.

mod draw;

use draw::Rng;
use wire::ask::{put_ask_more_write, put_ask_room_write, put_ask_touch, put_ask_write, Guard};
use wire::change::{put_steps, Step, Type};
use wire::code::{is_named, DONE};
use wire::edit::reach;
use wire::num::put_varint;
use wire::op::Op;
use wire::step::{flag, put_look, put_look_at, put_question, End, Question};
use wire::value::{put_value, Value, DEPTH_MAX};
use wire::{Keys, Reader, Refused, Version};

/// A question's parts, its writes and its row keys in bytes.
#[derive(Clone, Debug, PartialEq)]
struct Parts {
    call: (u32, u64),
    flags: u8,
    end: Option<(u8, Vec<u8>)>,
    writes: Vec<Vec<u8>>,
    /// Each a partition or not, its key's bytes, and a place's path's.
    reads: Vec<(bool, Vec<u8>, Option<Vec<u8>>)>,
}

impl Parts {
    fn put(&self, out: &mut Vec<u8>) {
        let end = self.end.as_ref().map(|(code, value)| End { code: *code, value });
        put_question(out, self.call, self.flags, end.as_ref(), self.writes.len() as u64);
        out.extend(self.writes.iter().flatten());
        if self.end.is_none() {
            put_varint(out, self.reads.len() as u64);
            for (partition, key, path) in &self.reads {
                match path {
                    Some(path) => put_look_at(out, key, path),
                    None => put_look(out, *partition, key),
                }
            }
        }
    }

    /// The parts of a read question, by its walks.
    fn of(q: &Question<'_>) -> Parts {
        let (mut writes, mut reads) = (q.writes, q.reads);
        let left = |all: &[u8], rest: &[u8]| all[..all.len() - rest.len()].to_vec();
        Parts {
            call: (q.link, q.ask),
            flags: if q.first { flag::FIRST } else { 0 } | if q.behind { flag::BEHIND } else { 0 },
            end: q.end.map(|e| (e.code, e.value.to_vec())),
            writes: core::iter::from_fn(|| {
                let all = writes.bytes();
                writes.write().map(|_| left(all, writes.bytes()))
            })
            .collect(),
            reads: core::iter::from_fn(|| reads.look())
                .map(|l| (l.partition, l.key.bytes().to_vec(), (l.path.left() > 0).then(|| l.path.bytes().to_vec())))
                .collect(),
        }
    }
}

const VALUES: [&[u8]; 5] = [&[0x01], &[0x02], &[0x05, 0x7f], &[0x07, 0x02, 0xc3, 0xa9], &[0x09, 0x01, 0x03]];

fn step(rng: &mut Rng) -> Step<'static> {
    *rng.pick(&[Step::Text("u1"), Step::Text("eu"), Step::Number(0), Step::Number(300)])
}

fn write(rng: &mut Rng) -> Vec<u8> {
    let (row, mut out) = (step(rng), Vec::new());
    let guard = *rng.pick(&[Guard::None, Guard::Absent, Guard::Version(Version::new(1, 300).unwrap())]);
    let value = Some(*rng.pick(&VALUES[2..3]));
    match rng.below(5) {
        0 => put_ask_touch(&mut out, &[row], guard, *rng.pick(&[0, 30_000])),
        1 => put_ask_room_write(&mut out, Type::Remove, &[row], &[], None, None, Guard::None),
        2 => put_ask_more_write(&mut out, false, Type::Update, &[row], &[], None, value, guard, 7, Some(Op::Add)),
        3 => put_ask_write(&mut out, Type::Remove, &[row, step(rng)], &[], None, None, guard),
        _ => put_ask_write(&mut out, Type::Update, &[row], &[Step::Text("n")], None, value, guard),
    }
    out
}

fn question(rng: &mut Rng) -> Parts {
    let end = match rng.below(4) {
        0 => Some((DONE, rng.pick(&VALUES).to_vec())),
        1 => Some((*rng.pick(&[1, 52, 56]), rng.pick(&VALUES).to_vec())),
        _ => None,
    };
    let bare = end.as_ref().is_some_and(|(code, _)| *code != DONE);
    let writes = if bare { 0 } else { rng.below(4) };
    let reads = if end.is_some() { 0 } else { rng.below(3) };
    Parts {
        call: (*rng.pick(&[0, 7, u32::MAX]), *rng.pick(&[0, 3, 300, u64::MAX])),
        flags: *rng.pick(&[0, flag::FIRST, flag::BEHIND, flag::FIRST | flag::BEHIND]),
        end,
        writes: (0..writes).map(|_| write(rng)).collect(),
        reads: (0..reads)
            .map(|_| {
                let (mut key, mut path) = (Vec::new(), Vec::new());
                put_steps(&mut key, &[step(rng)]);
                put_steps(&mut path, &[step(rng), step(rng)][..1 + rng.index(2)]);
                match rng.below(3) {
                    0 => (false, key, Some(path)),
                    form => (form == 1, key, None),
                }
            })
            .collect(),
    }
}

/// Every question of `bytes`, or the first refusal, which moves nothing.
fn read(bytes: &[u8]) -> Result<Vec<Parts>, Refused> {
    let (mut r, mut all) = (Reader::new(bytes), Vec::new());
    while !r.is_done() {
        let at = r.rest();
        match r.question(&mut Keys::new()) {
            Ok(q) => all.push(Parts::of(&q)),
            Err(why) => {
                assert_eq!(r.rest(), at, "{bytes:02x?}: a refused read moved the reader");
                return Err(why);
            }
        }
    }
    Ok(all)
}

#[test]
fn random_questions_read_back_and_mutated_bytes_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut accepted, mut refused) = (0u32, 0u32);
    for _ in 0..20_000 {
        let all: Vec<Parts> = (0..1 + rng.below(3)).map(|_| question(&mut rng)).collect();
        let mut bytes = Vec::new();
        all.iter().for_each(|q| q.put(&mut bytes));
        assert_eq!(read(&bytes), Ok(all));
        // A byte changed, cut or added.
        let at = rng.index(bytes.len());
        match rng.below(3) {
            0 => bytes[at] = rng.byte(),
            1 => bytes.truncate(at),
            _ => bytes.insert(at, *rng.pick(&[0, 1, 2, 5, 7, 0x20, 0x40, 0x80, 0xff])),
        }
        if let Ok(back) = read(&bytes) {
            let mut again = Vec::new();
            back.iter().for_each(|q| q.put(&mut again));
            assert_eq!(again, bytes, "not its one legal form");
            accepted += 1;
        } else {
            refused += 1;
        }
    }
    assert!(accepted > 2_000 && refused > 5_000, "{accepted} accepted, {refused} refused");
}

#[test]
fn an_end_reads_with_a_code_shapes_11_7_names_and_with_writes_beside_a_return_value_alone() {
    for code in 0..=u8::MAX {
        for writes in 0..3 {
            let all = Parts {
                call: (7, 3),
                flags: 0,
                end: Some((code, vec![0x01])),
                writes: vec![vec![0x02, 0x01, 0x01, 0x02, 0x75, 0x31, 0x00, 0x00]; writes],
                reads: vec![],
            };
            let mut bytes = Vec::new();
            all.put(&mut bytes);
            let reads = code == DONE || (is_named(code) && writes == 0);
            assert_eq!(read(&bytes), if reads { Ok(vec![all]) } else { Err(Refused::BadHand) }, "{code}, {writes}");
        }
    }
}

/// How far a look at a place gets (SHAPES 10.2): through objects and arrays
/// alone, `undefined` for what they have not got, and stopped before a step
/// into anything else or into an array by a name.
#[test]
fn a_place_is_reached_through_objects_and_arrays_alone() {
    let mut row = Vec::new();
    let of = |pairs: &[(&str, Value)]| Value::Object(pairs.iter().map(|(k, v)| ((*k).into(), v.clone())).collect());
    let list = Value::Array(vec![of(&[("n", Value::Int(1))]), Value::Int(5)]);
    let word = Value::Text("abc".into());
    let nested = of(&[("deep", word.clone())]);
    let bytes = Value::Bytes(vec![7, 8]);
    let whole = of(&[
        ("bytes", bytes.clone()),
        ("list", list.clone()),
        ("none", Value::Null),
        ("o", nested.clone()),
        ("word", word.clone()),
    ]);
    put_value(&mut row, &whole);
    let (t, n) = (Step::Text, Step::Number);
    let gone = Value::Undefined;
    let cases: [(&[Step<'_>], u64, &Value); 17] = [
        (&[], 0, &whole),
        (&[t("o")], 0, &nested),
        (&[t("o"), t("deep")], 0, &word),
        (&[t("list"), n(1)], 0, &Value::Int(5)),
        (&[t("list"), t("0"), t("n")], 0, &Value::Int(1)),
        (&[t("list"), n(2)], 0, &gone),
        (&[t("list"), n(4_294_967_294)], 0, &gone),
        // Past JavaScript's last index, and names.
        (&[t("list"), n(4_294_967_295)], 1, &list),
        (&[t("list"), t("01"), t("n")], 2, &list),
        (&[t("list"), t("length")], 1, &list),
        (&[t("gone"), t("n")], 0, &gone),
        (&[t("o"), t("toString")], 0, &gone),
        (&[t("none"), t("n")], 1, &Value::Null),
        (&[t("word"), n(0)], 1, &word),
        (&[t("o"), t("deep"), t("length"), t("x")], 2, &word),
        (&[t("bytes"), n(1)], 1, &bytes),
        (&[t("__proto__")], 0, &gone),
    ];
    for (path, left, value) in cases {
        let mut want = Vec::new();
        put_value(&mut want, value);
        assert_eq!(reach(&row, path), Ok((left, &want[..])), "{path:?}");
    }
}

/// A field past a value nested as deep as a value may be is reached; one a
/// level deeper, which no record holds, is refused by its name and not
/// walked to its end.
#[test]
fn a_field_past_a_value_nested_too_deep_is_refused() {
    let row = |deep: u32| {
        let nested = (0..deep).fold(Value::Null, |inner, _| Value::Array(vec![inner]));
        let mut row = Vec::new();
        put_value(&mut row, &Value::Object(vec![("a".into(), nested), ("z".into(), Value::Int(1))]));
        row
    };
    let (z, mut one) = ([Step::Text("z")], Vec::new());
    put_value(&mut one, &Value::Int(1));
    assert_eq!(reach(&row(DEPTH_MAX), &z[..]), Ok((0, &one[..])));
    assert_eq!(reach(&row(DEPTH_MAX + 1), &z[..]), Err(Refused::TooDeep));
}
