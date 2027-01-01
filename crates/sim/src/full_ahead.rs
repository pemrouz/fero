//! A take made ahead in a server of several threads (spec/ROWSTORE.md part
//! 2; spec/SHELL.md 2.15), as `io`'s threads make it: a thread steps its
//! gather (form 12) when it passes on its wake, after the step that woke
//! it, and its items wait in its slot for the hub's take, which hands it
//! form 25 once it has them. A wake before form 25 waits for it. A read
//! until then is as of the take before, so a read's mark
//! ([`crate::full_threads::Hub::gathered`]) moves at form 25.

use crate::exec::Out;
use crate::full::{room_for, FullWorld, Msg, Srv};
use crate::num::ix;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use kernel::hub::Got;
use kernel::NodeIn;
use wire::tape::Hand;

/// How far each group of a thread had applied, by its resource and group.
type Marks = Vec<((u64, u16), u64)>;

/// A server's takes made ahead, a life's.
#[derive(Debug, Default)]
pub(crate) struct Ahead {
    /// Each thread's take made ahead, until a take takes it, with the rows
    /// its gather let go and the calls it found ended
    /// ([`FullWorld::unheard`]).
    made: BTreeMap<u32, (Got, u64)>,
    /// The threads whose form 25 has not come, each with how far its groups
    /// had applied at its take.
    untaken: BTreeMap<u32, Marks>,
    /// The threads woken whose take is to be made, and those woken before
    /// their form 25.
    due: BTreeSet<u32>,
    late: BTreeSet<u32>,
    /// Those of the takes made ahead that a take has taken, a life's count:
    /// the gather lets them go before the take (spec/SURFACE.md 5.15).
    pub(crate) let_go: u64,
}

impl Ahead {
    /// Thread `t`'s take made ahead, out of its slot.
    pub(crate) fn take(&mut self, t: u32) -> Option<Got> {
        let (got, let_go) = self.made.remove(&t)?;
        self.let_go += let_go;
        Some(got)
    }
}

impl FullWorld {
    /// A thread's Node woke the main thread: its take is made after the
    /// step, or after its form 25 while the last one waits for it.
    pub(crate) fn woke_ahead(&mut self, server: u32, thread: u32) {
        let a = &mut self.servers[ix(server)].hub.ahead;
        if a.untaken.contains_key(&thread) {
            a.late.insert(thread);
        } else {
            a.due.insert(thread);
        }
    }

    /// Form 25 at `thread`: reads move to its take made ahead, and a wake
    /// that waited for it is due.
    pub(crate) fn taken_ahead(&mut self, server: u32, thread: u32) {
        let hub = &mut self.servers[ix(server)].hub;
        let marks = hub.ahead.untaken.remove(&thread).expect("full: form 25 at a thread with no take made ahead");
        hub.gathered.extend(marks);
        if hub.ahead.late.remove(&thread) {
            hub.ahead.due.insert(thread);
        }
    }

    /// Each take due, stepped as a gather on its thread and left in its
    /// slot; then the thread joins the woken set.
    pub(crate) fn made_ahead(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        while let Some(thread) = self.servers[ix(server)].hub.ahead.due.pop_first() {
            let before = self.rows_let_go(server);
            self.node_step(server, thread, NodeIn::Hand(Hand::Gather), room_for(1), out);
            let let_go = self.rows_let_go(server).saturating_sub(before) + self.unheard(server, thread);
            let marks = self.marks(server, thread);
            let Srv { threads, hub, .. } = &mut self.servers[ix(server)];
            let o = &threads[ix(thread)].out;
            let got = Got { line: o.line, filled: Vec::new(), items: o.items.clone(), cuts: o.cuts.clone() };
            hub.ahead.made.insert(thread, (got, let_go));
            hub.ahead.untaken.insert(thread, marks);
            self.thread_made(server, thread, out.now);
        }
    }

    /// How far each group thread `thread` holds had applied.
    fn marks(&self, server: u32, thread: u32) -> Marks {
        let Srv { threads, places, .. } = &self.servers[ix(server)];
        let node = &threads[ix(thread)].node;
        let mut marks = Vec::new();
        for (&number, two) in places {
            for (g, _) in (0u16..).zip(two).filter(|(_, t)| **t == thread) {
                if let Some((group, _)) = node.group(number, g) {
                    marks.push(((number, g), group.applied()));
                }
            }
        }
        marks
    }
}
