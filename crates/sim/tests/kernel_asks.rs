//! Every write the world sends reaches the kernel's judge: the kernel's
//! path turns each into SHAPES 7.5's bytes, reads them back strictly and
//! hands them through the door, with no stop of its own on the way.
//!
//! The world runs on the model's path, so its seeds go on past the first
//! write. Each write is also given to a kernel's path of the same copy,
//! whose judge is not built until step B5: so the one stop a write may
//! meet there is the door's own panic for `Input::Asks`. Anything else is
//! the kernel's path refusing a write the world makes. The review of step
//! B1 found one: a stale guard on a key the client never knew, which wraps
//! below (0, 0) to a sequence SHAPES 3 cannot hold.
//!
//! As step B5 builds the judge, this test changes with it. It names no
//! `wire` or `kernel` item, and runs alone in its own binary, since it
//! quiets the panic hook while the door's panics come.

use core::cell::RefCell;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use sim::exec::Exec;
use sim::lead::{
    run_lead_seed, AnswerOut, Ask, AskBody, Bytes, Config, EndItem, HandIn, Judged, Key, LeadWorld, LogEntry,
    NumberedVisit, Path, PathTally, Plant, Plantable, RowVisit, StreamOption, TableItem, Taken, Version,
};
use sim::lead_kernel::KernelPath;
use sim::lead_path::ModelPath;

/// The door's panic for a write: the judge is not built yet.
const DOOR: &str = "kernel: Input::Asks is not built yet; step B5 builds it (DESIGN 6)";

thread_local! {
    /// The writes handed to the kernel's path, and each stop that was not
    /// the door's, with its write.
    static SEEN: RefCell<(u64, Vec<String>)> = const { RefCell::new((0, Vec::new())) };
}

/// The model's path, with a kernel's path beside it that sees each write.
struct Both {
    m: ModelPath,
    k: KernelPath,
}

impl Plantable for Both {
    fn set_plant(&mut self, p: Plant) {
        self.m.set_plant(p);
    }
    fn carry_from(&mut self, old: &Self) {
        self.m.carry_from(&old.m);
    }
    fn set_free_list(&mut self, on: bool) {
        self.m.set_free_list(on);
    }
}

impl Path for Both {
    const BYTES: Bytes = <ModelPath as Path>::BYTES;

    fn new_copy(server: u32, group: u32, opt: StreamOption) -> Both {
        Both { m: ModelPath::new_copy(server, group, opt), k: KernelPath::new_copy(server, group, opt) }
    }
    fn judge(&mut self, ask: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        if matches!(ask.body, AskBody::Write(_)) {
            let run = catch_unwind(AssertUnwindSafe(|| self.k.judge(ask, &mut Vec::new())));
            let stop = match run {
                Ok(_) => String::from("the judge returned"),
                Err(e) => match (e.downcast_ref::<String>(), e.downcast_ref::<&str>()) {
                    (Some(s), _) => s.clone(),
                    (None, Some(s)) => (*s).to_string(),
                    (None, None) => String::from("a panic with no text"),
                },
            };
            SEEN.with_borrow_mut(|(n, bad)| {
                *n += 1;
                if stop != DOOR {
                    bad.push(format!("{stop}, for {ask:?}"));
                }
            });
        }
        self.m.judge(ask, out)
    }
    fn batch(&mut self, clock: u64) -> Option<Vec<u8>> {
        self.m.batch(clock)
    }
    fn appended(&mut self, index: u64, term: u64) {
        self.m.appended(index, term);
    }
    fn dropped(&mut self, target: Option<u32>, tail: &[LogEntry], out: &mut Vec<AnswerOut>) {
        self.m.dropped(target, tail, out);
    }
    fn committed(&mut self, c: u64, out: &mut Vec<AnswerOut>) {
        self.m.committed(c, out);
    }
    fn apply(&mut self, e: &LogEntry) -> u32 {
        self.m.apply(e)
    }
    fn gained(&mut self, term: u64, tail: &[LogEntry]) {
        self.m.gained(term, tail);
    }
    fn lost(&mut self, out: &mut Vec<AnswerOut>) {
        self.m.lost(out);
    }
    fn cut(&mut self, from: u64) {
        self.m.cut(from);
    }
    fn applied(&self) -> u64 {
        self.m.applied()
    }
    fn rows(&self, f: &mut RowVisit<'_>) {
        self.m.rows(f);
    }
    fn table(&self, f: &mut dyn FnMut(TableItem)) {
        self.m.table(f);
    }
    fn log_end(&self, f: &mut dyn FnMut(EndItem)) {
        self.m.log_end(f);
    }
    fn tally(&self) -> PathTally {
        self.m.tally()
    }
    fn hand_in(&mut self, h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        self.m.hand_in(h, out)
    }
    fn take(&mut self) -> Taken {
        self.m.take()
    }
    fn taken(&self) -> u64 {
        self.m.taken()
    }
    fn read(&self, key: &Key) -> Option<(Version, Vec<u8>)> {
        self.m.read(key)
    }
    fn read_pass(&self, f: &mut NumberedVisit<'_>) {
        self.m.read_pass(f);
    }
    fn key_at(&self, row: u32) -> Option<Vec<u8>> {
        self.m.key_at(row)
    }
    fn listen(&mut self, on: bool) {
        self.m.listen(on);
    }
}

#[test]
fn every_write_the_world_sends_reaches_the_kernels_judge() {
    // Seed 1 of every configuration, with calls and writes-only: the review
    // of step B1 found a stale guard the adapter could not write on every
    // seed it tried. The door panics once a write, so the hook is quiet
    // meanwhile, and put back before anything is asserted.
    let opt = StreamOption::parse("kag-c0").expect("kag-c0 is an option");
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut red = Vec::new();
    for name in Config::ALL {
        for writes_only in [false, true] {
            let cfg = Config { writes_only, ..Config::named(name).expect("a configuration") };
            let run =
                catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut Exec::new(LeadWorld::<Both>::new(cfg, opt)), 1)));
            if run.is_err() {
                red.push(format!("{name}, writes-only {writes_only}"));
            }
        }
    }
    std::panic::set_hook(hook);
    let (n, bad) = SEEN.take();
    assert!(red.is_empty(), "seeds red on the model's path: {red:?}");
    assert!(n > 1000, "only {n} writes reached the kernel's path");
    let first: Vec<&String> = bad.iter().take(3).collect();
    assert!(bad.is_empty(), "{} of {n} writes stopped before the door, first: {first:#?}", bad.len());
}
