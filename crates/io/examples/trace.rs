//! `trace`: a real run's dirs made ready for the viewer (spec/SHELL.md
//! 2.9, "TEST-08's viewer on real dirs").
//!
//! ```text
//! cargo run --release -p io --example trace -- --out <folder> <dir>...
//! ```
//!
//! Each dir is read as a trace (`io::tape::Trace`); each life's Node is
//! made from its `node-<E>` and the members' names, as the replay of H7's
//! tests makes it, and its tape is replayed twice through `sim`'s loop,
//! once for R7's sent view and once for R9's line view. A world life's
//! views come from the same loop, so `world/view.ts --real` reads these
//! as it reads a world's. It writes a folder a server, `s<k>`, `k` its
//! place in `hosts`, and in it, a life by its epoch `E`: `<E>.tape`, the
//! life's tape files joined; `<E>.sent` and `<E>.lines`; and `<E>.gap`,
//! the replay's words, when the life does not replay the same or cannot
//! be replayed. It ends `ok trace: <s> servers, <l> lives, <g> gaps`.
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

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::io::Write as _;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::{Path, PathBuf};

    use io::disk::RealDisk;
    use io::names::Cluster;
    use io::tape::{Trace, Traced};

    /// What one life's replay gave: its two views, or why there are none.
    enum Views {
        Both(Vec<u8>, Vec<u8>),
        Gap(String),
    }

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
            Ok((servers, lives, gaps)) => {
                let _ = writeln!(std::io::stdout(), "ok trace: {servers} servers, {lives} lives, {gaps} gaps");
                0
            }
            Err(e) => {
                let _ = writeln!(std::io::stdout(), "FAIL trace: {e}");
                1
            }
        }
    }

    /// Each dir's lives replayed and written: servers, lives and gaps.
    fn run(out: &Path, dirs: &[String]) -> Result<(usize, usize, usize), String> {
        let (mut lives, mut gaps) = (0, 0);
        let mut seen = Vec::new();
        for dir in dirs {
            let trace = Trace::read(&RealDisk, Path::new(dir)).map_err(|e| format!("{dir}: {e}"))?;
            let Some(first) = trace.lives.first() else {
                return Err(format!("{dir}: no life wrote its node record"));
            };
            let me = first.made.me;
            if seen.contains(&me) {
                return Err(format!("{dir}: a second dir of server {me}"));
            }
            seen.push(me);
            let folder = out.join(format!("s{me}"));
            fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            for life in &trace.lives {
                if life.made.me != me {
                    return Err(format!("{dir}: life {} is server {}, not {me}", life.epoch, life.made.me));
                }
                let put = |ext: &str, bytes: &[u8]| {
                    let f = folder.join(format!("{}.{ext}", life.epoch));
                    fs::write(&f, bytes).map_err(|e| format!("{}: {e}", f.display()))
                };
                put("tape", &life.tape)?;
                match views(&trace, life) {
                    Views::Both(sent, lines) => {
                        put("sent", &sent)?;
                        put("lines", &lines)?;
                    }
                    Views::Gap(why) => {
                        put("gap", why.as_bytes())?;
                        gaps += 1;
                    }
                }
                lives += 1;
            }
        }
        Ok((seen.len(), lives, gaps))
    }

    /// One life replayed twice, made from its own `node-<E>`.
    fn views(trace: &Trace, life: &Traced) -> Views {
        if life.from > 0 {
            return Views::Gap(format!("its tape begins at event {}: the window took its first files", life.from));
        }
        if life.tape.is_empty() {
            return Views::Both(Vec::new(), Vec::new());
        }
        let rows = match trace.rows(life.epoch) {
            Ok(r) => r,
            Err(e) => return Views::Gap(format!("its view of the journal: {e}")),
        };
        let m = &life.made;
        let hosts: Vec<&str> = m.hosts.iter().map(String::as_str).collect();
        let cluster = match Cluster::new(&m.project, &hosts, m.me) {
            Ok(c) => c,
            Err(r) => return Views::Gap(format!("its names: {r}")),
        };
        let members = cluster.for_node();
        let made = sim::replay::Made {
            opts: m.opts(cluster.mine().name, &members),
            every: m.every,
            plant: None,
            own: sim::replay::Own::Chain,
        };
        let Ok(n) = u32::try_from(life.epoch) else {
            return Views::Gap("an epoch past u32".into());
        };
        let (mut sent, mut lines) = (Vec::new(), Vec::new());
        for (k, view) in [&mut sent, &mut lines].into_iter().enumerate() {
            let mut at = [0u64; 4];
            let r = catch_unwind(AssertUnwindSafe(|| {
                if k == 0 {
                    sim::replay::replay_made_sent(&made, n, &life.tape, &rows, &mut at, view)
                } else {
                    sim::replay::replay_made_lines(&made, n, &life.tape, &rows, &mut at, view)
                }
            }));
            match r {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => return Views::Gap(format!("the replay {e}")),
                Err(p) => {
                    let text = p
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_string())
                        .or_else(|| p.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    return Views::Gap(format!("the replay faults at input {}: {text}", at[1]));
                }
            }
        }
        Views::Both(sent, lines)
    }
}
