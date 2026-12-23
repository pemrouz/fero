//! `lead-plants` on the model's own path: each planted mistake on its
//! configuration, then on the scenarios that name it.

use crate::args::{
    config_healed, flag, heal_dial, monitor_of, option, panic_text, path_dial, quiet_hook, reading, writes_only_dial,
    Core,
};
use crate::kernel_plants::kernel_plants;
use crate::scripts::run_scenario;
use sim::exec::Exec;
use sim::lead::{run_lead_seed, Config, LeadWorld, Path, PathTally, Plant, Plantable, StreamOption, PLANTS};
use sim::lead_path::ModelPath;
use sim::lead_script::{SCENARIOS, SCRIPTS_WRITES_ONLY};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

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
    /// For a plant counted only if reached: the seeds tried, green with
    /// the plant, that reached it (`Plant::reached`).
    pub(crate) reached: u64,
}

/// What a plant's run on its configuration showed.
#[derive(Debug, PartialEq, Eq)]
enum Shown {
    /// Caught at this seed, by this panic.
    Caught(u64, String),
    /// Not caught in the seeds tried; reached in this many of them, for a
    /// plant counted only if reached.
    Missed(u64),
    /// Counted only if reached, and no seed tried reached it: it counts
    /// neither way.
    NotReached,
}

/// How a plant's catch reads. A plant counted only if reached (the
/// kernel's design, 4.1; the writes-only reading's s10) that a seed
/// reached and no seed caught is missed, like any other.
fn shown(c: Catch, if_reached: bool) -> Shown {
    match c.first {
        Some((seed, msg)) => Shown::Caught(seed, msg),
        None if if_reached && c.reached == 0 => Shown::NotReached,
        None => Shown::Missed(c.reached),
    }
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

/// `first_catch` on the model's world: `cfg`'s seeds under `opt`.
fn plant_catch(cfg: Config, opt: StreamOption, plant: Plant, max: u64) -> Catch {
    plant_catch_by::<ModelPath>(cfg, opt, plant, max, |t| plant.reached(t))
}

/// `plant_catch` on the path `P`, with `reach` telling from a seed's tally
/// how often the seed reached the plant (`Plant::reached` in a run), so a
/// test can count the reach of a plant that is never caught. The kernel's
/// plants count reach by their marker instead, so they give no `reach`.
pub(crate) fn plant_catch_by<P: Path + Plantable>(
    cfg: Config,
    opt: StreamOption,
    plant: Plant,
    max: u64,
    reach: impl Fn(&PathTally) -> Option<u64>,
) -> Catch {
    let world = |p: Plant| {
        let mut w = LeadWorld::<P>::new(cfg, opt);
        w.set_plant(p);
        Exec::new(w)
    };
    // A red seed leaves its world broken: the next seed starts a new one.
    let (mut planted, mut clean) = (world(plant), world(Plant::None));
    let mut reached = 0;
    let mut c = first_catch(max, |seed, with| {
        let e = if with { &mut planted } else { &mut clean };
        match catch_unwind(AssertUnwindSafe(|| run_lead_seed(e, seed))) {
            Ok(_) => {
                if with && reach(&e.world().tally()).is_some_and(|n| n > 0) {
                    reached += 1;
                }
                Ok(())
            }
            Err(p) => {
                *e = world(if with { plant } else { Plant::None });
                Err(panic_text(p.as_ref()))
            }
        }
    });
    c.reached = reached;
    c
}

/// `lead-plants [--path P]`: the model's plants, or on the kernel's path
/// the kernel's (`kernel_plants`).
pub(crate) fn lead_plants(args: &[String]) -> ExitCode {
    match path_dial(args, "lead-plants") {
        Some(Core::Model) => model_plants(args),
        Some(Core::Kernel) => kernel_plants(args),
        None => ExitCode::from(2),
    }
}

/// `lead-plants --option O [--max N] [--only id,...] [--heal N]
/// [--writes-only]`: each built plant on its configuration from seed 1
/// until a seed is red with it and green without it, at most `max` seeds;
/// then its scripted scenarios. With `--writes-only`: the stage-B plants,
/// on their configurations writes-only, then their scenarios of that
/// reading; a plant counted only if reached (s10) that no seed tried
/// reached is `unproven`, and counts neither way, and one that a seed
/// reached and no seed caught fails.
fn model_plants(args: &[String]) -> ExitCode {
    let Some((oname, opt)) = option(args, "lead-plants") else { return ExitCode::from(2) };
    let max: u64 = flag(args, "--max").and_then(|m| m.parse().ok()).unwrap_or(200);
    let only: Vec<&str> = flag(args, "--only").map(|o| o.split(',').collect()).unwrap_or_default();
    let Some(heal) = heal_dial(args, "lead-plants") else { return ExitCode::from(2) };
    let Some(wo) = writes_only_dial(args, "lead-plants", opt) else { return ExitCode::from(2) };
    let left = plants_left_out(&only, wo, opt);
    if !left.is_empty() {
        let what = if wo { "the stage-B plants" } else { "the built plants that apply" };
        eprintln!("sim-run lead-plants: --only names no plant this run holds: {}; it runs {what}", left.join(", "));
        return ExitCode::from(2);
    }
    quiet_hook();
    let (mut seen, mut all, mut unproven) = (0, 0, 0);
    for row in PLANTS.iter().filter(|r| runs_plant(r.plant, wo, opt)) {
        if !only.is_empty() && !only.contains(&row.id) {
            continue;
        }
        all += 1;
        let mut line = format!("{} {}", row.id, row.breaks);
        let mut good = true;
        if !row.config.is_empty() {
            let Some(cfg) = config_healed(row.config, heal, wo) else {
                println!("FAIL plant {}: its configuration {} is not built", row.id, row.config);
                continue;
            };
            let c = plant_catch(cfg, opt, row.plant, max);
            let skipped = c.skipped.clone();
            let tried = c.tried;
            match shown(c, wo && Plant::IF_REACHED.contains(&row.plant)) {
                Shown::NotReached => {
                    // Counted only if reached, and no seed tried reached
                    // it: it counts neither way.
                    all -= 1;
                    unproven += 1;
                    println!(
                        "unproven {line}: not reached in {tried} seeds of {}, writes-only; counted only if reached",
                        row.config
                    );
                    continue;
                }
                Shown::Missed(0) => {
                    good = false;
                    line.push_str(&format!(": NOT caught in {max} seeds of {}", row.config));
                }
                Shown::Missed(n) => {
                    good = false;
                    line.push_str(&format!(
                        ": NOT caught in {max} seeds of {}, though {n} of them reached it",
                        row.config
                    ));
                }
                Shown::Caught(seed, msg) => {
                    let m = monitor_of(&msg);
                    let inside = row.monitors.contains(&m.as_str());
                    good &= inside;
                    line.push_str(&format!(" caught by {m} at seed {seed} of {}", row.config));
                    if !inside {
                        line.push_str(&format!(", OUTSIDE its row: {msg}"));
                    }
                }
            }
            if !skipped.is_empty() {
                let s: Vec<String> = skipped.iter().map(u64::to_string).collect();
                line.push_str(&format!(" (skipped, red without the plant: seed {})", s.join(", ")));
            }
        }
        for name in row.scenarios.iter().filter(|n| SCENARIOS.contains(n) && (!wo || SCRIPTS_WRITES_ONLY.contains(n))) {
            match run_scenario(Core::Model, name, row.plant, opt) {
                Err(msg) => {
                    let m = monitor_of(&msg);
                    let inside = row.monitors.contains(&m.as_str());
                    good &= inside;
                    line.push_str(&format!("; scenario {name}: caught by {m}"));
                    if !inside {
                        line.push_str(&format!(", OUTSIDE its row: {msg}"));
                    }
                }
                Ok(r) => {
                    good = false;
                    line.push_str(&format!("; scenario {name}: NOT caught ({r:?})"));
                }
            }
        }
        if good {
            seen += 1;
            println!("caught {line}");
        } else {
            println!("FAIL plant {line}");
        }
    }
    let mut dial = if heal == Config::BASE.heal_ticks { String::new() } else { format!(", heal {heal}") };
    if unproven > 0 {
        dial.push_str(&format!(", {unproven} unproven: not reached"));
    }
    dial.push_str(reading(wo));
    if seen == all {
        println!("ok lead plants {oname}: {seen} of {all} planted mistakes seen{dial}");
        ExitCode::SUCCESS
    } else {
        println!("FAILED lead plants {oname}: {seen} of {all} planted mistakes seen{dial}");
        ExitCode::from(1)
    }
}

/// Whether `lead-plants` runs a plant's row under `opt`: a built plant
/// that applies to it, and with `--writes-only` a stage-B one.
fn runs_plant(plant: Plant, wo: bool, opt: StreamOption) -> bool {
    Plant::BUILT.contains(&plant) && plant.applies(opt) && (!wo || Plant::STAGE_B.contains(&plant))
}

/// The `--only` ids that name no plant this run holds.
fn plants_left_out<'a>(only: &[&'a str], wo: bool, opt: StreamOption) -> Vec<&'a str> {
    only.iter().copied().filter(|id| !PLANTS.iter().any(|r| r.id == *id && runs_plant(r.plant, wo, opt))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{args, code};

    /// Whether a seed of `cfg` under `opt` is green with no plant.
    fn green(cfg: Config, opt: StreamOption, seed: u64) -> bool {
        let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
        catch_unwind(AssertUnwindSafe(|| run_lead_seed(&mut e, seed))).is_ok()
    }

    #[test]
    fn under_kbg_c0_s04_is_caught_on_calls_only_where_calls_is_green() {
        // Seed 5 of `calls` is red under kbg-c0 with no plant at the page's
        // heal (it needs 251 calm ticks). The plant runner once read s04's
        // red at seed 5 as its catch, by `finish`, outside s04's row; and
        // with s04's K-b form not built, no other seed caught it.
        let opt = StreamOption::parse("kbg-c0").expect("an option");
        let cfg = Config::CALLS;
        let row = Plant::S04.row().expect("s04's row");
        let c = plant_catch(cfg, opt, Plant::S04, 200);
        let (seed, msg) = c.first.expect("s04 is caught");
        assert!(green(cfg, opt, seed), "the catch's seed {seed} is green with no plant");
        assert!(row.monitors.contains(&monitor_of(&msg).as_str()), "caught by a monitor of its row: {msg}");
        for s in &c.skipped {
            assert!(!green(cfg, opt, *s), "a skipped seed {s} is red with no plant");
        }
    }

    #[test]
    fn a_plant_counted_only_if_reached_fails_when_reached_and_not_caught() {
        // s10 in the writes-only reading counts only if reached (the
        // kernel's design, 4.1). The runner once called every s10 that no
        // seed caught "unproven: not reached", reached or not, so in that
        // reading s10 could never fail.
        let missed = |reached: u64| Catch { tried: 200, reached, ..Catch::default() };
        assert_eq!(shown(missed(3), true), Shown::Missed(3), "reached and not caught is a miss");
        assert_eq!(shown(missed(0), true), Shown::NotReached, "reached on no seed tried counts neither way");
        assert_eq!(shown(missed(0), false), Shown::Missed(0), "any other plant not caught is a miss");
        let caught = Catch { first: Some((4, "monitor: answers: x".into())), tried: 4, reached: 1, ..Catch::default() };
        assert_eq!(shown(caught, true), Shown::Caught(4, "monitor: answers: x".into()));
        // On the model's world: s10 on `tail`'s writes-only seeds is
        // reached, and caught at the first seed tried.
        let opt = StreamOption::parse("kag-c0").expect("an option");
        let tail = Config { writes_only: true, ..Config::TAIL };
        let c = plant_catch(tail, opt, Plant::S10, 3);
        assert!(matches!(shown(c, true), Shown::Caught(1, ref m) if monitor_of(m) == "answers"));
        // A plant with no reach counter counts no reach.
        let c = plant_catch(tail, opt, Plant::M2, 1);
        assert_eq!((c.first.map(|f| f.0), c.reached), (Some(1), 0));
        // The count of seeds that reached a plant, on the model's world:
        // no plant, which no seed catches, read by s10's counter, which
        // rises on `tail`'s writes-only seeds with or without s10. Each
        // seed tried that reached it counts, and the run reads as a miss.
        let c = plant_catch_by::<ModelPath>(tail, opt, Plant::None, 3, |t| Plant::S10.reached(t));
        assert_eq!((c.first.as_ref(), c.tried), (None, 3), "no plant is caught");
        assert!(matches!(shown(c, true), Shown::Missed(n) if n > 0), "reached, not caught: a miss");
    }

    #[test]
    fn only_names_a_plant_the_run_has() {
        // `--only` with an id the run does not hold once ran no plant and
        // ended `ok lead plants kag-c0: 0 of 0`: an unknown id, or with
        // `--writes-only` a plant that is not a stage-B one, such as s09.
        let two = code(ExitCode::from(2));
        for only in ["nosuch", "s09", "M2,s09"] {
            let a = args(&["lead-plants", "--option", "kag-c0", "--writes-only", "--only", only]);
            assert_eq!(code(lead_plants(&a)), two, "--only {only}");
        }
        let a = args(&["lead-plants", "--option", "kag-c0", "--only", "nosuch"]);
        assert_eq!(code(lead_plants(&a)), two);
        assert_eq!(plants_left_out(&["M2", "s09"], true, StreamOption::parse("kag-c0").expect("an option")), ["s09"]);
        assert!(plants_left_out(&["M2", "s09"], false, StreamOption::parse("kag-c0").expect("an option")).is_empty());
    }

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
        assert_eq!((c.first.clone(), c.skipped.as_slice(), c.tried), (None, &[1, 2, 3, 4, 5][..], 0));
        assert_eq!(runs, 10, "each seed once with the plant and once without it");
        assert_eq!(shown(c, false), Shown::Missed(0), "nothing caught: the plant is missed");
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
