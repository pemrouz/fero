//! The journal reader (spec/SHELL.md 2.5, "As built at H3"): it answers a
//! reopen's restore (`NodeOut.restores`, SHELL 2.6, "H4b's review fixes").
//!
//! It holds, after boot, the segments boot read (their folders read only,
//! each to where boot found its rows end), and lists this life's folder for
//! its own segments when it reads. A restore is every row from the
//! journal's first to the chain number Node asks, given once the durable
//! mark has reached it: as boot read them, then this life's own, in tape
//! kind 6's pieces, the last marked. Node takes the rows of the resource it
//! restores and passes over the rest. Each entry's batch is checked under
//! its own checksum, as boot checks it: a row head's checksum does not
//! cover the batch, and this life's own segments were never read before
//! (SHELL 2.5, "H3's review fixes").

use std::io;

use kernel::Restore;
use wire::Reader;

use crate::boot::{node_row, pieces, read_whole, whole, Booted, Piece, Span};
use crate::dir::{chain_of, Files, Retired};
use crate::segment::HEAD;

/// The journal reader of one life.
#[derive(Debug)]
pub struct JournalReader {
    retired: Vec<Retired>,
    spans: Vec<Span>,
    files: Files,
    /// This life's first chain number.
    next: u64,
    /// A piece's cap, in bytes of bodies.
    piece: u64,
}

impl JournalReader {
    /// The reader of this life: the folders boot read, what it read there,
    /// this life's folder, and the pieces' cap.
    #[must_use]
    pub fn new(retired: Vec<Retired>, booted: &Booted, files: Files, piece: u64) -> JournalReader {
        JournalReader { retired, spans: booted.spans.clone(), files, next: booted.start.next, piece }
    }

    /// Answers a restore, given the durable mark `mark`: every row up to
    /// `r.last`, in pieces.
    ///
    /// # Panics
    /// A restore past the mark is the caller's fault.
    ///
    /// # Errors
    /// The disk's error; `InvalidData` when a row the mark covers does not
    /// read, or its batch fails its checksum.
    pub fn restore(&self, r: &Restore, mark: u64) -> io::Result<Vec<Piece>> {
        assert!(
            r.last <= mark,
            "io: a restore to chain {} past the durable mark {mark} is the caller's fault (spec/SHELL.md 2.5)",
            r.last
        );
        let mut rows = Vec::new();
        for span in &self.spans {
            if span.first > r.last {
                break;
            }
            let f = &self.retired[span.folder];
            let file = f.open(&span.name)?;
            let bytes = read_whole(f, &file)?;
            take(&bytes, span.first, span.last.min(r.last), &mut rows)?;
        }
        if r.last >= self.next {
            let mut own: Vec<(u64, String)> = self
                .files
                .list()?
                .into_iter()
                .filter_map(|n| chain_of(&n, self.files.epoch()).map(|c| (c, n)))
                .collect();
            own.sort_unstable();
            for (k, (n, name)) in own.iter().enumerate() {
                if *n > r.last {
                    break;
                }
                let end = own.get(k + 1).map_or(r.last, |(m, _)| (m - 1).min(r.last));
                let h = self.files.open_read(name)?;
                let bytes = self.files.disk().read_all(&h)?;
                take(&bytes, *n, end, &mut rows)?;
            }
        }
        let first = rows.first().map_or(1, |row: &kernel::Row| row.chain);
        let whole =
            (first..).zip(&rows).all(|(c, row)| row.chain == c) && rows.last().is_none_or(|l| l.chain == r.last);
        if !whole {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the journal's rows up to chain {} do not read whole", r.last),
            ));
        }
        Ok(pieces(rows, self.piece))
    }
}

/// The rows of one segment's bytes from chain `from` to `to`, appended.
fn take(bytes: &[u8], from: u64, to: u64, rows: &mut Vec<kernel::Row>) -> io::Result<()> {
    let mut r = Reader::new(bytes.get(usize::try_from(HEAD).unwrap_or(45)..).unwrap_or_default());
    let mut next = from;
    while next <= to {
        match r.journal_row() {
            Ok(row) if row.chain == next && whole(&row) => {
                rows.push(node_row(&row).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?);
                next += 1;
            }
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, format!("chain {next} does not read"))),
        }
    }
    Ok(())
}
