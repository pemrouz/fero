//! The links table (spec/SHELL.md 5.3; 2.7, "As built at H5"): each row of
//! `tests/common/lrows.rs`, the rows on one link's bytes and the rows on
//! real loopback sockets, with every rule on. `tests/plants.rs` runs the
//! same rows with each rule switched off in turn.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::Row;

fn run(rows: &[(&str, Row)]) {
    let mut red = Vec::new();
    for (name, row) in rows {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => red.push(format!("{name}: {why}")),
            Err(_) => red.push(format!("{name}: panicked")),
        }
    }
    assert!(red.is_empty(), "red rows:\n{}", red.join("\n"));
}

#[test]
fn the_links_table_on_bytes() {
    run(common::lrows::LINK_ROWS);
}

#[test]
fn the_links_table_on_sockets() {
    run(common::lrows::SOCKET_ROWS);
}

/// The rows under the test feature `tls-timing` (spec/SHELL.md 2.11):
/// `cargo test --release -p io --features tls-timing`.
#[cfg(feature = "tls-timing")]
#[test]
fn the_links_table_under_tls() {
    run(common::lrows::tls::TLS_ROWS);
}

/// The row that runs a process out of handles (SHELL 7.2, found at H5): in
/// a child process of this binary, named by `IO_LINKS_HANDLES`, since it
/// takes every handle the process may open and the other tests here run
/// beside it.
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
