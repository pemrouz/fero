// Licensed under the Apache License, Version 2.0. See the LICENSE and NOTICE
// files of this crate.

//! Not Go's: an entry's data, shared (spec/SHELL.md 2.6, "Before H4c's
//! switch", CP1's cuts).
//!
//! Go's `Entry.Data` is a byte slice, and a copy of an entry shares the
//! slice's array: no byte moves. The port's `Vec<u8>` copied every byte
//! at each clone of an entry, and Raft clones its entries at every
//! `Ready`, every storage message and every `MsgApp`. [`Data`] gives back
//! Go's sharing: an [`Rc`] of a value the host made, which gives the
//! bytes ([`Payload`]). A clone counts a reference and copies no byte.
//! `Rc` holds no atomic, and the crate keeps one thread, as Go's `RawNode`
//! does. Two handles are equal when their bytes are, and print as their
//! bytes, so every output of the port reads as before.
//!
//! The payload may keep something beside the bytes, which Raft never
//! reads: a host gets its own value back with [`Data::payload`].

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::any::Any;
use core::fmt;
use core::ops::Deref;

/// What an entry's data holds: its bytes, and whatever the host keeps
/// beside them, which Raft never reads.
pub trait Payload: Any + fmt::Debug {
    /// The bytes.
    fn bytes(&self) -> &[u8];
}

impl Payload for Vec<u8> {
    fn bytes(&self) -> &[u8] {
        self
    }
}

/// An entry's data: bytes shared by every copy of the entry.
#[derive(Clone)]
pub struct Data(Rc<dyn Payload>);

impl Data {
    /// A handle to `p`: one heap block, the handle's, and `p` moved in.
    #[must_use]
    pub fn new<P: Payload>(p: P) -> Data {
        Data(Rc::new(p))
    }

    /// The host's own value, when it is a `P`.
    #[must_use]
    pub fn payload<P: Payload>(&self) -> Option<&P> {
        let any: &dyn Any = &*self.0;
        any.downcast_ref()
    }
}

/// The bytes moved into a handle, not copied.
impl From<Vec<u8>> for Data {
    fn from(v: Vec<u8>) -> Data {
        Data::new(v)
    }
}

impl Deref for Data {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.0.bytes()
    }
}

impl AsRef<[u8]> for Data {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl PartialEq for Data {
    fn eq(&self, other: &Data) -> bool {
        **self == **other
    }
}

impl Eq for Data {}

/// As the bytes print, so an entry prints as it did with a `Vec<u8>`.
impl fmt::Debug for Data {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::{Data, Payload};
    use alloc::format;
    use alloc::vec;
    use alloc::vec::Vec;

    #[derive(Debug)]
    struct Marked {
        bytes: Vec<u8>,
        mark: u32,
    }

    impl Payload for Marked {
        fn bytes(&self) -> &[u8] {
            &self.bytes
        }
    }

    #[test]
    fn a_clone_shares_the_bytes_and_compares_and_prints_by_them() {
        let v = vec![1u8, 2, 3];
        let at = v.as_ptr();
        let d = Data::from(v);
        assert_eq!(d.as_ptr(), at, "the bytes are moved in, not copied");
        let c = d.clone();
        assert_eq!(c.as_ptr(), at, "a clone shares them");
        assert_eq!(c, Data::from(vec![1u8, 2, 3]));
        assert_ne!(c, Data::from(vec![1u8, 2]));
        assert_eq!(format!("{d:?}"), format!("{:?}", vec![1u8, 2, 3]));
    }

    #[test]
    fn a_host_gets_its_own_payload_back() {
        let d = Data::new(Marked { bytes: vec![9; 4], mark: 7 });
        assert_eq!(&*d, &[9; 4]);
        assert_eq!(d.payload::<Marked>().map(|m| m.mark), Some(7));
        assert!(d.payload::<Vec<u8>>().is_none());
        assert_eq!(d, Data::from(vec![9; 4]), "equal by bytes, whatever the payload");
    }
}
