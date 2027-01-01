//! Node with `flow`, the live link's server half (server/DESIGN.md 2.11).
//!
//! Node owns one `flow::Links` and feeds it inside its own step, so every
//! input `flow` reads is on the tape (`input-recorder.1`) and a replay
//! makes every message again. Each group of an open resource is a `flow`
//! group: Node gives it each applied entry (`Applied`), and `Loaded` once
//! the entries committed at the open are applied (`subscribe.4`'s half).
//! A `SUB` or `END` comes on a link or by call 3, on the local link; what
//! `flow` gives back is read here: a batch or an end for a local reader
//! becomes an item of kind 1 or 11 (`subscribe.6`'s half), a picture is
//! walked from the group's rows across steps, as its link takes bytes and
//! within a bound a step, each row as it stood at the picture's start
//! (client/DESIGN.md 2.10, "A picture across steps"), and a reader below
//! the ring gets a feed of the log, which comes from outside the kernel as
//! `NodeIn::Log`, its link `flow`'s by number (spec/LOG.md pick 5). At the
//! step's end `flow`'s frames go after Node's own messages, and its
//! `Close` closes a link `backpressure` (`subscribe.31`'s half, held by a
//! row with no switch).

use alloc::collections::btree_map::Entry as Slot;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

use flow::{Ask, Cause, Effect, GroupNo, GroupOpts as FlowOpts, Input as FlowIn, LinkId, Took};
use rule::rule;
use wire::batch::Checked;
use wire::flow::{put_end, At, Places, BACKPRESSURE, DROPPED, MOVED, RETRY};
use wire::frame::{self, END, MESSAGE_HEAD, SUB};
use wire::line::item;
use wire::num::{ix, ix64, len64, put_varint};
use wire::slot::SLOTS;
use wire::Version;

use crate::drops::Late;
use crate::line::{item, put_group};
use crate::link;
use crate::lost::Lost;
use crate::node::{LogRead, Node, NodeOut};
use crate::retell::RETELL_LINK;
use crate::view::TableItem;

/// The most places a step's walks of pictures visit, and the most bytes of
/// rows they write, the row or piece that reaches it written whole
/// (client/DESIGN.md 2.10, "A picture across steps"): the builder's
/// guesses, about a tenth of a millisecond of walk on the cloud box,
/// provisional.
pub const WALK_PLACES: u32 = 4096;
pub const WALK_BYTES: u64 = 64 << 10;

/// What keeping one copy of a row costs beside its key's and value's
/// bytes, as a hold's copies count in its link's queue (client/DESIGN.md
/// 2.10, "A picture across steps"): a fixed charge, the builder's, about
/// what a 64-bit build lays out for a copy in its map with the allocator's
/// 16 bytes for each of its two blocks, rounded up.
pub const COPY: u64 = 128;

/// A picture walked across steps: its group, the key of the rows it is of,
/// a partition's or one row's, empty for the whole group's, the next place
/// its walk reads, how many places the group had given at its start (a place
/// at or past it was made since, and is not walked), and the rows saved
/// before an apply changed them, by place, with what they cost as `flow`
/// counts them in the link's queue.
#[derive(Debug)]
pub(crate) struct Hold {
    group: GroupNo,
    one: Vec<u8>,
    next: Option<u32>,
    to: u32,
    saved: BTreeMap<u32, Saved>,
    bytes: u64,
}

impl Hold {
    /// Whether the walk has place `k` before it, of the row whose key's
    /// bytes are `key`.
    fn waits(&self, k: u32, key: &[u8]) -> bool {
        let of = self.one.get(1..).unwrap_or_default();
        k < self.to && self.next.is_some_and(|n| k >= n) && key.get(1..).is_some_and(|steps| steps.starts_with(of))
    }

    /// How many rows the hold has saved.
    pub(crate) fn saved(&self) -> u32 {
        u32::try_from(self.saved.len()).unwrap_or(u32::MAX)
    }
}

/// A row as it stood at a picture's start, saved before an apply changed
/// it: its key, and its version and value, or none when it was not there.
#[derive(Debug)]
struct Saved {
    key: Vec<u8>,
    row: Option<(Version, Vec<u8>)>,
}

impl Saved {
    /// What it costs in its link's queue: its key's and value's bytes and
    /// the fixed charge.
    fn cost(&self) -> u64 {
        len64(&self.key).saturating_add(self.row.as_ref().map_or(0, |r| len64(&r.1))).saturating_add(COPY)
    }
}

/// The one local link call 3 takes in slice 1 (SHAPES 10.1): items of
/// kinds 1 and 11 name no link, so a second one's could not be told apart
/// (server/DESIGN.md 2.11). `io` numbers every remote link from 1, so a
/// read of the log names its link by number alone (spec/LOG.md pick 5).
const LOCAL_LINK: u32 = 0;

/// What a reader of a flow message Node kept says: its frame's read did.
pub(crate) const KEPT: &str = "kernel: a SUB, END or CREDIT kept reads, as it did at the frame";

/// A feed of a group's log for a reader below the ring, as `flow` takes
/// it: what the world gives next is a `LogFrom` when one is owed, and else
/// each `Past` from `next` up to `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Feed {
    /// The reader's link: 0 the local link, else a remote one by `io`'s
    /// number (spec/LOG.md pick 5).
    pub link: u32,
    /// The reader's sub number.
    pub sub: u64,
    /// The resource's number.
    pub resource: u64,
    /// The group's number in it.
    pub group: u16,
    /// The index the feed ends before: the ring's first entry's.
    pub to: u64,
    /// The next index `flow` takes; none before a `LogFrom`.
    pub next: Option<u64>,
    /// Whether a `LogFrom` is owed: one is given at each `NeedLog`.
    pub owed: bool,
    /// Which entries below `to` it asks for (spec/LOG.md pick 5).
    pub ask: Ask,
}

/// A fault `flow` gave: Node gave it what it cannot take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowFault {
    /// The resource's number.
    pub resource: u64,
    /// The group's number in it.
    pub group: u16,
    /// Why.
    pub why: Cause,
    /// Whether it came after a `LogFrom` or a `Past`, a fault of the log:
    /// that reader alone ended `retry`. Else it came after an `Applied`,
    /// Node's own bug, and the group serves no more.
    pub log: bool,
}

/// What one link was handed in `NodeOut::frames`, what the network took of
/// it, and where `flow`'s bytes lie in that run of bytes, each `[from,
/// to)`, the oldest first.
#[derive(Debug, Default)]
pub(crate) struct Out {
    handed: u64,
    taken: u64,
    theirs: VecDeque<(u64, u64)>,
}

/// The bytes a `Past` fed, and its group: what a `Past` effect hands up.
#[derive(Clone, Copy)]
struct Fed<'a> {
    group: GroupNo,
    batch: &'a [u8],
}

/// A group's number in `flow`: the resource's number and the group's.
pub(crate) fn group_no(number: u64, group: u16) -> GroupNo {
    let res = u32::try_from(number).expect("kernel: a life opens fewer than 2^32 resources (server/DESIGN.md 2.11)");
    GroupNo { res, group }
}

/// A remote link, as `flow` names it.
pub(crate) fn remote(link: u32) -> LinkId {
    LinkId { no: link, local: false }
}

impl Node {
    /// At an open: the resource's two groups in `flow`, each told it is
    /// loaded if it is.
    pub(crate) fn flow_open(&mut self, number: u64) {
        let id = self.resources.get(&number).expect("kernel: a resource just opened is open").id;
        let r = &self.resources[&number];
        let held = [r.holds(0), r.holds(1)];
        for group in (0..2).filter(|&g| held[ix(u32::from(g))]) {
            let opts = FlowOpts { resource: id, slots: u32::from(SLOTS) };
            self.flow.group(group_no(number, group), opts).expect("kernel: 4,096 slots are a power of two");
            self.load(number, group);
        }
    }

    /// At a close: each remote subscription of it ends `retry`, since
    /// another server may have the table open; the feeds of its groups and
    /// the pictures held of them are let go, and `flow` lets the groups go.
    pub(crate) fn flow_close(&mut self, number: u64, out: &mut NodeOut) {
        self.subs_over(number, RETRY, None, out);
        self.feeds.retain(|_, f| f.resource != number);
        self.retells.closed(number);
        let flow = &mut self.flow;
        self.holds.retain(|&(link, sub), h| {
            let keep = u64::from(h.group.res) != number;
            if !keep {
                // Its copies go with it, from its link's queue too.
                flow.copies(link, sub, 0);
            }
            keep
        });
        for group in (0..2).map(|g| group_no(number, g)) {
            self.flow.step(FlowIn::Gone { group }, &mut self.ffx);
        }
    }

    /// `Loaded`, once a life, and once more after an [`unload`], when the
    /// group has applied the index the first `Committed` since named: that
    /// index, its slots and each one's sequence.
    ///
    /// [`unload`]: Node::unload
    pub(crate) fn load(&mut self, number: u64, group: u16) {
        let Some(r) = self.resources.get_mut(&number) else { return };
        let Some(h) = r.groups[ix(u32::from(group))].as_mut() else { return };
        if h.loaded {
            return;
        }
        let replayed = h.loads.is_some_and(|c| h.g.applied() >= c);
        // `subscribe.4`, Node's half (N17): `flow` is told the fold is
        // loaded only once the entries committed at the open or a restart
        // are applied. Off, at the open.
        if !rule!("subscribe.4", replayed, off = true) {
            return;
        }
        h.loaded = true;
        let ((first, count), applied) = (h.g.opts().held, h.g.applied());
        let (mut slots, mut seqs) = (Vec::new(), Vec::new());
        h.g.table(&mut |item| {
            if let TableItem::Seq { slot, seq } = item {
                if slot >= first && slot - first < count {
                    slots.push(u16::try_from(slot).expect("kernel: a slot is below 4,096"));
                    seqs.push(seq);
                }
            }
        });
        self.flows(FlowIn::Loaded { group: group_no(number, group), applied, slots: &slots, seqs: &seqs });
    }

    /// A group that holds nothing begins to load a save. A restore before
    /// this one may have ended with no row (spec/DISK.md 2.13) and the group
    /// been read so: `flow` ends those reads, and `Loaded` is due again.
    pub(crate) fn unload(&mut self, number: u64, group: u16) {
        let Some(h) = self.resources.get_mut(&number).and_then(|r| r.groups[ix(u32::from(group))].as_mut()) else {
            return;
        };
        (h.loads, h.loaded) = (None, false);
        self.flows(FlowIn::Unloaded { group: group_no(number, group) });
    }

    /// After a group applied the entry at `index`: `Applied`, Raft's own
    /// entries too, as empty bytes, with the mark of the apply's strict
    /// read or open, so `flow` opens the batch and does not read it again
    /// (`batch-checksum.1`); then `Loaded`, if it is due; then the repeats'
    /// answers that waited for it.
    pub(crate) fn applied(&mut self, number: u64, group: u16, batch: &[u8], index: u64, checked: Option<Checked>) {
        self.flows(FlowIn::Applied { group: group_no(number, group), batch, applied: index, checked });
        self.load(number, group);
        self.retell_near(number, group);
    }

    /// One input to `flow`, no read of the log, and what it asks.
    fn flows(&mut self, input: FlowIn<'_>) {
        self.flow.step(input, &mut self.ffx);
        self.flowed(None, false);
    }

    /// The group a `SUB` names: the number of its resource, 0 for one not
    /// open, lost, or closing for another word ([`differs`]), which names no
    /// `flow` group, so `flow` ends it `retry`. One this server follows is
    /// read here.
    ///
    /// [`differs`]: crate::resource::Resource::differs
    fn named(&self, s: &wire::flow::Sub<'_>) -> GroupNo {
        let held = self.ids.get(&s.resource).filter(|n| {
            let r = &self.resources[n];
            r.lost.as_ref().is_none_or(Lost::goes_on) && !r.differs()
        });
        let res = held.map_or(0, |&n| group_no(n, s.group).res);
        GroupNo { res, group: s.group }
    }

    /// A `SUB`, an `END` or a `CREDIT` that came on `link`, read strictly
    /// with its frame. A `SUB` or an `END` ends what its number had; a
    /// link's own `CREDIT` is its link thread's (5.19 pick 2).
    pub(crate) fn remote_sub(&mut self, link: u32, verb: u8, flags: u8, body: &[u8], out: &mut NodeOut) {
        if verb == SUB {
            let s = wire::flow::sub(flags, body).expect(KEPT);
            self.fresh_dropped(link, Some(s.sub));
            // A table another server holds is read there (spec/DISK.md 2.6),
            // or here from the rows followed, but for a fresh read (2.13).
            let group = self.named(&s);
            let number = self.ids.get(&s.resource).copied();
            let held = number.filter(|_| s.fresh || group.res == 0).and_then(|n| self.holder_of(n));
            let to = held.and_then(|h| self.moved_to(h)).map(String::from);
            // One that is dropped is read nowhere (spec/DROP.md 2).
            let dead = self.drops.shut(number);
            if to.is_some() || dead {
                let (code, to) = if dead { (DROPPED, None) } else { (MOVED, to.as_deref()) };
                self.sub_over((link, s.sub), group, code, to);
            } else if number.is_none() {
                self.late(&s.resource, (link, s.sub, Late::Sub(s.group)), out);
            } else if !s.fresh || !self.fresh_sub(link, &s, body, out) {
                self.serve(remote(link), s);
            }
        } else if verb == END {
            let sub = wire::flow::end(flags, body).expect(KEPT).sub;
            self.drops.sub_ended(link, sub);
            self.end_sub(remote(link), sub);
        } else if let (sub @ 1.., bytes) = wire::flow::sub_credit(body).expect(KEPT) {
            self.flows(FlowIn::Credit { link: remote(link), sub, bytes });
        }
    }

    /// The table numbered `number` is lost, and its rows here stand still:
    /// each remote subscription of it, and each fresh read that waits, goes
    /// to the live server at `holder`, when that is one (spec/DISK.md 2.6).
    pub(crate) fn subs_moved(&mut self, number: u64, holder: &str, out: &mut NodeOut) {
        if let Some(to) = self.moved_to(holder).map(String::from) {
            self.subs_over(number, MOVED, Some(&to), out);
        }
    }

    /// Each remote subscription of the table numbered `number`, and each
    /// fresh read that waits, ends with `code`.
    pub(crate) fn subs_over(&mut self, number: u64, code: u8, to: Option<&str>, out: &mut NodeOut) {
        for group in (0..2).map(|g| group_no(number, g)) {
            self.flow.step(FlowIn::Over { group, code, to }, &mut self.ffx);
        }
        self.feeds.retain(|k, f| k.0 == LOCAL_LINK || f.resource != number);
        self.ffx.clear();
        self.rounds_over(number, None, to, out);
    }

    /// Sub `sub` on client link `link` ends with `code`, which no group's
    /// record gave.
    pub(crate) fn sub_over(&mut self, (link, sub): (u32, u64), group: GroupNo, code: u8, to: Option<&str>) {
        self.feeds.remove(&(link, sub));
        self.flow.step(FlowIn::SubOver { link: remote(link), sub, group, code, to }, &mut self.ffx);
        self.flowed(None, false);
    }

    /// The `SUB` `s`, that came on `link`, to `flow`. It ends the feed its
    /// number had.
    pub(crate) fn serve(&mut self, link: LinkId, s: wire::flow::Sub<'_>) {
        self.feeds.remove(&(link.no, s.sub));
        let group = self.named(&s);
        self.flows(FlowIn::Sub { link, group, sub: s });
    }

    /// Sub `sub` on `link` ends, with no `END` sent: its reader's `END`, or
    /// form 9 (spec/SHELL.md 2.15).
    pub(crate) fn end_sub(&mut self, link: LinkId, sub: u64) {
        self.feeds.remove(&(link.no, sub));
        self.fresh_dropped(link.no, Some(sub));
        self.flows(FlowIn::End { link, sub });
    }

    /// Call 3: a local reader's `SUB` or `END` on the local link `link`,
    /// which must be local link 0. Either ends the feed its number had.
    pub(crate) fn local_sub(&mut self, link: u32, message: &[u8]) {
        assert!(
            link == LOCAL_LINK,
            "kernel: a call 3 on local link {link}, not local link 0, is the caller's fault: items of kinds 1 and 11 \
             name no link (server/DESIGN.md 2.11)"
        );
        let bad = "kernel: a call 3 whose message does not read is the caller's fault (server/DESIGN.md 2.11)";
        let body = message.get(ix(MESSAGE_HEAD)..).unwrap_or_default();
        let local = LinkId { no: link, local: true };
        match message {
            [SUB, 0, ..] => self.serve(local, wire::flow::sub(0, body).expect(bad)),
            [END, 0, ..] => self.end_sub(local, wire::flow::end(0, body).expect(bad).sub),
            _ => panic!("{bad}"),
        }
    }

    /// Each feed of the log Node keeps for a log reader below the ring, by
    /// its link and sub number: what the world gives next is a `LogFrom`
    /// when one is owed, and else each `Past` from the feed's next index up
    /// to its `to` (server/DESIGN.md 2.11, spec/LOG.md pick 5). One of a
    /// table that waits for its folder is left out until the folder is
    /// held again (spec/DISK.md 2.6) or followed (2.13). A view.
    pub fn feeds(&self) -> impl Iterator<Item = &Feed> {
        self.feeds.values().filter(|f| !self.resources[&f.resource].lost.as_ref().is_some_and(Lost::asked))
    }

    /// A read of a group's log for the feed of `link` and `sub`, the link
    /// `flow`'s by its number: 0 the local link, any other remote
    /// (spec/LOG.md pick 5). One for a feed Node does not hold is passed
    /// over.
    pub(crate) fn log(&mut self, link: u32, sub: u64, read: &LogRead<'_>, out: &mut NodeOut) {
        if link == RETELL_LINK {
            return self.retell_fed(sub, read, out);
        }
        let Some(f) = self.feeds.get_mut(&(link, sub)) else { return };
        let on = LinkId { no: link, local: link == LOCAL_LINK };
        let group = group_no(f.resource, f.group);
        match *read {
            LogRead::From { first, cut } => {
                f.owed = false;
                if f.next.is_none_or(|n| first > n) {
                    f.next = Some(first);
                }
                let (slots, seqs): (Vec<u16>, Vec<u64>) = cut.iter().copied().unzip();
                self.flow.step(FlowIn::LogFrom { link: on, sub, first, slots: &slots, seqs: &seqs }, &mut self.ffx);
                self.flowed(None, true);
            }
            LogRead::Past { index, batch, .. } => {
                if f.next == Some(index) {
                    f.next = Some(index + 1);
                }
                self.flow.step(FlowIn::Past { link: on, sub, batch, applied: index }, &mut self.ffx);
                self.flowed(Some(Fed { group, batch }), true);
            }
        }
        // Every index below `to` fed: the reader joined the ring.
        if self.feeds.get(&(link, sub)).is_some_and(|f| f.next.is_some_and(|n| n >= f.to)) {
            self.feeds.remove(&(link, sub));
        }
    }

    /// Reads what the last call into `flow` gave, then clears it. `fed` is
    /// what a `Past` fed; `log` says the call was a read of the log.
    fn flowed(&mut self, fed: Option<Fed<'_>>, log: bool) {
        let fx = core::mem::take(&mut self.ffx);
        for e in &fx.list {
            match *e {
                Effect::Batch { sub, at, .. } => {
                    // `subscribe.6`, Node's half (N18): the batch is copied
                    // when its effect comes, since the ring can drop it
                    // before the take. Off, its place is kept and the batch
                    // copied at the take.
                    if rule!("subscribe.6", true, off = false) {
                        let id = self.id_of(at.group);
                        let batch = self.flow.batch(at).expect("kernel: a Batch effect names a batch its ring holds");
                        put_batch(&mut self.local, sub, &id, at.group.group, batch);
                    } else {
                        self.later.push((sub, at));
                    }
                }
                Effect::Past { sub, .. } => {
                    let f = fed.expect("kernel: a Past effect comes only after a Past");
                    let id = self.id_of(f.group);
                    put_batch(&mut self.local, sub, &id, f.group.group, f.batch);
                }
                Effect::Ended { link, sub, code, earliest } => {
                    self.feeds.remove(&(link.no, sub));
                    put_ended(&mut self.local, sub, code, earliest.map(|s| At::Slots(fx.places(s))));
                }
                Effect::NeedPicture { link, sub, group } => self.picture(link, sub, group),
                Effect::NeedLog { link, sub, group, to, ask } => {
                    let (res, group) = (u64::from(group.res), group.group);
                    let fresh = Feed { link: link.no, sub, resource: res, group, to, next: None, owed: true, ask };
                    // Another ask, a top part, or one after a feed fed to its
                    // end (a time found at its last probe), is a new feed.
                    let f = self.feeds.entry((link.no, sub)).or_insert(fresh);
                    if f.ask != ask || ask == Ask::Top || f.next.is_some_and(|n| n >= f.to) {
                        *f = fresh;
                    }
                    (f.to, f.owed) = (f.to.max(to), true);
                }
                Effect::Fault { group, why } => {
                    self.faults.push(FlowFault { resource: u64::from(group.res), group: group.group, why, log });
                }
                // Only `Links::seal` gives these (`flush`).
                Effect::Frame { .. } | Effect::Close { .. } => {}
            }
        }
        self.ffx = fx;
        self.ffx.clear();
    }

    /// The id of the resource a `flow` group is of.
    fn id_of(&self, group: GroupNo) -> [u8; 16] {
        self.resources.get(&u64::from(group.res)).expect("kernel: flow names a group of an open resource").id
    }

    /// A picture: Node holds a place in the group's places given now, from
    /// the first, and walks it at once, within what is left of the step's
    /// bound. A partition's and a one-time read's walk the places of the
    /// rows they name alone: one row's, or a room's. A hold its sub number
    /// had goes.
    fn picture(&mut self, link: LinkId, sub: u64, group: GroupNo) {
        let r = self.resources.get(&u64::from(group.res)).expect("kernel: flow asks a picture of an open resource");
        let g = &r.groups[ix(u32::from(group.group))].as_ref().expect(crate::resource::HELD).g;
        let one = self.flow.one(link, sub).unwrap_or_default();
        let (next, to) = (g.from(&r.chunks, &one, 0), g.places());
        self.holds.insert((link, sub), Hold { group, one, next, to, saved: BTreeMap::new(), bytes: 0 });
        self.walk((link, sub));
    }

    /// Walks a held picture from its place, while the step's bound has
    /// room and `flow` takes its rows; a row a place's copy holds is read
    /// from it, else as it stands. The hold goes once the walk has passed
    /// its last place, the last part then `flow`'s, or `flow` no longer
    /// waits for it.
    fn walk(&mut self, at: (LinkId, u64)) {
        let Node { holds, resources, flow, walked, .. } = self;
        let Some(h) = holds.get_mut(&at) else { return };
        let Some(r) = resources.get(&u64::from(h.group.res)) else { return };
        let g = &r.groups[ix(u32::from(h.group.group))].as_ref().expect(crate::resource::HELD).g;
        let Some(mut p) = flow.picture(at.0, at.1) else {
            holds.remove(&at);
            return;
        };
        p.limit(WALK_BYTES.saturating_sub(walked.1));
        let (mut key, mut value) = (Vec::new(), Vec::new());
        let took = loop {
            let Some(k) = h.next.filter(|&k| k < h.to) else { break None };
            if walked.0 >= WALK_PLACES || walked.1.saturating_add(p.spent()) >= WALK_BYTES {
                break Some(Took::Wait);
            }
            let row = match h.saved.get(&k) {
                Some(s) => s.row.as_ref().map(|(v, b)| (s.key.as_slice(), *v, b.as_slice())),
                None => g.place_at(&r.chunks, k, &mut key, &mut value).and_then(|(kb, v, b)| Some((kb, v, b?))),
            };
            let took = row.map_or(Took::Row, |(kb, v, b)| p.row(kb, v, b));
            if took != Took::Row {
                break Some(took);
            }
            walked.0 += 1;
            // A copy goes as the walk passes its place, and its bytes from
            // its link's queue.
            if let Some(s) = h.saved.remove(&k) {
                h.bytes = h.bytes.saturating_sub(s.cost());
                p.copies(h.bytes);
            }
            h.next = g.after(&h.one, k);
        };
        walked.1 = walked.1.saturating_add(p.spent());
        match took {
            Some(Took::Wait) => p.pause(),
            None => {
                p.end();
                holds.remove(&at);
            }
            Some(Took::Gone | Took::Row) => {
                drop(p);
                holds.remove(&at);
            }
        }
    }

    /// At the step's end, before the seal: the holds `flow` no longer waits
    /// for go (an `END`, a new `SUB` with the number, a link gone,
    /// `backpressure`, a fault), then the others are walked in turn, from
    /// the one after the picture walked last, while the step's bound has
    /// room.
    fn walk_held(&mut self) {
        if self.holds.is_empty() {
            return;
        }
        let flow = &self.flow;
        self.holds.retain(|&(link, sub), _| flow.walking(link, sub));
        let mut order: Vec<(LinkId, u64)> = self.holds.keys().copied().collect();
        if let Some(after) = self.walk_after {
            let k = order.partition_point(|&at| at <= after);
            order.rotate_left(k);
        }
        for at in order {
            if self.walked.0 >= WALK_PLACES || self.walked.1 >= WALK_BYTES {
                break;
            }
            self.walk(at);
            self.walk_after = Some(at);
        }
    }

    /// Before group `group` of resource `number` applies an entry: for
    /// each picture of the group held, a copy of each row the entry's
    /// changes reach whose place is at or past the walk's and below the
    /// places given at its start, saved once, so the walk reads every row
    /// as it stood at the start. The copies count in each hold's link's
    /// queue: copies that take a link past its cap cut it `backpressure`,
    /// and its hold goes at once. The entry is opened by the mark of the
    /// link's strict read, else read strictly here, and the mark is given
    /// back for the group and `flow` to open it by (`batch-checksum.1`:
    /// each receiver runs the checksum once). Bytes that do not read save
    /// nothing: the apply or `flow` faults on them, and the picture ends.
    pub(crate) fn hold_copies(
        &mut self,
        number: u64,
        group: u16,
        data: &[u8],
        mark: Option<Checked>,
    ) -> Option<Checked> {
        let no = group_no(number, group);
        if data.is_empty() || !self.holds.values().any(|h| h.group == no) {
            return mark;
        }
        let Node { holds, resources, keys, flow, .. } = self;
        let read = match mark {
            Some(m) => wire::batch::open(data, m),
            None => wire::batch::read(data, keys),
        };
        let Ok(b) = read else { return mark };
        let Some(r) = resources.get(&number) else { return mark };
        let g = &r.groups[ix(u32::from(group))].as_ref().expect(crate::resource::HELD).g;
        let (mut key, mut value) = (Vec::new(), Vec::new());
        for rec in b.records() {
            let Some((row, _, Some(_))) = crate::apply::parts(&rec.body) else { continue };
            let Some(k) = g.place_of(&r.chunks, row.bytes()) else { continue };
            for h in holds.values_mut().filter(|h| h.group == no && h.waits(k, row.bytes())) {
                let Slot::Vacant(slot) = h.saved.entry(k) else { continue };
                if let Some((kb, v, b)) = g.place_at(&r.chunks, k, &mut key, &mut value) {
                    let s = Saved { key: kb.to_vec(), row: b.map(|b| (v, b.to_vec())) };
                    h.bytes = h.bytes.saturating_add(s.cost());
                    slot.insert(s);
                }
            }
        }
        // `flow` counts each hold's copies in its link's queue; a hold
        // whose link they cut, or that `flow` no longer waits for, goes.
        holds.retain(|&(link, sub), h| h.group != no || flow.copies(link, sub, h.bytes));
        Some(b.checked())
    }

    /// The items a take gathers after the notices: each local reader's
    /// batches and ends, in the order made.
    pub(crate) fn gather_local(&mut self, items: &mut Vec<u8>) {
        items.extend_from_slice(&self.local);
        self.local.clear();
        for (sub, at) in core::mem::take(&mut self.later) {
            let id = self.id_of(at.group);
            if let Some(batch) = self.flow.batch(at) {
                put_batch(items, sub, &id, at.group.group, batch);
            }
        }
    }

    /// Forms 13 and 14, to `flow` (spec/SURFACE.md 5.19 pick 4); at form
    /// 14 each subscription that skipped asks its fresh picture (pick 5).
    pub(crate) fn paused(&mut self, link: u32, paused: bool) {
        let link = remote(link);
        self.flows(if paused { FlowIn::Paused { link } } else { FlowIn::Go { link } });
    }

    /// A link that went down: `flow` drops its subscriptions.
    pub(crate) fn gone(&mut self, link: u32) {
        self.feeds.retain(|k, _| k.0 != link);
        self.fresh_dropped(link, None);
        self.flow.step(FlowIn::Down { link: remote(link) }, &mut self.ffx);
        self.ffx.clear();
        self.outs.remove(&link);
    }

    /// `Sent`: of the count, the bytes that fall on `flow`'s go to `flow`.
    /// A count past what the link was handed is passed over.
    pub(crate) fn sent(&mut self, link: u32, count: u64) {
        let Some(o) = self.outs.get_mut(&link) else { return };
        let end = o.taken.saturating_add(count).min(o.handed);
        let mut share = 0;
        while let Some(&(from, to)) = o.theirs.front() {
            if from >= end {
                break;
            }
            share += to.min(end) - from.max(o.taken);
            if to > end {
                break;
            }
            o.theirs.pop_front();
        }
        o.taken = end;
        if share > 0 {
            self.flow.step(FlowIn::Sent { link: remote(link), bytes: share }, &mut self.ffx);
            self.ffx.clear();
        }
    }

    /// At the step's end: `flow` is told of this step's closes, the held
    /// pictures are walked, and `flow` seals its round; every frame goes
    /// out, `flow`'s messages in frames of their own after Node's own,
    /// each sealed with their splices and its shared parts copied in; then
    /// `flow`'s closes. So no answer waits behind a reader's credit
    /// (`subscribe.33`; spec/SURFACE.md 5.19 pick 3).
    pub(crate) fn flush(&mut self, out: &mut NodeOut) {
        for k in 0..len64(&out.closed) {
            let link = out.closed[ix64(k)].0;
            self.gone(link);
        }
        self.walk_held();
        self.flow.seal(&mut self.ffx);
        let fx = core::mem::take(&mut self.ffx);
        // Each frame that holds `flow`'s bytes: its place in `out.frames`,
        // and where those bytes start in it and how many they are.
        let mut theirs: Vec<(u64, u64, u64)> = Vec::new();
        let mut closes = Vec::new();
        let mut splices = Vec::new();
        for e in &fx.list {
            match *e {
                Effect::Frame { link, pieces } if self.links.is_up(link.no) => {
                    let len = fx.frame_len(pieces);
                    if let Some(mut mine) = self.sending.remove(&link.no) {
                        link::seal(&mut mine, &[]);
                        out.frames.push((link.no, mine));
                    }
                    let mut f = Vec::with_capacity(ix(frame::HEAD) + ix64(len));
                    frame::begin(&mut f);
                    let from = len64(&f);
                    splices.clear();
                    fx.put_frame(pieces, &mut f, &mut splices);
                    link::seal(&mut f, &splices);
                    f.truncate(ix64(from));
                    fx.messages(pieces, &mut f);
                    theirs.push((len64(&out.frames), from, len));
                    out.frames.push((link.no, f));
                }
                Effect::Close { link } => closes.push(link.no),
                _ => {}
            }
        }
        self.ffx = fx;
        self.ffx.clear();
        for (link, mut f) in core::mem::take(&mut self.sending) {
            if self.links.is_up(link) {
                link::seal(&mut f, &[]);
                out.frames.push((link, f));
            }
        }
        let mut at = theirs.iter().peekable();
        for (k, (link, f)) in (0u64..).zip(&out.frames) {
            let o = self.outs.entry(*link).or_default();
            if let Some(&(_, from, len)) = at.next_if(|t| t.0 == k) {
                o.theirs.push_back((o.handed + from, o.handed + from + len));
            }
            o.handed += len64(f);
        }
        // `flow`'s `Close`, after the frame that holds each `END
        // backpressure`: the link closes `backpressure` (`subscribe.31`,
        // Node's half; no switch, server/DESIGN.md 4.3).
        for link in closes {
            if self.links.is_up(link) {
                self.links.close(link, BACKPRESSURE, out);
            }
            self.gone(link);
        }
    }
}

/// Appends a kind 1 item: the sub number, the group (18 bytes), then the
/// batch (SHAPES 10.3).
fn put_batch(out: &mut Vec<u8>, sub: u64, id: &[u8; 16], group: u16, batch: &[u8]) {
    item(out, item::BATCHES, |b| {
        put_varint(b, sub);
        put_group(b, id, group);
        b.extend_from_slice(batch);
    });
}

/// Appends a kind 11 item: the sub number, then the `END` body (SHAPES
/// 10.3, 7.6), its places with `expired`.
fn put_ended(out: &mut Vec<u8>, sub: u64, code: u8, earliest: Option<At<Places<'_>>>) {
    let mut msg = Vec::new();
    put_end(&mut msg, sub, code, None, earliest).expect("kernel: an END fits its message");
    item(out, item::ENDED, |b| {
        put_varint(b, sub);
        b.extend_from_slice(&msg[ix(MESSAGE_HEAD)..]);
    });
}
