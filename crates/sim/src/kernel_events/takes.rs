//! The tables of E13: the take, with and without a listener, and its reads
//! as of the last take.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::bench::{apply, batch, bytes, key, obj, want, want_rows, Bench, Rec};
use super::writes::wide;
use crate::num::ix;
use kernel::Input;
use wire::change::Type;
use wire::value::Value;

/// A notice as a table reads it after a take: its flags, its row number,
/// the sequence of its version, and its bytes copied out of the arena.
type Noted = (u8, u32, u64, Option<Vec<u8>>);

/// What the last take handed on, in the order made.
fn noted(b: &Bench) -> Vec<Noted> {
    let bytes = |s: kernel::Span| b.fx.arena[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
    b.fx.notices.iter().map(|n| (n.flags, n.row, n.version.seq(), n.bytes.map(bytes))).collect()
}

/// `Ok` when the last take handed on exactly `wanted`, whether something
/// listened is `listened`, each notice with bit 2 has its bytes before,
/// and the arena holds exactly the bytes of the notices, of their bytes
/// before and of the rows to read again.
fn want_taken(b: &Bench, wanted: &[Noted], listened: bool, what: &str) -> Result<(), String> {
    let got = noted(b);
    want(got == wanted, &format!("{what}: the take handed on {got:?}"))?;
    let listener = b.fx.listened;
    want(listener == listened, &format!("{what}: the take says something listened: {listener}"))?;
    let firsts = b.fx.notices.iter().filter(|n| n.before()).count();
    let befores = b.fx.before.len();
    want(firsts == befores, &format!("{what}: {firsts} notices with bit 2, {befores} bytes before"))?;
    let carried: u32 = b.fx.notices.iter().filter_map(|n| n.bytes.map(|s| s.len)).sum::<u32>()
        + b.fx.before.iter().map(|s| s.len).sum::<u32>()
        + b.fx.again.iter().filter_map(|a| a.before.map(|(_, s)| s.len)).sum::<u32>();
    let arena = b.fx.arena.len();
    want(ix(carried) == arena, &format!("{what}: the arena holds {arena} bytes, the take's spans {carried}"))
}

/// E13, the take with nothing listening (CP5). The take hands on one
/// notice for each row the window's records reached, in the order of each
/// row's first record (spec/SURFACE.md 5.15): its last record's change type
/// and version, bit 3 only if every record left the row as it was, bit 5
/// for a row there as the last take left it and not now, its row number,
/// and no bytes, with the arena empty. A row made and taken out in the
/// window gets none. It sets the taken index to the applied one. A record
/// that moved no version is no record of the row's, and a take of an empty
/// window hands on nothing.
pub(super) fn take_table(b: &mut Bench) -> Result<(), String> {
    b.step(Input::Take);
    want_taken(b, &[], false, "a new copy's first take")?;
    want(b.g.taken() == 0, "a new copy's first take has taken nothing")?;
    apply(b, 1, 1, &[]);
    let recs = [
        Rec::Set("x", &[], obj(&[("a", 1)])),
        Rec::Set("y", &[], Value::Int(7)),
        Rec::Set("x", &["a"], Value::Int(1)),
        Rec::Nothing("z"),
        Rec::Remove("x", &["b"]),
        Rec::Remove("y", &[]),
        Rec::Remove("y", &[]),
    ];
    apply(b, 2, 1, &batch(1, 1, &recs));
    want(b.g.taken() == 0, "an apply leaves the taken index")?;
    b.step(Input::Take);
    let (set, cut) = (Type::Update.code(), Type::Remove.code());
    let (same, gone) = (kernel::Notice::SAME, kernel::Notice::GONE);
    // x made, left as it was, then a field it lacks removed: one notice,
    // the last record's; y made and taken out: none.
    want_taken(b, &[(cut, 0, 5, None)], false, "the take after entry 2")?;
    want(b.g.taken() == 2, "the take sets the taken index to the applied one")?;
    b.step(Input::Take);
    want_taken(b, &[], false, "a take of an empty window")?;
    want(b.g.taken() == 2, "a take of an empty window keeps the taken index")?;
    // Every record of x leaves it as it was: bit 3; y made again.
    let recs = [Rec::Set("x", &["a"], Value::Int(1)), Rec::Remove("x", &["b"]), Rec::Set("y", &[], Value::Int(4))];
    apply(b, 3, 1, &batch(1, 8, &recs));
    b.step(Input::Take);
    want_taken(b, &[(cut | same, 0, 9, None), (set, 1, 10, None)], false, "the take after entry 3")?;
    // y there as the last take left it, written, then taken out: bit 5.
    apply(b, 4, 1, &batch(1, 11, &[Rec::Set("y", &[], Value::Int(5)), Rec::Remove("y", &[])]));
    b.step(Input::Take);
    want_taken(b, &[(cut | gone, 1, 12, None)], false, "the take after entry 4")
}

/// E13 with a listener (`row-store.4`). `Listen` switches the listener at
/// the next take, so the window open when it was asked runs as it was.
/// While something listens, a row's one notice carries its bytes as the
/// take leaves it, a long row's among them, unless its records left it as
/// it was or took it out; and the take says whether something listened in
/// the window it closed. Every notice, while something listens, has bit 2
/// and the row as the last take left it, or no row (SHAPES 10.6 field 5;
/// spec/SURFACE.md 5.15). At a take something listens to whose window had
/// nothing listening at some moment since the take before, the take gives
/// each row the window's notices named, once, in row number order, as the
/// last take left it, in place of the notices (SHAPES 10.3 kind 8): the
/// take that turns listening on, and one after listening went off and came
/// back. The take that turns it off gives notices, and a key removed and
/// set again keeps its row number.
pub(super) fn listen_table(b: &mut Bench) -> Result<(), String> {
    let (set, cut) = (Type::Update.code(), Type::Remove.code());
    let (first, gone) = (kernel::Notice::BEFORE, kernel::Notice::GONE);
    b.step(Input::Listen(true));
    apply(b, 1, 1, &[]);
    apply(b, 2, 1, &batch(1, 1, &[Rec::Set("x", &[], obj(&[("a", 1)]))]));
    b.step(Input::Take);
    want_taken(b, &[], false, "the window open at the listen")?;
    want_reread(b, &[], &[(0, None)], "the window open at the listen")?;
    let recs = [
        Rec::Set("x", &["a"], Value::Int(2)),
        Rec::Set("x", &["a"], Value::Int(2)),
        Rec::Set("y", &[], wide(Value::Int(1), Value::Int(2))),
        Rec::Remove("x", &[]),
        Rec::Set("y", &["a"], Value::Int(3)),
    ];
    apply(b, 3, 1, &batch(1, 2, &recs));
    b.step(Input::Take);
    // x written, then taken out: bit 5, no bytes; y made long, then written.
    let wanted =
        [(cut | gone | first, 0, 5, None), (set | first, 1, 6, Some(bytes(&wide(Value::Int(3), Value::Int(2)))))];
    want_taken(b, &wanted, true, "the first window with a listener")?;
    want_reread(b, &[Some(bytes(&obj(&[("a", 1)]))), None], &[], "the first window with a listener")?;
    // Off and on again between two takes: some of the window's records
    // could have been applied while nothing listened.
    b.step(Input::Listen(false));
    apply(b, 4, 1, &batch(1, 7, &[Rec::Set("y", &[], Value::Int(8)), Rec::Set("z", &[], Value::Int(1))]));
    b.step(Input::Listen(true));
    apply(b, 5, 1, &batch(1, 9, &[Rec::Set("x", &[], Value::Int(4)), Rec::Remove("x", &[])]));
    b.step(Input::Take);
    want_taken(b, &[], true, "the window listening went off and came back in")?;
    let y = bytes(&wide(Value::Int(3), Value::Int(2)));
    want_reread(b, &[], &[(0, None), (1, Some((6, y))), (2, None)], "the window listening went off and came back in")?;
    b.step(Input::Listen(false));
    apply(b, 6, 1, &batch(1, 11, &[Rec::Set("x", &[], Value::Int(1))]));
    b.step(Input::Take);
    let wanted = [(set | first, 0, 11, Some(bytes(&Value::Int(1))))];
    want_taken(b, &wanted, true, "the window open when the listener left")?;
    want_reread(b, &[None], &[], "the window open when the listener left")?;
    apply(b, 7, 1, &batch(1, 12, &[Rec::Set("x", &[], Value::Int(2))]));
    b.step(Input::Take);
    want_taken(b, &[(set, 0, 12, None)], false, "the window after the listener left")?;
    want_reread(b, &[], &[], "the window after the listener left")?;
    b.step(Input::Listen(true));
    b.step(Input::Take);
    want_taken(b, &[], false, "an empty window that turns listening on")?;
    want_reread(b, &[], &[], "an empty window that turns listening on")
}

/// A row a take gave to read again: its row number, and the sequence of
/// its version and its bytes as the take before left it, or none when it
/// was not there.
type Reread = (u32, Option<(u64, Vec<u8>)>);

/// `Ok` when the last take gave exactly `before` as the bytes before of
/// its notices with bit 2, in order, none for no row, and `again` as its
/// rows to read again.
fn want_reread(b: &Bench, before: &[Option<Vec<u8>>], again: &[Reread], what: &str) -> Result<(), String> {
    let bytes = |s: kernel::Span| b.fx.arena[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
    let got: Vec<_> = b.fx.before.iter().map(|s| (s.len > 0).then(|| bytes(*s))).collect();
    want(got == before, &format!("{what}: the bytes before are {got:?}"))?;
    let got: Vec<Reread> = b.fx.again.iter().map(|a| (a.row, a.before.map(|(v, s)| (v.seq(), bytes(s))))).collect();
    want(got == again, &format!("{what}: the rows to read again are {got:?}"))
}

/// A row as a read shows it: its name, its row number, the sequence of
/// its version and its value.
type Shown<'a> = (&'a str, u32, u64, Value);

/// `Ok` when the reads show exactly `rows` as of the last take: each by
/// its key and by its number, and all of them, no other, in a pass.
fn want_reads(b: &Bench, rows: &[Shown<'_>], what: &str) -> Result<(), String> {
    let mut out = Vec::new();
    for (name, row, seq, value) in rows {
        let got = b.g.read(&b.chunks, &key(name), &mut out).map(|(v, val)| (v.epoch(), v.seq(), val.to_vec()));
        want(got == Some((0, *seq, bytes(value))), &format!("{what}: the read of {name} gives {got:?}"))?;
        let got = b.g.key_at(&b.chunks, *row, &mut out).map(<[u8]>::to_vec);
        want(got == Some(key(name)), &format!("{what}: row {row}'s key is {got:?}"))?;
    }
    let mut pass = Vec::new();
    b.g.read_pass(&b.chunks, &mut |row, k, v, val| pass.push((row, k.to_vec(), v.epoch(), v.seq(), val.to_vec())));
    pass.sort();
    let mut wanted: Vec<_> = rows.iter().map(|(n, row, seq, v)| (*row, key(n), 0, *seq, bytes(v))).collect();
    wanted.sort();
    want(pass == wanted, &format!("{what}: a pass reads {pass:?}"))
}

/// `Ok` when a read by key finds no row `name` as of the last take.
fn want_unread(b: &Bench, name: &str, what: &str) -> Result<(), String> {
    let mut out = Vec::new();
    let got = b.g.read(&b.chunks, &key(name), &mut out).map(|(v, val)| (v.seq(), val.to_vec()));
    want(got.is_none(), &format!("{what}: the read of {name} gives {got:?}"))
}

/// E13's reads (`row-store.3`). Between two takes a read shows each row as
/// of the last take, by its key, by its number and in a pass: a row the
/// open window changed, twice even, from its saved copy, a long row written
/// in place among them; a row the window took out as it was; and a row the
/// window made not at all. The take moves the reads to the rows as applied,
/// and a row taken out keeps its place and its key. Made again in a later
/// window, that row reads as not there until the next take, from a copy of
/// a row not there, and then in its old place. A listener that comes across
/// a lean take made ahead (spec/ROWSTORE.md part 2) reads as of the take
/// before past its `Taken`, and the next take reads its rows again.
pub(super) fn reads_table(b: &mut Bench) -> Result<(), String> {
    apply(b, 1, 1, &[]);
    let long = wide(Value::Int(1), Value::Int(2));
    let recs =
        [Rec::Set("x", &[], obj(&[("a", 1)])), Rec::Set("y", &[], Value::Int(7)), Rec::Set("w", &[], long.clone())];
    apply(b, 2, 1, &batch(1, 1, &recs));
    want_reads(b, &[], "before the first take")?;
    want_unread(b, "x", "before the first take")?;
    let mut out = Vec::new();
    want(b.g.key_at(&b.chunks, 0, &mut out).is_none(), "before the first take, row 0 was not there")?;
    b.step(Input::Take);
    let first = [("x", 0, 1, obj(&[("a", 1)])), ("y", 1, 2, Value::Int(7)), ("w", 2, 3, long)];
    want_reads(b, &first, "after the first take")?;
    let longer = wide(Value::Int(9), Value::Text(String::from("longer")));
    let recs = [
        Rec::Set("x", &["a"], Value::Int(2)),
        Rec::Set("x", &["b"], Value::Int(3)),
        Rec::Remove("y", &[]),
        Rec::Set("w", &["a"], Value::Int(9)),
        Rec::Set("w", &["b"], Value::Text(String::from("longer"))),
        Rec::Set("z", &[], Value::Int(5)),
    ];
    apply(b, 3, 1, &batch(1, 4, &recs));
    let now = [("x", 5, obj(&[("a", 2), ("b", 3)])), ("w", 8, longer.clone()), ("z", 9, Value::Int(5))];
    want_rows(b, &now, "the rows as applied after entry 3")?;
    want_reads(b, &first, "between the takes")?;
    want_unread(b, "z", "between the takes")?;
    want(b.g.key_at(&b.chunks, 3, &mut out).is_none(), "between the takes, z's row 3 was not there")?;
    b.step(Input::Take);
    let second = [("x", 0, 5, obj(&[("a", 2), ("b", 3)])), ("w", 2, 8, longer), ("z", 3, 9, Value::Int(5))];
    want_reads(b, &second, "after the second take")?;
    want_unread(b, "y", "after the second take")?;
    let got = b.g.key_at(&b.chunks, 1, &mut out).map(<[u8]>::to_vec);
    want(got == Some(key("y")), &format!("after the second take, the row taken out keeps its key, not {got:?}"))?;
    apply(b, 4, 1, &batch(1, 10, &[Rec::Set("y", &[], Value::Int(11))]));
    let now = [
        ("x", 5, obj(&[("a", 2), ("b", 3)])),
        ("y", 10, Value::Int(11)),
        ("w", 8, second[1].3.clone()),
        ("z", 9, Value::Int(5)),
    ];
    want_rows(b, &now, "the rows as applied after entry 4")?;
    want_reads(b, &second, "between the second and third takes")?;
    want_unread(b, "y", "between the second and third takes")?;
    b.step(Input::Take);
    let mut third = second.to_vec();
    third.push(("y", 1, 10, Value::Int(11)));
    want_reads(b, &third, "after the third take")?;
    let recs = [Rec::Set("x", &[], Value::Int(1)), Rec::Set("v", &[], Value::Int(4)), Rec::Remove("y", &[])];
    apply(b, 5, 1, &batch(1, 11, &recs));
    b.step(Input::Ahead);
    want_taken(b, &[(0, 0, 11, None), (0, 4, 12, None), (2 | 32, 1, 13, None)], false, "a lean take made ahead")?;
    b.step(Input::Listen(true));
    apply(b, 6, 1, &batch(1, 14, &[Rec::Set("x", &[], Value::Int(2))]));
    want_reads(b, &third, "a listener after the take made ahead, x written again")?;
    b.step(Input::Taken);
    want_reads(b, &third, "its Taken, which a listener came across")?;
    b.step(Input::Take);
    let again = [(0, Some((5, bytes(&third[0].3)))), (1, Some((10, bytes(&third[3].3)))), (4, None)];
    want_reread(b, &[], &again, "the take after it")?;
    let fourth = [third[1].clone(), third[2].clone(), ("x", 0, 14, Value::Int(2)), ("v", 4, 12, Value::Int(4))];
    want_reads(b, &fourth, "after the take that read them again")?;
    want_unread(b, "y", "after the take that read them again")
}
