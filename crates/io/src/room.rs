//! The room (spec/SHELL.md 2.8, "The hop's cuts, before H8", cut 2): a
//! buffer the line calls that fill a buffer write into.
//!
//! A room goes to the kernel thread with each call that fills it (a take,
//! a read, and since H8 call 4's health) and comes back in the call's
//! answer, Node having written from its first byte as many bytes as the
//! answer says. It is never cut or moved while it lives. A call asks as
//! many bytes as its caller's buffer holds, at most the room's length, and
//! the tape records that size (2.8, "As built at H8", pick 4). The take
//! room is made once, of its length, and never grown: `bare` and the
//! tests make one a server, and the addon's is one for the process, kept
//! and never freed (`line.rs`, "H8's review fixes", fix 2), over whose
//! bytes the addon makes one external `ArrayBuffer`, so JavaScript reads
//! each take where Node wrote it and the main thread copies nothing. The
//! addon's read room is not the take room: it is made anew, larger, when
//! a call asks more than it holds (`line.rs`). The memory is Rust's: no
//! pointer to JavaScript's memory crosses to the kernel thread.

/// One buffer of a fixed length, lent with each call that fills it.
#[derive(Debug, Default)]
pub struct Room {
    bytes: Bytes,
    /// How many of its bytes the next call that fills it may fill, and
    /// the size its tape event records: its length unless asked less
    /// (SHELL 2.8, "As built at H8", pick 4).
    asked: usize,
}

/// A room's memory: its own, freed with it, or kept for the process.
#[derive(Debug)]
enum Bytes {
    Owned(Box<[u8]>),
    Kept(&'static mut [u8]),
}

impl Default for Bytes {
    fn default() -> Bytes {
        Bytes::Owned(Box::default())
    }
}

impl Room {
    /// A room of `len` bytes, zeroed, its own memory, freed with it.
    #[must_use]
    pub fn new(len: usize) -> Room {
        Room { bytes: Bytes::Owned(vec![0; len].into_boxed_slice()), asked: len }
    }

    /// A room of `len` bytes whose memory is kept for the whole process,
    /// never freed, whatever becomes of the room (SHELL 2.8, "As built at
    /// H8", pick 4): the addon's take room, made once a process, which
    /// JavaScript reads through an external buffer that may outlive any
    /// server.
    #[must_use]
    pub fn kept(len: usize) -> Room {
        Room { bytes: Bytes::Kept(Box::leak(vec![0; len].into_boxed_slice())), asked: len }
    }

    /// Its length, the most a call that fills it may ask.
    #[must_use]
    pub fn len(&self) -> usize {
        self.all().len()
    }

    /// Asks the next call that fills it for `n` bytes at most: the size
    /// of the caller's buffer, which the call's tape event records.
    ///
    /// # Panics
    /// When `n` is past its length: the caller grows a room first.
    pub fn ask(&mut self, n: usize) {
        assert!(n <= self.len(), "io: a call asks {n} bytes of a room of {}", self.len());
        self.asked = n;
    }

    /// The size the next call that fills it asks.
    #[must_use]
    pub fn asked(&self) -> usize {
        self.asked
    }

    /// Where its bytes start, as a pointer for the addon's one external
    /// buffer over a kept room. Making it is safe; only a read or write
    /// through it is not, and that is the addon's to justify.
    #[must_use]
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.all_mut().as_mut_ptr()
    }

    fn all(&self) -> &[u8] {
        match &self.bytes {
            Bytes::Owned(b) => b,
            Bytes::Kept(b) => b,
        }
    }

    fn all_mut(&mut self) -> &mut [u8] {
        match &mut self.bytes {
            Bytes::Owned(b) => b,
            Bytes::Kept(b) => b,
        }
    }

    /// Whether it has no bytes: only the empty room a call's room leaves
    /// behind while it is out.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    /// Where its bytes start: the same for its whole life, so the addon
    /// makes its one external buffer over them once.
    #[must_use]
    pub fn addr(&self) -> usize {
        self.all().as_ptr().addr()
    }

    /// The first `n` bytes, what a call's answer says it filled.
    ///
    /// # Panics
    /// When `n` is past its length: Node never fills more than its room.
    #[must_use]
    pub fn filled(&self, n: u64) -> &[u8] {
        let n = usize::try_from(n).expect("io: a call's length fits a usize");
        &self.all()[..n]
    }

    /// Its bytes the call asked, for Node to write into.
    pub(crate) fn bytes_mut(&mut self) -> &mut [u8] {
        let n = self.asked;
        &mut self.all_mut()[..n]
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

    #[test]
    fn a_room_asked_less_lends_that_many_bytes() {
        for mut r in [Room::new(64), Room::kept(64)] {
            assert_eq!((r.len(), r.asked(), r.bytes_mut().len()), (64, 64, 64));
            r.ask(10);
            assert_eq!((r.len(), r.asked(), r.bytes_mut().len()), (64, 10, 10));
            r.bytes_mut()[9] = 7;
            assert_eq!(r.filled(10)[9], 7);
            let p = r.as_mut_ptr().addr();
            assert_eq!(p, r.addr());
        }
    }

    #[test]
    #[should_panic(expected = "asks 65 bytes of a room of 64")]
    fn a_room_asked_past_its_length_is_the_caller_s_fault() {
        Room::new(64).ask(65);
    }
}
