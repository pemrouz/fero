//! The row store's parts (DESIGN 2.2, 2.3; ROWSTORE parts 2 and 4), as
//! step B2 builds them: long rows and their free list.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::Big;

/// The message a closure panicked with, or none if it returned.
fn panic_text(f: impl FnOnce()) -> Option<String> {
    let err = catch_unwind(AssertUnwindSafe(f)).err()?;
    if let Some(s) = err.downcast_ref::<String>() {
        return Some(s.clone());
    }
    Some(err.downcast_ref::<&str>().map_or_else(String::new, |s| (*s).to_string()))
}

// ---- long rows ----

#[test]
fn a_buffer_given_back_is_taken_again_with_its_room() {
    let mut big = Big::new();
    let a = big.take();
    let b = big.take();
    assert_eq!((a, b), (0, 1));
    big.bytes_mut(a).extend_from_slice(&[7; 1000]);
    big.bytes_mut(b).extend_from_slice(b"long");
    assert_eq!((big.made(), big.held(), big.spare()), (2, 2, 0));
    big.give(a);
    assert_eq!((big.made(), big.held(), big.spare()), (2, 1, 1));
    let again = big.take();
    assert_eq!(again, a, "the free list's buffer is taken before a new one is made");
    assert!(big.bytes(again).is_empty(), "a buffer given back is emptied");
    assert!(big.bytes_mut(again).capacity() >= 1000, "a buffer given back keeps its room");
    assert_eq!(big.bytes(b), b"long", "the other buffer is untouched");
    assert_eq!((big.made(), big.held(), big.spare()), (2, 2, 0));
}

#[test]
fn the_free_list_is_last_in_first_out() {
    let mut big = Big::new();
    let ids: Vec<u32> = (0..5).map(|_| big.take()).collect();
    assert_eq!(ids, [0, 1, 2, 3, 4]);
    for n in [1, 3, 0] {
        big.give(n);
    }
    let again: Vec<u32> = (0..4).map(|_| big.take()).collect();
    assert_eq!(again, [0, 3, 1, 5], "given back last, taken first; then a new one");
    assert_eq!((big.made(), big.held(), big.spare()), (6, 6, 0));
}

#[test]
fn a_buffer_no_row_holds_is_a_fault() {
    let gone = "row-store.1: long row buffer 0 is held by no row";
    let never = "row-store.1: long row buffer 9 is held by no row";
    let mut big = Big::new();
    let n = big.take();
    big.give(n);
    assert_eq!(panic_text(|| big.give(n)).as_deref(), Some(gone), "given back twice");
    assert_eq!(
        panic_text(|| {
            let _ = big.bytes(n);
        })
        .as_deref(),
        Some(gone),
        "read once given back"
    );
    assert_eq!(
        panic_text(|| {
            let _ = big.bytes_mut(n);
        })
        .as_deref(),
        Some(gone),
        "written once given back"
    );
    assert_eq!(
        panic_text(|| {
            let _ = big.bytes(9);
        })
        .as_deref(),
        Some(never),
        "never taken"
    );
    assert_eq!(panic_text(|| big.give(9)).as_deref(), Some(never), "never taken");
}
