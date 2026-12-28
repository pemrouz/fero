//! The directory host (spec/HEAL.md 2.13): the rows of `common/drows.rs`,
//! each a test here, and a timed reading.
//!
//! `a_lookup_round_trip_through_the_host` is ignored in the suite: run it
//! alone, under the box's timing lock, with
//! `cargo test --release -p io --test dirhost -- --ignored --nocapture`.

mod common;

use std::time::Instant;

use ::io::server::Server;
use common::drows::{self, free, listed, Caller};
use common::open::say;
use common::scratch::Scratch;
use common::server::{open, ports, Halts};

/// Runs row `name` of the table.
fn row(name: &str) {
    let (_, r) = drows::DIR_ROWS.iter().find(|(n, _)| *n == name).expect("a row of the table");
    if let Err(e) = r() {
        panic!("{name}: {e}");
    }
}

#[test]
fn a_server_hosts_the_directory_and_announces_what_it_opens() {
    row("a_server_hosts_the_directory_and_announces_what_it_opens");
}

#[test]
fn another_server_takes_the_host_s_place() {
    row("another_server_takes_the_host_s_place");
}

#[test]
fn a_caller_with_no_hello_is_ended_in_20_beats() {
    row("a_caller_with_no_hello_is_ended_in_20_beats");
}

#[test]
fn a_caller_that_never_reads_is_ended_past_the_cap() {
    row("a_caller_that_never_reads_is_ended_past_the_cap");
}

#[test]
fn two_links_hellos_share_no_nonce_bytes() {
    row("two_links_hellos_share_no_nonce_bytes");
}

/// Runs a row that takes every handle its process may open (SHELL 7.2), in
/// a child process of this binary, named by `IO_DIRHOST_HANDLES`.
fn alone(name: &str, r: fn() -> Result<(), String>) {
    if std::env::var_os("IO_DIRHOST_HANDLES").is_some() {
        if let Err(e) = r() {
            panic!("{name}: {e}");
        }
        return;
    }
    let (passed, text) = rule::copy::again(&[name], &[("IO_DIRHOST_HANDLES", "1")]);
    assert!(passed, "the child:\n{text}");
}

#[test]
fn a_caller_met_out_of_handles_is_taken_after() {
    alone("a_caller_met_out_of_handles_is_taken_after", drows::a_caller_met_out_of_handles_is_taken_after);
}

#[test]
fn a_first_caller_met_out_of_handles_is_taken_after() {
    alone("a_first_caller_met_out_of_handles_is_taken_after", drows::a_first_caller_met_out_of_handles_is_taken_after);
}

#[test]
fn a_closed_copy_is_withdrawn() {
    for name in [
        "a_closed_copy_is_withdrawn_under_one",
        "a_closed_copy_is_withdrawn_under_group",
        "a_closed_copy_is_withdrawn_under_shared",
    ] {
        row(name);
    }
}

/// A reading: the time of a `LOOKUP`'s round trip through the host on
/// loopback, the median and the 99th of 20,000, after 2,000 to warm.
#[test]
#[ignore = "a timed reading: run it alone"]
fn a_lookup_round_trip_through_the_host() {
    let halts = Halts::default();
    let dir = Scratch::new();
    let (hosts, rendezvous) = (ports(1), free());
    let s = Server::start(drows::opts(&dir, "shop", &hosts, rendezvous, &halts)).unwrap();
    open(&s, "orders");
    assert_eq!(listed(&[&s], rendezvous, "shop", "orders", &hosts, 5_000), hosts);
    let mut c = Caller::dial(rendezvous, "shop").unwrap();
    let mut times = Vec::new();
    for k in 0..22_000 {
        let at = Instant::now();
        assert_eq!(c.lookup("orders").as_deref(), Some(&hosts[..]));
        if k >= 2_000 {
            times.push(at.elapsed());
        }
    }
    times.sort();
    say(&format!("lookup round trip: median {:?}, 99th {:?}", times[times.len() / 2], times[times.len() * 99 / 100]));
    assert!(s.stop());
}
