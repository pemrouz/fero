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
//! that holds the field. Where the new leaf has the old one's length, the
//! fold writes it over them with [`Place::write_at`], touching only the
//! words it covers. Every other write unpacks the value, runs `set_at` and
//! sets the whole value. So the row, the answer and each refusal are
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
use wire::edit::{leaf_span, remove_at, set_at, Edit, FieldPath, Leaf, Span};
use wire::num::{len32, len64};
use wire::value::by_value;
use wire::{Refused, Version};

use crate::big::Big;
use crate::place::Place;

/// The buffers a fold reuses: a value unpacked from a place's words, and
/// an edit's new row.
#[derive(Debug, Default)]
pub(crate) struct Buffers {
    value: Vec<u8>,
    edit: Vec<u8>,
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
    let done = rule!("fold-all.1", edit(place, big, buf, path, value), off = Ok(false));
    let Ok(same) = done else { return Folded::Nothing };
    // Off, a field write leaves the row's version as it was.
    let moved = rule!("row-version.1", v, off = place.applied());
    place.set_applied(moved, true);
    Folded::Moved { same }
}

/// Writes a field edit into the row's bytes, by `wire`'s edits: `Ok(true)`
/// when the row is as it was.
fn edit<'s>(
    place: &mut Place,
    big: &mut Big,
    buf: &mut Buffers,
    path: impl FieldPath<'s>,
    value: Option<&[u8]>,
) -> Result<bool, Refused> {
    let Buffers { value: unpacked, edit } = buf;
    edit.clear();
    let row = place.value(big, unpacked);
    let Some(new) = value else {
        if remove_at(row, path, edit)? == Edit::Same {
            return Ok(true);
        }
        place.set_value(big, edit);
        return Ok(false);
    };
    let over = match leaf_span(row, path, new)? {
        Span::Same => return Ok(true),
        Span::Leaf { start, len } if len == len64(new) => Some(start),
        Span::Leaf { .. } | Span::Copy => {
            if set_at(row, path, new, edit)? == Edit::Same {
                return Ok(true);
            }
            None
        }
    };
    match over {
        // The leaf's start is inside a value under 2^32 bytes.
        Some(start) => place.write_at(big, u32::try_from(start).unwrap_or(u32::MAX), new),
        None => place.set_value(big, edit),
    }
    Ok(false)
}
