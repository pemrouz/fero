//! What the kernel's step and the boundary with Node need of a store of rows
//! held as bytes. Two stores answer it: the baseline's (`store.rs`, a slot
//! per row and the row's bytes in a buffer of their own) and way 2's
//! (`store2.rs`, one 128-byte slot per row holding its versions, its shadow
//! and, when they fit, its bytes). Copied from probes/p4-perf/rust; the
//! stacked form adds the count of a window's notices and a full pass.

use crate::kernel::Op;
use crate::store::{Refused, Span};
use std::vec::Vec;

/// A store of rows held as bytes, behind the kernel's lock.
pub trait Rows: Send + Sync + std::fmt::Debug {
    /// Each key's slot (`u32::MAX` when it has none) into `out`: the judge's
    /// lookup. `keys` are spans of `src`.
    fn find_all(&self, src: &[u8], keys: &[(usize, usize)], hs: &mut Vec<u32>, out: &mut Vec<u32>);
    /// Whether the store keeps each row's version at the log end (way 2).
    fn holds_logend(&self) -> bool {
        false
    }
    /// A row's version at the log end, when the store keeps it.
    fn logend(&self, _slot: u32) -> u64 {
        0
    }
    /// Sets a row's version at the log end, when the store keeps it.
    fn set_logend(&self, _slot: u32, _v: u64) {}
    /// Applies some records of a batch, parsing each and finding its row.
    fn apply_spans(&mut self, b: &[u8], spans: &[Span]);
    /// Applies records whose parts and slots the judge found (way 1).
    fn apply_ops(&mut self, batches: &[Vec<u8>], ops: &[Op]);
    /// Opens a batch: until it closes, `take` waits.
    fn begin_batch(&mut self);
    /// Closes a batch.
    fn end_batch(&mut self);
    /// Whether a batch is part applied.
    fn in_batch(&self) -> bool;
    /// A slot's value and version as `data` knows them.
    fn read_slot_ver(&self, slot: usize) -> Option<(&[u8], u64)>;
    /// A slot's value as `data` knows it.
    fn read_slot(&self, slot: usize) -> Option<&[u8]> {
        self.read_slot_ver(slot).map(|(v, _)| v)
    }
    /// A row's value and version as `data` knows them.
    fn read_ver(&self, key: &[u8]) -> Option<(&[u8], u64)>;
    /// A row's slot, if `data` knows it as live.
    fn slot_of(&self, key: &[u8]) -> Option<usize>;
    /// A slot's value and version as applied (not as `data` was told).
    fn live_ver(&self, slot: usize) -> Option<(&[u8], u64)>;
    /// Live rows as `data` knows them.
    fn size(&self) -> usize;
    /// Hands the notices to JavaScript and starts a new window.
    fn take(&mut self, dst: &mut [u8]) -> Result<usize, Refused>;
    /// The bytes the rows hold.
    fn bytes_held(&self) -> usize;
    /// Records applied, batches applied, records refused.
    fn counts(&self) -> (u64, u64, u64);
    /// A planted mistake for the check: lose every n-th field write.
    fn set_plant_skip(&mut self, n: u64);
    /// The big tables, as (address, length), for advice to the system.
    fn regions(&self) -> Vec<(usize, usize)> {
        Vec::new()
    }
    /// A planted mistake for the check (the slot store): reads ignore the
    /// shadow.
    fn set_plant_live(&mut self) {}
    /// Notices left in this window (the slot store counts them).
    fn noticed(&self) -> u64 {
        0
    }
    /// Rows from `start` in slot order, as `data` knows them (the slot
    /// store): the bytes filled into `dst` and the next slot.
    fn dump(&self, start: usize, _dst: &mut [u8], _slots: bool) -> (usize, usize) {
        (0, start)
    }
}
