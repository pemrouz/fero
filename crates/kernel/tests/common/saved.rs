//! A group's save in the tests: a cut's rows read a piece at a time,
//! `wire`'s own file of them and of the cut's tables, and a file loaded
//! into a new group. Every file is written and read by `wire`, never by
//! hand.

use kernel::snap::{Cut, Load, Piece, Size};
use kernel::{Chunks, Group, GroupOpts};
use wire::file::Header;
use wire::snapshot::{read, seal, Extra, Head, Own, Row, Rows, Writer};
use wire::tape;
use wire::Version;

/// One row of a cut, owned: its key, version and bytes, and its end and
/// its tie.
pub type Owned = (Vec<u8>, Version, Vec<u8>, Extra);

/// The rows of `p`, put after `rows`.
pub fn keep(p: &Piece, rows: &mut Vec<Owned>) {
    rows.extend(p.rows().map(|(r, x)| (r.key.to_vec(), r.version, r.bytes.to_vec(), x)));
}

/// One piece of `cut` more, its rows put after `rows`: whether it was the
/// last.
pub fn piece(cut: &mut Cut, g: &Group, c: &Chunks, size: Size, rows: &mut Vec<Owned>) -> bool {
    let mut p = Piece::new();
    let done = cut.piece(g, c, size, &mut p);
    keep(&p, rows);
    done
}

/// The file of a cut that is done: its `rows`, as its pieces gave them,
/// and its tables, its index of term `term`.
pub fn file(o: &GroupOpts, cut: Cut, term: u64, rows: &[Owned]) -> Vec<u8> {
    let (index, offset, t) = (cut.index(), cut.offset(), cut.into_tables());
    let head = Head {
        header: Header { epoch: 1, member: [9; 16] },
        own: Own::default(),
        group: tape::Group { resource: o.resource, group: o.group },
        index,
        term,
        offset,
        voters: &[1, 2, 3],
        learners: &[],
        config_at: 0,
        cursor: t.cursor(),
    };
    let mut out = Vec::new();
    let mut w = Writer::new(&mut out, &head);
    for (key, version, bytes, x) in rows {
        w.row(&mut out, &Row { key, version: *version, bytes }, x);
    }
    let sealed = t.end(w, &mut out);
    seal(&mut out, &sealed);
    out
}

/// The file of `g`, cut whole in pieces of `size`, its applied index of
/// term `term`.
pub fn save(g: &Group, c: &Chunks, term: u64, size: Size) -> Vec<u8> {
    let (mut cut, mut rows) = (Cut::open(g), Vec::new());
    while !piece(&mut cut, g, c, size, &mut rows) {}
    file(&g.opts(), cut, term, &rows)
}

/// Loads the file `bytes` into the new group `g`, a piece of `size` a
/// step: how many steps it took, or what the file's reader found.
pub fn load(g: &mut Group, c: &mut Chunks, bytes: &[u8], size: Size, told: bool) -> Result<u32, String> {
    let s = read(bytes).map_err(|e| format!("the snapshot does not read: {e:?}"))?;
    let mut load = Load::begin(g, &s.head, told);
    let mut rows = Rows::new(s.rows);
    let mut steps = 1;
    while !load.piece(g, c, &mut rows, size) {
        steps += 1;
        if steps > 10_000_000 {
            return Err("a load that never ends".into());
        }
    }
    load.end(g, c, &s.tables);
    Ok(steps)
}
