//! `reroll`: a start's recording written again in small files (spec/SHELL.md
//! 2.9), so that a reader of its later files alone can be tried at many
//! places of a short run.
//!
//! ```text
//! cargo run --release -p io --example reroll -- <bytes> <folder> <root>
//! ```
//!
//! `<folder>` is a start's, in a server's `runs/`. A new start is made in
//! the empty dir `<root>`, and the tape writer writes each thread's events
//! there, a new file once one holds `<bytes>`. It ends `ok reroll: <n>
//! files`.

use std::io::Write as _;

#[cfg(not(target_os = "linux"))]
fn main() {
    let _ = writeln!(std::io::stderr(), "reroll: Linux only");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let said = match &args[..] {
        [roll, folder, root] => roll.parse().map_err(|e| format!("{roll}: {e}")).and_then(|n| run(n, folder, root)),
        _ => Err("usage: reroll <bytes> <folder> <root>".into()),
    };
    let _ = match &said {
        Ok(files) => writeln!(std::io::stdout(), "ok reroll: {files} files"),
        Err(e) => writeln!(std::io::stdout(), "FAIL reroll: {e}"),
    };
    std::process::exit(i32::from(said.is_err()));
}

#[cfg(target_os = "linux")]
fn run(roll: u64, folder: &str, root: &str) -> Result<u64, String> {
    use std::sync::{atomic::Ordering, Arc};

    use io::disk::RealDisk;
    use io::tape::{Dials, TapeWriter};

    let mut tapes: Vec<(u64, u64)> = Vec::new();
    for f in std::fs::read_dir(folder).map_err(|e| e.to_string())? {
        let name = f.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
        let of = name.strip_prefix("tape-").and_then(|n| n.split_once('-'));
        tapes.extend(of.and_then(|(k, n)| Some((k.parse().ok()?, n.parse().ok()?))));
    }
    tapes.sort_unstable();
    let opts = io::dir::Opts { project: "reroll".into(), address: "reroll:1".into(), dials: io::lease::Dials::SHELL };
    let lost = Box::new(|_| {});
    let life = io::dir::open(Arc::new(RealDisk), root.as_ref(), &opts, lost).map_err(|e| e.to_string())?;
    let dials = Dials { hand: 1, roll, window: u64::MAX, ..Dials::SHELL };
    let w = TapeWriter::start(life.files(), dials).map_err(|e| e.to_string())?;
    let mut end = None;
    for (thread, n) in tapes {
        if n == 0 {
            end = w.end(thread, 1 << 30);
        }
        let bytes = std::fs::read(format!("{folder}/tape-{thread}-{n}")).map_err(|e| e.to_string())?;
        let read = wire::tape::read(&bytes).map_err(|e| format!("{e:?}"))?;
        let (mut r, end) = (wire::Reader::new(read.events), end.as_mut().ok_or("no first file")?);
        while !r.is_done() {
            // One event a buffer: a file may end behind any.
            let from = r;
            r.tape_event().map_err(|e| format!("{e:?}"))?;
            end.give(&mut r.since(from).to_vec()).map_err(|_| "the writer stopped")?;
        }
        while !end.flush().map_err(|_| "the writer stopped")? || !end.written() {
            std::thread::yield_now();
        }
    }
    let counts = Arc::clone(w.counts());
    w.stop();
    match counts.failed.get() {
        Some(why) => Err(why.clone()),
        None => Ok(counts.files.load(Ordering::Acquire)),
    }
}
