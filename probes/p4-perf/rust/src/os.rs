//! Way 5a: advice to the system about the store's memory. Not kernel code:
//! the kernel stays free of `unsafe`; the shell (here, the boundary) asks.

use std::ffi::{c_int, c_void};

/// Linux's advice that a range may use huge pages.
const MADV_HUGEPAGE: c_int = 14;
/// A huge page: 2 MB on this machine (x86-64).
const HUGE: usize = 2 << 20;

extern "C" {
    /// The C library's `madvise`.
    fn madvise(addr: *mut c_void, len: usize, advice: c_int) -> c_int;
}

/// Asks the system to back each range with huge pages. It must come before
/// the memory is first touched: pages already made stay small until the
/// system's background collapse gets to them. Only whole 2 MB pages inside a
/// range can be huge. Returns how many bytes were advised.
#[allow(unsafe_code)] // a call into the C library; the block says why it is sound
pub fn advise_huge(regions: &[(usize, usize)]) -> usize {
    let mut done = 0;
    for &(addr, len) in regions {
        let start = addr.div_ceil(HUGE) * HUGE;
        let end = (addr + len) / HUGE * HUGE;
        if end > start {
            // SAFETY: the range lies inside an allocation its owner keeps;
            // advice only says how to back its pages, and MADV_HUGEPAGE never
            // changes their contents or makes them invalid.
            let r = unsafe { madvise(start as *mut c_void, end - start, MADV_HUGEPAGE) };
            if r == 0 {
                done += end - start;
            }
        }
    }
    done
}

/// Way 5e: a hint that the cache line holding `*p` will be read soon. The
/// processor starts fetching it and goes on at once; it never faults and
/// never changes memory, whatever the address.
#[allow(unsafe_code)] // an intrinsic that needs it; the block says why it is sound
pub fn prefetch<T>(p: &T) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: `prefetcht0` only hints; the reference is valid anyway, and
    // the SSE feature it needs is part of every x86-64 processor.
    unsafe {
        std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>((p as *const T).cast());
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = p;
}
