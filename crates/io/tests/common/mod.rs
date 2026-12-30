//! What the lease table and its bite share: `FaultDisk`, the rows, and the
//! helpers rows are made of.

#![allow(dead_code)]

pub mod bare;
pub mod calls;
pub mod client;
pub mod damage;
pub mod drows;
pub mod fault;
pub mod grows;
pub mod hrows;
pub mod idrows;
pub mod jr;
pub mod jrows;
pub mod jspace;
pub mod lrows;
pub mod open;
pub mod replay;
pub mod rows;
pub mod scratch;
pub mod server;
pub mod srows;
pub mod trows;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use ::io::dir::{self, Opened, Opts};
use ::io::lease::{Dials, Error, OnLost};
use ::io::Refused;
use wire::file::Header;

use fault::{FaultDisk, Who, World};
pub use scratch::{Scratch, DIALS};

/// A row: it says what it found wrong, or nothing.
pub type Row = fn() -> Result<(), String>;

/// One lease, as nanoseconds.
pub const LEASE: u64 = DIALS.lease_ns;

/// The address the roots open under, which each start's record names.
pub const ADDRESS: &str = "127.0.0.1:4000";

/// Fails the row with a message when `cond` is false.
#[macro_export]
macro_rules! check {
    ($cond:expr, $($why:tt)+) => {
        if !$cond {
            return Err(format!($($why)+));
        }
    };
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

/// A server start's record, `data/#log/<word>` (spec/DISK.md 3): the lock's
/// line with its address.
pub fn start_line(w: &Who, epoch: u64) -> String {
    format!("{} address={ADDRESS}\n", lock_line(w, epoch).trim_end())
}

/// The word of an earlier start the tests make, `k` in its last digits.
#[must_use]
pub const fn word(k: u64) -> u64 {
    0xa000_0000_0000_0000 | k
}

/// A start's file of `kind`: `<word>-<kind>`.
pub fn named(word: u64, kind: &str) -> String {
    format!("{word:016x}-{kind}")
}

/// A root's `data/#log/`.
pub fn log_of(dir: &Path) -> PathBuf {
    dir.join("data").join("#log")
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

/// Makes an earlier server start of word `word` that held the lock at
/// `epoch`: the root's id `member` (unless it has one), the start's record,
/// and journal segments of these sizes, by first chain number.
pub fn earlier_start(dir: &Scratch, word: u64, epoch: u64, member: [u8; 16], segs: &[(u64, usize)]) {
    let log = log_of(dir.path());
    fs::create_dir_all(&log).unwrap();
    let id = dir.join("data").join("#id");
    if !id.exists() {
        fs::write(&id, member).unwrap();
    }
    fs::write(log.join(format!("{word:016x}")), start_line(&who(4100), epoch)).unwrap();
    for (chain, size) in segs {
        fs::write(log.join(named(word, &chain.to_string())), vec![0xab; *size]).unwrap();
    }
}

/// A start's tape files of kernel thread 0 in its recording folder `runs`,
/// in order: each one's number, its first event's, and its bytes.
pub fn tape_files(runs: &Path) -> Vec<(u64, Vec<u8>)> {
    let mut out: Vec<(u64, Vec<u8>)> = fs::read_dir(runs)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            let n = name.strip_prefix("tape-0-")?.parse().unwrap();
            Some((n, fs::read(runs.join(&name)).unwrap()))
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
    Opts { project: "shop".into(), address: ADDRESS.into(), dials: DIALS }
}

/// Opens the dir as the process `disk` plants.
pub fn open(disk: &Arc<FaultDisk>, dir: &Scratch) -> Result<Opened, Error> {
    open_with(disk, dir).map(|(o, _)| o)
}

/// Opens the dir, keeping the lost lease's hook.
pub fn open_with(disk: &Arc<FaultDisk>, dir: &Scratch) -> Result<(Opened, Lost), Error> {
    open_as(disk, dir, ADDRESS)
}

/// The same, at the address `address`, which the start's record names.
pub fn open_as(disk: &Arc<FaultDisk>, dir: &Scratch, address: &str) -> Result<(Opened, Lost), Error> {
    let (on, lost) = hook();
    let d: Arc<dyn ::io::disk::Disk> = Arc::clone(disk) as Arc<dyn ::io::disk::Disk>;
    dir::open(d, dir.path(), &Opts { address: address.into(), ..opts() }, on).map(|o| (o, lost))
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
