//! The room (spec/SHELL.md 2.8, "The hop's cuts, before H8", cut 2): the
//! one buffer the line calls that fill a buffer write into.
//!
//! It is made once, of the take room's length, and never grown, cut or
//! moved: it goes whole to the kernel thread with each call that fills it
//! (a take, a read, and at H8 call 4's health) and comes back in the
//! call's answer, Node having written from its first byte as many bytes
//! as the answer says. The addon makes one external `ArrayBuffer` over
//! its bytes at its start (H8), so JavaScript reads each answer where Node
//! wrote it and the main thread copies nothing. The memory is Rust's: no
//! pointer to JavaScript's memory crosses to the kernel thread.

/// One buffer of a fixed length, lent whole with each call that fills it.
#[derive(Debug, Default)]
pub struct Room {
    bytes: Box<[u8]>,
}

impl Room {
    /// A room of `len` bytes, zeroed: the main thread's, made once.
    #[must_use]
    pub fn new(len: usize) -> Room {
        Room { bytes: vec![0; len].into_boxed_slice() }
    }

    /// Its length, the room a call that fills it has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether it has no bytes: only the empty room a call's room leaves
    /// behind while it is out.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Where its bytes start: the same for its whole life, so the addon
    /// makes its one external buffer over them once.
    #[must_use]
    pub fn addr(&self) -> usize {
        self.bytes.as_ptr().addr()
    }

    /// The first `n` bytes, what a call's answer says it filled.
    ///
    /// # Panics
    /// When `n` is past its length: Node never fills more than its room.
    #[must_use]
    pub fn filled(&self, n: u64) -> &[u8] {
        let n = usize::try_from(n).expect("io: a call's length fits a usize");
        &self.bytes[..n]
    }

    /// Its bytes, for Node to write into.
    pub(crate) fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::Room;

    #[test]
    fn a_room_keeps_its_place_and_length_when_moved() {
        let r = Room::new(4096);
        let (at, len) = (r.addr(), r.len());
        let moved = std::thread::spawn(move || r).join().unwrap();
        assert_eq!((moved.addr(), moved.len()), (at, len));
        assert!(Room::default().is_empty() && !moved.is_empty());
        assert_eq!(moved.filled(3), [0, 0, 0]);
    }
}
