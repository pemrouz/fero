//! The long work a kernel thread does a piece at a time beside its other
//! inputs: the restores and saves of its groups (spec/SHELL.md 2.15,
//! spec/DISK.md 2.3, 2.7).

use kernel::NodeIn;
use wire::tape::Hand;

use super::Run;
use crate::clock;
use crate::reader::{ReadAsk, Step};
use crate::steps::Input;

impl Run {
    /// The next step of a restore, if one waits here, else of a save. Under
    /// `shared` the other inputs then have the thread for as long as it took,
    /// so a large resource that opens, or whose rows are saved, and the
    /// groups beside it each get about half (spec/SHELL.md 2.15).
    pub(super) fn piece(&mut self) -> bool {
        if !self.asked.waits() && !self.k.saves.any() {
            return false;
        }
        let from = clock::steady_ns();
        let more = self.restore() || self.save();
        self.line();
        let to = clock::steady_ns();
        self.share = to + to.saturating_sub(from);
        more
    }

    /// The next step of a restore, if one waits here, and the reader asked
    /// for the run after it.
    fn restore(&mut self) -> bool {
        match self.asked.step() {
            Some(Step::Boot(group, p)) => {
                self.step(Input::Read, NodeIn::Boot { group, first: p.first, last: p.last, end: p.end, rows: &p.rows });
            }
            Some(Step::Load(rows, run)) => {
                let file = (rows.file.hold, rows.file.word, rows.file.index);
                let load = NodeIn::Load { group: rows.group, file, part: run.part, at: run.at, bytes: &run.bytes };
                self.step(Input::Read, load);
            }
            Some(Step::Follows((name, group, address))) => {
                if let Some(resource) = self.node.resource(&name, group) {
                    self.step(Input::Read, NodeIn::Hand(Hand::Follows { resource, address: &address }));
                }
            }
            Some(Step::Wants((name, group))) => {
                if let Some(resource) = self.node.resource(&name, group) {
                    self.step(Input::Read, NodeIn::Hand(Hand::Wants { resource }));
                }
            }
            Some(Step::Next(_)) | None => return false,
        }
        self.read_ahead();
        true
    }

    /// Asks the reader for the next run of saved rows, once it may be read.
    pub(super) fn read_ahead(&mut self) {
        if let Some(at) = self.asked.ahead() {
            self.ask_reader(ReadAsk::Run(at));
        }
    }

    /// The next step of a save (spec/DISK.md 2.7), if one can be made.
    fn save(&mut self) -> bool {
        let Some(input) = self.k.saves.next(self.chain, clock::steady_ns) else { return false };
        self.step(Input::Read, input);
        let save = self.out.save.take();
        save.is_some_and(|save| self.k.saves.gave(save, &self.k.bell, clock::steady_ns))
    }
}
