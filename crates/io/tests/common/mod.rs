//! What the lease table and its bite share: `FaultDisk`, the rows, and the
//! helpers rows are made of.

#![allow(dead_code)]

pub mod bare;
pub mod calls;
pub mod client;
pub mod fault;
pub mod grows;
pub mod jr;
pub mod jrows;
pub mod jspace;
pub mod lrows;
pub mod replay;
pub mod rows;
pub mod server;
pub mod srows;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use ::io::dir::{self, Opened, Opts};
use ::io::lease::{Dials, Error, OnLost};
use ::io::Refused;
use wire::boot::{put_boot, Boot};
use wire::file::Header;

use fault::{FaultDisk, Who, World};

/// A row: it says what it found wrong, or nothing.
pub type Row = fn() -> Result<(), String>;

/// The lease table's dials: a lease of 300 ms, a touch each 15 ms, a poll
/// each 5 ms (SHELL 2.4).
pub const DIALS: Dials = Dials { lease_ns: 300_000_000, touch_ns: 15_000_000, poll_ns: 5_000_000 };

/// One lease, as nanoseconds.
pub const LEASE: u64 = DIALS.lease_ns;

/// The member name the dirs open under.
pub const NAME: [u8; 16] = [7; 16];

/// Fails the row with a message when `cond` is false.
#[macro_export]
macro_rules! check {
    ($cond:expr, $($why:tt)+) => {
        if !$cond {
            return Err(format!($($why)+));
        }
    };
}

/// A fresh empty folder, removed when dropped.
#[derive(Debug)]
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Scratch {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("io-lease-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The boot id of this machine in the tests, and its machine id.
pub const BOOT: &str = "boot-a";
pub const HOST: &str = "host-a";
/// This pid namespace, and another.
pub const NS: &str = "pid:[4026531836]";
pub const NS2: &str = "pid:[4026532999]";

/// A process of this machine, this boot and this pid namespace.
pub fn who(pid: u32) -> Who {
    Who { pid, start: u64::from(pid) + 1000, boot: BOOT.into(), ns: NS.into(), host: Some(HOST.into()) }
}

/// A process in another pid namespace.
pub fn who_ns2(pid: u32) -> Who {
    Who { ns: NS2.into(), ..who(pid) }
}

/// The line a record holds.
pub fn line(head: &str, w: &Who, epoch: u64) -> String {
    let host = w.host.clone().unwrap_or_else(|| "-".into());
    format!(
        "{head} pid={} start={} boot={} ns={} host={host} epoch={epoch} made=1700000000000000000\n",
        w.pid, w.start, w.boot, w.ns
    )
}

pub fn lock_line(w: &Who, epoch: u64) -> String {
    line("fero-lock 1", w, epoch)
}

pub fn marker_line(w: &Who, epoch: u64) -> String {
    line("fero-takeover 1", w, epoch)
}

/// Sets a file's touch time to `ago` before now.
pub fn touch_ago(path: &Path, ago: Duration) {
    let f = fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - ago).unwrap();
}

/// Puts `text` at `name` in the dir, touched `ago` before now.
pub fn plant(dir: &Scratch, name: &str, text: &str, ago: Duration) {
    fs::write(dir.join(name), text).unwrap();
    touch_ago(&dir.join(name), ago);
}

/// Long past any lease.
pub const OLD: Duration = Duration::from_secs(3600);
/// Just now.
pub const NOW: Duration = Duration::ZERO;

/// Makes an earlier life's folder `e<k>/` with its boot record (member
/// `member`, naming `retired` and `end`) and journal segments of these
/// sizes, by first chain number.
pub fn life_folder(dir: &Scratch, name: &str, k: u64, member: [u8; 16], segs: &[(u64, usize)]) {
    life_folder_naming(dir, name, k, member, segs, (0, 0));
}

/// As `life_folder`, with a boot record that names the retired folder
/// `named.0` and its bound `named.1`.
pub fn life_folder_naming(
    dir: &Scratch,
    name: &str,
    k: u64,
    member: [u8; 16],
    segs: &[(u64, usize)],
    named: (u64, u64),
) {
    let f = dir.join(name);
    fs::create_dir_all(&f).unwrap();
    let mut b = Vec::new();
    let (retired, end) = named;
    put_boot(&mut b, &Boot { header: Header { epoch: k, member }, project: "shop", retired, end, peer: 7 });
    fs::write(f.join(format!("boot-{k}")), b).unwrap();
    for (chain, size) in segs {
        fs::write(f.join(format!("journal-{k}-{chain}")), vec![0xab; *size]).unwrap();
    }
}

/// Life `epoch`'s tape files of kernel thread 0 in `folder`, in order: each
/// one's number, its first event's, and its bytes.
pub fn tape_files(folder: &Path, epoch: u64) -> Vec<(u64, Vec<u8>)> {
    let mut out: Vec<(u64, Vec<u8>)> = fs::read_dir(folder)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            let n = name.strip_prefix(&format!("tape-{epoch}-0-"))?.parse().unwrap();
            Some((n, fs::read(folder.join(&name)).unwrap()))
        })
        .collect();
    out.sort_by_key(|(n, _)| *n);
    out
}

/// What a lost lease left: the refusal, once it came.
pub type Lost = Arc<Mutex<Option<Refused>>>;

/// A hook for a lost lease that keeps the refusal.
pub fn hook() -> (OnLost, Lost) {
    let lost: Lost = Arc::new(Mutex::new(None));
    let l = Arc::clone(&lost);
    let on: OnLost = Box::new(move |r| *l.lock().unwrap_or_else(PoisonError::into_inner) = Some(r));
    (on, lost)
}

pub fn lost_of(l: &Lost) -> Option<Refused> {
    l.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn opts() -> Opts {
    Opts { project: "shop".into(), name: NAME, dials: DIALS }
}

/// Opens the dir as the process `disk` plants.
pub fn open(disk: &Arc<FaultDisk>, dir: &Scratch) -> Result<Opened, Error> {
    open_with(disk, dir).map(|(o, _)| o)
}

/// Opens the dir, keeping the lost lease's hook.
pub fn open_with(disk: &Arc<FaultDisk>, dir: &Scratch) -> Result<(Opened, Lost), Error> {
    let (on, lost) = hook();
    let d: Arc<dyn ::io::disk::Disk> = Arc::clone(disk) as Arc<dyn ::io::disk::Disk>;
    dir::open(d, dir.path(), &opts(), on).map(|o| (o, lost))
}

/// Whether an open was refused `dir-held`.
pub fn held_off<T>(r: &Result<T, Error>) -> bool {
    matches!(r, Err(Error::Refused(Refused { name: "dir-held", code: 122, .. })))
}

/// What an open gave, for a message.
pub fn shown<T>(r: &Result<T, Error>) -> String {
    match r {
        Ok(_) => "taken".into(),
        Err(e) => e.to_string(),
    }
}

/// The line `lock` holds now, or "" with none.
pub fn lock_now(dir: &Scratch) -> String {
    fs::read_to_string(dir.join("lock")).unwrap_or_default()
}

/// A process of a test world, with its disk.
pub fn process(world: &Arc<World>, w: Who) -> Arc<FaultDisk> {
    FaultDisk::new(w, world)
}
