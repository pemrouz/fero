//! Seeds of the leader-path world, run one after another, a red one caught.

use crate::args::panic_text;
use sim::exec::{Exec, Outcome};
use sim::lead::{run_lead_seed, Config, LeadWorld, Plant, StreamOption};
use sim::lead_kernel::KernelPath;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// A configuration under one plant, or none, and the world its seeds run in.
pub(crate) struct Seeds {
    cfg: Config,
    opt: StreamOption,
    plant: Plant,
    exec: Exec<LeadWorld<KernelPath>>,
}

impl Seeds {
    pub(crate) fn new(cfg: Config, opt: StreamOption, plant: Plant) -> Seeds {
        Seeds { cfg, opt, plant, exec: fresh(cfg, opt, plant) }
    }

    /// The world, as the last seed left it.
    pub(crate) fn world(&self) -> &LeadWorld<KernelPath> {
        self.exec.world()
    }

    /// Runs one seed: its outcome, or a red seed's panic text. A red seed
    /// leaves its world broken, so the next one starts in a new one.
    pub(crate) fn run(&mut self, seed: u64) -> Result<Outcome, String> {
        catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut self.exec, seed))).map_err(|p| {
            self.exec = fresh(self.cfg, self.opt, self.plant);
            panic_text(p.as_ref())
        })
    }
}

fn fresh(cfg: Config, opt: StreamOption, plant: Plant) -> Exec<LeadWorld<KernelPath>> {
    let mut w = LeadWorld::new(cfg, opt);
    w.set_plant(plant);
    Exec::new(w)
}
