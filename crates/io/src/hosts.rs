//! The hosts' disk ids, kept in the root (spec/HEAL.md 2.1, "The table's
//! rows"; SHAPES 6.1), as `data/#log/<word>-hosts-<n>`.
//!
//! A host's peer id is made from its root's id (`names`), and only its
//! `HELLO` names that id. So the first member `HELLO` of each other host is
//! kept: a new file `<word>-hosts-<n>` with every host kept so far, written
//! whole and flushed, before the kernel thread that took the `HELLO` steps
//! it. With no room for it the server stops `disk-full`; one that cannot be
//! written for another reason, or flushed, condemns the root (SHELL 2.14).
//! A start reads them back from every `<word>-hosts-<n>` in `#log/` that
//! reads, of any word, with a record or not: each host's disk id from the
//! oldest such file that names it, by its modified time, so the first one
//! kept stands (spec/DISK.md 2.2). A root is at one address, so no two
//! hosts are kept with one disk id. Node takes them as `NodeOpts.disks`,
//! with their peer ids: a host heard once is a row from the start, and one
//! back with another disk id is a new peer (`raft-config.15`).

use std::io;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use rule::rule;
use wire::link::Role;

use crate::dir::{Files, Life};
use crate::disk::found;
use crate::lease::{live_now, Dials, Holder};
use crate::names::Cluster;
use crate::root::word_of;
use crate::segment::full;
use crate::Refused;

/// The record's first words (SHAPES 6.1); a reader takes no other.
const HEAD: &str = "fero-hosts 1";

/// The disk ids this dir keeps, one slot a host, in `hosts`' order.
#[derive(Debug)]
pub struct Kept {
    files: Files,
    names: Vec<[u8; 16]>,
    me: usize,
    /// This root's id.
    own: [u8; 16],
    held: Mutex<Held>,
}

#[derive(Debug)]
struct Held {
    disks: Vec<Option<[u8; 16]>>,
    /// The next file's `n` in this start.
    next: u64,
}

impl Kept {
    /// What the root of id `own` keeps of `cluster`'s hosts (the module's
    /// page), to keep more in `files`.
    ///
    /// # Errors
    /// `config` with the disk's words, for a file that cannot be read.
    pub fn open(cluster: &Cluster, files: Files, own: [u8; 16]) -> Result<Kept, Refused> {
        let names: Vec<[u8; 16]> = cluster.members.iter().map(|m| m.name).collect();
        let mut disks = vec![None; names.len()];
        let d = files.disk();
        let mut kept = Vec::new();
        for name in d.list(files.folder())? {
            let Some((w, n)) = name.split_once("-hosts-") else { continue };
            if word_of(w).is_none() || w.len() != 16 || n.parse::<u64>().is_err() {
                continue;
            }
            // A file gone meanwhile was another start's tidy: passed over.
            let Some(h) = found(d.open_read(&files.folder().join(&name)))? else { continue };
            let bytes = d.read_all(&h)?;
            if let Some(read) = read(&bytes, &names, cluster.me) {
                kept.push((d.modified_ns(&h)?, name, read));
            }
        }
        kept.sort_unstable();
        for (_, _, read) in kept {
            for (k, disk) in (0..).zip(read) {
                let _ = disk.is_some_and(|d| keep(&mut disks, k, d));
            }
        }
        Ok(Kept { files, names, me: cluster.me, own, held: Mutex::new(Held { disks, next: 0 }) })
    }

    /// Each host's disk id, where one is kept (`NodeOpts.disks`).
    #[must_use]
    pub fn disks(&self) -> Vec<Option<[u8; 16]>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner).disks.clone()
    }

    /// A link's `HELLO`, before a kernel thread takes it: a member's of a
    /// host with no disk id kept is kept, flushed. Every other, one from a
    /// server on this root too, is left to Node.
    ///
    /// # Errors
    /// `disk-full`, when there is no room for the file; `dir-held`, when it
    /// fails since another process took the dir; `dir-condemned`, when it
    /// cannot be written for another reason or flushed.
    pub fn hello(&self, body: &[u8]) -> Result<(), Refused> {
        let Ok(h) = wire::link::hello(body) else { return Ok(()) };
        let Some(k) = self.names.iter().position(|n| *n == h.member) else { return Ok(()) };
        if h.role != Role::Member || k == self.me || h.disk == self.own {
            return Ok(());
        }
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if !keep(&mut held.disks, k, h.disk) {
            return Ok(());
        }
        let name = self.files.name(&format!("hosts-{}", held.next));
        held.next += 1;
        let disk = self.files.disk();
        let why = |e: &io::Error| format!("the hosts file {name} could not be kept: {e}");
        // Once the record is gone, a make or flush that fails is put down
        // to it (`dir-lease.8`), not the disk.
        let bad = |e: io::Error| match self.files.lost() {
            true => self.files.taken(&format!("the hosts file {name} is not kept")),
            false => Refused::dir_condemned(self.files.condemn(&why(&e))),
        };
        // A flush that fails is never a full disk (`journal.12`).
        let unmade = |e: io::Error| if full(&e) { Refused::disk_full(why(&e)) } else { bad(e) };
        let h = self.files.create(&name).map_err(unmade)?;
        disk.write_all_at(&h, 0, line(&self.names, &held.disks).as_bytes()).map_err(unmade)?;
        disk.sync_all(&h).and_then(|()| self.files.sync()).map_err(bad)?;
        // A start whose record went still makes its own names, so a look
        // comes before the `HELLO` is stepped (`dir-lease.8`).
        match self.files.lost() {
            true => Err(self.files.taken(&format!("the hosts file {name} is not kept"))),
            false => Ok(()),
        }
    }
}

/// Refuses the start `life` of the root at `dir` while a live start there is
/// another place of its own `hosts` list: each place is a voter, and a root
/// is one (spec/DISK.md 2.12).
///
/// # Errors
/// `config`, naming both places and the root, or with the disk's words.
pub fn alone(cluster: &Cluster, life: &Life, dir: &Path, dials: Dials) -> Result<(), Refused> {
    let (files, record, mine) = (life.files(), life.lease().record(), cluster.mine());
    for name in files.disk().list(files.folder())? {
        if name.len() != 16 || word_of(&name).is_none() {
            continue;
        }
        let live = live_now(files.disk(), &record.who, dials, &files.folder().join(&name))?;
        let other = |h: &Holder| cluster.members.iter().any(|m| m.text == h.address && m.text != mine.text);
        if let Some(h) = live.filter(|h| rule!("dir-lease.19/hosts", other(h), off = false)) {
            return Err(Refused::config(format!(
                "hosts: {} and {} are both on the dir {}, which can be only one of a list's servers: give each a dir \
                 of its own",
                mine.text,
                h.address,
                dir.display()
            )));
        }
    }
    Ok(())
}

/// Host `k` is kept with `disk`, unless one is kept for it: whether it was.
/// Another host kept with it is as one never heard, since the root moved.
fn keep(disks: &mut [Option<[u8; 16]>], k: usize, disk: [u8; 16]) -> bool {
    if disks[k].is_some() {
        return false;
    }
    disks.iter_mut().filter(|d| **d == Some(disk)).for_each(|d| *d = None);
    disks[k] = Some(disk);
    true
}

fn hex(b: &[u8; 16]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 16]> {
    let mut out = [0u8; 16];
    if s.len() != 32 {
        return None;
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The record's line, with its end: each kept host, `<name>=<disk>`.
fn line(names: &[[u8; 16]], disks: &[Option<[u8; 16]>]) -> String {
    let mut s = String::from(HEAD);
    for (n, d) in names.iter().zip(disks) {
        if let Some(d) = d {
            s.push_str(&format!(" {}={}", hex(n), hex(d)));
        }
    }
    s.push('\n');
    s
}

/// A record's disk ids by host, if it reads: a name `hosts` does not give,
/// and this server's own, is left out.
fn read(bytes: &[u8], names: &[[u8; 16]], me: usize) -> Option<Vec<Option<[u8; 16]>>> {
    let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
    let mut words = text.strip_prefix(HEAD)?.split(' ');
    if words.next() != Some("") {
        return None;
    }
    let mut disks = vec![None; names.len()];
    for w in words {
        let (n, d) = w.split_once('=')?;
        let (n, d) = (unhex(n)?, unhex(d)?);
        if let Some(k) = names.iter().position(|x| *x == n).filter(|&k| k != me) {
            disks[k] = Some(d);
        }
    }
    Some(disks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_reads_back_and_a_torn_one_does_not() {
        let names = [[1; 16], [2; 16], [3; 16]];
        let disks = [None, Some([7; 16]), Some([8; 16])];
        let l = line(&names, &disks);
        assert_eq!(l, format!("{HEAD} {}={} {}={}\n", hex(&[2; 16]), hex(&[7; 16]), hex(&[3; 16]), hex(&[8; 16])));
        assert_eq!(read(l.as_bytes(), &names, 0), Some(disks.to_vec()));
        // This server's own, and a name not in `hosts`, are left out.
        assert_eq!(read(l.as_bytes(), &names, 2), Some(vec![None, Some([7; 16]), None]));
        assert_eq!(read(l.as_bytes(), &[[1; 16], [2; 16]], 0), Some(vec![None, Some([7; 16])]));
        for k in 0..l.len() {
            assert_eq!(read(&l.as_bytes()[..k], &names, 0), None, "cut at {k}");
        }
        assert_eq!(read(b"fero-hosts 2\n", &names, 0), None);
    }
}
