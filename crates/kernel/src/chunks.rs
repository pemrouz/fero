//! The resource's list of chunks of places (ROWSTORE part 4; DESIGN 2.2).
//!
//! A row number is a place's index in this list. The list belongs to the
//! resource, not to one group, so it is passed into each step and each
//! view, never held by a group: two groups can share one with no state
//! shared between steps.
//!
//! The door names it from step B1; its chunks, places and row numbers come
//! at step B2. Until then it holds nothing.

/// The resource's chunks of places. Empty until step B2.
#[derive(Debug, Default)]
pub struct Chunks {}

impl Chunks {
    /// A list with no chunk yet.
    #[must_use]
    pub fn new() -> Chunks {
        Chunks {}
    }
}
