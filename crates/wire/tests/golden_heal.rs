//! Slice 2's new shapes, the ones slice 1 never writes (spec/HEAL.md 6,
//! step GW's first half): their golden files, `golden/heal-*.txt` and
//! `golden/bad-heal-*.txt`.
//!
//! Each file is in `tests/golden.rs`'s form: the first line is `= ` and the
//! case's meaning as one line of JSON; each line after is hex bytes, then
//! `#` and the SHAPES field they hold. The files are made by hand from the
//! page's tables, their checksums worked out apart from this crate, never by
//! its writer, so a mistake the writer and the reader share still shows.
//!
//! A meaning starts with a `form`, then a `shape` naming the new shape. The
//! form is one the readers of slice 1's files already know to leave alone
//! (a Raft message, a journal row, a journal file), so a new file does not
//! trip them; the shape is what this test reads the bytes as. A good file
//! reads as its meaning and is written back as the same bytes; a `bad-` file
//! is refused by the name its meaning gives, and a refused read leaves the
//! reader where it was. Every such file has a case here, and every case a
//! file.

mod draw;
mod golden_common;

use std::fs;

use draw::Rng;
use golden_common::json::{hex, list, num, text};
use golden_common::{bytes_of, golden_dir, meaning_of};
use wire::file::Header;
use wire::groupseg;
use wire::ids::{self, StoreId};
use wire::journal::Row;
use wire::link::{self, put_ping};
use wire::link_heal::{self, HintKind, Link, Machine};
use wire::marks::{self, BadMarks};
use wire::raft;
use wire::raft_heal::{self, Leave, Message, Peers, Quiet, Snapshot, Verb};
use wire::rows::{put_any_row, Body, Change, Conf};
use wire::snapshot;
use wire::system::{self, Gate, GroupKind, GroupRead, GroupRecord};
use wire::tape::Group;
use wire::{Reader, Refused};

/// Every `heal-` and `bad-heal-` file, by name.
const CASES: &[&str] = &[
    "heal-ping-full",
    "heal-ping-drained",
    "heal-row-install-kept",
    "heal-row-install-whole",
    "heal-row-member-learner",
    "heal-row-member-remove",
    "heal-row-member-voter",
    "heal-row-joint",
    "heal-row-leave",
    "heal-row-repair",
    "bad-heal-row-entry-type-4",
    "bad-heal-row-install-kept-2",
    "bad-heal-row-install-length",
    "bad-heal-row-install-short",
    "bad-heal-row-kind-6",
    "bad-heal-row-member-crc",
    "bad-heal-row-member-kind-2",
    "bad-heal-row-member-kind-4",
    "bad-heal-row-member-length",
    "bad-heal-row-joint-count-1",
    "bad-heal-row-joint-crc",
    "bad-heal-row-joint-kind-3",
    "bad-heal-row-repair-crc",
    "bad-heal-row-repair-no-batch",
    "bad-heal-row-repair-short",
    "bad-heal-row-reserved",
    "heal-raft-leave-ask",
    "heal-raft-leave-yes",
    "heal-raft-quiet-at",
    "heal-raft-quiet-end",
    "heal-raft-quiet-end-most",
    "heal-raft-quiet-wake",
    "heal-raft-repair",
    "heal-raft-repaired",
    "heal-raft-snapshot-first",
    "heal-raft-snapshot-last",
    "heal-raft-snapshot-middle",
    "heal-raft-snapshot-third",
    "heal-raft-snapshot-whole",
    "heal-raft-transfer",
    "heal-raft-transfer-incarnation-300",
    "bad-heal-raft-leave-index-2-62",
    "bad-heal-raft-leave-kind-3",
    "bad-heal-raft-leave-yes-short",
    "bad-heal-raft-quiet-at-2-62",
    "bad-heal-raft-quiet-flag-0",
    "bad-heal-raft-quiet-kind-0",
    "bad-heal-raft-quiet-kind-4",
    "bad-heal-raft-quiet-wake-trailing",
    "bad-heal-raft-repair-short",
    "bad-heal-raft-repair-term-2-62",
    "bad-heal-raft-repaired-batch-past",
    "bad-heal-raft-repaired-batch-short",
    "bad-heal-raft-repaired-trailing",
    "bad-heal-raft-snapshot-chunk-past-64k",
    "bad-heal-raft-snapshot-chunk-short",
    "bad-heal-raft-snapshot-flag-3",
    "bad-heal-raft-snapshot-index-2-62",
    "bad-heal-raft-snapshot-peer-in-both",
    "bad-heal-raft-snapshot-third-and-first",
    "bad-heal-raft-snapshot-third-chunk",
    "bad-heal-raft-snapshot-voters-order",
    "bad-heal-raft-snapshot-voters-twice",
    "bad-heal-raft-transfer-flag-0",
    "bad-heal-raft-transfer-incarnation-long",
    "bad-heal-raft-transfer-term-2-62",
    "bad-heal-raft-transfer-trailing",
    "bad-heal-raft-verb-appended",
    "heal-link-announce-machine",
    "heal-link-announce-machine-bare",
    "heal-link-announce-resource",
    "heal-link-announce-resource-unicode",
    "heal-link-hint-gone",
    "heal-link-hint-lead",
    "heal-link-hint-place",
    "heal-link-listing-addresses",
    "heal-link-listing-machines",
    "heal-link-listing-none",
    "heal-link-lookup-machines",
    "heal-link-lookup-resource",
    "heal-link-withdraw-machine",
    "heal-link-withdraw-resource",
    "bad-heal-link-announce-flag-0",
    "bad-heal-link-announce-hashes-short",
    "bad-heal-link-announce-kind-3",
    "bad-heal-link-announce-name-not-utf8",
    "bad-heal-link-announce-trailing",
    "bad-heal-link-hint-flag-0",
    "bad-heal-link-hint-gone-two",
    "bad-heal-link-hint-group-twice",
    "bad-heal-link-hint-groups-order",
    "bad-heal-link-hint-kind-4",
    "bad-heal-link-hint-lead-none",
    "bad-heal-link-hint-no-group",
    "bad-heal-link-hint-place-none",
    "bad-heal-link-hint-place-twice",
    "bad-heal-link-listing-count-past",
    "bad-heal-link-listing-kind-0",
    "bad-heal-link-lookup-kind-3",
    "bad-heal-link-lookup-number-long",
    "bad-heal-link-verb-hello",
    "bad-heal-link-withdraw-empty",
    "bad-heal-link-withdraw-kind-0",
    "bad-heal-link-withdraw-machine-trailing",
    "heal-sys-drop-closed",
    "heal-sys-drop-gone",
    "heal-sys-drop-told",
    "heal-sys-fold",
    "heal-sys-group-first-placement",
    "heal-sys-group-founding",
    "heal-sys-group-lead-hint",
    "heal-sys-group-tail",
    "heal-sys-group-update",
    "heal-sys-group-saved",
    "heal-sys-members",
    "heal-sys-members-none",
    "heal-sys-placement",
    "heal-sys-recover",
    "heal-sys-settings-open",
    "heal-sys-settings-read-only",
    "heal-sys-settings-taken",
    "heal-sys-skipped-130",
    "heal-sys-skipped-255",
    "heal-sys-slot-table-home",
    "heal-sys-slot-table-one-group",
    "heal-sys-slot-table-three",
    "heal-sys-slot-table-two",
    "heal-sys-version",
    "heal-sys-version-taken",
    "bad-heal-sys-body-past",
    "bad-heal-sys-change-type-3",
    "bad-heal-sys-code-0",
    "bad-heal-sys-code-127",
    "bad-heal-sys-code-8",
    "bad-heal-sys-drop-closed-group",
    "bad-heal-sys-drop-kind-4",
    "bad-heal-sys-drop-told-home",
    "bad-heal-sys-group-first-placement-at",
    "bad-heal-sys-group-first-placement-empty",
    "bad-heal-sys-group-first-placement-voter",
    "bad-heal-sys-group-founding-at",
    "bad-heal-sys-group-founding-no-placement",
    "bad-heal-sys-group-founding-no-voter",
    "bad-heal-sys-group-kind-0",
    "bad-heal-sys-group-saved-no-voter",
    "bad-heal-sys-group-saved-no-placement",
    "bad-heal-sys-group-kind-7",
    "bad-heal-sys-group-lead-hint-none",
    "bad-heal-sys-group-lead-hint-placement",
    "bad-heal-sys-group-lead-hint-voter",
    "bad-heal-sys-group-placement-twice",
    "bad-heal-sys-group-update-at-0",
    "bad-heal-sys-group-update-no-leader",
    "bad-heal-sys-group-update-no-placement",
    "bad-heal-sys-group-update-no-voter",
    "bad-heal-sys-group-update-preferred",
    "bad-heal-sys-group-voter-learner",
    "bad-heal-sys-group-voters-order",
    "bad-heal-sys-kind-at",
    "bad-heal-sys-kind-data",
    "bad-heal-sys-kind-insert",
    "bad-heal-sys-length-past",
    "bad-heal-sys-members-order",
    "bad-heal-sys-members-state-2",
    "bad-heal-sys-members-twice",
    "bad-heal-sys-placement-empty",
    "bad-heal-sys-placement-twice",
    "bad-heal-sys-recover-order",
    "bad-heal-sys-seq",
    "bad-heal-sys-settings-gate-2",
    "bad-heal-sys-settings-options-tag-0",
    "bad-heal-sys-slot-table-empty-run",
    "bad-heal-sys-slot-table-gap",
    "bad-heal-sys-slot-table-lone-home",
    "bad-heal-sys-slot-table-past",
    "bad-heal-sys-slot-table-short",
    "bad-heal-sys-slot-table-touching",
    "bad-heal-sys-slot-table-version",
    "bad-heal-sys-trailing",
    "heal-ask-system",
    "heal-ask-system-drop",
    "heal-ask-system-drop-name",
    "heal-ask-system-founding",
    "heal-ask-system-told",
    "bad-heal-ask-system-before",
    "bad-heal-ask-system-call-id",
    "bad-heal-ask-system-check",
    "bad-heal-ask-system-code-1",
    "bad-heal-ask-system-copy",
    "bad-heal-ask-system-count-0",
    "bad-heal-ask-system-drop-name-id",
    "bad-heal-ask-system-field-path",
    "bad-heal-ask-system-floor",
    "bad-heal-ask-system-gone",
    "bad-heal-ask-system-group",
    "bad-heal-ask-system-item-data",
    "bad-heal-ask-system-kind-5",
    "bad-heal-ask-system-number",
    "bad-heal-ask-system-path",
    "bad-heal-ask-system-stage-1",
    "bad-heal-ask-system-stage-3",
    "bad-heal-ask-system-stream",
    "bad-heal-ask-system-trailing",
    "heal-snapshot",
    "heal-snapshot-empty",
    "heal-snapshot-absent",
    "bad-heal-snapshot-absent-twice",
    "heal-snapshot-sessions",
    "bad-heal-snapshot-lapsed-order",
    "bad-heal-snapshot-lapsed-twice",
    "bad-heal-snapshot-leases-order",
    "bad-heal-snapshot-leases-twice",
    "bad-heal-snapshot-answer-code",
    "bad-heal-snapshot-answer-flag-3",
    "bad-heal-snapshot-answer-flags-both",
    "bad-heal-snapshot-answers-order",
    "bad-heal-snapshot-block-crc",
    "bad-heal-snapshot-cursor-empty",
    "bad-heal-snapshot-cut-short",
    "bad-heal-snapshot-digest",
    "bad-heal-snapshot-fences-order",
    "bad-heal-snapshot-caller-key",
    "heal-snapshot-held",
    "bad-heal-snapshot-held-flags",
    "bad-heal-snapshot-held-length-0",
    "bad-heal-snapshot-held-no-row",
    "bad-heal-snapshot-held-twice",
    "bad-heal-snapshot-system-order",
    "bad-heal-snapshot-system-trailing",
    "bad-heal-snapshot-file-kind",
    "bad-heal-snapshot-format-2",
    "bad-heal-snapshot-head-crc",
    "bad-heal-snapshot-own-crc",
    "bad-heal-snapshot-row-empty-key",
    "bad-heal-snapshot-row-trailing",
    "bad-heal-snapshot-row-twice",
    "bad-heal-snapshot-rows-order",
    "bad-heal-snapshot-sessions-order",
    "bad-heal-snapshot-stream-slot",
    "bad-heal-snapshot-streams-order",
    "bad-heal-snapshot-trailing",
    "bad-heal-snapshot-voter-learner",
    "bad-heal-snapshot-writer-time-none",
    "bad-heal-snapshot-writer-time-two",
    "heal-groupseg",
    "heal-groupseg-cut",
    "heal-groupseg-cut-start",
    "heal-groupseg-install",
    "heal-groupseg-install-kept",
    "heal-groupseg-install-kept-next",
    "heal-groupseg-no-entry",
    "heal-groupseg-overwrite",
    "heal-groupseg-repair",
    "bad-heal-groupseg-below",
    "bad-heal-groupseg-chain",
    "bad-heal-groupseg-count",
    "bad-heal-groupseg-crc",
    "bad-heal-groupseg-cut-below",
    "bad-heal-groupseg-cut-past",
    "bad-heal-groupseg-file-kind",
    "bad-heal-groupseg-first-entry",
    "bad-heal-groupseg-group",
    "bad-heal-groupseg-hole",
    "bad-heal-groupseg-index",
    "bad-heal-groupseg-install-first",
    "bad-heal-groupseg-install-kept-first",
    "bad-heal-groupseg-install-late",
    "bad-heal-groupseg-no-row",
    "bad-heal-groupseg-overwrite",
    "bad-heal-groupseg-places",
    "bad-heal-groupseg-row-crc",
    "bad-heal-groupseg-rows-end",
    "heal-store-id",
    "heal-store-id-bom",
    "bad-heal-store-id-crc",
    "bad-heal-store-id-file-kind",
    "bad-heal-store-id-not-utf8",
    "bad-heal-store-id-short",
    "bad-heal-store-id-trailing",
    "heal-bad-marks",
    "heal-bad-marks-three",
    "bad-heal-bad-marks-count-past",
    "bad-heal-bad-marks-crc",
    "bad-heal-bad-marks-falling",
    "bad-heal-bad-marks-file-kind",
    "bad-heal-bad-marks-long-count",
    "bad-heal-bad-marks-none",
    "bad-heal-bad-marks-same-index",
    "bad-heal-bad-marks-trailing",
    "heal-unsure",
    "heal-unsure-both-not-sound",
    "heal-unsure-header-not-sound",
    "heal-unsure-not-sound",
    "bad-heal-unsure-file-kind",
    "bad-heal-unsure-short",
    "bad-heal-unsure-trailing",
    "bad-heal-unsure-version",
];

fn group(g: &Group) -> String {
    format!("{{\"resource\":{},\"group\":{}}}", hex(&g.resource), num(g.group))
}

fn change(c: Change) -> &'static str {
    match c {
        Change::Voter => "voter",
        Change::Remove => "remove",
        Change::Learner => "learner",
    }
}

fn body(b: &Body<'_>) -> String {
    match b {
        Body::Entry(e) => format!(
            "[\"entry\",{{\"index\":{},\"term\":{},\"batch\":{}}}]",
            num(e.index),
            num(e.term),
            e.batch.map_or("null".into(), hex)
        ),
        Body::Member { index, term, change: Conf::Simple(c) } => format!(
            "[\"member\",{{\"index\":{},\"term\":{},\"change\":\"{}\",\"peer\":{}}}]",
            num(index),
            num(term),
            change(c.change),
            num(c.peer)
        ),
        Body::Member { index, term, change: Conf::Enter([p, q]) } => format!(
            "[\"joint\",{{\"index\":{},\"term\":{},\"voters\":[{},{}]}}]",
            num(index),
            num(term),
            num(p),
            num(q)
        ),
        Body::Member { index, term, change: Conf::Leave } => {
            format!("[\"leave\",{{\"index\":{},\"term\":{}}}]", num(index), num(term))
        }
        Body::HardState { term, vote, commit } => {
            format!("[\"hard-state\",{{\"term\":{},\"vote\":{},\"commit\":{}}}]", num(term), num(vote), num(commit))
        }
        Body::Cut { offset, index } => format!("[\"cut\",{{\"offset\":{},\"index\":{}}}]", num(offset), num(index)),
        Body::Repair { index, term, batch } => {
            format!("[\"repair\",{{\"index\":{},\"term\":{},\"batch\":{}}}]", num(index), num(term), hex(batch))
        }
        Body::Install { index, term, kept } => {
            format!("[\"install\",{{\"index\":{},\"term\":{},\"kept\":{kept}}}]", num(index), num(term))
        }
    }
}

fn row(r: &Row<'_>) -> (String, Vec<u8>) {
    let b = r.any_body().expect("a row read has a body");
    let mut out = Vec::new();
    put_any_row(&mut out, r.chain, &r.group, &b);
    let line = format!(
        "{{\"form\":\"journal-row\",\"shape\":\"row\",\"row\":{{\"kind\":{},\"chain\":{},\"group\":{},\"body\":{}}}}}",
        num(r.kind),
        num(r.chain),
        group(&r.group),
        body(&b)
    );
    (line, out)
}

/// One message's verb, flags and body (SHAPES 7.2), the flags not checked
/// against the verb, since the frame's walk does not read slice 2's verbs
/// yet; the reader moves past it only when it reads.
fn message<'a>(r: &mut Reader<'a>) -> Result<(u8, u8, &'a [u8]), Refused> {
    let mut w = *r;
    let verb = w.u8()?;
    let flags = w.u8()?;
    let len = w.u32()?;
    let body = w.take(u64::from(len))?;
    *r = w;
    Ok((verb, flags, body))
}

fn peers(p: Peers<'_>) -> String {
    list(p.iter().map(num))
}

fn peer_list(p: Peers<'_>) -> Vec<u64> {
    p.iter().collect()
}

/// One of slice 2's Raft messages: its meaning line and its bytes again.
fn heal_raft(verb: u8, flags: u8, body: &[u8]) -> Result<(String, Vec<u8>), Refused> {
    let m = raft_heal::read(verb, flags, body, raft::MOST)?;
    let h = m.head;
    let (name, own) = match m.verb {
        Verb::Snapshot(Snapshot::Third) => ("snapshot", ",\"snapshot\":[\"third\"]".to_string()),
        Verb::Snapshot(Snapshot::Chunk { first, last, place, bytes }) => {
            let first = first.map_or("null".into(), |f| {
                format!(
                    "{{\"index\":{},\"term\":{},\"voters\":{},\"learners\":{},\"size\":{}}}",
                    num(f.index),
                    num(f.term),
                    peers(f.voters),
                    peers(f.learners),
                    num(f.size)
                )
            });
            let own = format!(
                ",\"snapshot\":[\"chunk\",{{\"first\":{first},\"last\":{last},\"place\":{},\"bytes\":{}}}]",
                num(place),
                hex(bytes)
            );
            ("snapshot", own)
        }
        Verb::Quiet(Quiet::At(i)) => ("quiet", format!(",\"quiet\":[\"at\",{{\"index\":{}}}]", num(i))),
        Verb::Quiet(Quiet::Wake) => ("quiet", ",\"quiet\":[\"wake\"]".into()),
        Verb::Quiet(Quiet::End { index, term }) => {
            ("quiet", format!(",\"quiet\":[\"end\",{{\"index\":{},\"term\":{}}}]", num(index), num(term)))
        }
        Verb::Repair { index, term } => {
            ("repair", format!(",\"repair\":{{\"index\":{},\"term\":{}}}", num(index), num(term)))
        }
        Verb::Repaired { index, term, batch } => {
            let own =
                format!(",\"repaired\":{{\"index\":{},\"term\":{},\"batch\":{}}}", num(index), num(term), hex(batch));
            ("repaired", own)
        }
        Verb::Transfer => ("transfer", String::new()),
        Verb::Leave(Leave::Ask) => ("leave", ",\"leave\":[\"ask\"]".into()),
        Verb::Leave(Leave::Yes(i)) => ("leave", format!(",\"leave\":[\"yes\",{{\"index\":{}}}]", num(i))),
    };
    let line = format!(
        "{{\"form\":\"raft\",\"shape\":\"raft\",\"verb\":\"{name}\",\"resource\":{},\"group\":{},\"incarnation\":{},\"from\":{},\"to\":{},\"term\":{}{own}}}",
        hex(&h.group.resource),
        num(h.group.group),
        num(h.incarnation),
        num(h.from),
        num(h.to),
        num(h.term)
    );
    let mut out = Vec::new();
    match m.verb {
        // A first chunk is written from lists, as a writer has them.
        Verb::Snapshot(Snapshot::Chunk { first: Some(f), last, bytes, place: 0 }) => {
            let (voters, learners) = (peer_list(f.voters), peer_list(f.learners));
            let c = raft_heal::FirstChunk {
                index: f.index,
                term: f.term,
                voters: &voters,
                learners: &learners,
                size: f.size,
                last,
                bytes,
            };
            raft_heal::put_first_chunk(&mut out, &h, &c)?;
        }
        _ => raft_heal::put(&mut out, &Message { head: h, verb: m.verb })?,
    }
    Ok((line, out))
}

fn machine(m: &Machine<'_>) -> String {
    format!(
        "{{\"peer\":{},\"address\":{},\"copies\":{},\"room\":{},\"hashes\":{}}}",
        num(m.peer),
        text(m.address),
        num(m.copies),
        num(m.room),
        list(m.hashes().map(hex))
    )
}

/// A `PING` with slice 2's flag bits, bit 2 disk full and bit 3 drained
/// (SHAPES 7.3 `PING` field 2): only a member pings, and only a member, so
/// no client reads these.
fn ping(verb: u8, flags: u8, body: &[u8]) -> Result<(String, Vec<u8>), Refused> {
    if verb != wire::frame::PING {
        return Err(Refused::BadVerb);
    }
    // The frame's walk refuses a bit the verb does not name (`links.3`).
    if flags & !wire::frame::flags_named(verb)? != 0 {
        return Err(Refused::BadFlags);
    }
    let p = link::ping(flags, body)?;
    let mut out = Vec::new();
    put_ping(&mut out, p)?;
    let line = format!(
        "{{\"form\":\"raft\",\"shape\":\"ping\",\"clock\":{},\"draining\":{},\"retiring\":{},\"full\":{},\"drained\":{}}}",
        num(p.clock),
        p.draining,
        p.retiring,
        p.full,
        p.drained
    );
    Ok((line, out))
}

/// One of slice 2's link messages: its meaning line and its bytes again,
/// a list written from its items.
fn link(verb: u8, flags: u8, body: &[u8]) -> Result<(String, Vec<u8>), Refused> {
    let m = link_heal::read(verb, flags, body)?;
    let mut out = Vec::new();
    let (name, own) = match m {
        Link::AnnounceResource { name, id, address } => (
            "announce",
            format!(
                ",\"announce\":[\"resource\",{{\"name\":{},\"id\":{},\"address\":{}}}]",
                text(name),
                hex(&id),
                text(address)
            ),
        ),
        Link::AnnounceMachine(x) => ("announce", format!(",\"announce\":[\"machine\",{}]", machine(&x))),
        Link::WithdrawResource(name) => {
            ("withdraw", format!(",\"withdraw\":[\"resource\",{{\"name\":{}}}]", text(name)))
        }
        Link::WithdrawMachine => ("withdraw", ",\"withdraw\":[\"machine\"]".into()),
        Link::LookupResource { number, name } => {
            ("lookup", format!(",\"number\":{},\"lookup\":[\"resource\",{{\"name\":{}}}]", num(number), text(name)))
        }
        Link::LookupMachines { number } => ("lookup", format!(",\"number\":{},\"lookup\":[\"machines\"]", num(number))),
        Link::ListingAddresses { number, addresses } => {
            let a: Vec<&str> = addresses.texts().collect();
            link_heal::put_listing_addresses(&mut out, number, &a)?;
            let own =
                format!(",\"number\":{},\"listing\":[\"addresses\",{}]", num(number), list(a.iter().map(|x| text(x))));
            ("listing", own)
        }
        Link::ListingMachines { number, machines } => {
            let ms: Vec<Machine<'_>> = machines.machines().collect();
            link_heal::put_listing_machines(&mut out, number, &ms)?;
            let own =
                format!(",\"number\":{},\"listing\":[\"machines\",{}]", num(number), list(ms.iter().map(machine)));
            ("listing", own)
        }
        Link::Hint(h) => {
            let (groups, machines): (Vec<u16>, Vec<u64>) = (h.groups.groups().collect(), h.machines.peers().collect());
            link_heal::put_hint(&mut out, h.kind, &h.resource, &groups, &machines)?;
            let kind = match h.kind {
                HintKind::Gone => "gone",
                HintKind::Lead => "lead",
                HintKind::Place => "place",
            };
            let own = format!(
                ",\"kind\":\"{kind}\",\"resource\":{},\"groups\":{},\"machines\":{}",
                hex(&h.resource),
                list(groups.iter().map(num)),
                list(machines.iter().map(num))
            );
            ("hint", own)
        }
    };
    if out.is_empty() {
        link_heal::put(&mut out, &m)?;
    }
    Ok((format!("{{\"form\":\"raft\",\"shape\":\"link\",\"verb\":\"{name}\"{own}}}"), out))
}

fn group_kind(k: GroupKind) -> &'static str {
    match k {
        GroupKind::Founding => "founding",
        GroupKind::FirstPlacement => "first-placement",
        GroupKind::Update => "update",
        GroupKind::LeadHint => "lead-hint",
        GroupKind::Saved { placed: false } => "saved",
        GroupKind::Saved { placed: true } => "saved-placed",
    }
}

/// A group record's meaning, and its lists to write it again.
fn group_json(g: &GroupRead<'_>) -> (String, [Vec<u64>; 3]) {
    let lists = [g.voters.iter().collect(), g.learners.iter().collect(), g.placement.iter().collect::<Vec<u64>>()];
    let ids = |l: &Vec<u64>| list(l.iter().map(num));
    let line = format!(
        "{{\"group\":{},\"incarnation\":{},\"voters\":{},\"learners\":{},\"leader\":{},\"placement\":{},\"preferred\":{},\"kind\":\"{}\",\"at\":{}}}",
        num(g.group),
        num(g.incarnation),
        ids(&lists[0]),
        ids(&lists[1]),
        num(g.leader),
        ids(&lists[2]),
        num(g.preferred),
        group_kind(g.kind),
        num(g.at)
    );
    (line, lists)
}

fn group_record<'a>(g: &GroupRead<'_>, lists: &'a [Vec<u64>; 3]) -> GroupRecord<'a> {
    GroupRecord {
        group: g.group,
        incarnation: g.incarnation,
        voters: &lists[0],
        learners: &lists[1],
        leader: g.leader,
        placement: &lists[2],
        preferred: g.preferred,
        kind: g.kind,
        at: g.at,
    }
}

/// A system record: its meaning line and its bytes again, its body written
/// from its items.
fn system_line(x: &system::System<'_>) -> (String, Vec<u8>) {
    let mut body = Vec::new();
    let (code, own) = match x.body {
        system::Body::SlotTable(runs) => {
            let rs: Vec<_> = runs.iter().collect();
            system::put_slot_table(&mut body, &rs);
            let runs =
                list(rs.iter().map(|r| {
                    format!("{{\"first\":{},\"len\":{},\"group\":{}}}", num(r.first), num(r.len), num(r.group))
                }));
            (system::code::SLOT_TABLE, format!("{{\"runs\":{runs}}}"))
        }
        system::Body::Group(g) => {
            let (line, lists) = group_json(&g);
            system::put_group(&mut body, &group_record(&g, &lists));
            (system::code::GROUP, line)
        }
        system::Body::Version(v) => {
            system::put_version(&mut body, v);
            (system::code::VERSION, format!("{{\"version\":{}}}", num(v)))
        }
        system::Body::Fold { schedule, fold } => {
            system::put_fold(&mut body, schedule, fold);
            (system::code::FOLD, format!("{{\"schedule\":{},\"fold\":{}}}", num(schedule), num(fold)))
        }
        system::Body::Members(ms) => {
            let ms: Vec<_> = ms.iter().collect();
            system::put_members(&mut body, &ms);
            let members = list(ms.iter().map(|m| {
                format!(
                    "{{\"peer\":{},\"name\":{},\"disk\":{},\"address\":{},\"gone\":{}}}",
                    num(m.peer),
                    hex(&m.name),
                    hex(&m.disk),
                    text(m.address),
                    m.gone
                )
            }));
            (system::code::MEMBERS, format!("{{\"members\":{members}}}"))
        }
        system::Body::VersionTaken(v) => {
            system::put_version_taken(&mut body, v);
            (system::code::VERSION_TAKEN, format!("{{\"version\":{}}}", num(v)))
        }
        system::Body::Drop(step) => {
            system::put_drop(&mut body, step);
            (system::code::DROP, drop_json(step))
        }
        system::Body::Settings(st) => {
            system::put_settings(&mut body, &st);
            let gate = match st.gate {
                Gate::Open => "[\"open\"]".to_string(),
                Gate::ReadOnly(why) => format!("[\"read-only\",{}]", text(why)),
            };
            let own = format!(
                "{{\"version\":{},\"options\":{},\"hashes\":{},\"gate\":{gate}}}",
                num(st.version),
                hex(st.options),
                list(st.hashes.chunks(16).map(hex))
            );
            (system::code::SETTINGS, own)
        }
        system::Body::SettingsTaken(v) => {
            system::put_settings_taken(&mut body, v);
            (system::code::SETTINGS_TAKEN, format!("{{\"version\":{}}}", num(v)))
        }
        system::Body::Recover(rc) => {
            let kept: Vec<u64> = rc.kept.iter().collect();
            system::put_recover(&mut body, rc.group, rc.incarnation, &kept);
            let own = format!(
                "{{\"group\":{},\"incarnation\":{},\"kept\":{}}}",
                num(rc.group),
                num(rc.incarnation),
                list(kept.iter().map(num))
            );
            (system::code::RECOVER, own)
        }
        system::Body::Placement(p) => {
            let ps: Vec<u64> = p.iter().collect();
            system::put_placement(&mut body, &ps);
            (system::code::PLACEMENT, format!("{{\"placement\":{}}}", list(ps.iter().map(num))))
        }
        system::Body::Skipped { code, bytes } => {
            body.push(code);
            body.extend_from_slice(bytes);
            (code, format!("{{\"bytes\":{}}}", hex(bytes)))
        }
    };
    let mut out = Vec::new();
    system::put_record(&mut out, &body, x.tail);
    let line = format!(
        "{{\"form\":\"journal-row\",\"shape\":\"system\",\"code\":{},\"body\":{own},\"tail\":{}}}",
        num(code),
        hex(x.tail)
    );
    (line, out)
}

/// A step of a drop, as a meaning line has it.
fn drop_json(step: system::DropStep) -> String {
    let (kind, group) = match step {
        system::DropStep::Closed => ("closed", 0),
        system::DropStep::Told(group) => ("told", group),
        system::DropStep::Gone => ("gone", 0),
    };
    format!("{{\"kind\":{},\"group\":{}}}", text(kind), num(group))
}

/// An `ASK` of kind 6: its meaning line and its bytes again.
fn ask_system(verb: u8, flags: u8, body: &[u8]) -> Result<(String, Vec<u8>), Refused> {
    if verb != wire::frame::ASK {
        return Err(Refused::BadVerb);
    }
    let a = system::system_ask(flags, body)?;
    let mut out = Vec::new();
    let record = match a.body {
        system::Body::Group(g) => {
            let (line, lists) = group_json(&g);
            system::put_system_ask(&mut out, a.ask, &a.resource, a.time_left, &group_record(&g, &lists))?;
            format!("\"group\":{line}")
        }
        system::Body::Drop(step) => {
            let mut body = Vec::new();
            system::put_drop(&mut body, step);
            match &a.check {
                Some(c) => system::put_drop_by_name(&mut out, a.ask, c, a.time_left)?,
                None => system::put_system_ask_of(&mut out, a.ask, &a.resource, a.time_left, &body)?,
            }
            format!("\"drop\":{}", drop_json(step))
        }
        _ => return Err(Refused::BadCode),
    };
    let check = a.check.map_or(String::new(), |c| {
        let name = format!("{{\"name\":{},\"version\":{},", text(c.name), num(u64::from(c.version)));
        format!("\"check\":{name}\"incarnation\":{}}},", num(c.incarnation))
    });
    let line = format!(
        "{{\"form\":\"raft\",\"shape\":\"ask-system\",\"ask\":{},\"resource\":{},{check}\"time_left\":{},{record}}}",
        num(a.ask),
        hex(&a.resource),
        num(a.time_left)
    );
    Ok((line, out))
}

fn version(v: wire::Version) -> String {
    golden_common::json::version(v)
}

/// A snapshot file: its meaning line and its bytes again.
fn snapshot_line(x: &snapshot::Read<'_>) -> (String, Vec<u8>) {
    let (h, t) = (&x.head, &x.tables);
    let (voters, learners): (Vec<u64>, Vec<u64>) = (h.voters.iter().collect(), h.learners.iter().collect());
    let cursor: Vec<_> = h.cursor.collect();
    let (sessions, lapsed, leases) = (t.sessions(), t.lapsed(), t.leases());
    let mut streams = Vec::new();
    t.streams(|s| streams.push((s.slot, s.stream, s.high, s.floor, s.answers.to_vec())));
    let rows: Vec<_> = snapshot::Rows::new(x.rows).collect();
    let (mut fences, mut held, mut system) = (Vec::new(), Vec::new(), Vec::new());
    t.fences(|f| fences.push(f));
    t.extras(|place, x| held.push((place, x)));
    t.system(|index, record| system.push((index, record)));
    let of = |place: u64| held.iter().find(|h| h.0 == place).map_or(snapshot::Extra::default(), |h| h.1);
    let mut out = Vec::new();
    snapshot::put_snapshot(
        &mut out,
        &snapshot::Head {
            header: h.header,
            own: h.own,
            group: h.group,
            index: h.index,
            term: h.term,
            offset: h.offset,
            voters: &voters,
            learners: &learners,
            config_at: h.config_at,
            cursor: &cursor,
        },
        (0..).zip(&rows).map(|(k, r)| (*r, of(k))),
        streams.iter().map(|&(slot, stream, high, floor, ref answers)| snapshot::Stream {
            slot,
            stream,
            high,
            floor,
            answers,
        }),
        &snapshot::Tables {
            fences: &fences,
            writer_time: t.writer_time,
            sessions: &sessions,
            lapsed: &lapsed,
            leases: &leases,
            system: &system,
        },
    );
    let ids = |l: &[u64]| list(l.iter().map(num));
    let answer = |a: &snapshot::Answer| {
        let position = a.position.map_or("null".into(), |(bit, v)| {
            let what = if bit == snapshot::HAS_VERSION { "version" } else { "current" };
            format!("[\"{what}\",{}]", version(v))
        });
        format!(
            "{{\"number\":{},\"index\":{},\"code\":{},\"skipped\":{},\"position\":{position}}}",
            num(a.number),
            num(a.index),
            num(a.code),
            a.skipped
        )
    };
    let line = format!(
        "{{\"form\":\"journal\",\"shape\":\"snapshot\",\"header\":{{\"epoch\":{},\"member\":{}}},\"own\":[{},{},{}],\"group\":{},\"index\":{},\"term\":{},\"offset\":{},\"voters\":{},\"learners\":{},\"config_at\":{},\"cursor\":{},\"digest\":\"{:016x}\",\"rows\":{},\"streams\":{},\"writer_time\":{},\"sessions\":{},\"lapsed\":{},\"leases\":{},\"fences\":{},\"extras\":{},\"system\":{}}}",
        num(h.header.epoch),
        hex(&h.header.member),
        num(h.own.mark),
        num(h.own.term),
        num(h.own.vote),
        group(&h.group),
        num(h.index),
        num(h.term),
        num(h.offset),
        ids(&voters),
        ids(&learners),
        num(h.config_at),
        list(cursor.iter().map(|(s, v)| format!("{{\"slot\":{},\"version\":{}}}", num(s), version(*v)))),
        h.digest,
        list(rows.iter().map(|r| format!(
            "{{\"key\":{},\"version\":{},\"bytes\":{}}}",
            hex(r.key),
            version(r.version),
            hex(r.bytes)
        ))),
        list(streams.iter().map(|(slot, stream, high, floor, answers)| format!(
            "{{\"slot\":{},\"stream\":{},\"high\":{},\"floor\":{},\"answers\":{}}}",
            num(slot),
            num(stream),
            num(high),
            num(floor),
            list(answers.iter().map(answer))
        ))),
        num(t.writer_time),
        ids(&sessions),
        ids(&lapsed),
        list(leases.iter().map(|&(id, time)| format!("{{\"session\":{},\"time\":{}}}", num(id), num(time)))),
        list(fences.iter().map(|f| format!(
            "{{\"slot\":{},\"name\":\"{}\",\"token\":{}}}",
            num(f.slot),
            f.name,
            version(f.token)
        ))),
        list(held.iter().map(|(place, x)| format!(
            "{{\"row\":{},\"end\":{},\"length\":{},\"tie\":{}}}",
            num(place),
            num(x.ending.end),
            num(x.ending.length),
            x.tie.map_or("null".into(), num)
        ))),
        list(system.iter().map(|(at, r)| format!("{{\"index\":{},\"record\":{}}}", num(at), hex(r)))),
    );
    (line, out)
}

/// A group segment: its meaning line and its bytes again, each row's bytes
/// copied as they are and the index made by the writer's own replay.
fn groupseg_line(x: &groupseg::Segment<'_>) -> (String, Vec<u8>) {
    let head = 36 + 18;
    let mut r = Reader::new(x.rows);
    let mut rows = Vec::new();
    let mut lines = Vec::new();
    while !r.is_done() {
        let at = r;
        let place = head + x.rows.len() - r.rest().len();
        r.any_journal_row().unwrap();
        rows.push(r.since(at));
        lines.push(format!("{{\"place\":{},\"row\":{}}}", num(place), hex(r.since(at))));
    }
    let mut out = Vec::new();
    groupseg::put_segment(&mut out, &x.header, &x.group, x.first, rows).unwrap();
    let line = format!(
        "{{\"form\":\"journal\",\"shape\":\"groupseg\",\"header\":{{\"epoch\":{},\"member\":{}}},\"group\":{},\"first\":{},\"rows\":{},\"index\":{}}}",
        num(x.header.epoch),
        hex(&x.header.member),
        group(&x.group),
        num(x.first),
        list(lines),
        list(x.places().map(num))
    );
    (line, out)
}

fn header_json(h: &Header) -> String {
    format!("{{\"epoch\":{},\"member\":{}}}", num(h.epoch), hex(&h.member))
}

/// The store's id object: its meaning line and its bytes again.
fn store_id_line(x: &StoreId<'_>) -> (String, Vec<u8>) {
    let mut out = Vec::new();
    ids::put_store_id(&mut out, x);
    let line = format!(
        "{{\"form\":\"journal\",\"shape\":\"store-id\",\"header\":{},\"project\":{},\"name\":{},\"id\":{}}}",
        header_json(&x.header),
        text(x.project),
        text(x.name),
        hex(&x.id)
    );
    (line, out)
}

/// The bad marks: their meaning line and their bytes again.
fn bad_marks_line(x: &BadMarks) -> (String, Vec<u8>) {
    let mut out = Vec::new();
    marks::put_bad_marks(&mut out, x).unwrap();
    let line = format!(
        "{{\"form\":\"journal\",\"shape\":\"bad-marks\",\"header\":{},\"group\":{},\"marks\":{}}}",
        header_json(&x.header),
        group(&x.group),
        list(x.marks.iter().map(|m| format!("{{\"index\":{},\"term\":{}}}", num(m.index), num(m.term))))
    );
    (line, out)
}

/// The unsure mark: its meaning line and its bytes again. A mark whose
/// checksum fails, the header's or the group's, is still the mark: its line
/// names each checksum that fails as it is held, and each is written back
/// as it was.
fn unsure_line(x: &marks::Unsure, bytes: &[u8]) -> (String, Vec<u8>) {
    let mut out = Vec::new();
    marks::put_unsure(&mut out, &x.header, &x.group);
    let mut line = format!(
        "{{\"form\":\"journal\",\"shape\":\"unsure\",\"header\":{},\"group\":{},\"sound\":{}",
        header_json(&x.header),
        group(&x.group),
        x.sound
    );
    if !x.sound {
        let (head, held) = (&bytes[32..36], &bytes[bytes.len() - 4..]);
        let head_fails = out[32..36] != *head;
        let group_fails = wire::crc::crc32(&bytes[36..bytes.len() - 4]).to_le_bytes() != *held;
        out[32..36].copy_from_slice(head);
        let end = out.len() - 4;
        out[end..].copy_from_slice(held);
        if group_fails {
            line.push_str(&format!(",\"checksum\":{}", hex(held)));
        }
        if head_fails {
            line.push_str(&format!(",\"header_checksum\":{}", hex(head)));
        }
    }
    line.push('}');
    (line, out)
}

/// A file's bytes read as `shape`: its meaning line and its bytes written
/// again from what the read gave, or the refusal's name. A refused read
/// must leave the reader where it was.
fn read(shape: &str, bytes: &[u8]) -> Result<Result<(String, Vec<u8>), String>, String> {
    let mut r = Reader::new(bytes);
    let got = match shape {
        "row" => r.any_journal_row().map(|x| row(&x)).map_err(|e| format!("{e:?}")),
        // A message's reader takes its body, not a reader: so the test's
        // own reader moves past it only once it reads.
        "system" => r.system_record().map(|x| system_line(&x)).map_err(|e| format!("{e:?}")),
        // A file's reader takes the whole file's bytes, not a reader.
        "snapshot" | "groupseg" | "store-id" | "bad-marks" | "unsure" => {
            let e = |e: &dyn core::fmt::Debug| format!("{e:?}");
            let got = match shape {
                "snapshot" => snapshot::read(bytes).map(|x| snapshot_line(&x)).map_err(|x| e(&x)),
                "groupseg" => groupseg::read(bytes).map(|x| groupseg_line(&x)).map_err(|x| e(&x)),
                "store-id" => ids::read_store_id(bytes).map(|x| store_id_line(&x)).map_err(|x| e(&x)),
                "bad-marks" => marks::read_bad_marks(bytes).map(|x| bad_marks_line(&x)).map_err(|x| e(&x)),
                _ => marks::read_unsure(bytes).map(|x| unsure_line(&x, bytes)).map_err(|x| e(&x)),
            };
            if got.is_ok() {
                r = Reader::new(&[]);
            }
            got
        }
        "raft" | "link" | "ask-system" | "ping" => {
            let mut w = r;
            let got = message(&mut w)
                .and_then(|(v, f, b)| match shape {
                    "raft" => heal_raft(v, f, b),
                    "ask-system" => ask_system(v, f, b),
                    "ping" => ping(v, f, b),
                    _ => link(v, f, b),
                })
                .map_err(|e| format!("{e:?}"));
            if got.is_ok() {
                r = w;
            }
            got
        }
        _ => return Err(format!("the shape `{shape}`")),
    };
    match got {
        Ok(x) if r.is_done() => Ok(Ok(x)),
        Ok(_) => Ok(Err("Trailing".into())),
        Err(e) if r.rest() == bytes => Ok(Err(e)),
        Err(e) => Err(format!("a read refused as {e} moved the reader")),
    }
}

/// A meaning line's form, its shape, and the refusal it names for a bad
/// file.
fn shape_of(line: &str) -> (&str, &str, Option<&str>) {
    let rest = line.strip_prefix("{\"form\":\"").expect("the meaning's first field is its form");
    let (form, rest) = rest.split_once('"').unwrap();
    let rest = rest.strip_prefix(",\"shape\":\"").expect("the meaning's second field is its shape");
    let (shape, rest) = rest.split_once('"').unwrap();
    let refused = rest.strip_prefix(",\"refused\":\"").map(|r| r.strip_suffix("\"}").expect("a refusal line"));
    (form, shape, refused)
}

/// The forms a new file may give: ones the readers of slice 1's files leave
/// alone, by its shape.
fn form_for(shape: &str) -> &'static str {
    match shape {
        "row" | "system" => "journal-row",
        "snapshot" | "groupseg" | "store-id" | "bad-marks" | "unsure" => "journal",
        "raft" | "link" | "ask-system" | "ping" => "raft",
        _ => "",
    }
}

/// The check of one file. Gives whether the file is a good one, or what is
/// wrong with it.
fn check(name: &str, line: &str, bytes: &[u8]) -> Result<bool, String> {
    let (form, shape, refused) = shape_of(line);
    if form != form_for(shape) {
        return Err(format!("{name}: the form `{form}` for the shape `{shape}`"));
    }
    let got = read(shape, bytes).map_err(|e| format!("{name}: {e}"))?;
    match (refused, got) {
        (None, Ok((read_line, back))) => {
            if name.starts_with("bad-") {
                return Err(format!("{name}: a bad file with a meaning"));
            }
            if read_line != line {
                return Err(format!("{name}: the bytes are read as another meaning:\n{read_line}\n{line}"));
            }
            if back != bytes {
                return Err(format!("{name}: what was read is written as other bytes"));
            }
            Ok(true)
        }
        (None, Err(e)) => Err(format!("{name}: refused as {e}")),
        (Some(why), got) => {
            if !name.starts_with("bad-") {
                return Err(format!("{name}: a refusal in a good file"));
            }
            match got {
                Err(e) if e == why => Ok(false),
                got => Err(format!("{name}: the bytes are not refused as {why}, but {:?}", got.map(|x| x.0))),
            }
        }
    }
}

#[test]
fn every_heal_file_reads_as_its_meaning_and_writes_back_or_is_refused_by_name() {
    let (mut good, mut bad) = (0, 0);
    for name in CASES {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        match check(name, meaning_of(name, &text), &bytes_of(name, &text)) {
            Ok(true) => good += 1,
            Ok(false) => bad += 1,
            Err(e) => panic!("{e}"),
        }
    }
    assert!(good == 91 && bad == 206, "{good} good and {bad} bad files");
}

#[test]
fn every_heal_file_has_a_case_and_every_case_a_file() {
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("heal-") || name.starts_with("bad-heal-"))
        .collect();
    files.sort();
    let mut cases: Vec<String> = CASES.iter().map(|name| format!("{name}.txt")).collect();
    cases.sort();
    assert_eq!(files, cases);
}

#[test]
fn the_check_can_fail() {
    // The check passes the file as it stands, then fails it for a meaning
    // line one field off, for each byte one bit off, for a good file named
    // as a bad one, and for a bad file given another refusal's name.
    let name = "heal-row-member-voter";
    let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
    let (line, bytes) = (meaning_of(name, &text), bytes_of(name, &text));
    assert_eq!(check(name, line, &bytes), Ok(true));
    let off = line.replace("\"voter\"", "\"learner\"");
    assert_ne!(off, line);
    assert!(check(name, &off, &bytes).is_err());
    for i in 0..bytes.len() {
        let mut b = bytes.clone();
        b[i] ^= 1;
        assert!(check(name, line, &b).is_err(), "byte {i}");
    }
    assert!(check("bad-heal-row-member-voter", line, &bytes).is_err());
    let name = "bad-heal-row-install-kept-2";
    let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
    let (line, bytes) = (meaning_of(name, &text), bytes_of(name, &text));
    assert_eq!(check(name, line, &bytes), Ok(false));
    assert!(check(name, &line.replace("LogKept", "BodyLength"), &bytes).is_err());
    assert!(check("heal-row-install-kept-2", line, &bytes).is_err());
    assert!(check(name, &line.replace("journal-row", "raft"), &bytes).is_err());
}

#[test]
fn the_any_row_reader_reads_slice_1s_rows_as_slice_1_does() {
    // Every slice 1 row file reads the same through the reader of a row of
    // any kind, but the two that slice 1 refuses for being slice 2's: a
    // kind 4 row and an entry of type 2.
    let names: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("journal-row-") || n.starts_with("bad-journal-row-"))
        .collect();
    assert!(names.len() >= 17, "{names:?}");
    let slice_2 = ["bad-journal-row-kind-4.txt", "bad-journal-row-entry-type-2.txt"];
    for n in &names {
        let text = fs::read_to_string(golden_dir().join(n)).unwrap();
        let bytes = bytes_of(n, &text);
        let (mut a, mut b) = (Reader::new(&bytes), Reader::new(&bytes));
        let (old, new) = (a.journal_row(), b.any_journal_row());
        if slice_2.contains(&n.as_str()) {
            assert!(old.is_err(), "{n}");
            continue;
        }
        assert_eq!(old, new, "{n}");
        assert_eq!(a.rest(), b.rest(), "{n}");
        if let Ok(r) = new {
            let (_, back) = row(&r);
            assert_eq!(back, bytes, "{n}");
        }
    }
}

/// `b` changed once: a bit flipped, a byte set, cut short, a byte put in
/// or taken out, or a run of random bytes.
fn mutate(rng: &mut Rng, b: &[u8]) -> Vec<u8> {
    let mut out = b.to_vec();
    let at = rng.index(b.len() + 1);
    match rng.below(6) {
        0 if at < out.len() => out[at] ^= 1 << rng.below(8),
        1 if at < out.len() => out[at] = rng.byte(),
        2 => out.truncate(at),
        3 => out.insert(at, rng.byte()),
        4 if at < out.len() => {
            out.remove(at);
        }
        _ => {
            let n = rng.below(48);
            out = (0..n).map(|_| rng.byte()).collect();
        }
    }
    out
}

#[test]
fn every_change_to_a_heal_file_is_refused_where_it_was_or_read_in_its_one_form() {
    // Each good file's bytes, changed at random, through the reader of its
    // shape: nothing panics, a refused read leaves the reader where it was,
    // and bytes it takes are written back as the same bytes.
    let mut rng = Rng(0x5eed_9a7e);
    let mut taken = 0;
    for name in CASES.iter().filter(|n| !n.starts_with("bad-")) {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let (line, bytes) = (meaning_of(name, &text), bytes_of(name, &text));
        let (_, shape, _) = shape_of(line);
        for round in 0..2_000 {
            let b = mutate(&mut rng, &bytes);
            let got = std::panic::catch_unwind(|| read(shape, &b))
                .unwrap_or_else(|_| panic!("{name} round {round}: a panic on {}", hex(&b)));
            match got {
                Err(e) => panic!("{name} round {round}: {e} on {}", hex(&b)),
                Ok(Ok((_, back))) => {
                    assert_eq!(back, b, "{name} round {round}: read but not in its one form");
                    taken += 1;
                }
                Ok(Err(_)) => {}
            }
        }
    }
    assert!(taken > 0, "no changed bytes were taken");
}

/// Rows of about 30 KB each, in their order: a number partition each, a
/// text value.
fn big_rows(n: u64, keys: &mut Vec<Vec<u8>>, values: &mut Vec<Vec<u8>>) {
    use wire::change::{put_steps, Step};
    let mut made: Vec<(u16, Vec<u8>, Vec<u8>)> = (1..=n)
        .map(|i| {
            let mut key = Vec::new();
            put_steps(&mut key, &[Step::Number(i)]);
            let slot = Reader::new(&key).steps().unwrap().slot(wire::slot::SLOT_MASK).unwrap();
            let mut value = vec![7];
            let body = "x".repeat(30_000);
            wire::text::put_text(&mut value, &body);
            (slot, key, value)
        })
        .collect();
    made.sort();
    for (_, k, v) in made {
        keys.push(k);
        values.push(v);
    }
}

/// A snapshot file of `rows`, its rows cut into blocks after the counts
/// `cuts` gives, the rest as `put_snapshot` writes them.
fn cut_by_hand(good: &[u8], rows: &[snapshot::Row<'_>], cuts: &[usize]) -> Vec<u8> {
    use wire::crc::crc32;
    // The rows start after the head's digest and checksum, which are
    // written again here.
    let x = snapshot::read(good).unwrap();
    let rows_at = x.rows.as_ptr() as usize - good.as_ptr() as usize;
    let tables_at = rows_at + x.rows.len();
    let (mut blocks, mut sums) = (Vec::new(), Vec::new());
    let mut from = 0;
    for &n in cuts.iter().chain([0].iter()) {
        let start = blocks.len();
        wire::num::put_varint(&mut blocks, n as u64);
        for r in &rows[from..from + n] {
            blocks.extend_from_slice(r.key);
            wire::version::put_position(&mut blocks, r.version);
            wire::text::put_bytes(&mut blocks, r.bytes);
        }
        let crc = crc32(&blocks[start..]).to_le_bytes();
        blocks.extend_from_slice(&crc);
        sums.extend_from_slice(&crc);
        from += n;
    }
    let mut out = good[..rows_at].to_vec();
    let digest = wire::slot::fnv1a64(&sums);
    let d = rows_at - 12;
    out[d..d + 8].copy_from_slice(&digest.to_le_bytes());
    let crc = crc32(&out[wire::num::ix64(snapshot::FIELDS)..d + 8]);
    out[d + 8..d + 12].copy_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&blocks);
    out.extend_from_slice(&good[tables_at..]);
    out
}

#[test]
fn a_snapshot_past_64_kib_is_cut_into_blocks_by_the_rule() {
    // Five rows of about 30 KB: the first block ends after the third row,
    // which brings it past 64 KiB, and the second holds the last two.
    let (mut keys, mut values) = (Vec::new(), Vec::new());
    big_rows(5, &mut keys, &mut values);
    let rows: Vec<snapshot::Row<'_>> = keys
        .iter()
        .zip(&values)
        .map(|(k, v)| snapshot::Row { key: k, version: wire::Version::new(0, 1).unwrap(), bytes: v })
        .collect();
    let h = snapshot::Head {
        header: Header { epoch: 1, member: [9; 16] },
        own: snapshot::Own::default(),
        group: Group { resource: [1; 16], group: 0 },
        index: 3,
        term: 1,
        offset: 5,
        voters: &[1],
        learners: &[],
        config_at: 0,
        cursor: &[(0, wire::Version::new(0, 1).unwrap())],
    };
    let mut good = Vec::new();
    let plain = rows.iter().map(|r| (*r, snapshot::Extra::default()));
    snapshot::put_snapshot(&mut good, &h, plain, [], &snapshot::Tables::default());
    let x = snapshot::read(&good).unwrap();
    assert_eq!(snapshot::Rows::new(x.rows).collect::<Vec<_>>(), rows);
    let mut r = Reader::new(x.rows);
    let counts: Vec<u64> = core::iter::from_fn(|| {
        let n = r.varint().ok()?;
        for _ in 0..n {
            r.steps().unwrap();
            r.position().unwrap();
            r.bytes().unwrap();
        }
        r.u32().unwrap();
        Some(n)
    })
    .collect();
    assert_eq!(counts, [3, 2, 0]);
    // The same rows cut by hand where the writer cuts them read; cut
    // anywhere else, they are refused.
    assert_eq!(cut_by_hand(&good, &rows, &[3, 2]), good);
    for cuts in [&[4, 1][..], &[2, 3], &[5], &[3, 1, 1], &[1, 2, 2]] {
        let bad = cut_by_hand(&good, &rows, cuts);
        assert_eq!(snapshot::read(&bad).map(|_| ()), Err(snapshot::Bad::Cut), "{cuts:?}");
    }
    // Read a run of bytes at a time, whatever the runs, each block is
    // taken once, when it is whole, and the ending block's digest checked.
    let (head, at) = snapshot::head(&good).unwrap();
    let end = usize::try_from(at).unwrap() + x.rows.len();
    for step in [1000, 70_000, 200_000] {
        let mut blocks = snapshot::RowBlocks::new(&head);
        let (mut at, mut to, mut got) = (usize::try_from(at).unwrap(), 0, Vec::new());
        loop {
            to = (to + step).min(end);
            let (len, ended) = blocks.take(&good[at.min(to)..to]).unwrap();
            let whole = &good[at..at + usize::try_from(len).unwrap()];
            got.extend(snapshot::Rows::new(whole));
            at += whole.len();
            if ended {
                break;
            }
        }
        assert_eq!((at, got), (end, rows.clone()), "{step}");
    }
    // A cut missed is found across two runs of bytes too.
    let bad = cut_by_hand(&good, &rows, &[2, 3]);
    let (head, at) = snapshot::head(&bad).unwrap();
    let rest = &bad[usize::try_from(at).unwrap()..];
    // The first block: its count, two rows of a key, a version in 2 bytes
    // and a value behind its length in 3, and its checksum.
    let first = 1 + rows[..2].iter().map(|r| r.key.len() + 2 + 3 + r.bytes.len()).sum::<usize>() + 4;
    let mut blocks = snapshot::RowBlocks::new(&head);
    assert_eq!(blocks.take(&rest[..first]), Ok((first as u64, false)));
    let rest = &rest[first..];
    assert_eq!(blocks.take(rest).map(|_| ()), Err(snapshot::Bad::Cut));
}

#[test]
fn the_bad_marks_writer_writes_only_their_one_form() {
    // No mark, or marks whose indexes do not rise, are refused by the
    // writer as by the reader, and nothing is written.
    let header = Header { epoch: 1, member: [9; 16] };
    let group = Group { resource: [1; 16], group: 0 };
    let mark = |index, term| marks::Mark { index, term };
    for (list, why) in [
        (vec![], marks::Bad::Field(Refused::BadCount)),
        (vec![mark(5, 1), mark(5, 2)], marks::Bad::Order),
        (vec![mark(6, 1), mark(5, 1)], marks::Bad::Order),
    ] {
        let mut out = vec![7];
        let m = BadMarks { header, group, marks: list };
        assert_eq!(marks::put_bad_marks(&mut out, &m), Err(why));
        assert_eq!(out, [7]);
    }
    let mut out = Vec::new();
    let m = BadMarks { header, group, marks: vec![mark(5, 1), mark(6, 1)] };
    marks::put_bad_marks(&mut out, &m).unwrap();
    assert_eq!(marks::read_bad_marks(&out), Ok(m));
}

#[test]
fn a_long_list_that_names_a_peer_twice_is_refused_as_a_short_one_is() {
    // Lists past 16 peers are checked by a sort, shorter ones pair by
    // pair: a place HINT and a placement record refuse a peer named twice
    // at either length, its two places near or far apart.
    let hint = |machines: &[u64]| {
        let mut out = Vec::new();
        link_heal::put_hint(&mut out, HintKind::Place, &[1; 16], &[2], machines).unwrap();
        link_heal::read(out[0], out[1], &out[6..]).map(|_| ())
    };
    let ask = |placement: &[u64]| {
        let g = GroupRecord {
            group: 1,
            incarnation: 2,
            voters: &[3],
            learners: &[],
            leader: 3,
            placement,
            preferred: 0,
            kind: GroupKind::Update,
            at: 9,
        };
        let mut out = Vec::new();
        system::put_system_ask(&mut out, 7, &[1; 16], 5000, &g).unwrap();
        system::system_ask(out[1], &out[6..]).map(|_| ())
    };
    for n in [2_u64, 3, 16, 17, 40, 1000] {
        let distinct: Vec<u64> = (0..n).map(|i| (i * 7919) % 1_000_003 + 1).collect();
        assert_eq!(hint(&distinct), Ok(()), "{n}");
        assert_eq!(ask(&distinct), Ok(()), "{n}");
        let last = distinct.len() - 1;
        for (a, b) in [(0, last), (last - 1, last), (0, 1)] {
            let mut twice = distinct.clone();
            twice[b] = twice[a];
            assert_eq!(hint(&twice), Err(Refused::BadList), "{n} {a} {b}");
            assert_eq!(ask(&twice), Err(Refused::BadList), "{n} {a} {b}");
        }
    }
}

/// SHAPES 6.1's `ids` field: each id file at boot as `<name in
/// hex>:<state>:<id>:<home>`, a comma between, `-` for none; read back,
/// and refused when a part is missing, past its list, or out of order.
#[test]
fn the_settings_ids_field_reads_as_it_writes_and_refuses_what_is_not_its_form() {
    use wire::ids::{put_ids, read_ids, Dir, Held};
    let ids = [("items", Dir::Candidate([0x11; 16]), Held::First), ("orders", Dir::Id([0x22; 16]), Held::Copy)];
    let mut t = String::new();
    put_ids(&mut t, ids.iter().copied().chain([("skipped", Dir::Nothing, Held::Nothing)]));
    let want = format!("6974656d73:1:{}:2,6f7264657273:2:{}:1", "11".repeat(16), "22".repeat(16));
    assert_eq!(t, want, "a name the dir holds no file of is left out");
    let back: Vec<(String, Dir, Held)> = ids.iter().map(|&(n, d, h)| (n.to_string(), d, h)).collect();
    assert_eq!(read_ids(&t), Some(back));
    let mut none = String::new();
    put_ids(&mut none, []);
    assert_eq!((none.as_str(), read_ids("-")), ("-", Some(Vec::new())));
    for bad in [
        "",
        ":1:00:0",
        &want.replace("6974656d73:1", "6974656d73:3"),
        &want.replace(":2,6f", ":3,6f"),
        &want.replace(&format!(":{}:1", "22".repeat(16)), ":22:1"),
        &want.replace(":1", ":1:0"),
        &want.replace("6f7264657273", "6161"),
        &want.replace("6974656d73", "697"),
        &format!("{want},"),
    ] {
        assert_eq!(read_ids(bad), None, "`{bad}` was read");
    }
}
