//! The line's calls as Node takes them (SHAPES 10.1; server/DESIGN.md 2.5
//! and 2.6).
//!
//! The line is how the main thread's JavaScript calls into the kernel. Each
//! call is one Node input, put on the tape before Node chooses where it goes
//! (`input-recorder.6`, in `node.rs`). The line checks each call's bytes
//! with the tape's reader before the step (spec/RECORDER.md 7.2 item 4), so
//! Node takes a call as given. A call that fills a buffer carries it, and
//! `NodeOut::line` says how many bytes it filled.
//!
//! As built at S3b (server/DESIGN.md 2.5): a take gathers the items in
//! pick 16's order and hands whole items; a read gives forms 1 and 2 as of
//! the last take; a listen switches both groups' notices; an open makes a
//! resource's two groups, and a close forgets them. Node does nothing with
//! a drain, since the caller copies the tape. A read's forms 4 and 3 over
//! the whole resource panic after their record, naming the step that
//! builds them; since the deriver's R4, form 3 passes over one partition
//! and form 5 gives a name part's marks. Since S3f a local subscription goes to `flow` on its local link
//! (`live.rs`), and a take gathers its batches and ends, kinds 1 and 11,
//! after the notices.
//!
//! As built at S5a (server/DESIGN.md 2.10): a hand-in holds own asks, each
//! a local link `u32`, then one whole `ASK` message, read strictly and
//! routed as a client's ask (`route.rs`); their answers come up at a take
//! as kind 9 items, after the notices and before the local readers' items.

use alloc::string::String;
use alloc::vec::Vec;

use wire::ask::ask as read_ask;
use wire::frame::{flags_named, ASK};
use wire::num::{ix, ix64, len64, put_u16, put_u32, put_u64, put_varint, varint_len};
use wire::tape::Event;
use wire::version::put_position;
use wire::Reader;

use crate::chunks::Chunks;
use crate::input::Input;
use crate::node::{made, resource_id, Node, NodeOut, Resource, LOCAL, SPLIT};
use crate::route::LAYOUT;

/// SHAPES 10.3's item kinds Node makes at S3b, and kind 9 since S5a.
const LEADERSHIP: u8 = 3;
const NOTICES: u8 = 7;
pub(crate) const ANSWERS: u8 = 9;
const OPENED: u8 = 10;

/// The one local link call 1 serves in slice 1, as call 3 does.
const LINE_LINK: u32 = 0;

/// The low 12 bits of a partition's hash: its slot of 4,096 (SHAPES 2).
const MASK: u16 = 4095;

/// The room a pass keeps for its end: the 0, and the place to go on from,
/// a `u32` as a `varint` of 5 bytes at most (SHAPES 10.1 call 6, form 3).
const PASS_END: u64 = 6;

/// One call over the line: calls 1 to 3 and 5 to 8 of SHAPES 10.1. Call 4,
/// read health, is 1b's.
#[derive(Debug, PartialEq, Eq)]
pub enum LineCall<'a> {
    /// Call 1: the writes of runs and own asks. Since S5a it holds own
    /// asks alone, back to back, each a local link `u32`, which must be 0,
    /// then one whole `ASK` message, as SHAPES 7.2 draws it (a draft:
    /// server/DESIGN.md 2.10, as built at S5a). Hand-ins of SHAPES 10.2
    /// come with S7.
    HandIn(&'a [u8]),
    /// Call 2: a take, into the caller's buffer.
    Take(&'a mut [u8]),
    /// Call 3: a local subscription's `SUB` or `END` message on local link
    /// `link`, as SHAPES 7.2 draws it. Slice 1 takes local link 0 alone.
    Sub {
        /// The local link's number.
        link: u32,
        /// The whole message: verb, flags, length, body.
        message: &'a [u8],
    },
    /// Call 5: a drain of the tape, into a buffer of `room` bytes. The
    /// caller copies the tape itself.
    Drain {
        /// The caller's buffer's size.
        room: u64,
    },
    /// Call 6: a read of rows, in one of SHAPES 10.1's five forms, into the
    /// caller's buffer.
    Read {
        /// The resource's number.
        resource: u64,
        /// The form, 1 to 5.
        form: u8,
        /// The form's operands, as SHAPES 10.1 draws them.
        operands: &'a [u8],
        /// The caller's buffer, which the read fills.
        buf: &'a mut [u8],
    },
    /// Call 7: whether anything listens to a resource's rows, and to which
    /// fields.
    Listen {
        /// The resource's number.
        resource: u64,
        /// Whether anything listens.
        on: bool,
        /// The fields, as SHAPES 10.1 draws them.
        fields: &'a [u8],
    },
    /// Call 8: open a resource by name, with its options as a value.
    Open {
        /// The resource's name.
        name: &'a str,
        /// Its options (SHAPES 4).
        options: &'a [u8],
    },
    /// Call 8: close a resource.
    Close {
        /// The resource's number.
        resource: u64,
    },
}

impl LineCall<'_> {
    /// The call's tape event (SHAPES 10.4): its input whole, a buffer by its
    /// size.
    pub(crate) fn event(&self) -> Event<'_> {
        match self {
            LineCall::HandIn(b) => Event::HandIn(b),
            LineCall::Take(buf) => Event::Take { room: len64(buf) },
            LineCall::Sub { link, message } => Event::Sub { link: *link, message },
            LineCall::Drain { room } => Event::Drain { room: *room },
            LineCall::Read { resource, form, operands, buf } => {
                Event::Read { resource: *resource, room: len64(buf), form: *form, operands }
            }
            LineCall::Listen { resource, on, fields } => Event::Listen { resource: *resource, on: *on, fields },
            LineCall::Open { name, options } => Event::Open { name, options },
            LineCall::Close { resource } => Event::Close { resource: *resource },
        }
    }

    /// The bytes the call filled: the first `line` of its buffer, for a take
    /// or a read; none for the others.
    pub(crate) fn filled(&self, line: u64) -> &[u8] {
        match self {
            LineCall::Take(buf) | LineCall::Read { buf, .. } => &buf[..ix64(line.min(len64(buf)))],
            _ => &[],
        }
    }
}

impl Node {
    /// Takes a call, after its record.
    pub(crate) fn call(&mut self, call: &mut LineCall<'_>, out: &mut NodeOut) {
        match call {
            LineCall::Drain { .. } => out.line = 0,
            LineCall::HandIn(b) => out.line = self.hand_in(b, out),
            LineCall::Sub { link, message } => self.local_sub(*link, message),
            LineCall::Take(buf) => out.line = self.take(buf),
            LineCall::Read { resource, form, operands, buf } => out.line = self.read(*resource, *form, operands, buf),
            LineCall::Listen { resource, on, .. } => self.listen(*resource, *on),
            LineCall::Open { name, .. } => out.line = self.open(name),
            LineCall::Close { resource } => self.close(*resource),
        }
    }

    /// Call 1, a hand-in of own asks: each read strictly and routed as a
    /// client's ask from local link 0, then each group with asks judges
    /// them; the count of asks taken (server/DESIGN.md 2.10, as built at
    /// S5a). Node does not encode an ask again: the line's codec writes
    /// the legal form, and the strict read refuses any other.
    fn hand_in(&mut self, buf: &[u8], out: &mut NodeOut) -> u64 {
        let bad = "kernel: a hand-in that does not read as own asks, each a local link, then one whole ASK message, \
                   is the caller's fault (server/DESIGN.md 2.10, as built at S5a)";
        let mut rd = Reader::new(buf);
        let mut judge = Vec::new();
        let mut count = 0;
        while !rd.is_done() {
            let link = rd.u32().expect(bad);
            assert!(
                link == LINE_LINK,
                "kernel: an own ask on local link {link} is the caller's fault: slice 1 takes local link 0 alone \
                 (server/DESIGN.md 2.10, as built at S5a)"
            );
            let verb = rd.u8().expect(bad);
            assert!(verb == ASK, "{bad}: verb {verb:#x}");
            let flags = rd.u8().expect(bad);
            assert!(flags & !flags_named(ASK).expect("ASK names its flags") == 0, "{bad}: flags {flags:#x}");
            let len = rd.u32().expect(bad);
            let body = rd.take(u64::from(len)).expect(bad);
            let mut keys = core::mem::take(&mut self.keys);
            let read = read_ask(flags, body, &mut keys);
            self.keys = keys;
            let a = read.unwrap_or_else(|r| panic!("{bad}: {r:?}"));
            self.ask(LOCAL | link, flags, body, &a, &mut judge, out);
            count += 1;
        }
        self.judge(&judge, out);
        count
    }

    /// Call 8, an open: the resource's number, made the first time its
    /// name is opened, with its id and its two groups over one `Chunks`.
    /// Node reads nothing in the options at S3b.
    fn open(&mut self, name: &str) -> u64 {
        if let Some(&number) = self.names.get(name) {
            return number;
        }
        let id = resource_id(&self.project, name);
        assert!(!self.ids.contains_key(&id), "kernel: two names of one project hash to one resource id");
        let number = self.next;
        self.next += 1;
        let groups = [made(id, 0), made(id, 1)];
        let r = Resource { id, name: String::from(name), chunks: Chunks::new(), groups, opened: false };
        self.resources.insert(number, r);
        self.ids.insert(id, number);
        self.names.insert(String::from(name), number);
        self.flow_open(number);
        number
    }

    /// Call 8, a close: the resource and its groups go, with what waits on
    /// them.
    fn close(&mut self, number: u64) {
        let r = self
            .resources
            .remove(&number)
            .expect("kernel: a close of a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        self.ids.remove(&r.id);
        self.names.remove(&r.name);
        self.relays.closed(number);
        self.leads.retain(|l| l.resource != number);
        self.flow_close(number);
    }

    /// Call 7, a listen: both groups' notices switch at the next take.
    fn listen(&mut self, number: u64, on: bool) {
        let r = self
            .resources
            .get_mut(&number)
            .expect("kernel: a listen to a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        for h in &mut r.groups {
            h.g.step(&mut r.chunks, Input::Listen(on), &mut self.fx);
        }
    }

    /// Call 6, a read, as of the last take, in forms 1, 2 and 3 over one
    /// partition, and in form 5 as the marks stand; the bytes it filled in
    /// `buf`, or 0 when they do not fit.
    fn read(&mut self, number: u64, form: u8, operands: &[u8], buf: &mut [u8]) -> u64 {
        let r = self
            .resources
            .get(&number)
            .expect("kernel: a read of a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        let mut o = core::mem::take(&mut self.msg);
        o.clear();
        let mut rd = Reader::new(operands);
        let bad = "kernel: a read's operands that do not read are the caller's fault";
        let (mut room, mut key_room) = (Vec::new(), Vec::new());
        match form {
            // By key: per key, 1, its row number, version and bytes, or 0.
            1 => {
                for _ in 0..rd.varint().expect(bad) {
                    let key = rd.steps().expect(bad);
                    let slot = key.slot(MASK).expect("kernel: a read's key holds its partition");
                    let h = &r.groups[ix(u32::from(u32::from(slot) >= SPLIT))];
                    match h.g.read_row(&r.chunks, key.bytes(), &mut room) {
                        Some((row, version, bytes)) => {
                            o.push(1);
                            put_varint(&mut o, u64::from(row));
                            put_position(&mut o, version);
                            o.extend_from_slice(bytes);
                        }
                        None => o.push(0),
                    }
                }
            }
            // By number: per number, its place's key (a count of 0 for no
            // place), then 1 with the version and bytes, or 0.
            2 => {
                let mut key = Vec::new();
                for _ in 0..rd.varint().expect(bad) {
                    // A number past a `u32` names no place.
                    let row = u32::try_from(rd.varint().expect(bad)).ok();
                    let mut found = None;
                    for h in row.map_or(&r.groups[..0], |_| &r.groups[..]) {
                        if let Some(k) = h.g.key_at(&r.chunks, row.unwrap_or_default(), &mut key_room) {
                            key.clear();
                            key.extend_from_slice(k);
                            found = Some(h);
                            break;
                        }
                    }
                    let Some(h) = found else {
                        put_varint(&mut o, 0);
                        continue;
                    };
                    o.extend_from_slice(&key);
                    match h.g.read(&r.chunks, &key, &mut room) {
                        Some((version, bytes)) => {
                            o.push(1);
                            put_position(&mut o, version);
                            o.extend_from_slice(bytes);
                        }
                        None => o.push(0),
                    }
                }
            }
            // A pass over one partition, from a place: per row of the
            // partition, 1, its key, row number, version and bytes; then 0
            // and the place to go on from, 0 once done. The whole
            // resource's pass is S6's.
            3 => {
                let from = rd.varint().expect(bad);
                if rd.u8().expect(bad) == 0 {
                    not_built("Read in form 3 over the whole resource", "S6");
                }
                let part = rd.steps().expect(bad);
                assert!(
                    part.left() == 1,
                    "kernel: a pass over a partition of {} steps is the caller's fault",
                    part.left()
                );
                // The partition's step as written: a row's key holds it
                // first, after its count, and steps end themselves.
                let step = &part.bytes()[ix(varint_len(1))..];
                let slot = part.slot(MASK).expect("kernel: a partition has its step");
                let h = &r.groups[ix(u32::from(u32::from(slot) >= SPLIT))];
                let mut gave = false;
                // A place past a u32 is past every place given.
                let next = u32::try_from(from).ok().and_then(|from| {
                    h.g.read_pass_from(&r.chunks, from, &mut |row, key, version, bytes| {
                        let mut k = Reader::new(key);
                        let count = k.varint().expect("kernel: a row's key reads");
                        if count == 0 || !k.rest().starts_with(step) {
                            return true;
                        }
                        let at = o.len();
                        o.push(1);
                        o.extend_from_slice(key);
                        put_varint(&mut o, u64::from(row));
                        put_position(&mut o, version);
                        o.extend_from_slice(bytes);
                        if len64(&o) + PASS_END > len64(buf) {
                            o.truncate(at);
                            return false;
                        }
                        gave = true;
                        true
                    })
                });
                match next {
                    // Not even the first row fits: nothing is filled.
                    Some(_) if !gave => {}
                    Some(k) => {
                        o.push(0);
                        put_varint(&mut o, u64::from(k));
                    }
                    None => o.extend_from_slice(&[0, 0]),
                }
            }
            4 => not_built("Read in form 4", "S6"),
            // Marks: per stream of the name part with an applied mark, its
            // output slot, the stream and the mark, as they stand now.
            5 => {
                let name = rd.u64().expect(bad);
                assert!(name < 1 << 51, "kernel: a name part of {name}, past 51 bits, is the caller's fault");
                for h in &r.groups {
                    h.g.marks(name, &mut |slot, stream, mark| {
                        put_u16(&mut o, slot);
                        put_u64(&mut o, stream);
                        put_varint(&mut o, mark);
                    });
                }
            }
            _ => panic!("kernel: a read in form {form} is the caller's fault (SHAPES 10.1 call 6)"),
        }
        assert!(rd.is_done(), "{bad}");
        let filled = if len64(&o) <= len64(buf) {
            buf[..o.len()].copy_from_slice(&o);
            len64(&o)
        } else {
            0
        };
        self.msg = o;
        filled
    }

    /// Call 2, a take: whole items, in order, as many as fit in `buf`; the
    /// bytes it filled. With none left from an earlier take it gathers
    /// first.
    fn take(&mut self, buf: &mut [u8]) -> u64 {
        if self.handed >= len64(&self.items) {
            self.gather();
        }
        let (start, end) = (self.handed, len64(&self.items));
        let room = len64(buf);
        let mut at = start;
        while at < end {
            let k = ix64(at);
            let len = u32::from_le_bytes([self.items[k + 1], self.items[k + 2], self.items[k + 3], self.items[k + 4]]);
            let next = at + 5 + u64::from(len);
            if next - start > room {
                break;
            }
            at = next;
        }
        if at == start && start < end {
            let k = ix64(start);
            let len = u32::from_le_bytes([self.items[k + 1], self.items[k + 2], self.items[k + 3], self.items[k + 4]]);
            panic!(
                "kernel: a take of {room} bytes cannot hold the next item, {} bytes long: the caller's fault \
                 (server/DESIGN.md 2.5)",
                u64::from(len) + 5
            );
        }
        buf[..ix64(at - start)].copy_from_slice(&self.items[ix64(start)..ix64(at)]);
        self.handed = at;
        at - start
    }

    /// Gathers the items a take hands (pick 16's order): the leadership
    /// events, then each group's notices, in resource number and group
    /// order, then the answers to own asks, then each local reader's
    /// batches and ends, in the order made, then each resource held and
    /// applied since.
    fn gather(&mut self) {
        let mut items = core::mem::take(&mut self.items);
        items.clear();
        self.handed = 0;
        for l in core::mem::take(&mut self.leads) {
            let Some(r) = self.resources.get(&l.resource) else { continue };
            item(&mut items, LEADERSHIP, |b| {
                put_group(b, &r.id, l.group);
                b.push(u8::from(l.gained));
                put_varint(b, l.term);
            });
        }
        for r in self.resources.values_mut() {
            for h in &mut r.groups {
                h.g.step(&mut r.chunks, Input::Take, &mut self.fx);
                h.made = false;
                let fx = &self.fx;
                if fx.notices.is_empty() {
                    continue;
                }
                let group = h.g.opts().group;
                item(&mut items, NOTICES, |b| {
                    put_group(b, &r.id, group);
                    for n in &fx.notices {
                        b.push(n.flags);
                        put_varint(b, u64::from(n.row));
                        put_position(b, n.version);
                        if let Some(s) = n.bytes {
                            b.extend_from_slice(&fx.arena[ix(s.at)..ix(s.at) + ix(s.len)]);
                        }
                    }
                });
            }
        }
        items.extend_from_slice(&self.answered);
        self.answered.clear();
        self.gather_local(&mut items);
        for (&number, r) in &mut self.resources {
            if !r.ready() {
                continue;
            }
            r.opened = true;
            let mut rows = 0u64;
            for h in &r.groups {
                h.g.read_pass(&r.chunks, &mut |_, _, _, _| rows += 1);
            }
            item(&mut items, OPENED, |b| {
                put_varint(b, number);
                b.extend_from_slice(&r.id);
                put_varint(b, len64(&LAYOUT));
                for run in &LAYOUT {
                    put_u16(b, run.first);
                    put_varint(b, run.len);
                    put_u16(b, run.group);
                    b.extend_from_slice(&[0; 4]);
                }
                put_varint(b, rows);
            });
        }
        self.items = items;
    }
}

/// Appends one item (SHAPES 10.3): its kind, its body's length as a `u32`,
/// and the body `body` writes.
pub(crate) fn item(out: &mut Vec<u8>, kind: u8, body: impl FnOnce(&mut Vec<u8>)) {
    out.push(kind);
    let at = out.len();
    put_u32(out, 0);
    body(out);
    let len = u32::try_from(out.len() - at - 4).expect("kernel: an item's body is under 4 GiB");
    out[at..at + 4].copy_from_slice(&len.to_le_bytes());
}

/// A group as SHAPES 10.4 writes it: the resource id, then the group's
/// number as a `u16`: 18 bytes.
fn put_group(out: &mut Vec<u8>, id: &[u8; 16], group: u16) {
    out.extend_from_slice(id);
    put_u16(out, group);
}

/// The panic of a call whose function is not built yet, as the door's.
fn not_built(call: &str, step: &str) -> ! {
    panic!("kernel: LineCall::{call} is not built yet; step {step} builds it (server/DESIGN.md 6)")
}
