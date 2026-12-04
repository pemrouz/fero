//! The log-end facts of a key (DESIGN 2.2, 2.5): what the judge reads of
//! a row, as it will stand once every record judged so far is applied.
//!
//! A key's facts are its place's log-end version and presence, `ve` and
//! `pe` (`writer-judging.1`); else, for a key judged with no place yet, the
//! overlay's (`fold-all.2`); else (0, 0) and not there. A remove reads
//! presence at the log end too (`judged-writes.4`).
//!
//! **One probe.** The judge's warming found each ask's first index entry
//! with the key's hash before any ask was judged. When that entry holds the
//! key, it is the find; when the warming found no entry and the index has
//! not changed since, its hole is the find. Only a key that shares its hash
//! with another, or a miss after an earlier ask of the same step put a key
//! in the index, finds again (CP3).
use rule::rule;
use wire::Version;

use crate::big::Big;
use crate::chunks::Chunks;
use crate::index::{Hole, Id, Index};
use crate::overlay::Overlay;
use crate::place::KeyWords;

/// Where a key's facts were found.
#[derive(Clone, Copy, Debug)]
pub(crate) enum At {
    /// Its place.
    Row(u32),
    /// The overlay, by id.
    Overlay(u32),
    /// Nowhere: where it goes in the key index.
    Hole(Hole),
}

/// A key's log-end facts, and where they were found.
#[derive(Clone, Copy, Debug)]
pub(crate) struct End {
    pub(crate) version: Version,
    pub(crate) here: bool,
    pub(crate) at: At,
    /// Whether the version read differs from the place's applied one.
    #[cfg_attr(not(feature = "tally"), allow(dead_code))]
    pub(crate) differs: bool,
    /// How many finds of the key index it took beyond the warming's: 0 or
    /// 1.
    #[cfg_attr(not(feature = "tally"), allow(dead_code))]
    pub(crate) finds: u32,
}

/// What the facts are read from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Store<'s> {
    pub(crate) chunks: &'s Chunks,
    pub(crate) big: &'s Big,
    pub(crate) index: &'s Index,
    pub(crate) overlay: &'s Overlay,
}

/// Whether the index entry `id` holds `key`. Off, the overlay is not
/// looked at, so a key with no place yet looks never written (the
/// leader-path page's plant M1o).
fn holds(s: Store<'_>, id: Id, key: &KeyWords<'_>) -> bool {
    match id {
        Id::Row(r) => s.chunks.place(r).key_is(s.big, key),
        Id::Overlay(o) => rule!("fold-all.2", s.overlay.key_is(o, key.key()), off = false),
    }
}

/// The log-end facts of `key`, whose hash is `hash`, given what the
/// warming found for it. `remove`: the ask removes, so presence is read for
/// a remove.
pub(crate) fn end_of(s: Store<'_>, hash: u32, key: &KeyWords<'_>, warm: Result<Id, Hole>, remove: bool) -> End {
    let (found, finds) = match warm {
        Ok(id) if holds(s, id, key) => (Ok(id), 0),
        Err(hole) if s.index.fresh(&hole) => (Err(hole), 0),
        _ => (s.index.find(hash, |id| holds(s, id, key)), 1),
    };
    match found {
        Ok(Id::Row(r)) => {
            let p = s.chunks.place(r);
            // The version and presence at the log end. Off, the applied
            // ones, for every read (the leader-path page's plant M1).
            let version = rule!("writer-judging.1", p.end(), off = p.applied());
            let here = rule!("writer-judging.1", p.here_at_end(), off = p.here_applied());
            // A remove reads presence at the log end too. Off, the applied
            // one (plant M1p).
            let here = if remove { rule!("judged-writes.4", here, off = p.here_applied()) } else { here };
            End { version, here, at: At::Row(r), differs: version != p.applied(), finds }
        }
        Ok(Id::Overlay(o)) => {
            let (version, here) = s.overlay.end(o);
            End { version, here, at: At::Overlay(o), differs: false, finds }
        }
        Err(hole) => End { version: Version::ZERO, here: false, at: At::Hole(hole), differs: false, finds },
    }
}

/// The log-end facts a change leaves on a key that was `here`, stamped
/// `v`: a whole-row set leaves it there; a whole remove leaves it gone; a
/// field write or a field remove leaves it there. `None` when the change
/// leaves nothing: a field change or a remove on a key not there.
pub(crate) fn after(here: bool, whole: bool, remove: bool, v: Version) -> Option<(Version, bool)> {
    match (whole, remove) {
        (true, false) => Some((v, true)),
        (true, true) | (false, _) => here.then_some((v, !(whole && remove))),
    }
}
