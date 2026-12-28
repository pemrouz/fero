//! The table of a sitting's readings, and the page's rules.

use crate::Form;
use std::fmt::Write;

const ROUNDS: usize = 3;
const RATES: [u64; 3] = [0, 70, 140];

struct Reading {
    form: String,
    tape: u64,
    journal: f64,
    p50: f64,
    p99: f64,
    taped: f64,
    trimmed: u64,
}

/// A line run.sh kept: "round 1 base tape 0 journal 61.2 MB/s p50 ...".
fn reading(line: &str) -> Option<Reading> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let after = |name: &str| words.get(words.iter().position(|w| *w == name)? + 1).copied();
    Some(Reading {
        form: (*words.get(2)?).to_string(),
        tape: after("tape")?.parse().ok()?,
        journal: after("journal")?.parse().ok()?,
        p50: after("p50")?.parse().ok()?,
        p99: after("p99")?.parse().ok()?,
        taped: after("taped")?.parse().ok()?,
        trimmed: after("trimmed")?.parse().ok()?,
    })
}

pub fn table(text: &str) -> String {
    let all: Vec<Reading> = text.lines().filter_map(reading).collect();
    let of = |form: Form, tape: u64| all.iter().filter(move |r| r.form == form.name() && r.tape == tape);
    let journal = |form, tape| of(form, tape).map(|r| r.journal).collect::<Vec<_>>();
    let mut out = String::from(
        "| Form | Tape MB/s | Journal MB/s, each round | Flush p50 ms | Flush p99 ms | Tape written MB/s | Segments trimmed |\n\
         |---|---|---|---|---|---|---|\n",
    );
    for form in Form::ALL {
        for tape in RATES.into_iter().filter(|&t| of(form, t).next().is_some()) {
            let cells = |f: fn(&Reading) -> String| of(form, tape).map(f).collect::<Vec<_>>().join(", ");
            let _ = writeln!(
                out,
                "| {} | {tape} | {} | {} | {} | {} | {} |",
                form.name(),
                cells(|r| format!("{:.1}", r.journal)),
                cells(|r| format!("{:.2}", r.p50)),
                cells(|r| format!("{:.2}", r.p99)),
                cells(|r| format!("{:.0}", r.taped)),
                cells(|r| r.trimmed.to_string()),
            );
        }
    }
    out.push('\n');
    if of(Form::Base, 140).next().is_some() {
        let base = journal(Form::Base, 140);
        for (design, what, its) in [
            ("A", "base at 70 against base at 140", journal(Form::Base, 70)),
            ("B", "early against base, both at 140", journal(Form::Early, 140)),
            ("C", "written against base, both at 140", journal(Form::Written, 140)),
            ("D", "direct against base, both at 140", journal(Form::Direct, 140)),
        ] {
            let _ = writeln!(out, "{design}: {} ({what})", verdict(&its, &base));
        }
    } else {
        for form in [Form::Both, Form::Through] {
            for tape in [70, 140] {
                let v = verdict(&journal(form, tape), &journal(Form::Written, tape));
                let _ = writeln!(out, "D on top of C, {}: {v} (against written, both at {tape})", form.name());
            }
        }
    }
    out
}

/// A design passes when each of its readings beats each of the base's. An
/// equal reading beats nothing.
fn verdict(its: &[f64], base: &[f64]) -> &'static str {
    if its.len() != ROUNDS || base.len() != ROUNDS {
        "no verdict, readings are missing"
    } else if its.iter().all(|i| base.iter().all(|b| i > b)) {
        "pass"
    } else {
        "fail"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_design_passes_only_when_each_reading_beats_each_of_the_bases() {
        let base = [60.0, 62.0, 61.0];
        assert_eq!(verdict(&[63.0, 70.0, 62.1], &base), "pass");
        assert_eq!(verdict(&[63.0, 70.0, 61.9], &base), "fail");
        assert_eq!(verdict(&[63.0, 70.0, 62.0], &base), "fail");
        assert_eq!(verdict(&[63.0, 70.0], &base), "no verdict, readings are missing");
    }

    #[test]
    fn a_verdict_takes_the_page_s_form_and_rate() {
        let mut text = String::new();
        for round in 1..=3 {
            for (form, tape, mb) in [
                ("base", 0, 90),
                ("base", 70, 80),
                ("base", 140, 60),
                ("early", 70, 99),
                ("early", 140, 50),
                ("written", 140, 61),
                ("direct", 140, 60),
            ] {
                text += &format!(
                    "round {round} {form} tape {tape} journal {mb}.000 MB/s p50 1.0 ms p99 2.0 ms flushes 9 taped 7.0 MB/s trimmed 0\n"
                );
            }
        }
        let t = table(&text);
        for want in ["A: pass", "B: fail", "C: pass", "D: fail", "| base | 70 | 80.0, 80.0, 80.0 | 1.00,"] {
            assert!(t.contains(want), "{want} is not in\n{t}");
        }
        assert!(!t.contains("| both"), "a form with no reading is in\n{t}");
    }

    #[test]
    fn with_no_base_the_forms_on_top_of_written_are_judged_at_each_rate() {
        let mut text = String::new();
        for round in 1..=3 {
            for (form, tape, mb) in [
                ("written", 70, 60),
                ("written", 140, 50),
                ("both", 70, 61),
                ("both", 140, 50),
                ("through", 70, 59),
                ("through", 140, 51),
            ] {
                text += &format!(
                    "round {round} {form} tape {tape} journal {mb}.000 MB/s p50 1.0 ms p99 2.0 ms flushes 9 taped 7.0 MB/s trimmed 0\n"
                );
            }
        }
        let t = table(&text);
        for want in ["both: pass (against written, both at 70)", "both: fail (against written, both at 140)"] {
            assert!(t.contains(want), "{want} is not in\n{t}");
        }
        for want in ["through: fail (against written, both at 70)", "through: pass (against written, both at 140)"] {
            assert!(t.contains(want), "{want} is not in\n{t}");
        }
    }
}
