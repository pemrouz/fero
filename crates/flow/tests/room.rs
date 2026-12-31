//! What a link's waiting pictures keep of the process's memory
//! (`subscribe.31`; client DESIGN 2.10, "A picture across steps"), read
//! from the process itself: flow counts the bytes of rows its parts hold,
//! and a buffer that was sent and kept shows in no count of flow's.

extern crate alloc;

mod common;

use common::{bytes_value, key, links, load, seal, slot, step, sub, L1};
use flow::{Effect, Input, Took, QUEUE_CAP};
use wire::Version;

/// The most bytes of rows Node's walks write a step (`WALK_BYTES` in the
/// kernel's `live.rs`).
const STEP: u64 = 64 << 10;

/// The process's memory now, in bytes.
fn resident() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux's own reading");
    let line = status.lines().find(|l| l.starts_with("VmRSS:")).expect("VmRSS");
    line.split_whitespace().nth(1).and_then(|n| n.parse::<u64>().ok()).expect("a number of kB") * 1024
}

/// A client asks for 200 whole pictures of rows near 1 MB on one link and
/// takes every frame. Node walks them in turns, a row a step, so each
/// sends some rows and waits. What they hold together stays near the
/// link's cap: a picture that waits keeps no room of a part it sent.
#[test]
fn pictures_that_wait_keep_no_room_of_the_parts_they_sent() {
    const PICTURES: u64 = 200;
    let mut l = links();
    load(&mut l, &[(slot("u1"), 1)]);
    for n in 1..=PICTURES {
        sub(&mut l, L1, n, None);
    }
    let (k, v) = (key("r"), bytes_value(900_000, 7));
    let before = resident();
    let mut taken = vec![0u64; usize::try_from(PICTURES).unwrap()];
    let mut most = 0;
    for _ in 0..4 {
        for n in 1..=PICTURES {
            let mut p = l.picture(L1, n).expect("the picture waits for its walk");
            p.limit(STEP);
            if p.row(&k, Version::new(0, 1).unwrap(), &v) == Took::Row {
                taken[usize::try_from(n).unwrap() - 1] += 1;
            }
            p.pause();
            let fx = seal(&mut l);
            for e in &fx.list {
                if let Effect::Frame { link, pieces } = e {
                    step(&mut l, Input::Sent { link: *link, bytes: fx.frame_len(*pieces) });
                }
            }
            most = most.max(resident().saturating_sub(before));
        }
    }
    assert!(taken.iter().all(|&t| t > 0), "every picture moved: {taken:?}");
    assert!(most < 6 * QUEUE_CAP, "{PICTURES} pictures on one link hold {most} bytes, its cap is {QUEUE_CAP}");
}
