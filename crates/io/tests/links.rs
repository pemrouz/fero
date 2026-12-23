//! Two parts of the links table (spec/SHELL.md 5.3; 2.7) that cannot run
//! with the rest, which `tests/plants.rs` runs: the rows under TLS, and the
//! one that takes every handle its process may open.

mod common;

use rule::plants::{red, Check};

fn run(rows: &'static [(&'static str, Check)]) {
    let red = red(rows.iter().copied());
    assert!(
        red.is_empty(),
        "red rows:
{}",
        red.join(
            "
"
        )
    );
}

/// The rows under the test feature `tls-timing` (spec/SHELL.md 2.11):
/// `cargo test --release -p io --features tls-timing`.
#[cfg(feature = "tls-timing")]
#[test]
fn the_links_table_under_tls() {
    run(common::lrows::tls::TLS_ROWS);
}

/// The row that runs a process out of handles (SHELL 7.2), in a child
/// process of this binary, named by `IO_LINKS_HANDLES`.
#[test]
fn an_accept_out_of_handles_is_tried_again() {
    const ROW: &str = "an_accept_out_of_handles_is_tried_again";
    if std::env::var_os("IO_LINKS_HANDLES").is_some() {
        run(&[(ROW, common::lrows::an_accept_out_of_handles_is_tried_again)]);
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([ROW, "--exact", "--nocapture", "--test-threads", "1"])
        .env("IO_LINKS_HANDLES", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "the child:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
