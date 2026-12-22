//! A hand-in's two readers agree (SHAPES 10.2). `wire::hand` is the reader
//! the kernel's door reads with. The plain codec (`lead_plain_shapes`) is
//! the second reader, written from the page by another road. Over a seeded
//! fuzz of more than a million inputs, both take the same bytes and both
//! refuse the same bytes.
//!
//! The fuzz makes each hand-in as a tree, legal or bent past the page's
//! laws on purpose, and writes it with the plain writer, which writes what
//! it is given. It knows how many laws it bent, so a hand-in bent past none
//! must be taken by both readers, and one bent past any must be refused by
//! both. One input in four then has a byte changed, cut or added: there the
//! fuzz knows nothing, and the readers are held only to each other.
//!
//! A refusal's code is drawn from the whole byte half the time, so every
//! code SHAPES 11.7 names and every one it does not is tried, with changes
//! and without: only a named code reads, and only `threw` reads with
//! changes.
//!
//! This file and the slot test are the two tests here that name `wire`
//! (`tests/rules.rs` checks): each holds one thing of wire's against the
//! simulator's own. The plain codec and its golden test still take nothing
//! from `wire`.

use sim::lead_plain_shapes::{
    code_name, put_hand_in, read_hand_in, AskWrite, Change, Guard, HandIn, Position, Step, Turn, Type, Value,
};
use wire::hand;
use wire::Keys;

/// A fixed xorshift, so every run reads the same inputs.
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

    /// Once in `n` draws.
    fn rarely(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[usize::try_from(self.below(u64::try_from(from.len()).unwrap())).unwrap()]
    }
}

/// The laws of the page the fuzz bends, each by name.
const LAWS: [&str; 13] = [
    "a text that is not UTF-8",
    "a value nested past 60",
    "a float in a form that is not its one form",
    "an object's key named twice",
    "a number step of 2^53",
    "an epoch of 2^16",
    "a sequence of 2^47",
    "a row key of no step",
    "a marked write",
    "a number of 0, or not above the one before it",
    "group \"none\" with outcome 0 or with a change",
    "a refusal code 11.7 does not name",
    "a change after a refusal code other than `threw`",
];
const TEXT: usize = 0;
const DEEP: usize = 1;
const FLOAT: usize = 2;
const KEY_TWICE: usize = 3;
const STEP: usize = 4;
const EPOCH: usize = 5;
const SEQ: usize = 6;
const NO_ROW: usize = 7;
const MARK: usize = 8;
const NUMBER: usize = 9;
const NONE: usize = 10;
const UNNAMED: usize = 11;
const NAMED_WITH_CHANGES: usize = 12;

/// A maker of hand-ins that counts the laws it bends: `bent` is 0 for a
/// hand-in the page allows, and `last` is the law bent last.
struct Maker {
    rng: Rng,
    bent: u32,
    last: usize,
}

impl Maker {
    /// Counts one law as bent.
    fn bent(&mut self, law: usize) {
        self.bent += 1;
        self.last = law;
    }

    /// Bends a law once in `n` draws, and counts it.
    fn bend(&mut self, n: u64, law: usize) -> bool {
        let bend = self.rng.rarely(n);
        if bend {
            self.bent(law);
        }
        bend
    }

    fn text(&mut self) -> Vec<u8> {
        // A text that is not UTF-8.
        if self.bend(400, TEXT) {
            return vec![0x61, 0xff];
        }
        self.rng.pick::<&[u8]>(&[b"", b"a", b"u1", "caf\u{e9}".as_bytes(), b"a longer text, of 30 bytes ...."]).to_vec()
    }

    /// A value, at most `deep` levels of objects and arrays below it.
    fn value(&mut self, deep: u32) -> Value {
        // A value nested past 60 (SHAPES 1).
        if self.bend(3000, DEEP) {
            return (0..61).fold(Value::Null, |v, _| Value::Array(vec![v]));
        }
        let kinds = if deep == 0 { 7 } else { 9 };
        match self.rng.below(kinds) {
            0 => Value::Null,
            1 => Value::Undefined,
            2 => Value::Bool(self.rng.rarely(2)),
            3 => Value::Int(self.rng.pick(&[0, 1, -1, 63, 64, -65, i32::MAX, i32::MIN])),
            4 => {
                // A whole number of `i32` as a float, or a NaN in other
                // bits than its one form: each has one form, and not this.
                if self.bend(200, FLOAT) {
                    return Value::Float(self.rng.pick(&[2.0f64.to_bits(), 0.0f64.to_bits(), 0x7ff8_0000_0000_0001]));
                }
                Value::Float(self.rng.pick(&[
                    1.5f64.to_bits(),
                    (-0.0f64).to_bits(),
                    0x7ff8_0000_0000_0000,
                    f64::INFINITY.to_bits(),
                    4_294_967_296.0f64.to_bits(),
                ]))
            }
            5 => Value::Text(self.text()),
            6 => Value::Bytes(self.rng.pick::<&[u8]>(&[&[], &[0x00, 0xff], &[7; 20]]).to_vec()),
            7 => {
                let n = self.rng.pick(&[0, 1, 2, 3, 17, 20]);
                let mut fields: Vec<(Vec<u8>, Value)> =
                    (0..n).map(|i| (format!("k{i}").into_bytes(), self.value(deep - 1))).collect();
                // A key named twice: the last key is the first again.
                if n > 1 && self.bend(100, KEY_TWICE) {
                    fields[n - 1].0 = fields[0].0.clone();
                }
                Value::Object(fields)
            }
            _ => Value::Array((0..self.rng.below(4)).map(|_| self.value(deep - 1)).collect()),
        }
    }

    fn step(&mut self) -> Step {
        // A number step of 2^53 (SHAPES 5.1).
        if self.bend(600, STEP) {
            return Step::Number(1 << 53);
        }
        if self.rng.rarely(2) {
            Step::Text(self.text())
        } else {
            Step::Number(self.rng.pick(&[0, 1, 127, 128, 300, (1 << 53) - 1]))
        }
    }

    fn position(&mut self) -> Position {
        // An epoch of 2^16, or a sequence of 2^47 (SHAPES 3.1).
        let epoch = if self.bend(600, EPOCH) { 1 << 16 } else { self.rng.pick(&[0, 1, 65_535]) };
        let seq = if self.bend(600, SEQ) { 1 << 47 } else { self.rng.pick(&[0, 300, (1 << 47) - 1]) };
        Position { epoch, seq }
    }

    /// One write of an ask (SHAPES 7.5 fields 14 and 15).
    fn write(&mut self) -> AskWrite {
        let ty = self.rng.pick(&[Type::Update, Type::Insert, Type::Remove]);
        // A row key of no step.
        let rows =
            if self.bend(400, NO_ROW) { Vec::new() } else { (0..1 + self.rng.below(2)).map(|_| self.step()).collect() };
        let path = (0..self.rng.below(3)).map(|_| self.step()).collect();
        let at = (ty == Type::Insert && self.rng.rarely(2)).then(|| self.step());
        let value = (ty != Type::Remove).then(|| self.value(2));
        let guard = match self.rng.below(7) {
            0 => Guard::None,
            1 => Guard::Version(self.position()),
            2 => Guard::Equals(self.value(2)),
            3 => Guard::Absent,
            4 => Guard::Present,
            5 => Guard::Lock(self.text(), self.position()),
            _ => Guard::Expired,
        };
        // A marked write: a hand-in holds no mark.
        let mark = self.bend(60, MARK);
        AskWrite { change: Change { ty, rows, path, at, value }, guard, mark }
    }

    /// A hand-in (SHAPES 10.2), and whether its code was drawn alone: a
    /// refusal with its code from the whole byte and no change.
    fn hand_in(&mut self) -> HandIn {
        let mut group = [0u8; 18];
        match self.rng.below(6) {
            // Group "none": all 18 bytes zero.
            0 => {}
            // A zero resource id, as the simulator's groups have, and a
            // group number that is not 0.
            1 | 2 => group[16] = 1,
            3 => group[17] = 1,
            4 => group[usize::try_from(self.rng.below(16)).unwrap()] = 0xa5,
            _ => group = [0xff; 18],
        }
        let none = group == [0; 18];
        let turn = match self.rng.below(3) {
            0 => Turn::Goes,
            1 => Turn::Ended(self.value(3)),
            _ => {
                // The code: from the whole byte half the time, else
                // `threw`, else another code SHAPES 11.7 names.
                let code = match self.rng.below(4) {
                    0 | 1 => u8::try_from(self.rng.below(256)).unwrap(),
                    2 => 56,
                    _ => self.rng.pick(&[1, 19, 26, 50, 52, 59, 75, 91, 109, 128, 140, 146]),
                };
                Turn::Refused(code, self.value(3))
            }
        };
        // Changes: none for group "none" most times, else up to three.
        let count = if none && !self.rng.rarely(8) { 0 } else { self.rng.below(4) };
        // The numbers: from 1 or above and rising, by a step that is often
        // more than 1; or bent, a first number of 0, or one not above the
        // one before it.
        let mut number = self.rng.pick(&[0, 0, 4, 127, (1 << 32) - 1]);
        let mut changes = Vec::new();
        for i in 0..count {
            if self.bend(60, NUMBER) {
                if i == 0 {
                    number = 0;
                }
            } else {
                number += self.rng.pick(&[1, 1, 2, 128, 1 << 40]);
            }
            changes.push((number, self.write()));
        }
        // The page's laws on a hand-in's own fields, each bent or kept by
        // what was drawn above.
        if none && (turn == Turn::Goes || !changes.is_empty()) {
            self.bent(NONE);
        }
        if let Turn::Refused(code, _) = &turn {
            match code_name(*code) {
                None => self.bent(UNNAMED),
                Some(name) if name != "threw" && !changes.is_empty() => self.bent(NAMED_WITH_CHANGES),
                Some(_) => {}
            }
        }
        HandIn {
            group,
            link: self.rng.pick(&[0, 7, u32::MAX]),
            ask: self.rng.pick(&[0, 1, 127, 128, 300, u64::MAX]),
            whole: false,
            turn,
            changes,
        }
    }
}

/// What the fuzz counted, so the test can say each way was taken.
#[derive(Debug, Default)]
struct Tally {
    /// Inputs both readers took, and inputs both refused.
    taken: u32,
    refused: u32,
    /// Inputs with a byte changed, cut or added, taken and refused.
    mutated_taken: u32,
    mutated_refused: u32,
    /// Taken: a refusal with a code that is not `threw` (and so no
    /// change), and `threw` with a change.
    bare_code: u32,
    threw_with_changes: u32,
    /// Refused, bent past one law alone: how many for each of [`LAWS`].
    alone: [u32; LAWS.len()],
}

/// Reads `bytes` with both readers. They must both take them or both
/// refuse them; taken, they must say the same hand-in. Gives whether they
/// took them.
fn both(bytes: &[u8], keys: &mut Keys) -> bool {
    let by_wire = hand::read(bytes, keys);
    let by_plain = read_hand_in(bytes);
    let (h, tree) = match (by_wire, by_plain) {
        (Ok(h), Ok(tree)) => (h, tree),
        (Err(_), Err(_)) => return false,
        (w, p) => panic!(
            "the readers part on {bytes:02x?}: wire {:?}, plain {:?}",
            w.map(|_| "took it"),
            p.map(|_| "took it")
        ),
    };
    // One legal form: the plain writer gives the bytes back from its tree,
    // and wire read every byte.
    let mut again = Vec::new();
    put_hand_in(&mut again, &tree);
    assert_eq!(again, bytes, "the plain codec read {bytes:02x?} as another hand-in");
    assert_eq!(h.bytes(), bytes);
    // The same hand-in, in the fields both name.
    let head = h.head();
    let mut group = head.resource.to_vec();
    group.extend_from_slice(&head.group.to_le_bytes());
    assert_eq!((&group[..], head.link, head.ask), (&tree.group[..], tree.link, tree.ask), "{bytes:02x?}");
    assert_eq!(h.whole(), tree.whole, "{bytes:02x?}: the readers part on field 3's bit 7");
    let same_turn = match (h.outcome(), &tree.turn) {
        (hand::Outcome::Goes, Turn::Goes) | (hand::Outcome::Ended(_), Turn::Ended(_)) => true,
        (hand::Outcome::Refused { code, .. }, Turn::Refused(plain, _)) => code == *plain,
        _ => false,
    };
    assert!(same_turn, "{bytes:02x?}: the readers give two outcomes");
    assert!(h.writes().map(|w| w.number).eq(tree.changes.iter().map(|(number, _)| *number)), "{bytes:02x?}");
    assert!(h.writes().zip(&tree.changes).all(|(w, (_, plain))| w.write.marked == plain.mark), "{bytes:02x?}");
    true
}

#[test]
fn the_two_readers_of_a_hand_in_take_and_refuse_the_same_bytes() {
    const INPUTS: u32 = 1_200_000;
    let mut maker = Maker { rng: Rng(0x5eed_0fa4_a2d1_e551), bent: 0, last: 0 };
    let mut keys = Keys::new();
    let mut t = Tally::default();
    // For each code of the byte: tried with no change and nothing else
    // amiss, and read exactly when SHAPES 11.7 names it.
    let mut codes = [false; 256];
    let mut bytes = Vec::new();
    for _ in 0..INPUTS {
        maker.bent = 0;
        let h = maker.hand_in();
        bytes.clear();
        put_hand_in(&mut bytes, &h);
        // One input in four: a byte changed, cut or added. The fuzz no
        // longer knows whether the page allows it.
        if maker.rng.rarely(4) {
            let i = usize::try_from(maker.rng.below(u64::try_from(bytes.len()).unwrap())).unwrap();
            match maker.rng.below(4) {
                0 => bytes[i] = u8::try_from(maker.rng.below(256)).unwrap(),
                1 => bytes.truncate(i),
                2 => bytes.insert(i, maker.rng.pick(&[0x00, 0x01, 0x02, 0x38, 0x40, 0x80, 0xff])),
                _ => bytes.push(maker.rng.pick(&[0x00, 0x01, 0xff])),
            }
            if both(&bytes, &mut keys) {
                t.mutated_taken += 1;
            } else {
                t.mutated_refused += 1;
            }
            continue;
        }
        let took = both(&bytes, &mut keys);
        // The fuzz's own count of the laws it bent says which.
        assert_eq!(took, maker.bent == 0, "bent past {} laws, and the readers say {took}: {h:?}", maker.bent);
        t.taken += u32::from(took);
        t.refused += u32::from(!took);
        if let Turn::Refused(code, _) = &h.turn {
            let named = code_name(*code).is_some();
            let threw = code_name(*code) == Some("threw");
            if took {
                assert!(named && (threw || h.changes.is_empty()), "taken with code {code}: {h:?}");
                t.bare_code += u32::from(!threw);
                t.threw_with_changes += u32::from(threw && !h.changes.is_empty());
            }
            if h.changes.is_empty() && (took || maker.bent == 1) {
                codes[usize::from(*code)] |= took == named;
            }
        }
        // Bent past one law alone: both readers hold that law by itself.
        if maker.bent == 1 {
            t.alone[maker.last] += 1;
        }
    }
    // More than a million inputs, and each way taken often enough to mean
    // something.
    assert!(t.taken + t.refused + t.mutated_taken + t.mutated_refused >= 1_000_000, "{t:?}");
    assert!(t.taken > 300_000 && t.refused > 150_000, "{t:?}");
    assert!(t.mutated_taken > 20_000 && t.mutated_refused > 100_000, "{t:?}");
    assert!(t.bare_code > 20_000 && t.threw_with_changes > 20_000, "{t:?}");
    assert!(t.alone[UNNAMED] > 20_000 && t.alone[NAMED_WITH_CHANGES] > 20_000, "{t:?}");
    // Each law was bent alone, with every other law kept, and refused.
    for (law, alone) in LAWS.iter().zip(t.alone) {
        assert!(alone >= 100, "{law}: bent alone {alone} times");
    }
    // Every code of the byte was drawn with nothing else amiss: read if
    // SHAPES 11.7 names it, refused if not.
    let missed: Vec<usize> = (0..256).filter(|code| !codes[*code]).collect();
    assert!(missed.is_empty(), "codes never tried alone: {missed:?}");
}
