//! Every stream stage D makes keeps bit 63 clear (the kernel's design, 6,
//! D4's row).
//!
//! Bit 63 of a stream's id marks a deriver reader's stream (SHAPES 5.2
//! field 5), and a record in such a stream carries bit 6 in its kind. Stage D makes two kinds of stream that no
//! client holds. The slot leader's own, in which a handler's writes to its
//! own group go: the kernel names it, id 0 (`hand.rs`'s `OWN`). And a
//! run's, in which a handler's writes to the other group go: the world
//! names it here, and a server's build will (SHAPES 5.2 field 5). A call's
//! take record goes in the caller's stream.
//!
//! This test runs seeds of `calls` on the kernel's path under `kag-c0`,
//! with every rule on, and reads every record of every copy's log with the
//! plain codec's strict reader, which shares no code with the bytes'
//! crate; the test names nothing of that crate either, so a mistake there
//! cannot pass through it (`tests/rules.rs`). Each record's stream must
//! have bit 63 clear, and no record may be marked.
//! It also wants a take record, a record in the own stream and a record in
//! a run's stream each seen, so it cannot pass on a world that makes none.

use sim::exec::Exec;
use sim::lead::{is_run_stream, run_lead_seed, Config, LeadWorld, StreamOption, GROUPS, SERVERS};
use sim::lead_kernel::KernelPath;
use sim::lead_plain_shapes::{read_batch, Body, Outcome};

/// The bit of a stream's id that marks a deriver reader's stream (SHAPES
/// 5.2 field 5), written here from the page, not taken from the codec.
const MARK_STREAM: u64 = 1 << 63;

/// The slot leader's own stream: the kernel's `hand.rs` names it `OWN`.
const OWN: u64 = 0;

#[test]
fn every_stream_in_a_log_with_calls_keeps_bit_63_clear() {
    let cfg = Config::named("calls").expect("one of the page's configurations");
    let (mut records, mut takes, mut own, mut runs) = (0u64, 0u64, 0u64, 0u64);
    for seed in 1..=20 {
        let mut exec = Exec::new(LeadWorld::<KernelPath>::new(cfg, StreamOption::Pick));
        run_lead_seed(&mut exec, seed);
        let w = exec.world();
        for server in 0..SERVERS {
            for group in 0..GROUPS {
                for e in w.log_of(server, group).iter().filter(|e| !e.data.is_empty()) {
                    let at = format!("seed {seed}, server {server}, group {group}, entry {}", e.index);
                    let (_, recs) =
                        read_batch(&e.data).unwrap_or_else(|r| panic!("{at}: the batch does not read: {r:?}"));
                    for r in recs {
                        assert!(!r.mark, "{at}: a marked record, and this world has no deriver: {r:?}");
                        let n = r.numbers.unwrap_or_else(|| panic!("{at}: a record with no stream: {r:?}"));
                        assert_eq!(n.stream & MARK_STREAM, 0, "{at}: bit 63 is set in the stream of {r:?}");
                        records += 1;
                        takes += u64::from(matches!(r.body, Body::Outcome(_, Outcome::CallTaken)));
                        own += u64::from(n.stream == OWN);
                        runs += u64::from(is_run_stream(n.stream));
                    }
                }
            }
        }
    }
    assert!(takes > 0, "no take record in {records} records");
    assert!(own > 0, "no record in the slot leader's own stream in {records} records");
    assert!(runs > 0, "no record in a run's stream in {records} records");
}

#[test]
fn the_check_tells_a_marked_stream() {
    // The mask the test reads is bit 63, and neither kind of stream stage
    // D makes has it.
    assert_eq!(MARK_STREAM, 0x8000_0000_0000_0000);
    assert_eq!(OWN & MARK_STREAM, 0);
    assert!(is_run_stream((3 << 40) | 7) && !is_run_stream(OWN) && !is_run_stream(MARK_STREAM | (3 << 40)));
}
