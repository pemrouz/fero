//! `trace`: a real run's dirs made ready for the viewer (spec/SHELL.md 2.9;
//! 2.15).
//!
//! ```text
//! cargo run --release -p io --example trace -- --out <folder> <dir>...
//! ```
//!
//! Each dir is read as a trace (`io::tape::Trace`): a life is a server
//! start, numbered from 1 in the order the root's starts began, on one
//! kernel thread or several. Servers that share a root (spec/DISK.md
//! 2.10) are lives of one dir that overlap in time. Each thread's Node is
//! made from its start's `node-<k>` and the members' names, as the tests'
//! replay makes it, and its tape is replayed once through `sim`'s loop,
//! which gives its sent view and its side of the line's calls; a life's
//! line view is then the hub run again over its threads'. A world life's
//! views come from the same code, so `world/view.ts --real` reads these as
//! it reads a world's.
//!
//! It writes a folder a server, `s<k>`, `k` its place in `hosts`. In it,
//! for thread `k` of life `L`: `<L>-<k>.tape`, its tape files joined, and
//! `<L>-<k>.sent`, or `<L>-<k>.gap`, why it has none: it does not replay
//! the same or cannot be replayed. For the life: `<L>.threads`,
//! how its groups sat on its threads (`one`, `group`, or `shared` and the
//! most threads that share); `<L>.lines`, its line view, or `<L>.gap`, why
//! it has none; and `<L>.end`, when a hard kill lost a tape's end, where
//! the line view ends and why. A tape that a kill left ahead of its
//! journal, naming a row the journal has not, ends before that event: it is
//! written so, and a line says it (SHELL 2.9).
//!
//! Each `s<k>` is new or empty: files of an earlier run left in it would
//! be read as this one's, a `.gap` or an `.end` among them, so a folder that
//! holds any is refused and nothing is written to it.
//!
//! It ends `ok trace: <s> servers, <l> lives, <t> threads, <g> gaps`, a gap
//! a thread with no replay, or a life with no line view whose threads all
//! have one. The threads' replays run at once, as many as the box has
//! processors.
//!
//! An example, so `sim`, a test dependency of `io`, reaches no build that
//! ships.

#[cfg(target_os = "linux")]
fn main() {
    std::process::exit(linux::main());
}

#[cfg(not(target_os = "linux"))]
fn main() {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "trace: Linux only");
    std::process::exit(2);
}

/// A thread's and a life's views, shared with the tests.
#[cfg(target_os = "linux")]
#[path = "../tests/common/replay.rs"]
#[allow(dead_code)]
mod replay;

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::thread;

    use io::disk::RealDisk;
    use io::tape::Trace;
    use sim::replay::Viewed;

    use super::replay::{line, setting, viewed};

    pub fn main() -> i32 {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let (out, dirs) = match args.split_first() {
            Some((flag, rest)) if flag == "--out" && rest.len() >= 2 => (PathBuf::from(&rest[0]), &rest[1..]),
            _ => {
                let _ = writeln!(std::io::stderr(), "usage: trace --out <folder> <dir>...");
                return 2;
            }
        };
        match run(&out, dirs) {
            Ok(Counts { servers, lives, threads, gaps }) => {
                let _ = writeln!(
                    std::io::stdout(),
                    "ok trace: {servers} servers, {lives} lives, {threads} threads, {gaps} gaps"
                );
                0
            }
            Err(e) => {
                let _ = writeln!(std::io::stdout(), "FAIL trace: {e}");
                1
            }
        }
    }

    struct Counts {
        servers: usize,
        lives: usize,
        threads: usize,
        gaps: usize,
    }

    /// `f` of 0 to `n - 1`, as many at once as the box has processors; what
    /// each gave, in order.
    fn at_once<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
        let next = AtomicUsize::new(0);
        let done = Mutex::new(Vec::with_capacity(n));
        let workers = thread::available_parallelism().map_or(1, |p| p.get().min(n));
        thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n {
                        break;
                    }
                    let given = f(k);
                    done.lock().expect("no worker panics with the lock held").push((k, given));
                });
            }
        });
        let mut done = done.into_inner().expect("no worker panics with the lock held");
        done.sort_by_key(|d| d.0);
        done.into_iter().map(|d| d.1).collect()
    }

    /// One life of one dir: the dir's place among the traces, its server's
    /// folder, its number, and its threads' places among the trace's lives.
    struct Life {
        trace: usize,
        folder: PathBuf,
        epoch: u64,
        threads: std::ops::Range<usize>,
    }

    fn put(file: &Path, bytes: &[u8]) -> Result<(), String> {
        fs::write(file, bytes).map_err(|e| format!("{}: {e}", file.display()))
    }

    /// Each dir's lives replayed and written.
    fn run(out: &Path, dirs: &[String]) -> Result<Counts, String> {
        let read = |k: usize| Trace::read(&RealDisk, Path::new(&dirs[k])).map_err(|e| format!("{}: {e}", dirs[k]));
        let traces = at_once(dirs.len(), read).into_iter().collect::<Result<Vec<Trace>, String>>()?;
        let (mut lives, mut seen) = (Vec::<Life>::new(), Vec::<(usize, usize)>::new());
        for (t, (dir, trace)) in dirs.iter().zip(&traces).enumerate() {
            if trace.lives.is_empty() {
                return Err(format!("{dir}: no life wrote its node record"));
            }
            for (k, life) in trace.lives.iter().enumerate() {
                // Servers of two places in `hosts` may share a root (spec/DISK.md 2.10), each its own folder here.
                let me = life.made.me;
                let folder = out.join(format!("s{me}"));
                match seen.iter().find(|s| s.0 == me) {
                    Some(&(_, of)) if of != t => return Err(format!("{dir}: a second dir of server {me}")),
                    Some(_) => {}
                    None if fs::read_dir(&folder).is_ok_and(|mut held| held.next().is_some()) => {
                        return Err(format!("{}: holds files already; give --out a new folder", folder.display()));
                    }
                    None => {
                        fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
                        seen.push((me, t));
                    }
                }
                match lives.last_mut() {
                    Some(l) if l.trace == t && l.epoch == life.epoch => l.threads.end = k + 1,
                    _ => lives.push(Life { trace: t, folder, epoch: life.epoch, threads: k..k + 1 }),
                }
            }
        }
        let all: Vec<(usize, usize)> =
            lives.iter().enumerate().flat_map(|(l, life)| life.threads.clone().map(move |t| (l, t))).collect();
        // Each thread alone.
        let mut views = at_once(all.len(), |k| {
            let (l, t) = all[k];
            let (life, trace) = (&lives[l], &traces[lives[l].trace]);
            let thread = &trace.lives[t];
            let file = |ext: &str| life.folder.join(format!("{}-{}.{ext}", life.epoch, thread.thread));
            match viewed(trace, thread) {
                Ok(mut v) => {
                    let end = v.ahead.map_or(thread.tape.len(), sim::num::ix64);
                    put(&file("tape"), &thread.tape[..end])?;
                    put(&file("sent"), &std::mem::take(&mut v.sent))?;
                    if end < thread.tape.len() {
                        let _ = writeln!(
                            std::io::stdout(),
                            "server {} life {} thread {}: its tape ends {} bytes early, before an event that names a \
                             row its journal has not",
                            thread.made.me,
                            life.epoch,
                            thread.thread,
                            thread.tape.len() - end
                        );
                    }
                    Ok(Some(v))
                }
                Err(why) => {
                    put(&file("tape"), &thread.tape)?;
                    put(&file("gap"), why.as_bytes())?;
                    Ok(None)
                }
            }
        })
        .into_iter()
        .collect::<Result<Vec<Option<Viewed>>, String>>()?
        .into_iter();
        let threads = all.len();
        let views: Vec<Mutex<Vec<Option<Viewed>>>> =
            lives.iter().map(|l| Mutex::new(views.by_ref().take(l.threads.len()).collect())).collect();
        // Each life's line, over its threads'.
        let gaps = at_once(lives.len(), |k| {
            let life = &lives[k];
            let of = &traces[life.trace].lives[life.threads.clone()];
            let views = std::mem::take(&mut *views[k].lock().expect("each life is taken once"));
            let file = |ext: &str| life.folder.join(format!("{}.{ext}", life.epoch));
            let gone = views.iter().filter(|v| v.is_none()).count();
            put(&file("threads"), setting(of)?.as_bytes())?;
            match line(of, views) {
                Ok((view, end)) => {
                    put(&file("lines"), &view)?;
                    end.map_or(Ok(()), |why| put(&file("end"), why.as_bytes()))?;
                    Ok(0)
                }
                Err(why) => {
                    put(&file("gap"), why.as_bytes())?;
                    Ok(gone.max(1))
                }
            }
        });
        let gaps = gaps.into_iter().collect::<Result<Vec<usize>, String>>()?.into_iter().sum();
        Ok(Counts { servers: seen.len(), lives: lives.len(), threads, gaps })
    }
}
