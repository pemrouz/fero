//! How a planted mistake is caught on a configuration's seeds.

use crate::args::panic_text;
use sim::exec::Exec;
use sim::lead::{run_lead_seed, Config, LeadWorld, Plant, StreamOption};
use sim::lead_kernel::KernelPath;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Where a planted mistake was first caught on its configuration's seeds.
#[derive(Debug, Default)]
pub(crate) struct Catch {
    /// The first seed red with the plant and green without it, and what
    /// fired there.
    pub(crate) first: Option<(u64, String)>,
    /// Seeds red without the plant: skipped, never a catch (decision E13).
    pub(crate) skipped: Vec<u64>,
    /// Seeds run with the plant, less those skipped.
    pub(crate) tried: u64,
}

/// Runs seeds 1, 2, ... until one is red with the plant and green without
/// it, at most `max` seeds tried. `run(seed, planted)` runs one seed, with
/// the plant or without it, and gives the panic's text when it is red.
/// Decision E13: a catch counts only on a seed that is green without the
/// plant. A seed red with the plant and red without it is skipped, and the
/// next seed is tried; it does not count toward the seeds tried. The hunt
/// has an end (E13's dated line): it skips at most `max` seeds too, and
/// then ends with nothing caught. So a hunt that meets only red seeds runs
/// at most `max` of them, each twice.
fn first_catch(max: u64, mut run: impl FnMut(u64, bool) -> Result<(), String>) -> Catch {
    let mut c = Catch::default();
    let (mut seed, mut skipped) = (0, 0);
    while c.tried < max && skipped < max {
        seed += 1;
        let Err(msg) = run(seed, true) else {
            c.tried += 1;
            continue;
        };
        if run(seed, false).is_ok() {
            c.tried += 1;
            c.first = Some((seed, msg));
            break;
        }
        c.skipped.push(seed);
        skipped += 1;
    }
    c
}

/// `first_catch` on the leader-path world: `cfg`'s seeds under `opt`.
pub(crate) fn plant_catch(cfg: Config, opt: StreamOption, plant: Plant, max: u64) -> Catch {
    let world = |p: Plant| {
        let mut w = LeadWorld::<KernelPath>::new(cfg, opt);
        w.set_plant(p);
        Exec::new(w)
    };
    // A red seed leaves its world broken: the next seed starts a new one.
    let (mut planted, mut clean) = (world(plant), world(Plant::None));
    first_catch(max, |seed, with| {
        let e = if with { &mut planted } else { &mut clean };
        match catch_unwind(AssertUnwindSafe(|| run_lead_seed(e, seed))) {
            Ok(_) => Ok(()),
            Err(p) => {
                *e = world(if with { plant } else { Plant::None });
                Err(panic_text(p.as_ref()))
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plant_is_caught_only_on_a_seed_green_without_it() {
        // Seeds 2 and 3 are red without the plant; with it, 2, 3 and 4 are.
        let red_clean = |s: u64| s == 2 || s == 3;
        let red_planted = |s: u64| (2..=4).contains(&s);
        let c = first_catch(200, |seed, planted| {
            let red = if planted { red_planted(seed) } else { red_clean(seed) };
            if red {
                Err(format!("monitor: judge: seed {seed}"))
            } else {
                Ok(())
            }
        });
        assert_eq!(
            c.first,
            Some((4, "monitor: judge: seed 4".to_string())),
            "the catch is the first seed green without it"
        );
        assert_eq!(c.skipped, [2, 3], "the seeds red without the plant are skipped");
        assert_eq!(c.tried, 2, "seeds 1 and 4; the skipped ones do not count");
        // Skipped seeds do not use up the seeds a plant may try.
        let c = first_catch(4, |seed, planted| if planted || seed < 4 { Err(String::new()) } else { Ok(()) });
        assert_eq!((c.first.map(|f| f.0), c.skipped.as_slice(), c.tried), (Some(4), &[1, 2, 3][..], 1));
    }

    #[test]
    fn a_plants_hunt_that_meets_only_red_seeds_ends_with_nothing_caught() {
        // E13's dated line: a hunt skips at most as many seeds as it may
        // try. Before, a skipped seed counted toward nothing, so a hunt
        // whose every seed was red with the plant and red without it never
        // ended: a review saw `lead-plants` run 17 minutes on such a case.
        let mut runs = 0;
        let c = first_catch(5, |seed, _| {
            runs += 1;
            assert!(seed <= 5, "the hunt went past the seeds it may skip");
            Err("monitor: finish: red with the plant and without it".to_string())
        });
        assert_eq!((c.first, c.skipped.as_slice(), c.tried), (None, &[1, 2, 3, 4, 5][..], 0));
        assert_eq!(runs, 10, "each seed once with the plant and once without it");
        // A catch that sits behind more skipped seeds than the hunt may
        // try is not found: the stricter reading.
        let c = first_catch(2, |seed, planted| if planted || seed < 50 { Err(String::new()) } else { Ok(()) });
        assert_eq!((c.first, c.skipped.as_slice(), c.tried), (None, &[1, 2][..], 0));
        // Seeds green with the plant and skipped seeds, mixed: the hunt
        // ends at whichever count is full first.
        let c = first_catch(3, |seed, planted| if planted && seed % 2 == 0 { Ok(()) } else { Err(String::new()) });
        assert_eq!((c.first, c.skipped.as_slice(), c.tried), (None, &[1, 3, 5][..], 2));
    }
}
