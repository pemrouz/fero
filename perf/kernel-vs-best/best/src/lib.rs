//! Best: the fastest form the slice 0 probes found for judging and applying
//! writes over rows held as bytes (probe P4, "The stacked form"; its page
//! is probes/p4/README.md). The kernel's relative pins are timed
//! against it, so its code does not change: a change here moves every bar.
//!
//! The probe also had a boundary with Node, which the bench never built; it
//! is in git at 06104b4d, probes/p4-perf/best. So are the other probe folders
//! these files say they were copied from.

pub mod engine;
pub mod judge;
pub mod kernel;
pub mod os;
pub mod rows;
pub mod store;
pub mod store2;
pub mod value;
