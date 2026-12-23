//! The fold: one committed change applied to the place of its row
//! (DESIGN 2.2, 2.3; `fold-all.1`, `row-version.1`).
//!
//! A server's fold and a client's `data` lane must give the same row
//! (`fold-all.1`), so a field write or a field remove runs `wire`'s edits,
//! which copy `data` 5's laws (DESIGN 3.6). The version moves even when the
//! value does not: a write that leaves the row as it was still moves its
//! version, and its notice says so (`row-version.1`; SHAPES 10.6).
//!
//! **A field write in place** (DESIGN 2.3). `wire::edit::leaf_span` makes
//! `set_at`'s own checks, in its order, then says where the old leaf's
//! bytes sit in the row, but only where every step walks into an object
//! that holds the field. There `set_at`'s row is the old one with those
//! bytes replaced, at any length. Where the new leaf has the old one's
//! length, the fold writes it over them with [`Place::write_at`], touching
//! only the words it covers. Where it has another length, the fold splices
//! it in, with no second walk of the path. Every other write runs `set_at`
//! and sets the whole value. So the row, the answer and each refusal are
//! `set_at`'s.
//!
//! **What changes nothing.** A field write, a field remove or a whole
//! remove on a row that is not there changes nothing, not even its
//! version, as on a client, where such a record finds no row. So does a
//! field edit that `wire` refuses (an array's item removed, a step by an
//! inherited name, a row nested past 60): `data` 5's lane rejects a record
//! whose edit throws, and applies the others, so a client's row and its
//! version stay as they were too *(reasoned: `data` 5's `seam/index.ts`,
//! `lane`, at `92b96c9`)*. Such a record makes no notice.

use alloc::vec::Vec;

use rule::rule;
use wire::edit::{leaf_span, remove_at, set_at, set_each, EachRoom, Edit, FieldPath, Leaf, Span};
use wire::num::{ix64, len32, len64};
use wire::value::by_value;
use wire::{Refused, Version};

use crate::big::Big;
use crate::place::Place;

/// The buffers a fold reuses: a value unpacked from a place's words, an
/// edit's new row, and the room a run's one pass works in, which keeps
/// what each set of the run did.
#[derive(Debug, Default)]
pub(crate) struct Buffers {
    value: Vec<u8>,
    edit: Vec<u8>,
    each: EachRoom,
}

impl Buffers {
    /// Their room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        crate::tally::cap(&self.value) + crate::tally::cap(&self.edit) + self.each.room()
    }
}

/// What a fold did to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Folded {
    /// The record changed nothing, not even the version: it makes no
    /// notice.
    Nothing,
    /// The version moved. `same` when the row's bytes are as they were.
    Moved { same: bool },
}

/// How a field edit went into a row's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// The row is as it was.
    Same,
    /// The new leaf written over the old one's bytes, of its length.
    Over,
    /// The new leaf, of another length, spliced in where the old one was.
    Spliced,
    /// A new row made by `set_at` or `remove_at`, set whole.
    Whole,
}

/// Folds a change read strictly, at version `v`, into `place`, the place of
/// its row: `value` at the field `path`, or a remove at `path` when
/// `value` is none. A whole-row set makes the row there; a whole remove
/// takes it out, keeping the place and its key (`row-store.7` is slice
/// 3). The fold takes the path and the value apart from their change, so
/// that a tail row's spans can feed it too (DESIGN 2.6).
///
/// A whole-row set leaves the row as it was when the row is there and its
/// whole value is the value set, by `Object.is`, as `data` 5's lane reads
/// it (SHAPES 10.6): only a value held by value can be, a null, a boolean,
/// a number or a text. An object set over an equal one is a change, as at
/// a leaf, and a set that makes the row never leaves it as it was.
pub(crate) fn fold<'s>(
    place: &mut Place,
    big: &mut Big,
    buf: &mut Buffers,
    path: impl FieldPath<'s>,
    value: Option<&[u8]>,
    v: Version,
) -> Folded {
    if path.step_count() == 0 {
        let same = match value {
            Some(value) => {
                // Only a value of the old one's length can be it, so most
                // sets read nothing back.
                let same = place.here_applied()
                    && by_value(value)
                    && len32(value) == Some(place.value_len())
                    && Leaf::Value(place.value(big, &mut buf.value)).is(value);
                if !same {
                    place.set_value(big, value);
                }
                place.set_applied(v, true);
                same
            }
            None if place.here_applied() => {
                place.set_value(big, &[]);
                place.set_applied(v, false);
                false
            }
            None => return Folded::Nothing,
        };
        return Folded::Moved { same };
    }
    if !place.here_applied() {
        return Folded::Nothing;
    }
    // Off, the field edit is skipped: the row keeps its bytes, and its
    // version moves as for a change (X7's kernel form, DESIGN 4.1).
    let done = rule!("fold-all.1", edit(place, big, buf, path, value), off = Ok(Way::Whole));
    let Ok(way) = done else { return Folded::Nothing };
    // Off, a field write leaves the row's version as it was.
    let moved = rule!("row-version.1", v, off = place.applied());
    place.set_applied(moved, true);
    Folded::Moved { same: way == Way::Same }
}

/// Folds a run of field sets, each one text step deep and each its own
/// record, into `place`, the place of their row, which is there, in one
/// pass (spec/SURFACE.md 5.14): `sets` gives each set's name and value, in
/// the records' order. `wire::edit::set_each` reads the row once and
/// writes the row that `set_at` of each set in turn gives, which is set
/// into the place once; it moves no version. Gives how many sets it took:
/// `Ok` when it wrote them, after which [`run_set`] gives each record's own
/// fold, in turn; `Err` when the row is not an object read strictly, and
/// the place is as it was: the caller folds each record by [`fold`].
pub(crate) fn fold_run<'v>(
    place: &mut Place,
    big: &mut Big,
    buf: &mut Buffers,
    sets: impl IntoIterator<Item = (&'v [u8], &'v [u8])>,
) -> Result<u32, u32> {
    let Buffers { value: unpacked, edit, each } = buf;
    edit.clear();
    let (taken, done) = set_each(place.value(big, unpacked), sets, each, edit);
    match done {
        Some(Edit::Changed) => place.set_value(big, edit),
        Some(Edit::Same) => {}
        None => return Err(taken),
    }
    Ok(taken)
}

/// The fold of set `i` of the run [`fold_run`] folded last, the record of
/// version `v`, into `place`, whose row the run has written already: what
/// [`fold`] of that record alone, after the records of the run before it,
/// gives. A set `set_at` refuses changes nothing; any other moves the
/// version, and leaves the row as it was when its field was as it sets it.
pub(crate) fn run_set(place: &mut Place, buf: &Buffers, i: u32, v: Version) -> Folded {
    let Some(did) = buf.each.did(i) else { return Folded::Nothing };
    place.set_applied(v, true);
    Folded::Moved { same: did == Edit::Same }
}

/// Writes a field edit into the row's bytes, by `wire`'s edits, and says
/// how.
fn edit<'s>(
    place: &mut Place,
    big: &mut Big,
    buf: &mut Buffers,
    path: impl FieldPath<'s>,
    value: Option<&[u8]>,
) -> Result<Way, Refused> {
    let Buffers { value: unpacked, edit, .. } = buf;
    edit.clear();
    let row = place.value(big, unpacked);
    let Some(new) = value else {
        if remove_at(row, path, edit)? == Edit::Same {
            return Ok(Way::Same);
        }
        place.set_value(big, edit);
        return Ok(Way::Whole);
    };
    match leaf_span(row, path, new)? {
        Span::Same => Ok(Way::Same),
        Span::Leaf { start, len } if len == len64(new) => {
            // The leaf's start is inside a value under 2^32 bytes.
            place.write_at(big, u32::try_from(start).unwrap_or(u32::MAX), new);
            Ok(Way::Over)
        }
        Span::Leaf { start, len } => {
            // `set_at`'s row: the old one with the leaf's bytes replaced.
            let (start, end) = (ix64(start), ix64(start + len));
            edit.extend_from_slice(&row[..start]);
            edit.extend_from_slice(new);
            edit.extend_from_slice(&row[end..]);
            place.set_value(big, edit);
            Ok(Way::Spliced)
        }
        Span::Copy => {
            if set_at(row, path, new, edit)? == Edit::Same {
                return Ok(Way::Same);
            }
            place.set_value(big, edit);
            Ok(Way::Whole)
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec::Vec;

    use wire::edit::{remove_at, set_at, Edit, Step};
    use wire::value::{put_value, Value};
    use wire::{Refused, Version};

    use super::{edit, Buffers, Way};
    use crate::big::Big;
    use crate::place::Place;

    /// One field edit on a place that holds `row`: how it went, the bytes
    /// the place holds after it, and the row `wire`'s edits give.
    fn edited(row: &[u8], path: &[Step<'_>], new: Option<&[u8]>) -> (Result<Way, Refused>, Vec<u8>, Vec<u8>) {
        #[cfg(feature = "switch")]
        rule::switch_all_on();
        let (mut big, mut place, mut buf) = (Big::new(), Place::EMPTY, Buffers::default());
        let v = Version::new(0, 1).unwrap();
        place.make(&mut big, b"k", row, v, (v, true));
        let way = edit(&mut place, &mut big, &mut buf, path, new);
        let mut held = Vec::new();
        let held = place.value(&big, &mut held).to_vec();
        let mut out = Vec::new();
        let wanted = match new {
            Some(new) => set_at(row, path, new, &mut out),
            None => remove_at(row, path, &mut out),
        };
        let wanted = if wanted == Ok(Edit::Changed) { out } else { row.to_vec() };
        (way, held, wanted)
    }

    /// A field path, the value written there or none for a remove, and
    /// the way the edit should go.
    type Case<'a> = (&'a [Step<'a>], Option<&'a [u8]>, Way);

    fn enc(v: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        put_value(&mut out, v);
        out
    }

    /// Each way a field edit can go, short row and long, each leaving the
    /// bytes `wire`'s edits give: a leaf of the old one's length is written
    /// over it in place, one of another length is spliced in, and a write
    /// through a field not there, or a remove, makes a new row.
    #[test]
    fn each_field_edit_goes_its_own_way() {
        let (a, d, z) = ([Step::Text("a")], [Step::Text("d")], [Step::Text("z")]);
        let bc = [Step::Text("b"), Step::Text("c")];
        let (three, xy) = (enc(&Value::Int(3)), enc(&Value::Text(String::from("xy"))));
        let one = enc(&Value::Int(1));
        let inner = Value::Object([(String::from("c"), Value::Int(2))].into());
        let mut fields = alloc::vec![(String::from("a"), Value::Int(1)), (String::from("b"), inner)];
        let short = enc(&Value::Object(fields.clone()));
        fields.extend((0..30).map(|k| (alloc::format!("f{k}"), Value::Int(k))));
        let long = enc(&Value::Object(fields));
        assert!(short.len() < 88 && long.len() > 88);
        for row in [short, long] {
            let cases: [Case<'_>; 6] = [
                (&a, Some(&three), Way::Over),
                (&bc, Some(&xy), Way::Spliced),
                (&a, Some(&one), Way::Same),
                (&d, Some(&one), Way::Whole),
                (&a, None, Way::Whole),
                (&z, None, Way::Same),
            ];
            for (path, new, want) in cases {
                let (way, held, wanted) = edited(&row, path, new);
                assert_eq!(way, Ok(want), "{path:?} {new:?} on {} bytes", row.len());
                assert_eq!(held, wanted, "{path:?} {new:?} on {} bytes", row.len());
            }
            let (way, held, _) = edited(&row, &[Step::Text("toString")], Some(&one));
            assert_eq!((way, held), (Err(Refused::Inherited), row.clone()));
        }
    }
}
