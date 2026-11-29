//! Probe P4's stand-in for the kernel, as a real Node addon.
//!
//! JavaScript judges writes and hands them in. This addon numbers them and
//! echoes them back as committed, in batches of at most 256 records, into a
//! buffer the caller owns. It has no disk, no network and no Raft. It stands
//! where the kernel will stand, so the crossings are real and the rest is not.
//!
//! The bytes follow spec/SHAPES.md where they can: a record as section 5.2, a
//! batch as 5.3, an item coming up as 10.3. The probe's own choices are named
//! where they are made.
//!
//! The calls, all synchronous, on the JavaScript thread:
//! - `handIn(bytes, len, count)`: the first `len` bytes hold `count` records,
//!   each as SHAPES 5.2 (a varint length first). The records commit at once.
//!   Returns how many were taken.
//! - `take(bytes)`: fills the caller's buffer with whole items (SHAPES 10.3,
//!   kind 1: committed batches as 5.3). Returns how many bytes it filled.
//! - `stats(f64s)`: fills a Float64Array with the counters (see `Kernel::stats`).
//! - `reset()`: forgets everything.
//!
//! No outside crates. `unsafe` is only what Node's C interface needs. Each use
//! says why it is sound.

pub mod kernel {
    //! The stand-in itself: plain Rust, no Node, tested on its own.

    use std::vec::Vec;

    /// Records in one committed batch, at most (BUILD 3.3, probe P4).
    pub const BATCH: u32 = 256;
    /// A record is at most 1 MB, and so is a batch (SHAPES 1, the limits).
    pub const LIMIT: usize = 1 << 20;
    /// The probe's one group: a resource id of 16 bytes, then group number 0.
    pub const GROUP: [u8; 18] = *b"probe-p4-groupid\0\0";
    /// Item kind 1: committed batches (SHAPES 10.3).
    pub const ITEM_COMMITTED: u8 = 1;
    /// An item's head: its kind, then the length of its body.
    pub const ITEM_HEAD: usize = 1 + 4;
    /// A batch's bytes before its records: length, group, term, index, base
    /// offset, writer time, entry kind, count (SHAPES 5.3 fields 1 to 8).
    pub const BATCH_HEAD: usize = 4 + 18 + 8 + 8 + 8 + 8 + 1 + 4;
    /// A batch's bytes after its records: the checksum (field 10).
    pub const BATCH_TAIL: usize = 4;

    /// Why a call was refused.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Refused {
        /// A record's length does not decode, or runs past the bytes.
        Framing,
        /// A record is empty or over 1 MB.
        Size,
        /// The bytes hold more than `count` records.
        Count,
        /// The caller's buffer cannot hold even one item.
        Small,
    }

    impl Refused {
        /// The message, ending in a zero byte for Node's C interface.
        pub fn message(self) -> &'static [u8] {
            match self {
                Refused::Framing => b"p4: a record's length does not decode or runs past the bytes\0",
                Refused::Size => b"p4: a record is empty or over 1 MB\0",
                Refused::Count => b"p4: the bytes hold more records than the count says\0",
                Refused::Small => b"p4: the buffer cannot hold one item\0",
            }
        }
    }

    /// A varint as SHAPES 1: seven bits a byte, low bits first, shortest form
    /// only. Returns the number and the position after it.
    pub fn varint(buf: &[u8], pos: usize) -> Option<(u64, usize)> {
        let mut v = 0u64;
        let mut shift = 0u32;
        let mut i = pos;
        loop {
            let b = *buf.get(i)?;
            i += 1;
            if shift == 63 && b > 1 {
                return None;
            }
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                if b == 0 && i - pos > 1 {
                    return None; // not the shortest form
                }
                return Some((v, i));
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }

    /// One record's span: where its bytes start and where they end.
    fn record(buf: &[u8], pos: usize) -> Result<(usize, usize), Refused> {
        let (len, body) = varint(buf, pos).ok_or(Refused::Framing)?;
        let len = usize::try_from(len).map_err(|_| Refused::Size)?;
        if len == 0 || len > LIMIT {
            return Err(Refused::Size);
        }
        let end = body.checked_add(len).ok_or(Refused::Framing)?;
        if end > buf.len() {
            return Err(Refused::Framing);
        }
        Ok((pos, end))
    }

    /// The stand-in for the kernel.
    #[derive(Debug)]
    pub struct Kernel {
        term: u64,
        index: u64,
        offset: u64,
        out: Vec<u8>,
        read: usize,
        records_in: u64,
        batches: u64,
        items_taken: u64,
        bytes_taken: u64,
        calls_in: u64,
        calls_take: u64,
    }

    impl Default for Kernel {
        fn default() -> Self {
            Kernel::new()
        }
    }

    impl Kernel {
        /// A kernel with nothing committed, at term 1.
        pub fn new() -> Self {
            Kernel {
                term: 1,
                index: 0,
                offset: 0,
                out: Vec::new(),
                read: 0,
                records_in: 0,
                batches: 0,
                items_taken: 0,
                bytes_taken: 0,
                calls_in: 0,
                calls_take: 0,
            }
        }

        /// Takes `count` records and commits them at once: a batch for each
        /// run of up to 256 records and up to 1 MB. All or nothing: the
        /// bytes are checked whole before any batch is made.
        pub fn hand_in(&mut self, buf: &[u8], count: u32, now_ms: u64) -> Result<u32, Refused> {
            self.calls_in += 1;
            let mut pos = 0;
            for _ in 0..count {
                pos = record(buf, pos)?.1;
            }
            if pos != buf.len() {
                return Err(Refused::Count);
            }
            let mut start = 0;
            let mut n = 0u32;
            pos = 0;
            for _ in 0..count {
                let (_, end) = record(buf, pos)?;
                if n == BATCH || (n > 0 && end - start + BATCH_HEAD + BATCH_TAIL > LIMIT) {
                    self.commit(&buf[start..pos], n, now_ms);
                    start = pos;
                    n = 0;
                }
                pos = end;
                n += 1;
            }
            if n > 0 {
                self.commit(&buf[start..pos], n, now_ms);
            }
            self.records_in += u64::from(count);
            Ok(count)
        }

        /// One batch of `n` records, as SHAPES 5.3, inside one item of kind 1.
        /// The probe's choices: the term stays 1; the index counts batches;
        /// the checksum is left at zero (the real kernel makes it on its own
        /// threads, off the JavaScript thread).
        fn commit(&mut self, records: &[u8], n: u32, now_ms: u64) {
            let batch = BATCH_HEAD + records.len() + BATCH_TAIL;
            let body = GROUP.len() + batch;
            // Both fit a u32: a batch is at most 1 MB plus its head and tail.
            let (batch32, body32) = (u32::try_from(batch).unwrap_or(u32::MAX), u32::try_from(body).unwrap_or(u32::MAX));
            let out = &mut self.out;
            out.reserve(ITEM_HEAD + body);
            out.push(ITEM_COMMITTED);
            out.extend_from_slice(&body32.to_le_bytes());
            out.extend_from_slice(&GROUP);
            out.extend_from_slice(&batch32.to_le_bytes());
            out.extend_from_slice(&GROUP);
            out.extend_from_slice(&self.term.to_le_bytes());
            out.extend_from_slice(&(self.index + 1).to_le_bytes());
            out.extend_from_slice(&self.offset.to_le_bytes());
            out.extend_from_slice(&now_ms.to_le_bytes());
            out.push(0); // entry kind 0: records
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(records);
            out.extend_from_slice(&0u32.to_le_bytes());
            self.index += 1;
            self.offset += u64::from(n);
            self.batches += 1;
        }

        /// Copies as many whole items as fit into `dst`, in order, and returns
        /// the bytes filled. Zero when nothing waits.
        pub fn take(&mut self, dst: &mut [u8]) -> Result<usize, Refused> {
            self.calls_take += 1;
            let mut end = self.read;
            let mut items = 0u64;
            while end < self.out.len() {
                let h = &self.out[end..end + ITEM_HEAD];
                let body = u32::from_le_bytes([h[1], h[2], h[3], h[4]]) as usize;
                let next = end + ITEM_HEAD + body;
                if next - self.read > dst.len() {
                    break;
                }
                end = next;
                items += 1;
            }
            if items == 0 && end < self.out.len() {
                return Err(Refused::Small);
            }
            let n = end - self.read;
            dst[..n].copy_from_slice(&self.out[self.read..end]);
            self.read = end;
            if self.read == self.out.len() {
                self.out.clear();
                self.read = 0;
            }
            self.items_taken += items;
            self.bytes_taken += n as u64;
            Ok(n)
        }

        /// The counters, in this order: records taken in, batches committed,
        /// the next offset, items taken out, bytes taken out, hand-in calls,
        /// take calls, bytes waiting.
        pub fn stats(&self) -> [u64; 8] {
            [
                self.records_in,
                self.batches,
                self.offset,
                self.items_taken,
                self.bytes_taken,
                self.calls_in,
                self.calls_take,
                (self.out.len() - self.read) as u64,
            ]
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn put_varint(out: &mut Vec<u8>, mut v: u64) {
            while v >= 0x80 {
                out.push(u8::try_from(v & 0x7f).unwrap_or(0) | 0x80);
                v >>= 7;
            }
            out.push(u8::try_from(v).unwrap_or(0));
        }

        fn records(n: u32, size: usize) -> Vec<u8> {
            let mut out = Vec::new();
            for i in 0..n {
                put_varint(&mut out, size as u64);
                out.extend((0..size).map(|j| u8::try_from((j + i as usize) & 0xff).unwrap_or(0)));
            }
            out
        }

        fn batches(items: &[u8]) -> Vec<(u64, u32, usize)> {
            let mut got = Vec::new();
            let mut p = 0;
            while p < items.len() {
                assert_eq!(items[p], ITEM_COMMITTED);
                let body = u32::from_le_bytes(items[p + 1..p + 5].try_into().unwrap()) as usize;
                let b = p + ITEM_HEAD + GROUP.len();
                let blen = u32::from_le_bytes(items[b..b + 4].try_into().unwrap()) as usize;
                assert_eq!(body, GROUP.len() + blen);
                let base = u64::from_le_bytes(items[b + 38..b + 46].try_into().unwrap());
                let count = u32::from_le_bytes(items[b + 55..b + 59].try_into().unwrap());
                got.push((base, count, blen - BATCH_HEAD - BATCH_TAIL));
                p += ITEM_HEAD + body;
            }
            got
        }

        #[test]
        fn varints_take_only_the_shortest_form() {
            assert_eq!(varint(&[0x00], 0), Some((0, 1)));
            assert_eq!(varint(&[0xac, 0x02], 0), Some((300, 2)));
            assert_eq!(varint(&[0x80, 0x00], 0), None);
            assert_eq!(varint(&[0x80], 0), None);
        }

        #[test]
        fn a_hand_in_commits_in_batches_of_256() {
            let mut k = Kernel::new();
            let recs = records(600, 40);
            assert_eq!(k.hand_in(&recs, 600, 7), Ok(600));
            let mut dst = vec![0u8; 1 << 20];
            let n = k.take(&mut dst).unwrap();
            assert_eq!(batches(&dst[..n]), vec![(0, 256, 256 * 41), (256, 256, 256 * 41), (512, 88, 88 * 41)]);
            assert_eq!(k.take(&mut dst), Ok(0));
            assert_eq!(k.stats()[..3], [600, 3, 600]);
        }

        #[test]
        fn the_records_come_back_unchanged() {
            let mut k = Kernel::new();
            let recs = records(10, 33);
            k.hand_in(&recs, 10, 0).unwrap();
            let mut dst = vec![0u8; 4096];
            let n = k.take(&mut dst).unwrap();
            let start = ITEM_HEAD + GROUP.len() + BATCH_HEAD;
            assert_eq!(&dst[start..n - BATCH_TAIL], &recs[..]);
        }

        #[test]
        fn take_fills_only_whole_items() {
            let mut k = Kernel::new();
            k.hand_in(&records(256, 10), 256, 0).unwrap();
            k.hand_in(&records(256, 10), 256, 0).unwrap();
            let one = ITEM_HEAD + GROUP.len() + BATCH_HEAD + 256 * 11 + BATCH_TAIL;
            let mut dst = vec![0u8; one + one / 2];
            assert_eq!(k.take(&mut dst), Ok(one));
            assert_eq!(k.take(&mut dst), Ok(one));
            assert_eq!(k.take(&mut dst[..10]), Ok(0));
            k.hand_in(&records(1, 10), 1, 0).unwrap();
            assert_eq!(k.take(&mut dst[..10]), Err(Refused::Small));
        }

        #[test]
        fn bad_bytes_are_refused_whole() {
            let mut k = Kernel::new();
            let recs = records(3, 5);
            assert_eq!(k.hand_in(&recs, 4, 0), Err(Refused::Framing));
            assert_eq!(k.hand_in(&recs, 2, 0), Err(Refused::Count));
            assert_eq!(k.hand_in(&[0], 1, 0), Err(Refused::Size));
            assert_eq!(k.stats()[1], 0);
            let mut dst = vec![0u8; 64];
            assert_eq!(k.take(&mut dst), Ok(0));
        }

        #[test]
        fn a_batch_stays_under_1_mb() {
            let mut k = Kernel::new();
            k.hand_in(&records(5, 300_000), 5, 0).unwrap();
            let mut dst = vec![0u8; 4 << 20];
            let n = k.take(&mut dst).unwrap();
            let got = batches(&dst[..n]);
            assert_eq!(got.iter().map(|b| b.1).collect::<Vec<_>>(), vec![3, 2]);
        }
    }
}

#[cfg(not(test))]
mod node {
    //! The boundary with Node: its C interface (N-API), declared by hand.

    use crate::kernel::{Kernel, Refused};
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};
    use std::ptr;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[allow(non_camel_case_types)]
    type napi_env = *mut c_void;
    #[allow(non_camel_case_types)]
    type napi_value = *mut c_void;
    #[allow(non_camel_case_types)]
    type napi_callback_info = *mut c_void;
    #[allow(non_camel_case_types)]
    type napi_status = i32;
    #[allow(non_camel_case_types)]
    type napi_callback = Option<unsafe extern "C" fn(napi_env, napi_callback_info) -> napi_value>;

    const NAPI_OK: napi_status = 0;
    const UINT8_ARRAY: i32 = 1;
    const FLOAT64_ARRAY: i32 = 8;

    // Node's own functions. Node provides them when it loads the addon.
    extern "C" {
        fn napi_create_function(
            env: napi_env,
            name: *const c_char,
            length: usize,
            cb: napi_callback,
            data: *mut c_void,
            result: *mut napi_value,
        ) -> napi_status;
        fn napi_set_named_property(
            env: napi_env,
            object: napi_value,
            name: *const c_char,
            value: napi_value,
        ) -> napi_status;
        fn napi_get_cb_info(
            env: napi_env,
            info: napi_callback_info,
            argc: *mut usize,
            argv: *mut napi_value,
            this: *mut napi_value,
            data: *mut *mut c_void,
        ) -> napi_status;
        fn napi_get_typedarray_info(
            env: napi_env,
            value: napi_value,
            kind: *mut i32,
            length: *mut usize,
            data: *mut *mut c_void,
            buffer: *mut napi_value,
            offset: *mut usize,
        ) -> napi_status;
        fn napi_get_value_uint32(env: napi_env, value: napi_value, result: *mut u32) -> napi_status;
        fn napi_create_uint32(env: napi_env, value: u32, result: *mut napi_value) -> napi_status;
        fn napi_throw_error(env: napi_env, code: *const c_char, msg: *const c_char) -> napi_status;
    }

    thread_local! {
        static KERNEL: RefCell<Kernel> = RefCell::new(Kernel::new());
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn throw(env: napi_env, msg: &'static [u8]) -> napi_value {
        // SAFETY: `msg` ends in a zero byte (every message here is a literal
        // that does), and a null code is allowed.
        unsafe { napi_throw_error(env, ptr::null(), msg.as_ptr().cast()) };
        ptr::null_mut()
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn uint(env: napi_env, v: u32) -> napi_value {
        let mut out = ptr::null_mut();
        // SAFETY: `out` is a local Node writes one value into.
        let st = unsafe { napi_create_uint32(env, v, &mut out) };
        if st != NAPI_OK {
            return throw(env, b"p4: could not make a number\0");
        }
        out
    }

    /// The call's arguments, up to three.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn args(env: napi_env, info: napi_callback_info) -> Option<([napi_value; 3], usize)> {
        let mut argv = [ptr::null_mut(); 3];
        let mut argc = argv.len();
        // SAFETY: `info` is the one Node passed to this callback; `argv` has
        // room for `argc` values, and Node writes at most that many.
        let st = unsafe { napi_get_cb_info(env, info, &mut argc, argv.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) };
        (st == NAPI_OK).then_some((argv, argc))
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn u32_of(env: napi_env, v: napi_value) -> Option<u32> {
        let mut out = 0u32;
        // SAFETY: `out` is a local; Node checks that `v` is a number.
        let st = unsafe { napi_get_value_uint32(env, v, &mut out) };
        (st == NAPI_OK).then_some(out)
    }

    /// Runs `f` over the bytes of a typed array of the given kind.
    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn with_bytes<R>(
        env: napi_env,
        v: napi_value,
        kind: i32,
        size: usize,
        f: impl FnOnce(&mut [u8]) -> R,
    ) -> Option<R> {
        let mut k = -1;
        let mut len = 0usize;
        let mut data: *mut c_void = ptr::null_mut();
        // SAFETY: every out-pointer is a local; Node checks that `v` is a typed array.
        let st =
            unsafe { napi_get_typedarray_info(env, v, &mut k, &mut len, &mut data, ptr::null_mut(), ptr::null_mut()) };
        if st != NAPI_OK || k != kind {
            return None;
        }
        if len == 0 || data.is_null() {
            return Some(f(&mut []));
        }
        // SAFETY: Node says `data` points at the array's first element, with
        // `len` elements of `size` bytes after it. The array is an argument of
        // this call, so it stays alive and in place until the call returns,
        // and the slice does not leave `f`. No JavaScript runs during the call,
        // so nothing else reads or writes these bytes while `f` holds them.
        let bytes = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), len * size) };
        Some(f(bytes))
    }

    fn now_ms() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    fn refused(env: napi_env, r: Refused) -> napi_value {
        throw(env, r.message())
    }

    extern "C" fn hand_in(env: napi_env, info: napi_callback_info) -> napi_value {
        let Some((argv, 3)) = args(env, info) else { return throw(env, b"p4: handIn(bytes, len, count)\0") };
        let (Some(len), Some(count)) = (u32_of(env, argv[1]), u32_of(env, argv[2])) else {
            return throw(env, b"p4: handIn's len and count are numbers\0");
        };
        let now = now_ms();
        let got = with_bytes(env, argv[0], UINT8_ARRAY, 1, |b| {
            let Some(b) = b.get(..len as usize) else { return Err(Refused::Framing) };
            KERNEL.with(|k| k.borrow_mut().hand_in(b, count, now))
        });
        match got {
            None => throw(env, b"p4: handIn takes a Uint8Array\0"),
            Some(Err(r)) => refused(env, r),
            Some(Ok(n)) => uint(env, n),
        }
    }

    extern "C" fn take(env: napi_env, info: napi_callback_info) -> napi_value {
        let Some((argv, 1)) = args(env, info) else { return throw(env, b"p4: take(bytes)\0") };
        let got = with_bytes(env, argv[0], UINT8_ARRAY, 1, |b| KERNEL.with(|k| k.borrow_mut().take(b)));
        match got {
            None => throw(env, b"p4: take takes a Uint8Array\0"),
            Some(Err(r)) => refused(env, r),
            Some(Ok(n)) => uint(env, u32::try_from(n).unwrap_or(u32::MAX)),
        }
    }

    extern "C" fn stats(env: napi_env, info: napi_callback_info) -> napi_value {
        let Some((argv, 1)) = args(env, info) else { return throw(env, b"p4: stats(f64s)\0") };
        let got = with_bytes(env, argv[0], FLOAT64_ARRAY, 8, |b| {
            let s = KERNEL.with(|k| k.borrow().stats());
            for (i, v) in s.iter().enumerate() {
                if let Some(dst) = b.get_mut(i * 8..i * 8 + 8) {
                    #[allow(clippy::cast_precision_loss)]
                    dst.copy_from_slice(&(*v as f64).to_le_bytes());
                }
            }
        });
        match got {
            None => throw(env, b"p4: stats takes a Float64Array\0"),
            Some(()) => uint(env, 8),
        }
    }

    extern "C" fn reset(env: napi_env, _info: napi_callback_info) -> napi_value {
        KERNEL.with(|k| *k.borrow_mut() = Kernel::new());
        uint(env, 0)
    }

    #[allow(unsafe_code)] // a call into Node; the block says why it is sound
    fn define(
        env: napi_env,
        exports: napi_value,
        name: &'static [u8],
        cb: extern "C" fn(napi_env, napi_callback_info) -> napi_value,
    ) {
        let mut f = ptr::null_mut();
        // SAFETY: `name` ends in a zero byte and `cb` has the signature Node
        // calls; `f` is a local Node writes the new function into.
        let st = unsafe {
            napi_create_function(env, name.as_ptr().cast(), name.len() - 1, Some(cb), ptr::null_mut(), &mut f)
        };
        if st == NAPI_OK {
            // SAFETY: `exports` is the object Node passed in; `name` ends in a zero byte.
            unsafe { napi_set_named_property(env, exports, name.as_ptr().cast(), f) };
        }
    }

    /// Node finds the module's start by this exact name.
    #[allow(unsafe_code)] // an unmangled name is what Node looks up; nothing else is unsafe here
    #[no_mangle]
    pub extern "C" fn napi_register_module_v1(env: napi_env, exports: napi_value) -> napi_value {
        define(env, exports, b"handIn\0", hand_in);
        define(env, exports, b"take\0", take);
        define(env, exports, b"stats\0", stats);
        define(env, exports, b"reset\0", reset);
        exports
    }

    /// The N-API version the module is built against.
    #[allow(unsafe_code)] // an unmangled name is what Node looks up
    #[no_mangle]
    pub extern "C" fn node_api_module_get_api_version_v1() -> i32 {
        8
    }
}
