//! Node's half of quiet groups (spec/HEAL.md 2.9, "What Node does"): the
//! views of each copy's quiet state and the park's end.

use crate::node::Node;
use crate::quiet::State;

impl Node {
    /// The quiet state of the copy of group `group` of resource `resource`;
    /// none for a copy not here, or while Node runs no quiet copy.
    #[must_use]
    pub fn quiet(&self, resource: u64, group: u16) -> Option<State> {
        let _ = (resource, group);
        None
    }

    /// When this thread must next take a `Tick`, as steady milliseconds,
    /// once it has no copy in a turn and nothing else timed ("A thread's
    /// turns and its park"); none while it ticks every tick.
    #[must_use]
    pub fn idle_until(&self) -> Option<u64> {
        None
    }
}
