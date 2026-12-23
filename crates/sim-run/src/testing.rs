//! What the modes' tests share.

use std::process::ExitCode;

pub(crate) fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

pub(crate) fn code(c: ExitCode) -> String {
    format!("{c:?}")
}
