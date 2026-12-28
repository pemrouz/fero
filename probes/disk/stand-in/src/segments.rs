//! The journal's segments: made one ahead by a second thread (spec/SHELL.md
//! 2.3), or, in `written`, `both` and `through`, all there with old bytes
//! before the run.

use crate::{must, noise, Form, Plan};
use nix::fcntl::{fallocate, FallocateFlags, OFlag};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;

/// A segment's bytes.
pub const SEGMENT: u64 = 64 << 20;
/// A round starts only with this much left in the segment.
pub const MARGIN: u64 = 5 << 20;
/// A segment's head, as long as a real one's.
pub const HEAD: usize = 45;
/// The part of the head that a spare has before it is named.
const SPARE_HEAD: usize = 36;
/// The fewest segments a process can run with: the one being written, the
/// one before it, a spare, and one to drop.
pub const FEWEST: u64 = 4;
/// `written` makes enough segments for a journal this fast, in bytes a
/// second, where the room allows it.
const FASTEST: u64 = 500_000_000;

/// Where the journal gets its next segment.
pub enum Segments {
    Made {
        first: Option<Arc<File>>,
        ask: Sender<()>,
        made: Receiver<(Arc<File>, bool)>,
    },
    /// Every segment, and the number handed out.
    Written(Vec<Arc<File>>, usize),
}

impl Segments {
    pub fn open(plan: &Plan, folder: &Path) -> io::Result<Segments> {
        if plan.form.over_old() {
            let fit = plan.segments();
            let enough = FASTEST * plan.whole().as_secs() / SEGMENT + 2;
            let old = noise(1 << 20);
            let all = (0..fit.min(enough)).map(|n| written(folder, n, &old, plan.form)).collect::<io::Result<_>>()?;
            File::open(folder)?.sync_all()?;
            return Ok(Segments::Written(all, 0));
        }
        let mut maker = Maker {
            folder: folder.to_path_buf(),
            direct: plan.form == Form::Direct,
            most: plan.segments() as usize,
            kept: VecDeque::new(),
            next: 0,
        };
        maker.spare()?;
        let first = Some(maker.name()?);
        maker.spare()?;
        let (ask, asked) = channel();
        let (give, made) = channel();
        thread::spawn(move || {
            while asked.recv().is_ok() {
                let seg = must(maker.name(), "a segment's name");
                let dropped = maker.kept.len() >= maker.most;
                if give.send((seg, dropped)).is_err() {
                    return;
                }
                must(maker.spare(), "a spare segment");
            }
        });
        Ok(Segments::Made { first, ask, made })
    }

    /// Asks for the segment after this one, so it is there when this is full.
    pub fn ask(&self) {
        if let Segments::Made { ask, .. } = self {
            must(ask.send(()), "the segment maker");
        }
    }

    /// The next segment, waited for if it is late, and if an old one was
    /// dropped or is written again for it.
    pub fn next(&mut self) -> (Arc<File>, bool) {
        match self {
            Segments::Made { first, made, .. } => match first.take() {
                Some(f) => (f, false),
                None => must(made.recv(), "the segment maker"),
            },
            Segments::Written(all, n) => {
                let again = *n >= all.len();
                *n += 1;
                (Arc::clone(&all[(*n - 1) % all.len()]), again)
            }
        }
    }
}

fn create(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(path)
}

fn reserve(file: &File) -> io::Result<()> {
    fallocate(file.as_fd(), FallocateFlags::empty(), 0, SEGMENT as i64).map_err(io::Error::from)
}

/// A segment whose blocks hold old bytes, down on the disk. It is reserved
/// first, as the retired segment it stands for was.
fn written(folder: &Path, n: u64, old: &[u8], form: Form) -> io::Result<Arc<File>> {
    let path = folder.join(format!("journal-{n}"));
    let mut file = create(&path)?;
    reserve(&file)?;
    for at in (0..SEGMENT).step_by(old.len()) {
        file.write_all_at(old, at)?;
    }
    file.sync_all()?;
    if form.past_cache() {
        let through = if form == Form::Through { OFlag::O_DSYNC } else { OFlag::empty() };
        file = OpenOptions::new().write(true).custom_flags((OFlag::O_DIRECT | through).bits()).open(&path)?;
    }
    Ok(Arc::new(file))
}

/// Makes and names segments, step by step as the shell's maker does.
struct Maker {
    folder: PathBuf,
    direct: bool,
    /// The most segments kept, the spare with them.
    most: usize,
    /// The named segments, oldest first.
    kept: VecDeque<PathBuf>,
    next: u64,
}

impl Maker {
    /// A spare: its head, its blocks reserved, flushed, its folder flushed.
    /// At the cap the oldest segment goes first, as a trimmed one would.
    fn spare(&mut self) -> io::Result<()> {
        if self.kept.len() >= self.most {
            if let Some(old) = self.kept.pop_front() {
                fs::remove_file(old)?;
            }
        }
        let file = create(&self.folder.join("spare"))?;
        file.write_all_at(&[1; SPARE_HEAD], 0)?;
        reserve(&file)?;
        file.sync_all()?;
        self.flush_folder()
    }

    /// Names the spare: the rest of its head, flushed, then the name, flushed.
    fn name(&mut self) -> io::Result<Arc<File>> {
        let spare = self.folder.join("spare");
        let path = self.folder.join(format!("journal-{}", self.next));
        let mut file = OpenOptions::new().read(true).write(true).open(&spare)?;
        file.write_all_at(&[2; HEAD - SPARE_HEAD], SPARE_HEAD as u64)?;
        file.sync_data()?;
        fs::rename(spare, &path)?;
        self.flush_folder()?;
        if self.direct {
            file = OpenOptions::new().write(true).custom_flags(OFlag::O_DIRECT.bits()).open(&path)?;
        }
        self.kept.push_back(path);
        self.next += 1;
        Ok(Arc::new(file))
    }

    fn flush_folder(&self) -> io::Result<()> {
        File::open(&self.folder)?.sync_all()
    }
}
