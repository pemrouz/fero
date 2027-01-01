//! The disk seam's real form (`io::disk`): what each call of [`Disk`]
//! does on the file system under the system's temporary folder.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use io::disk::*;

/// A fresh empty folder under the system's temporary folder.
fn scratch() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("io-disk-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The free count is the file system's: a file reserved whole takes
/// its blocks out of it (spec/HEAL.md 2.11).
#[test]
fn a_reserved_file_takes_its_blocks_out_of_the_free_count() {
    let d = RealDisk;
    let h = d.create_new(&scratch().join("f")).unwrap();
    let before = d.free(&h).unwrap();
    d.reserve(&h, 64 << 20).unwrap();
    let after = d.free(&h).unwrap();
    assert!(before > 0 && after + (32 << 20) < before, "free {before}, then {after}");
}

#[test]
fn a_new_file_is_new_and_takes_writes_anywhere() {
    let d = RealDisk;
    let dir = scratch();
    let p = dir.join("f");
    let h = d.create_new(&p).unwrap();
    assert_eq!(d.create_new(&p).unwrap_err().kind(), ErrorKind::AlreadyExists);
    d.write_all_at(&h, 0, b"hello").unwrap();
    d.write_all_at(&h, 10, b"world").unwrap();
    d.sync_data(&h).unwrap();
    d.sync_all(&h).unwrap();
    assert_eq!(d.size(&h).unwrap(), 15);
    assert_eq!(d.size_of(&p).unwrap(), 15);
    let r = d.open_read(&p).unwrap();
    let mut buf = [0u8; 5];
    assert_eq!(d.read_at(&r, 10, &mut buf).unwrap(), 5);
    assert_eq!(&buf, b"world");
    assert_eq!(d.read_all(&r).unwrap(), b"hello\0\0\0\0\0world");
    assert_eq!(d.read_small(&p).unwrap().len(), 15);
    assert_eq!(h.path(), p.as_path());
    fs::remove_dir_all(dir).unwrap();
}

/// A flush through a handle opened to read only passes: `fdatasync`
/// needs an open file of any mode (SHELL 2.5).
#[test]
fn a_flush_through_a_read_only_handle_passes() {
    let d = RealDisk;
    let dir = scratch();
    let p = dir.join("seg");
    let w = d.create_new(&p).unwrap();
    assert_eq!(d.write_at(&w, 0, b"rows").unwrap(), 4);
    let r = d.open_read(&p).unwrap();
    d.sync_data(&r).unwrap();
    d.sync_all(&r).unwrap();
    assert_eq!(d.read_all(&r).unwrap(), b"rows");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reserve_sets_the_size_and_writes_nothing() {
    let d = RealDisk;
    let dir = scratch();
    let h = d.create_new(&dir.join("seg")).unwrap();
    d.write_all_at(&h, 0, b"head").unwrap();
    d.reserve(&h, 1 << 20).unwrap();
    assert_eq!(d.size(&h).unwrap(), 1 << 20);
    let mut buf = [9u8; 8];
    d.read_at(&h, 0, &mut buf).unwrap();
    assert_eq!(&buf, b"head\0\0\0\0");
    let w = d.open_write(&dir.join("seg")).unwrap();
    d.cut(&w, 2).unwrap();
    assert_eq!(d.size(&h).unwrap(), 2);
    fs::remove_dir_all(dir).unwrap();
}

/// A file made ahead of its rows: what was written far into its empty rest is
/// read, flushed or not, and no byte of it is passed over as never written.
#[test]
fn bytes_past_an_empty_part_are_read() {
    let d = RealDisk;
    let dir = scratch();
    let h = d.create_new(&dir.join("seg")).unwrap();
    let (size, far) = (8 << 20, (5 << 20) + 100);
    d.reserve(&h, size).unwrap();
    d.write_all_at(&h, 0, b"rows").unwrap();
    d.write_all_at(&h, far, b"late").unwrap();
    let mut want = vec![0; usize::try_from(size).unwrap()];
    for (at, bytes) in [(0, b"rows"), (usize::try_from(far).unwrap(), b"late")] {
        want[at..at + 4].copy_from_slice(bytes);
    }
    for _ in 0..2 {
        assert!(d.read_all(&d.open_read(h.path()).unwrap()).unwrap() == want);
        let parts = d.written(&h, 1 << 20).unwrap();
        assert!(parts.iter().any(|p| p.start <= far && far + 4 <= p.end), "{parts:?}");
        d.sync_all(&h).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn names_link_move_and_go() {
    let d = RealDisk;
    let dir = scratch();
    let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
    drop(d.create_new(&a).unwrap());
    d.hard_link(&a, &b).unwrap();
    assert_eq!(d.hard_link(&a, &b).unwrap_err().kind(), ErrorKind::AlreadyExists);
    d.rename(&b, &c).unwrap();
    d.create_dir(&dir.join("e1")).unwrap();
    d.sync_dir(&dir).unwrap();
    assert_eq!(d.list(&dir).unwrap(), ["a", "c", "e1"]);
    d.remove_file(&a).unwrap();
    assert_eq!(d.remove_file(&a).unwrap_err().kind(), ErrorKind::NotFound);
    assert_eq!(d.list(&dir).unwrap(), ["c", "e1"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_touch_goes_through_the_handle() {
    let d = RealDisk;
    let dir = scratch();
    let (a, b) = (dir.join("a"), dir.join("b"));
    let h = d.create_new(&a).unwrap();
    d.set_modified_ns(&h, 1_000_000_000_123).unwrap();
    assert_eq!(d.modified_ns(&h).unwrap(), 1_000_000_000_123);
    // The name now names another file; the touch still reaches the first.
    d.rename(&a, &b).unwrap();
    let other = d.create_new(&a).unwrap();
    d.set_modified_ns(&other, 5_000_000_000_000).unwrap();
    d.set_modified_ns(&h, 2_000_000_000_000).unwrap();
    assert_eq!(d.modified_ns(&d.open_read(&b).unwrap()).unwrap(), 2_000_000_000_000);
    assert_eq!(d.modified_ns(&d.open_read(&a).unwrap()).unwrap(), 5_000_000_000_000);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_hold_is_one_open_file_s_and_goes_with_it() {
    let d = RealDisk;
    let dir = scratch();
    let (a, b) = (dir.join("a"), dir.join("b"));
    let first = d.create_new(&a).unwrap();
    d.hard_link(&a, &b).unwrap();
    let second = d.open_read(&b).unwrap();
    assert!(d.hold(&first).unwrap());
    assert!(d.hold(&first).unwrap(), "a hold taken again by its own handle");
    assert!(!d.hold(&second).unwrap(), "two opens of one file, by two names, both held");
    drop(first);
    assert!(d.hold(&second).unwrap(), "the hold stayed after its handle went");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_file_id_follows_the_file_not_the_name() {
    let d = RealDisk;
    let dir = scratch();
    let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
    let h = d.create_new(&a).unwrap();
    let id = d.file_id(&h).unwrap();
    assert_eq!(d.file_id_of(&a).unwrap(), id);
    d.hard_link(&a, &b).unwrap();
    assert_eq!(d.file_id_of(&b).unwrap(), id);
    d.rename(&a, &c).unwrap();
    drop(d.create_new(&a).unwrap());
    assert_eq!(d.file_id_of(&c).unwrap(), id);
    assert_ne!(d.file_id_of(&a).unwrap(), id);
    assert_eq!(d.file_id_of(&dir.join("none")).unwrap_err().kind(), ErrorKind::NotFound);
    std::os::unix::fs::symlink(&c, dir.join("s")).unwrap();
    assert_ne!(d.file_id_of(&dir.join("s")).unwrap(), id, "a symbolic link followed");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proc_reads_go_through_the_seam() {
    let d = RealDisk;
    let stat = d.read_small(Path::new("/proc/self/stat")).unwrap();
    assert!(stat.starts_with(std::process::id().to_string().as_bytes()));
    assert!(d.read_link(Path::new("/proc/self/ns/pid")).unwrap().starts_with("pid:["));
}
