//! A group's saved rows (spec/DISK.md 2.7): the file `rows/rows-<n>-<word>-<index>`
//! in its folder (SHAPES 9), or `came-` with the same for rows that came from
//! another server (2.15), as a take and a restore read it.
//!
//! A take reads a file's head alone ([`SavedRows::find`]): the mark says from
//! which line it reads the log. The restore that follows has the kernel load
//! the file a run at a time ([`Cursor`]): the head, whole blocks of rows,
//! the tables, each checked by `wire` before the kernel has it, so a large
//! file is never held whole.

use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kernel::saves::{HEAD, ROWS, TABLES};
use wire::num::{ix64, len64};
use wire::snapshot::{self, Bad, RowBlocks, BLOCK};
use wire::start::{Range, Saved, Start};
use wire::tape::Group;

use crate::disk::{found, shown, Disk, Handle};
use crate::lease::Error;
use crate::ranges::{within, Lack, Place};
use crate::read::{head_of, Head, Refusal};
use crate::root::{word_name, word_of};
use crate::Refused;

/// The folder, in a group's, of its saved rows.
pub const FOLDER: &str = "rows";

/// The bytes a file's head is first read by; a longer head is read again by
/// twice as many.
const FIRST: usize = 64 << 10;

/// Why a file is refused whose head says another word, group or index than
/// its name and its folder, or another term than its `start`.
const OTHER: &str = "it is another's";

/// The name of a file of a copy's own rows.
#[must_use]
pub fn name(s: &Saved) -> String {
    format!("rows-{}-{}-{}", s.hold, word_name(s.word), s.index)
}

/// The name of one that came from another server (DISK 2.15): the group's log
/// here begins after it.
#[must_use]
pub fn came(s: &Saved) -> String {
    format!("came-{}-{}-{}", s.hold, word_name(s.word), s.index)
}

/// What the name of a rows file says, its term not known; none for a side
/// name of one being written.
fn named(name: &str) -> Option<Saved> {
    let mut parts = name.strip_prefix("rows-").or_else(|| name.strip_prefix("came-"))?.split('-');
    let (hold, word, index) = (parts.next()?.parse().ok()?, word_of(parts.next()?)?, parts.next()?.parse().ok()?);
    parts.next().is_none().then_some(Saved { hold, word, index, term: 0 })
}

/// A group's saved rows, as the head of their file says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRows {
    /// The group.
    pub group: Group,
    /// The file, as a `start` names it.
    pub file: Saved,
    /// Its path.
    pub path: PathBuf,
    /// Its mark: every line of the group up to this chain number of its
    /// word's log is in the rows, or a later one cut it.
    pub mark: u64,
    /// The offset of the last record in the rows, 0 for none.
    pub offset: u64,
    /// The file's size.
    pub bytes: u64,
}

impl SavedRows {
    /// The rows `file` of `group`, whose folder is `folder`, in the root of
    /// id `member`.
    pub(crate) fn find(
        d: &dyn Disk,
        folder: &Path,
        file: Saved,
        group: Group,
        member: [u8; 16],
    ) -> Result<SavedRows, Lack> {
        let read = |name| SavedRows::read(d, folder.join(FOLDER).join(name), file, group, member);
        let rows = match read(name(&file)) {
            Err(Lack::Missing(own)) => read(came(&file)).map_err(|e| match e {
                Lack::Missing(_) => Lack::Missing(own),
                e => e,
            }),
            read => read,
        }?;
        if rows.file.term != file.term {
            return Err(unread(&rows.path, &OTHER).into());
        }
        Ok(rows)
    }

    /// The last rows that came from another server and replaced the copy here,
    /// of those up to the saved rows that `s`, its newest `start`, names: of
    /// its `lines`, those up to their mark are no part of the group's log
    /// (DISK 2.15). None for a copy never replaced.
    pub(crate) fn base(
        d: &dyn Disk,
        folder: &Path,
        (s, lines): (&Start, &[Range]),
        group: Group,
        member: [u8; 16],
    ) -> Result<Option<SavedRows>, Lack> {
        let Some(newest) = s.saved else { return Ok(None) };
        let names = found(d.list(&folder.join(FOLDER)))?.unwrap_or_default();
        let came = names.iter().filter(|name| name.starts_with("came-")).filter_map(|name| named(name));
        let Some(file) = came.filter(|f| f.index <= newest.index).max_by_key(|f| (f.index, f.hold)) else {
            return Ok(None);
        };
        let rows = SavedRows::read(d, folder.join(FOLDER).join(self::came(&file)), file, group, member)?;
        Ok(lines.iter().any(|r| within(r, rows.place())).then_some(rows))
    }

    /// The rows in the file at `path`, whose name says `file`, its term apart.
    pub(crate) fn read(
        d: &dyn Disk,
        path: PathBuf,
        file: Saved,
        group: Group,
        member: [u8; 16],
    ) -> Result<SavedRows, Lack> {
        let read = found(d.open_read(&path)).and_then(|h| h.map(|h| Ok((begins(d, &h)?, d.size(&h)?))).transpose());
        let Some((bytes, size)) = read.map_err(|e| unread(&path, &e))? else { return Err(Lack::missing(&path)) };
        if head_of(&bytes, snapshot::FILE_KIND, snapshot::FILE_VERSION) == Head::Other {
            return Err(Refusal::Version(shown(&path).display().to_string()).named().into());
        }
        let (h, _) = snapshot::head(&bytes).map_err(|e| unread(&path, &format_args!("{e:?}")))?;
        if (h.header.epoch, h.header.member, h.group, h.index) != (file.word, member, group, file.index) {
            return Err(unread(&path, &OTHER).into());
        }
        let file = Saved { term: h.term, ..file };
        Ok(SavedRows { group, file, path: shown(&path), mark: h.own.mark, offset: h.offset, bytes: size })
    }

    /// Each slot's last change in the rows, as `(slot, sequence)`, the slots
    /// rising.
    pub(crate) fn places(&self, d: &dyn Disk) -> Result<Vec<(u16, u64)>, Error> {
        let bytes = d.open_read(&self.path).and_then(|h| begins(d, &h)).map_err(|e| unread(&self.path, &e))?;
        let (head, _) = snapshot::head(&bytes).map_err(|e| unread(&self.path, &format_args!("{e:?}")))?;
        Ok(head.cursor.map(|(slot, v)| (slot, v.seq())).collect())
    }

    /// The line its mark names.
    pub(crate) const fn place(&self) -> Place {
        (self.file.word, self.mark)
    }
}

/// Every rows file of `group`, whose folder is `folder`, and its bytes, for a
/// replay of a server start that may have loaded it ([`crate::tape::Trace`]).
///
/// # Errors
/// The disk's; `InvalidData` for one that does not read.
pub(crate) fn all(d: &dyn Disk, folder: &Path, group: Group) -> io::Result<Vec<(SavedRows, Vec<u8>)>> {
    let mut out = Vec::new();
    for name in found(d.list(&folder.join(FOLDER)))?.unwrap_or_default() {
        let Some(file) = named(&name) else { continue };
        let path = folder.join(FOLDER).join(&name);
        let h = d.open_read(&path)?;
        let bytes = part(d, &h, 0, ix64(d.size(&h)?))?;
        let (head, _) = snapshot::head(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e:?}", path.display())))?;
        let file = Saved { term: head.term, ..file };
        let rows = SavedRows { group, file, path, mark: head.own.mark, offset: head.offset, bytes: len64(&bytes) };
        out.push((rows, bytes));
    }
    Ok(out)
}

/// The refusal of the rows file at `path`, which does not read: its table is
/// broken, and no other (DISK 2.3).
fn unread(path: &Path, why: &dyn Display) -> Error {
    Refused::journal_unreadable(format!("{} does not read: {why}", shown(path).display())).into()
}

/// The file's first bytes, its head whole in them if it has one.
pub(crate) fn begins(d: &dyn Disk, h: &Handle) -> io::Result<Vec<u8>> {
    let mut room = FIRST;
    loop {
        let bytes = part(d, h, 0, room)?;
        let short = matches!(snapshot::head(&bytes), Err(Bad::Field(wire::Refused::PastEnd)));
        if !short || bytes.len() < room {
            return Ok(bytes);
        }
        room *= 2;
    }
}

/// The file's bytes from `at`, `room` of them or up to its end.
pub(crate) fn part(d: &dyn Disk, h: &Handle, mut at: u64, room: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; room];
    let mut got = 0;
    while let Some(rest) = bytes.get_mut(got..).filter(|rest| !rest.is_empty()) {
        match d.read_at(h, at, rest)? {
            0 => break,
            n => (got, at) = (got + n, at + len64(rest.get(..n).unwrap_or_default())),
        }
    }
    bytes.truncate(got);
    Ok(bytes)
}

/// A run of a rows file, checked: what one `NodeIn::Load` gives Node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// Which part of the file it is (`kernel::saves::HEAD`, `ROWS`,
    /// `TABLES`).
    pub part: u8,
    /// Its first byte's place in the file.
    pub at: u64,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// Where the load of a rows file stands: the next run's place, and what
/// checks it.
#[derive(Clone, Debug)]
pub struct Cursor {
    /// The rows.
    pub rows: Arc<SavedRows>,
    /// The number of this start's hold of the group, for whose copy they are
    /// loaded.
    pub hold: u64,
    /// Whether the copy lacks the rows, and not their head alone.
    whole: bool,
    at: u64,
    next: Next,
}

/// The part the next run is of: its file open, once its head was read.
#[derive(Clone, Debug)]
enum Next {
    Head,
    Rows(Arc<Handle>, Box<RowBlocks>),
    Tables(Arc<Handle>, u64),
}

impl Cursor {
    /// At the first run of `rows`' file, for a copy held by hold `hold`
    /// that has applied the entries to `applied`.
    #[must_use]
    pub fn new(rows: Arc<SavedRows>, hold: u64, applied: u64) -> Cursor {
        let whole = rows.file.index > applied;
        Cursor { rows, hold, whole, at: 0, next: Next::Head }
    }

    /// The next run, and where the one after it is; none after the last. A
    /// run of rows is the blocks that `most` bytes hold, one at least.
    ///
    /// # Errors
    /// `journal-unreadable` for a file that is not there or does not read.
    pub fn run(&self, d: &dyn Disk, most: u64) -> Result<(Run, Option<Cursor>), Error> {
        let bad = |why: &dyn Display| unread(&self.rows.path, why);
        let io = |e: io::Error| bad(&e);
        let (part_, bytes, next) = match &self.next {
            Next::Head => {
                let h = Arc::new(d.open_read(&self.rows.path).map_err(io)?);
                let mut bytes = begins(d, &h).map_err(io)?;
                let (blocks, len) = {
                    let (head, len) = snapshot::head(&bytes).map_err(|e| bad(&format_args!("{e:?}")))?;
                    (Box::new(RowBlocks::new(&head)), len)
                };
                bytes.truncate(ix64(len));
                (HEAD, bytes, self.whole.then_some(Next::Rows(h, blocks)))
            }
            Next::Rows(h, blocks) => {
                let mut room = ix64(most.saturating_add(BLOCK));
                let (bytes, blocks, ended) = loop {
                    let mut bytes = part(d, h, self.at, room).map_err(io)?;
                    let mut blocks = blocks.clone();
                    let (len, ended) = blocks.take(&bytes).map_err(|e| bad(&format_args!("{e:?}")))?;
                    if len > 0 {
                        bytes.truncate(ix64(len));
                        break (bytes, blocks, ended);
                    }
                    if bytes.len() < room {
                        return Err(bad(&"its rows do not end"));
                    }
                    room *= 2;
                };
                let next =
                    if ended { Next::Tables(Arc::clone(h), blocks.count()) } else { Next::Rows(Arc::clone(h), blocks) };
                (ROWS, bytes, Some(next))
            }
            Next::Tables(h, rows) => {
                let room = d.size(h).map_err(io)?.saturating_sub(self.at);
                let bytes = part(d, h, self.at, ix64(room)).map_err(io)?;
                snapshot::tables(&bytes, *rows).map_err(|e| bad(&format_args!("{e:?}")))?;
                (TABLES, bytes, None)
            }
        };
        let at = self.at + len64(&bytes);
        let next = next.map(|next| Cursor { rows: Arc::clone(&self.rows), at, next, ..*self });
        Ok((Run { part: part_, at: self.at, bytes }, next))
    }
}
