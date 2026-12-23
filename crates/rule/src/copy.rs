//! A rule switched off in a process of its own.
//!
//! The tests of one binary run in one process and share its one switch. So a
//! test that shows a rule bites runs its own binary again, with the rule off
//! and only the tests that must go red: [`bites`]. A test calls [`arm`]
//! before its first marker: it leaves every rule on, and in such a copy the
//! one rule off.

use std::process::Command;
use std::sync::Once;

/// The variable that names, in a copy, the rule that is off.
pub const OFF: &str = "RULE_OFF_IN_COPY";

/// Switches every rule on, once for the process, whatever `RULE_OFF` says in
/// the shell; then, in a copy that [`bites`] runs, its rule off.
pub fn arm() {
    static ARMED: Once = Once::new();
    ARMED.call_once(|| {
        #[cfg(feature = "switch")]
        {
            crate::switch_all_on();
            if let Ok(id) = std::env::var(OFF) {
                crate::switch_off(&id);
            }
        }
    });
}

/// Runs `tests` of this test binary again and alone, in a process with `env`
/// set and none of the shell's rule switches: whether each passed, and what
/// the process printed.
pub fn again(tests: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let out = Command::new(std::env::current_exe().expect("this test binary"))
        .args(["--exact", "--test-threads", "1"])
        .args(tests)
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .envs(env.iter().copied())
        .output()
        .expect("a copy of this test binary runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success() && text.contains(&format!(" {} passed;", tests.len())), text)
}

/// Runs `test` in a copy of this binary with the rule `id` off: it must fail.
#[cfg(feature = "switch")]
pub fn bites(id: &str, test: &str) {
    bites_each(id, &[test]);
}

/// As [`bites`], and the copy must print `says`: it fails where the rule is
/// checked, and nowhere before.
#[cfg(feature = "switch")]
pub fn bites_saying(id: &str, test: &str, says: &str) {
    let text = bites_each(id, &[test]);
    assert!(text.contains(says), "the copy with {id} off fails elsewhere, not saying {says:?}:\n{text}");
}

/// As [`bites`], for `tests`: each must fail. What the copy printed.
#[cfg(feature = "switch")]
pub fn bites_each(id: &str, tests: &[&str]) -> String {
    let (_, text) = again(tests, &[(OFF, id)]);
    assert!(text.contains(&format!(" {} failed;", tests.len())), "the copy with {id} off:\n{text}");
    text
}
