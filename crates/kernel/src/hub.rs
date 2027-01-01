//! The line's hub, its pure part (spec/SHELL.md 2.15).
//!
//! Under `group` each group of a process has a kernel thread of its own,
//! and thread 0, the front's, holds none. Whatever spans threads crosses
//! as an effect of one thread's step and an input of another's; the hub,
//! on the main thread's side of the line, is no kernel thread. This is
//! the part of it that holds no I/O, so the world runs it too:
//!
//! - [`merge`]: the woken threads' gathered items laid out in pick 16's
//!   order, kind by kind, a kind's parts by the giving thread's resource
//!   number and group (the front first), each part's items in its own
//!   order, and each kind 7 and 8 entry's start carried along; a
//!   resource's kinds 7 and 8 side by side, whichever threads gave them;
//! - [`take`]: Node's take and its part, moved out whole, over any such
//!   list: under `one` Node runs it over its own gathered list;
//! - [`Router::merge`]: the same where a thread may hold groups of several
//!   resources (spec/SHELL.md 2.15): each root call is kept under the
//!   resource its own `ASK` names;
//! - [`Router`]: for each message of a frame, its thread, every thread or
//!   the front, from the routing table and each link's sub numbers (a
//!   sub's own `CREDIT` to the sub's thread), and whether a `SUB` reuses a
//!   number live at another thread (form 9 owed first);
//! - [`Router::split_hand_in`] and [`split_read`]: call 1's entries, and
//!   call 6's form 1 keys and form 2 numbers, by group, whose answers
//!   [`join`] puts back in the caller's order;
//! - [`tag`]: a forward's ask number, its thread times 2^40 plus its count
//!   on its link from 1;
//! - [`Line`]: every call of the line over all of these, asking the threads
//!   by one door ([`Door`]);
//! - [`Seats`]: which thread each group runs on, with a limit on the
//!   threads made or none (spec/SHELL.md 2.15).

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

use wire::ask::{ask as read_ask, AskKind};
use wire::frame::{ANSWER, ASK, CREDIT, END, LISTING, PING, SUB};
use wire::line::{item, NOTES_VERB, ROOT_END_VERB, WORD_VERB};
use wire::num::{ix, ix64, len64, put_varint};
use wire::slot::{slot_group, SLOT_MASK};
use wire::{Keys, Reader};

mod line;
mod seats;

pub use line::{Ask, Door, Got, Line, Part};
pub use seats::{Seat, Seats};

/// The front thread's number: thread 0, which holds no group.
pub const FRONT: u64 = 0;

/// Where a forward's ask number keeps its thread: bits 40 up.
pub const THREAD_SHIFT: u32 = 40;

/// An item's head (its kind and its body's length) and a group (its
/// resource id and number).
const HEAD: u64 = 5;
const GROUP: u64 = 18;

/// Pick 16's order (server/DESIGN.md 2.5): an item kind's place in a take.
///
/// # Panics
/// A kind a gather never gives: the giver's fault.
#[must_use]
pub fn rank(kind: u8) -> u8 {
    match kind {
        item::LEADERSHIP => 0,
        item::NOTICES | item::AGAIN => 1,
        item::ANSWERS => 2,
        item::FRESH => 3,
        item::BATCHES | item::ENDED => 4,
        item::OPENED | item::WAITS | item::DROPPED => 5,
        item::CALL | item::CHECK => 6,
        k => panic!("kernel: a gathered item of kind {k} is not in pick 16's order (SHAPES 10.3)"),
    }
}

/// A forward's ask number under `group` (SHAPES 7.5 field 1, on member
/// links): its thread times 2^40, plus `n`, its count on that link from 1.
///
/// # Panics
/// A count of 0 or past 2^40, or a thread past 2^24: the caller's fault.
#[must_use]
pub fn tag(thread: u64, n: u64) -> u64 {
    assert!(n > 0 && n < 1 << THREAD_SHIFT, "kernel: a forward's count of {n} is from 1 and under 2^40");
    assert!(thread < 1 << 24, "kernel: thread {thread} is past 2^24");
    (thread << THREAD_SHIFT) | n
}

/// The thread a forward's ask number names.
#[must_use]
pub fn tagged(ask: u64) -> u64 {
    ask >> THREAD_SHIFT
}

/// A gathered list: the items not yet handed to the main thread, where
/// each kind 7 and 8 entry starts in them, and how many bytes went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    /// The items, back to back (SHAPES 10.3).
    pub items: Vec<u8>,
    /// Where each entry of a kind 7 or kind 8 item starts in `items`, in
    /// rising order, so a take whose first item is one of them and does
    /// not fit can give it in parts (spec/SHELL.md 2.8).
    pub cuts: Vec<u64>,
    /// How many of `items`' bytes the takes handed.
    pub handed: u64,
}

impl List {
    /// Whether every item went: the next take gathers.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.handed >= len64(&self.items)
    }

    /// Empties the list and keeps its room.
    pub fn clear(&mut self) {
        self.items.clear();
        self.cuts.clear();
        self.handed = 0;
    }

    /// The body length of the item at `at`.
    fn item_len(&self, at: u64) -> u64 {
        body_len(&self.items, at)
    }
}

/// The body length of the item at `at` of `items`.
fn body_len(items: &[u8], at: u64) -> u64 {
    let k = ix64(at);
    u64::from(u32::from_le_bytes([items[k + 1], items[k + 2], items[k + 3], items[k + 4]]))
}

/// One thread's gather, as its step handed it out.
#[derive(Clone, Copy, Debug)]
pub struct Gathered<'a> {
    /// The giving thread.
    pub thread: u64,
    /// The resource number and group it holds; `None` for the front. A
    /// thread that holds several groups names one of them, by which its
    /// part is ordered: its notices go by the group each names, and
    /// [`Router::merge`] reads each root call's own resource.
    pub from: Option<(u64, u16)>,
    /// Its items, in its own pick 16 order.
    pub items: &'a [u8],
    /// Where each of its kind 7 and 8 entries starts in `items`.
    pub cuts: &'a [u64],
}

/// Each root call a merge laid out as kind 2 (a call with no row key), by
/// its link and ask number: the thread that brought it up, where its end
/// goes, and its resource's number. A path
/// call is not kept: its end names its group.
pub type Calls = BTreeMap<(u32, u64), (u64, u64)>;

/// Lays the parts out into `list`, which it empties first: every kind 3,
/// then kinds 7 and 8, then 9, 12, 1 and 11, 10, and 2; within a kind by
/// the giving thread's resource number and group, the front first, each
/// part's items in its own order. Kinds 7 and 8 go resource by resource,
/// in the order the parts first name one, and group by group in it: a
/// thread may hold groups of several resources (spec/SHELL.md 2.15), and
/// the main thread tells a resource's notices to `data` as one commit. It
/// reads only each item's head, a kind 7 or 8 item's group, and a kind 2
/// item's `ASK`, whose link and ask number it keeps in `calls` when it is
/// a root call's.
///
/// # Panics
/// A part whose items do not walk by their heads: the giver's fault.
pub fn merge(parts: &mut [Gathered<'_>], list: &mut List, calls: &mut Calls) {
    lay(parts, list, &mut |call, _, p| {
        calls.insert(call, (p.thread, p.from.map_or(0, |f| f.0)));
    });
}

/// What [`lay`] tells of each root call: its link and ask number, its
/// `ASK`, and the part that gave it.
type Root<'c> = dyn FnMut((u32, u64), &wire::ask::Ask<'_>, &Gathered<'_>) + 'c;

/// [`merge`]'s walk, each root call told to `root`.
fn lay(parts: &mut [Gathered<'_>], list: &mut List, root: &mut Root<'_>) {
    list.clear();
    let mut keys = Keys::new();
    parts.sort_by_key(|p| p.from);
    // Kinds 7 and 8: their resource's place in the order the parts first
    // name one, their group, their part, and where they lie in it.
    let mut told: BTreeMap<[u8; 16], u64> = BTreeMap::new();
    let mut next = 0;
    let mut notices: Vec<(u64, u16, u64, u64, u64)> = Vec::new();
    for r in 0..7 {
        for (n, p) in (0u64..).zip(parts.iter()) {
            let mut at = 0;
            while at < len64(p.items) {
                let end = at + HEAD + body_len(p.items, at);
                assert!(end <= len64(p.items), "kernel: a gathered item runs past its part");
                let kind = p.items[ix64(at)];
                if rank(kind) == r {
                    if r == rank(item::NOTICES) {
                        let (id, group) = group_of(&p.items[ix64(at + HEAD)..ix64(end)]);
                        let place = *told.entry(id).or_insert(next);
                        next = next.max(place + 1);
                        notices.push((place, group, n, at, end));
                    } else {
                        put_item(list, p, at, end);
                    }
                    if kind == item::CALL {
                        root_call(&p.items[ix64(at + HEAD)..ix64(end)], &mut keys, &mut |call, a| root(call, a, p));
                    }
                }
                at = end;
            }
        }
        // Stable: a group's items stay in their own order.
        notices.sort_by_key(|&(resource, group, ..)| (resource, group));
        for (_, _, n, at, end) in notices.drain(..) {
            put_item(list, &parts[ix64(n)], at, end);
        }
    }
}

/// The item of `p` from `at` to `end` laid out next in `list`, its
/// entries' starts carried along.
fn put_item(list: &mut List, p: &Gathered<'_>, at: u64, end: u64) {
    let base = len64(&list.items);
    list.items.extend_from_slice(&p.items[ix64(at)..ix64(end)]);
    let lo = p.cuts.partition_point(|&c| c < at);
    let hi = p.cuts.partition_point(|&c| c < end);
    list.cuts.extend(p.cuts[lo..hi].iter().map(|&c| c - at + base));
}

/// The resource id and group a kind 7 or 8 item's body starts with.
///
/// # Panics
/// A body shorter than its group: the giver's fault.
fn group_of(body: &[u8]) -> ([u8; 16], u16) {
    let bad = "kernel: a kind 7 or 8 item starts with its group (SHAPES 10.3)";
    let mut r = Reader::new(body);
    (r.take16().expect(bad), r.u16().expect(bad))
}

/// Tells `root` a kind 2 item's link, ask number and `ASK`, when it is a
/// root call's: its `u32` link, then the whole `ASK` message (its verb,
/// flags and length, then its body), read strictly, a call with no row key.
///
/// # Panics
/// An item that does not hold a link and a whole `ASK` that reads: the
/// giver's fault.
fn root_call(body: &[u8], keys: &mut Keys, root: &mut dyn FnMut((u32, u64), &wire::ask::Ask<'_>)) {
    let bad = "kernel: a kind 2 item holds a link and a whole ASK that reads (SHAPES 10.3)";
    let mut r = Reader::new(body);
    let link = r.u32().expect(bad);
    let (_, flags, len) = (r.u8().expect(bad), r.u8().expect(bad), r.u32().expect(bad));
    let a = read_ask(flags, r.take(u64::from(len)).expect(bad), keys).expect(bad);
    if a.kind == AskKind::Call && a.rows.left() == 0 {
        root((link, a.ask), &a);
    }
}

/// Call 2, a take, from `list` into `buf` (SHAPES 10.3): whole items, in
/// order, each while kind 13's five bytes still fit after it, or while it
/// fits at all when it is the last item there is; then kind 13 when items
/// remain. So kind 13 never comes alone. A first item that does not fit
/// so, a resource's notices, is given in parts ([`take_part`]). The bytes
/// it filled; with the list empty, none.
pub fn take(list: &mut List, buf: &mut [u8]) -> u64 {
    let (start, end) = (list.handed, len64(&list.items));
    let room = len64(buf);
    let mut at = start;
    while at < end {
        let next = at + HEAD + list.item_len(at);
        let need = if next == end { next - start } else { next - start + 5 };
        if need > room {
            break;
        }
        at = next;
    }
    if at == start && start < end {
        return take_part(list, buf);
    }
    let n = ix64(at - start);
    buf[..n].copy_from_slice(&list.items[ix64(start)..ix64(at)]);
    list.handed = at;
    if at == end {
        return at - start;
    }
    buf[n..n + 5].copy_from_slice(&[item::MORE, 0, 0, 0, 0]);
    at - start + 5
}

/// A take whose first item does not fit with kind 13's 5 bytes after it,
/// unless it is the last there is (spec/SHELL.md 2.8). A kind 7 or kind 8
/// item gives its first part: an item of its kind and group with the most
/// of its entries, whole and in order, that fit with kind 13 after them;
/// then kind 13. The rest stays the next item: its head and group are
/// written just before its first entry, over bytes already handed.
///
/// # Panics
/// The caller's fault: a first item of another kind, or one whose first
/// entry does not fit with its head, its group and kind 13 after it.
fn take_part(list: &mut List, buf: &mut [u8]) -> u64 {
    let start = list.handed;
    let kind = list.items[ix64(start)];
    let stop = start + HEAD + list.item_len(start);
    let room = len64(buf);
    // The entries after the first: where a part may end.
    let lo = list.cuts.partition_point(|&e| e <= start + HEAD + GROUP);
    let hi = list.cuts.partition_point(|&e| e < stop);
    let cut = (kind == item::NOTICES || kind == item::AGAIN)
        .then(|| list.cuts[lo..hi].iter().rev().find(|&&e| e - start + 5 <= room).copied())
        .flatten();
    let Some(e) = cut else {
        panic!(
            "kernel: a take of {room} bytes cannot hold the next item, {} bytes long, of kind {kind}, with kind 13's \
             5 bytes after it unless it is the last, nor, for a resource's notices, its first entry: the caller's \
             fault (server/DESIGN.md 2.5; SHAPES 10.3; spec/SHELL.md 2.8)",
            stop - start
        );
    };
    let (s, n) = (ix64(start), ix64(e - start));
    buf[..n].copy_from_slice(&list.items[s..ix64(e)]);
    let body = u32::try_from(e - start - HEAD).expect("kernel: a part is shorter than its item");
    buf[1..5].copy_from_slice(&body.to_le_bytes());
    buf[n..n + 5].copy_from_slice(&[item::MORE, 0, 0, 0, 0]);
    // The rest: its group, then its head, just before its first entry.
    let h = ix64(e - HEAD - GROUP);
    list.items.copy_within(s + ix64(HEAD)..s + ix64(HEAD + GROUP), h + ix64(HEAD));
    let rest = u32::try_from(stop - e + GROUP).expect("kernel: the rest is shorter than its item");
    list.items[h] = kind;
    list.items[h + 1..h + 5].copy_from_slice(&rest.to_le_bytes());
    list.handed = e - HEAD - GROUP;
    e - start + 5
}

/// The ended sub numbers the routing keeps for a link, the last ones
/// (spec/SHELL.md 2.15).
pub const ENDED_KEPT: u64 = 64;

/// Where a message goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routed {
    /// To one thread: the front's is [`FRONT`].
    To(u64),
    /// To every thread.
    Every,
    /// A `SUB` whose number is live on its link at thread `held`, or was
    /// till its `END`, which that thread may not have read yet: form 9
    /// goes to `held` first, and the `SUB` to thread `to` once `held`'s
    /// answer has come back.
    Again {
        /// The thread that holds the old sub.
        held: u64,
        /// The thread the new `SUB` goes to.
        to: u64,
    },
}

/// One open resource in the routing table.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Open {
    id: [u8; 16],
    name: String,
    threads: [u64; 2],
}

/// The routing table and each link's sub numbers (spec/SHELL.md 2.15). The
/// line's hub writes the table at each open and close.
#[derive(Debug, Default)]
pub struct Router {
    open: BTreeMap<u64, Open>,
    ids: BTreeMap<[u8; 16], u64>,
    names: BTreeMap<String, u64>,
    /// Each live sub by its link and number: the thread that holds it.
    subs: BTreeMap<(u32, u64), u64>,
    /// Each link's last [`ENDED_KEPT`] ended numbers, the oldest first,
    /// each with the thread that held it.
    ended: BTreeMap<u32, VecDeque<(u64, u64)>>,
    /// The member links up ([`Router::up`]).
    members: BTreeSet<u32>,
    /// Each thread the table names, with the groups it holds, each its
    /// resource's number and its own, rising.
    held: BTreeMap<u64, BTreeSet<(u64, u16)>>,
    /// Each root call a take handed up, by its link and ask number: the
    /// thread that brought it and its resource ([`merge`]).
    pub calls: Calls,
    keys: Keys,
}

impl Router {
    /// An empty table.
    #[must_use]
    pub fn new() -> Router {
        Router::default()
    }

    /// Resource `number` opens as `name`, its id `id`, group 0 on thread
    /// `threads[0]` and group 1 on `threads[1]`.
    ///
    /// # Panics
    /// A number, name or id open already: the caller's fault.
    pub fn open(&mut self, number: u64, id: [u8; 16], name: &str, threads: [u64; 2]) {
        assert!(threads[0] != threads[1], "kernel: a resource's two groups are on two threads");
        assert!(
            !self.open.contains_key(&number) && !self.ids.contains_key(&id) && !self.names.contains_key(name),
            "kernel: resource {number} opens twice in the table"
        );
        self.ids.insert(id, number);
        self.names.insert(String::from(name), number);
        self.open.insert(number, Open { id, name: String::from(name), threads });
        for (g, t) in (0..).zip(threads) {
            self.held.entry(t).or_default().insert((number, g));
        }
    }

    /// Resource `number` closes: out of the table first, with its root
    /// calls. Its name, if it was open.
    pub fn close(&mut self, number: u64) -> Option<String> {
        self.calls.retain(|_, c| c.1 != number);
        let o = self.open.remove(&number)?;
        self.ids.remove(&o.id);
        self.names.remove(&o.name);
        self.held.retain(|_, groups| {
            groups.retain(|&(n, _)| n != number);
            !groups.is_empty()
        });
        Some(o.name)
    }

    /// [`merge`] with each root call kept under the resource its own `ASK`
    /// names, as the route reads it (its check's name, else field 3's id),
    /// not under its part's: a thread that holds groups of several
    /// resources (spec/SHELL.md 2.15) gives root calls of each, and a
    /// close of one must leave the others' ends their way. A call of a
    /// resource the table does not hold is not kept.
    ///
    /// # Panics
    /// As [`merge`]'s.
    pub fn merge(&mut self, parts: &mut [Gathered<'_>], list: &mut List) {
        let (names, ids, calls) = (&self.names, &self.ids, &mut self.calls);
        lay(parts, list, &mut |call, a, p| {
            let number = match a.check {
                Some(c) => names.get(c.name),
                None => ids.get(&a.resource),
            };
            if let Some(&number) = number {
                calls.insert(call, (p.thread, number));
            }
        });
    }

    /// The threads of resource `number`'s groups, when it is open.
    #[must_use]
    pub fn threads(&self, number: u64) -> Option<[u64; 2]> {
        self.open.get(&number).map(|o| o.threads)
    }

    /// The number `name` is open as.
    #[must_use]
    pub fn number(&self, name: &str) -> Option<u64> {
        self.names.get(name).copied()
    }

    /// The first group thread `thread` holds, by its resource's number and
    /// its own; none for the front, and for a thread whose resources are
    /// all closed.
    #[must_use]
    pub fn first(&self, thread: u64) -> Option<(u64, u16)> {
        self.held.get(&thread).and_then(|g| g.first().copied())
    }

    /// The groups open on `thread`, each by its resource's id and its own
    /// number, in the order of their resources' numbers.
    pub fn on(&self, thread: u64) -> impl Iterator<Item = ([u8; 16], u16)> + '_ {
        let held = self.held.get(&thread).into_iter().flatten();
        held.filter_map(|&(n, g)| self.open.get(&n).map(|o| (o.id, g)))
    }

    /// Every group open, by its resource's id and its number, rising.
    pub fn groups(&self) -> impl Iterator<Item = ([u8; 16], u16)> + '_ {
        self.ids.keys().flat_map(|&id| [(id, 0), (id, 1)])
    }

    /// Link `link` came up, a member's when `member` (its `HELLO`'s role).
    pub fn up(&mut self, link: u32, member: bool) {
        if member {
            self.members.insert(link);
        }
    }

    /// A link went down: its subs and its root calls go, and it is a
    /// member's no more.
    pub fn down(&mut self, link: u32) {
        self.subs.retain(|&(l, _), _| l != link);
        self.ended.remove(&link);
        self.calls.retain(|&(l, _), _| l != link);
        self.members.remove(&link);
    }

    /// The thread of group `group` of the resource `id` names.
    fn by_id(&self, id: &[u8; 16], group: u16) -> Option<u64> {
        let number = self.ids.get(id)?;
        self.open[number].threads.get(ix(u32::from(group))).copied()
    }

    /// Where one message of a frame on `link` goes: its verb, flags and
    /// legal body, as the link thread's parts give them.
    pub fn route(&mut self, link: u32, verb: u8, flags: u8, body: &[u8]) -> Routed {
        match verb {
            // A member's clock and a directory's sign of life are every
            // thread's; a client's question is one thread's to answer.
            PING if link & crate::DIRECTORY == 0 && !self.members.contains(&link) => Routed::To(FRONT),
            PING => Routed::Every,
            ASK => Routed::To(self.ask(flags, body)),
            // A member's answer to a relayed ask, on a member's link, and a
            // directory's listing (spec/HEAL.md 2.13): by the thread its ask
            // or lookup number carries, when the table names that thread;
            // any other goes to the front.
            ANSWER | LISTING => {
                let t = Reader::new(body).varint().map_or(FRONT, tagged);
                let named = (verb == LISTING || self.members.contains(&link)) && self.held.contains_key(&t);
                Routed::To(if named { t } else { FRONT })
            }
            SUB => {
                let Ok(s) = wire::flow::sub(flags, body) else { return Routed::To(FRONT) };
                let Some(to) = self.by_id(&s.resource, s.group) else { return Routed::To(FRONT) };
                let ended = self.used_again(link, s.sub);
                match self.subs.insert((link, s.sub), to).or(ended) {
                    Some(held) if held != to => Routed::Again { held, to },
                    _ => Routed::To(to),
                }
            }
            END => {
                let Ok(sub) = Reader::new(body).varint() else { return Routed::To(FRONT) };
                let Some(thread) = self.subs.remove(&(link, sub)) else { return Routed::To(FRONT) };
                let kept = self.ended.entry(link).or_default();
                if kept.len() == ix64(ENDED_KEPT) {
                    kept.pop_front();
                }
                kept.push_back((sub, thread));
                Routed::To(thread)
            }
            // A log reader's own `CREDIT` (spec/LOG.md pick 8): to the
            // thread that holds its sub, where `flow` keeps its count, so a
            // reader behind it is paused there (`subscribe.34`'s log half).
            // A link's, sub 0, which its link thread keeps, and one of a
            // number no sub holds go to the front, which passes them over.
            // Off, every one goes there, and no reader is paused by its own.
            CREDIT => {
                let sub = wire::flow::sub_credit(body).map_or(0, |c| c.0);
                let held = self.subs.get(&(link, sub)).copied().filter(|_| sub > 0);
                Routed::To(rule::rule!("subscribe.34", held, off = None).unwrap_or(FRONT))
            }
            v if crate::consensus::verbs::is_verb(v) => Routed::To(self.verb(body)),
            _ => Routed::To(FRONT),
        }
    }

    /// The thread that held `sub` of `link` till its `END`, if the routing
    /// keeps it; the number is in use again, so it is kept no more.
    fn used_again(&mut self, link: u32, sub: u64) -> Option<u64> {
        let kept = self.ended.get_mut(&link)?;
        let at = kept.iter().position(|&(s, _)| s == sub)?;
        kept.remove(at).map(|(_, thread)| thread)
    }

    /// A Raft verb: by the group its field 1 names, the first 18 bytes.
    fn verb(&self, body: &[u8]) -> u64 {
        let mut r = Reader::new(body);
        let (Ok(id), Ok(group)) = (r.take16(), r.u16()) else { return FRONT };
        self.by_id(&id, group).unwrap_or(FRONT)
    }

    /// An `ASK`: by its check's name or field 3's id, then its slot's
    /// group, as Node's route reads it (`route.rs`, steps 1 to 4). A hint,
    /// a root call and an ask whose item does not read go to the home
    /// thread; one that names no open resource, or does not read, to the
    /// front, which answers it as Node does.
    fn ask(&mut self, flags: u8, body: &[u8]) -> u64 {
        // A member's group record goes to its home group's thread (SHAPES
        // 7.5).
        if wire::system::is_system_ask(body) {
            let Ok(a) = wire::system::system_ask(flags, body) else { return FRONT };
            let number = a.check.map_or_else(|| self.ids.get(&a.resource), |c| self.names.get(c.name));
            return number.and_then(|n| self.open.get(n)).map_or(FRONT, |o| o.threads[0]);
        }
        let Ok(a) = read_ask(flags, body, &mut self.keys) else { return FRONT };
        let number = match a.check {
            Some(c) => self.names.get(c.name),
            None => self.ids.get(&a.resource),
        };
        let Some(o) = number.and_then(|n| self.open.get(n)) else { return FRONT };
        let home = o.threads[0];
        let slot = match (a.kind, a.parts()) {
            (AskKind::Call, _) => a.rows.slot(SLOT_MASK),
            (AskKind::Hint, _) | (_, None) => None,
            (_, Some(p)) => Some(p.item.slot(SLOT_MASK)),
        };
        let Some(slot) = slot else { return home };
        o.threads[ix(u32::from(slot_group(slot)))]
    }

    /// Call 1's buffer split by entry (spec/SHELL.md 2.15): a root
    /// call's end to the thread whose kind 2 brought that call up, a check's word and an own
    /// ask by its slot, as a link's ask; one that names no open resource to the front; the notes
    /// to none, since the front's record of the call holds them. Each
    /// thread's entries, in the buffer's order and its shape.
    ///
    /// # Panics
    /// A buffer that does not walk by its entries' heads: the caller's
    /// fault.
    pub fn split_hand_in(&mut self, buf: &[u8]) -> BTreeMap<u64, Vec<u8>> {
        let bad = "kernel: a hand-in that does not read as entries, each a local link, then a message, is the \
                   caller's fault (SHAPES 10.1 call 1)";
        let mut out: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        let mut rd = Reader::new(buf);
        while !rd.is_done() {
            let from = rd;
            let _link = rd.u32().expect(bad);
            let verb = rd.u8().expect(bad);
            let flags = rd.u8().expect(bad);
            let len = rd.u32().expect(bad);
            let body = rd.take(u64::from(len)).expect(bad);
            let to = match verb {
                NOTES_VERB => continue,
                ROOT_END_VERB => self.ends(body),
                WORD_VERB => self.word(body),
                _ => self.ask(flags, body),
            };
            out.entry(to).or_default().extend_from_slice(rd.since(from));
        }
        out
    }

    /// The thread a check's word goes to: its slot's.
    fn word(&self, body: &[u8]) -> u64 {
        let word = Reader::new(body).word().ok();
        let open = word.and_then(|w| Some(self.open.get(&w.resource)?.threads[ix(u32::from(slot_group(w.slot)))]));
        open.unwrap_or(FRONT)
    }

    /// The thread a root call's end goes to: the one that brought it up.
    fn ends(&mut self, body: &[u8]) -> u64 {
        let end = Reader::new(body).root_end(&mut self.keys);
        end.ok().and_then(|e| self.calls.remove(&(e.link, e.ask))).map_or(FRONT, |c| c.0)
    }
}

/// The one group every entry of call 6's form 1 or form 2 is of, when it is
/// one: its thread takes the operands as they came, and its answer is the
/// call's (most reads name one row). None for entries of both groups, for no
/// entry, and for another form.
///
/// # Panics
/// Operands that do not read: the caller's fault.
#[must_use]
pub fn one_group(form: u8, operands: &[u8]) -> Option<u8> {
    let mut rd = Reader::new(operands);
    let mut one = None;
    let mut same = true;
    if form == 1 || form == 2 {
        for _ in 0..rd.varint().expect(OPERANDS) {
            let g = entry_group(form, &mut rd);
            same &= one.is_none_or(|o| o == g);
            one = Some(g);
        }
        assert!(rd.is_done(), "{OPERANDS}");
    }
    one.filter(|_| same)
}

/// Why operands that do not read stop the kernel.
const OPERANDS: &str = "kernel: a read's operands that do not read are the caller's fault";

/// The next entry's group, `rd` left behind it: form 1's by its key's slot,
/// form 2's by its number's lowest bit.
fn entry_group(form: u8, rd: &mut Reader<'_>) -> u8 {
    if form == 1 {
        let slot = rd.steps().expect(OPERANDS).slot(SLOT_MASK).expect("kernel: a read's key holds its partition");
        u8::from(slot_group(slot) == 1)
    } else {
        u8::try_from(rd.varint().expect(OPERANDS) & 1).expect("one bit")
    }
}

/// Call 6's form 1 or form 2 split by group: each group's operands, and
/// each entry's group in the caller's order, by which the answers go back
/// in that order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SplitRead {
    /// Each group's operands, in the form's own shape.
    pub groups: [Vec<u8>; 2],
    /// Each entry's group, in the caller's order.
    pub order: Vec<u8>,
}

/// Call 6's form 1 keys by each key's slot, and form 2 numbers by each
/// number's lowest bit, its group (spec/SHELL.md 2.15). None for another
/// form.
///
/// # Panics
/// Operands that do not read: the caller's fault.
#[must_use]
pub fn split_read(form: u8, operands: &[u8]) -> Option<SplitRead> {
    if form != 1 && form != 2 {
        return None;
    }
    let mut rd = Reader::new(operands);
    let mut entries: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
    let mut counts = [0u64; 2];
    let mut order = Vec::new();
    for _ in 0..rd.varint().expect(OPERANDS) {
        let from = rd;
        let g = entry_group(form, &mut rd);
        entries[ix(u32::from(g))].extend_from_slice(rd.since(from));
        counts[ix(u32::from(g))] += 1;
        order.push(g);
    }
    assert!(rd.is_done(), "{OPERANDS}");
    let mut groups: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
    for ((to, n), e) in groups.iter_mut().zip(counts).zip(entries) {
        put_varint(to, n);
        to.extend_from_slice(&e);
    }
    Some(SplitRead { groups, order })
}

/// The two groups' answers of call 6's form 1 or form 2 put back in the
/// caller's order, `order` as [`split_read`] gave it.
///
/// # Panics
/// Answers that do not hold an entry for each of theirs in `order`: the
/// threads' fault.
#[must_use]
pub fn join(form: u8, order: &[u8], answers: [&[u8]; 2]) -> Vec<u8> {
    let bad = "kernel: a thread's answer holds each entry asked of it (SHAPES 10.1 call 6)";
    let mut out = Vec::with_capacity(answers[0].len() + answers[1].len());
    let mut rd = answers.map(Reader::new);
    for &g in order {
        let r = &mut rd[ix(u32::from(g))];
        let from = *r;
        // Form 1: 1, the row's number, then its row, or 0. Form 2: the
        // place's key, then 1 and its row, or 0; or a count of 0 alone, for
        // no place.
        let row = if form == 1 {
            let there = r.u8().expect(bad) != 0;
            if there {
                r.varint().expect(bad);
            }
            there
        } else {
            let mut key = *r;
            if key.varint().expect(bad) == 0 {
                *r = key;
                false
            } else {
                r.steps().expect(bad);
                r.u8().expect(bad) != 0
            }
        };
        if row {
            r.position().expect(bad);
            r.skip_value().expect(bad);
        }
        out.extend_from_slice(r.since(from));
    }
    assert!(rd.iter().all(Reader::is_done), "{bad}");
    out
}
