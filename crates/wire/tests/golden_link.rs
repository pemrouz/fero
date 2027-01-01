//! The link messages' golden files, in `golden/`: a frame (`frame-`), a
//! whole message (`msg-`), a cursor (`cursor-`), a whole Raft message
//! (`raft-`, SHAPES 7.4) and a frame of Raft messages (`raft-frame-`, its
//! checksum leaving out the batches), each also after `bad-` for bytes the
//! page makes illegal. A file's first line is `= ` and its
//! meaning as one line of JSON; each line after is hex bytes, then `#` and
//! the SHAPES field they hold, as in `tests/golden.rs`.
//!
//! Both the bytes and the meaning line were made from SHAPES's tables by a
//! script that shares no code with this crate, so a mistake this crate's
//! writer and reader share still shows. For a good file this test reads
//! the bytes, prints what the read gave as a meaning line and compares it
//! with the file's, then writes what the read gave and compares the bytes.
//! For a bad file the read must refuse the bytes by the name the file
//! gives. Every link file has a case here, and every case a file.

mod golden_common;
mod link_common;

use std::fs;

use golden_common::json::{guard, hex, num, op, outcome, reason, step, steps, text, value, version};
use golden_common::{bytes_of, golden_dir, is_link, meaning_of};
use link_common::again;
use wire::answer::{self, CheckAnswer};
use wire::ask::{self, Item};
use wire::change::{Change, Step, Steps, Type};
use wire::cursor::{Place, Slots};
use wire::flow::{self, At, Start, Until};
use wire::frame::{self, begin, begin_message, end_message, seal, CAP};
use wire::link::{self, put_hello, Hello, Role};
use wire::raft::{self, Data, Kind, Raft};
use wire::record::{Body, Record, HAS_MARK};
use wire::rows::{Change as MemberKind, Conf};
use wire::{Keys, Reader, Refused, Version};

/// Every link file: `good` ones hold a meaning, the others a refusal.
const CASES: &[&str] = &[
    "frame-one",
    "frame-three",
    "frame-later-version",
    "bad-frame-magic",
    "bad-frame-reserved",
    "bad-frame-empty",
    "bad-frame-too-big",
    "bad-frame-crc",
    "bad-frame-trailing",
    "bad-frame-short",
    "bad-frame-verb-raft",
    "bad-frame-verb-unlisted",
    "bad-frame-flags",
    "bad-frame-message-past-body",
    "msg-hello-client",
    "msg-hello-member",
    "msg-hello-directory",
    "msg-hello-directory-caller",
    "bad-msg-hello-role-4",
    "bad-msg-hello-client-member",
    "bad-msg-hello-client-disk",
    "bad-msg-hello-client-hashes",
    "bad-msg-hello-client-folds",
    "bad-msg-hello-directory-member",
    "bad-msg-hello-directory-disk",
    "bad-msg-hello-directory-hashes",
    "bad-msg-hello-directory-folds",
    "bad-msg-hello-folds-fall",
    "bad-msg-hello-folds-twice",
    "bad-msg-hello-folds-count-past",
    "bad-msg-hello-hashes-short",
    "bad-msg-hello-flags",
    "bad-msg-hello-trailing",
    "msg-ping",
    "msg-ping-draining-retiring",
    "msg-ping-draining",
    "msg-ping-retiring",
    "bad-msg-ping-flag-4",
    "bad-msg-ping-trailing",
    "msg-ask-write",
    "msg-ask-marked-write",
    "msg-ask-mark",
    "msg-ask-call",
    "msg-ask-call-root",
    "msg-ask-write-call-id-max",
    "msg-ask-hint",
    "msg-ask-hint-had",
    "msg-ask-batch-two",
    "msg-ask-batch-three",
    "bad-msg-ask-batch-mark",
    "bad-msg-ask-batch-bare-mark",
    "bad-msg-ask-kind-3",
    "bad-msg-ask-kind-4",
    "bad-msg-ask-stage-3",
    "bad-msg-ask-write-stage-1",
    "bad-msg-ask-write-stage-2",
    "bad-msg-ask-write-count-2",
    "bad-msg-ask-write-path",
    "bad-msg-ask-mark-plain-stream",
    "bad-msg-ask-write-deriver-unmarked",
    "bad-msg-ask-trace-flag",
    "bad-msg-ask-trailing",
    "bad-msg-ask-write-call-id-0",
    "bad-msg-ask-write-call-id-0-path",
    "bad-msg-ask-mark-call-id-0",
    "bad-msg-ask-call-id-long",
    "bad-msg-ask-write-call-id-0-stage-1",
    "bad-msg-ask-write-deriver-unmarked-call-id-0",
    "bad-msg-ask-call-count-1",
    "bad-msg-ask-call-call-id-0",
    "bad-msg-ask-call-no-row",
    "bad-msg-ask-call-root-number",
    "bad-msg-ask-hint-no-check",
    "bad-msg-ask-hint-number",
    "bad-msg-ask-hint-floor",
    "bad-msg-ask-hint-before",
    "bad-msg-ask-hint-row",
    "bad-msg-ask-hint-path",
    "bad-msg-ask-hint-count-1",
    "bad-msg-ask-hint-call-id",
    "bad-msg-ask-hint-no-check-call-id",
    "bad-msg-ask-call-root-floor",
    "bad-msg-ask-call-root-before",
    "bad-msg-ask-call-arg-key-twice",
    "bad-msg-ask-mark-stage-2",
    "bad-msg-ask-call-stage-1",
    "bad-msg-ask-hint-stage-1",
    "msg-ask-write-op",
    "msg-ask-write-op-max",
    "msg-ask-marked-write-op",
    "bad-msg-ask-write-op-more-0",
    "msg-ask-write-op-ttl",
    "bad-msg-ask-write-op-kind-9",
    "msg-ask-write-ttl",
    "msg-ask-write-ttl-expired",
    "msg-ask-write-field-ttl",
    "msg-ask-write-touch",
    "msg-ask-write-touch-no-ttl",
    "bad-msg-ask-write-ttl-0",
    "bad-msg-ask-write-ttl-2-53",
    "bad-msg-ask-write-ttl-remove",
    "bad-msg-ask-write-ttl-insert",
    "bad-msg-ask-write-more-bit-1",
    "msg-ask-write-tie",
    "msg-ask-write-tie-ttl",
    "msg-ask-write-tie-op",
    "bad-msg-ask-write-tie-mark-stream",
    "bad-msg-ask-room-ttl",
    "bad-msg-ask-touch-field",
    "bad-msg-ask-touch-value",
    "bad-msg-ask-touch-batch",
    "msg-ask-write-merge",
    "msg-ask-room-set",
    "msg-ask-room-remove",
    "bad-msg-ask-room-batch",
    "bad-msg-ask-room-batch-later",
    "bad-msg-ask-room-two-steps",
    "bad-msg-ask-room-path",
    "bad-msg-ask-room-at",
    "bad-msg-ask-room-insert",
    "bad-msg-ask-room-not-object",
    "bad-msg-ask-room-guard",
    "bad-msg-ask-room-marked",
    "bad-msg-ask-room-op-bits",
    "bad-msg-ask-write-op-bounds-0",
    "bad-msg-ask-write-op-remove",
    "msg-answer-done",
    "msg-answer-skipped",
    "msg-answer-result",
    "msg-answer-op",
    "msg-answer-moved",
    "msg-answer-no-leader",
    "msg-answer-busy",
    "msg-answer-conflict",
    "msg-answer-rule",
    "msg-answer-gap",
    "msg-answer-fenced",
    "msg-answer-retry",
    "msg-answer-read-only",
    "msg-answer-threw",
    "msg-answer-no-such-method",
    "msg-answer-methods-only",
    "msg-answer-bad-path",
    "msg-answer-conflict-reason",
    "msg-answer-invalid",
    "msg-answer-schema",
    "msg-answer-wrong-cluster",
    "msg-answer-wrong-cluster-none",
    "msg-answer-wrong-cluster-big",
    "msg-answer-unknown",
    "msg-answer-timeout",
    "msg-answer-hint",
    "msg-answer-conflict-check",
    "msg-answer-hint-beside",
    "msg-answer-hint-three-runs",
    "msg-answer-hint-group-300",
    "bad-msg-answer-skipped-refused",
    "bad-msg-answer-version-refused",
    "bad-msg-answer-reason-empty",
    "bad-msg-answer-reason-done",
    "bad-msg-answer-skipped-version",
    "bad-msg-answer-check-wrong-cluster",
    "bad-msg-answer-wrong-cluster-short",
    "bad-msg-answer-wrong-cluster-long",
    "bad-msg-answer-stage-3",
    "bad-msg-answer-stage-1",
    "bad-msg-answer-stage-2",
    "bad-msg-answer-trailing",
    "bad-msg-answer-result-key-twice",
    "bad-msg-answer-code-27",
    "bad-msg-answer-code-69",
    "bad-msg-answer-code-148",
    "bad-msg-answer-code-255",
    "bad-msg-answer-code-76",
    "bad-msg-answer-code-89",
    "bad-msg-answer-slot-version",
    "bad-msg-answer-run-empty",
    "bad-msg-answer-runs-overlap",
    "bad-msg-answer-runs-fall",
    "bad-msg-answer-run-past-4095",
    "bad-msg-answer-run-len-huge",
    "bad-msg-answer-runs-none",
    "bad-msg-answer-runs-gap",
    "bad-msg-answer-runs-short",
    "bad-msg-answer-runs-one-group-twice",
    "bad-msg-answer-run-group-unlisted",
    "bad-msg-answer-run-group-64",
    "bad-msg-answer-groups-fall",
    "bad-msg-answer-groups-twice",
    "bad-msg-answer-members-fall",
    "bad-msg-answer-member-twice",
    "bad-msg-answer-leader",
    "bad-msg-answer-shape-3",
    "bad-msg-answer-no-shape",
    "msg-answer-granted",
    "msg-answer-conflict-grant-1",
    "msg-answer-conflict-item",
    "bad-msg-answer-item-short",
    "msg-answer-places",
    "msg-answer-places-more",
    "msg-answer-places-16",
    "bad-msg-answer-grant-0",
    "bad-msg-answer-grant-short",
    "bad-msg-answer-places-17",
    "bad-msg-answer-places-falls",
    "bad-msg-answer-places-refusal",
    "bad-msg-answer-places-version",
    "bad-msg-answer-places-skipped",
    "msg-credit-window",
    "msg-credit-free",
    "msg-credit-sub",
    "bad-msg-credit-flag",
    "bad-msg-credit-trailing",
    "msg-sub-at",
    "msg-sub-at-word",
    "msg-sub-partition-word",
    "bad-msg-sub-word-from-now",
    "bad-msg-sub-word-one-read",
    "msg-sub-past",
    "bad-msg-sub-past-one-read",
    "bad-msg-sub-past-root",
    "msg-sub-from-now",
    "msg-sub-one-read",
    "msg-sub-one-read-row",
    "msg-sub-one-read-two-slots",
    "msg-sub-one-read-fresh",
    "msg-sub-log",
    "msg-sub-partition",
    "msg-sub-partition-from-now",
    "msg-sub-partition-other-slot",
    "bad-msg-sub-partition-log",
    "bad-msg-sub-partition-log-from-now",
    "bad-msg-sub-partition-two-slots",
    "bad-msg-sub-partition-two-steps",
    "bad-msg-sub-partition-two-slots-two-steps",
    "msg-sub-log-read-now",
    "msg-sub-log-read-seen",
    "msg-sub-log-read-place",
    "msg-sub-log-read-at",
    "msg-sub-log-read-row-at",
    "msg-sub-log-read-earliest",
    "msg-sub-log-read-version",
    "msg-sub-log-read-back",
    "msg-sub-log-read-back-now",
    "msg-sub-log-read-time",
    "bad-msg-sub-log-read-state",
    "bad-msg-sub-selector-5",
    "bad-msg-sub-log-read-root-back",
    "bad-msg-sub-log-read-root-version",
    "bad-msg-sub-log-read-root-until-version",
    "bad-msg-sub-log-read-version-place",
    "bad-msg-sub-log-read-earliest-place",
    "bad-msg-sub-log-read-time-place",
    "bad-msg-sub-log-read-back-0",
    "bad-msg-sub-log-read-rows-3",
    "bad-msg-sub-log-read-field-root",
    "bad-msg-sub-log-read-start-5",
    "bad-msg-sub-log-read-end-5",
    "bad-msg-sub-log-read-trailing",
    "bad-msg-sub-log-read-no-end",
    "bad-msg-sub-mode-3",
    "bad-msg-sub-one-read-log",
    "bad-msg-sub-key-empty",
    "bad-msg-sub-one-read-three-steps",
    "bad-msg-sub-flag",
    "bad-msg-sub-whole-slot",
    "bad-msg-sub-at-count",
    "bad-msg-sub-at-index-0",
    "bad-msg-sub-at-partition",
    "bad-msg-sub-at-whole-log",
    "bad-msg-sub-log-read-back-at",
    "bad-msg-sub-fresh-whole",
    "bad-msg-sub-fresh-partition",
    "bad-msg-sub-fresh-log-read",
    "bad-msg-sub-cursor-twice",
    "bad-msg-sub-trailing",
    "msg-snap-whole",
    "msg-snap-at",
    "msg-snap-at-no-slot",
    "msg-snap-first",
    "msg-snap-middle",
    "msg-snap-last",
    "bad-msg-snap-format-2",
    "bad-msg-snap-last-no-slot",
    "bad-msg-snap-row-two-values",
    "bad-msg-snap-row-no-key",
    "bad-msg-snap-flag",
    "bad-msg-snap-at-first",
    "bad-msg-snap-trailing",
    "bad-msg-snap-first-empty",
    "bad-msg-snap-middle-empty",
    "bad-msg-snap-row-key-twice",
    "bad-msg-snap-row-value-tag-11",
    "msg-snap-cut-first",
    "msg-snap-cut-middle",
    "msg-snap-cut-last",
    "msg-snap-cut-both",
    "msg-snap-cut-whole-cap",
    "bad-msg-snap-piece-first",
    "bad-msg-snap-cut-last",
    "bad-msg-snap-cut-empty",
    "bad-msg-snap-piece-empty",
    "bad-msg-snap-cut-piece-empty",
    "bad-msg-snap-cut-piece-whole",
    "bad-msg-snap-cut-piece-past",
    "bad-msg-snap-cut-piece-past-short",
    "bad-msg-snap-cut-whole-big",
    "bad-msg-snap-cut-trailing",
    "msg-delta",
    "msg-delta-at",
    "bad-msg-delta-at-step-0",
    "msg-delta-one",
    "msg-delta-word",
    "msg-delta-at-word",
    "bad-msg-delta-no-slot",
    "bad-msg-delta-no-run",
    "bad-msg-delta-run-empty",
    "bad-msg-delta-record-kind-7",
    "msg-delta-expiry",
    "bad-msg-delta-expiry-path",
    "bad-msg-delta-expiry-reason-0",
    "bad-msg-delta-expiry-reason-5",
    "bad-msg-delta-expiry-update",
    "bad-msg-delta-expiry-more",
    "bad-msg-delta-value-tag-11",
    "bad-msg-delta-runs-past",
    "bad-msg-delta-trailing",
    "msg-end",
    "msg-end-backpressure",
    "msg-end-moved",
    "msg-end-expired",
    "msg-end-expired-at",
    "bad-msg-end-at-retry",
    "msg-end-retry",
    "msg-end-bad-cursor",
    "msg-end-redeployed",
    "msg-end-view-too-big",
    "msg-end-dropped",
    "bad-msg-end-code-50",
    "bad-msg-end-code-0",
    "bad-msg-end-code-103",
    "bad-msg-end-code-108",
    "bad-msg-end-code-144",
    "bad-msg-end-expired-no-slot",
    "bad-msg-end-trailing",
    "raft-vote",
    "raft-vote-pre",
    "raft-vote-transfer",
    "raft-vote-most",
    "bad-raft-vote-flag-2",
    "bad-raft-vote-term-2-62",
    "bad-raft-vote-last-term-2-62",
    "bad-raft-vote-last-index-2-62",
    "raft-voted",
    "raft-voted-pre-refused",
    "bad-raft-voted-term-2-62",
    "bad-raft-voted-incarnation-long",
    "raft-append",
    "raft-append-none",
    "raft-append-heartbeat",
    "raft-append-heartbeat-bare",
    "raft-append-read-index",
    "raft-append-most",
    "raft-append-member",
    "raft-append-joint",
    "bad-raft-append-member-kind-2",
    "bad-raft-append-member-kind-4",
    "bad-raft-append-joint-count-1",
    "bad-raft-append-joint-kind-3",
    "bad-raft-append-term-2-62",
    "bad-raft-append-prev-term-2-62",
    "bad-raft-append-prev-index-2-62",
    "bad-raft-append-commit-2-62",
    "bad-raft-append-entry-term-2-62",
    "bad-raft-append-entry-index-2-62",
    "bad-raft-append-heartbeat-read-index",
    "bad-raft-append-context-on-entries",
    "bad-raft-append-context-empty",
    "bad-raft-append-heartbeat-entry",
    "bad-raft-append-read-index-entry",
    "bad-raft-append-entry-type-4",
    "bad-raft-append-batch-short",
    "bad-raft-append-count-past",
    "raft-appended",
    "raft-appended-refused",
    "raft-appended-heartbeat",
    "raft-appended-read-index",
    "raft-appended-most",
    "raft-appended-unhealthy",
    "raft-appended-heartbeat-unhealthy",
    "raft-appended-refused-unhealthy",
    "bad-raft-appended-flag-6",
    "bad-raft-appended-refused-heartbeat-unhealthy",
    "bad-raft-appended-term-2-62",
    "bad-raft-appended-index-2-62",
    "bad-raft-appended-hint-index-2-62",
    "bad-raft-appended-hint-term-2-62",
    "bad-raft-appended-refused-heartbeat",
    "bad-raft-appended-heartbeat-read-index",
    "bad-raft-appended-context-on-plain",
    "raft-timeout-now",
    "raft-timeout-now-hand-back",
    "raft-timeout-now-incarnation-2",
    "bad-raft-timeout-now-flag-1",
    "bad-raft-timeout-now-term-2-62",
    "bad-raft-timeout-now-trailing",
    "raft-frame-append",
    "raft-frame-vote",
    "raft-frame-member",
    "bad-raft-frame-crc-over-batches",
];

/// A list of already printed items.
fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> String) -> String {
    v.map_or_else(|| "null".into(), f)
}

fn steps_of(s: Steps<'_>) -> String {
    steps(&s.collect::<Vec<Step<'_>>>())
}

fn value_of(bytes: &[u8]) -> String {
    value(&Reader::new(bytes).value_tree().unwrap())
}

fn slots(s: Slots<'_>) -> String {
    list(s.map(|(slot, at)| format!("{{\"slot\":{},\"at\":{}}}", num(slot), version(at))))
}

/// An entry of a group's log: its epoch and its index.
fn entry(at: Version) -> String {
    format!("{{\"epoch\":{},\"index\":{}}}", num(at.epoch()), num(at.seq()))
}

/// A place in a group's log: its entry, then how many of its records.
fn place(p: Place) -> String {
    format!("{{\"epoch\":{},\"index\":{},\"count\":{}}}", num(p.at.epoch()), num(p.at.seq()), num(p.count))
}

/// A change's fields, as golden.rs prints a change.
fn change(c: &Change<'_>) -> String {
    let ty = match c.ty() {
        Type::Update => "update",
        Type::Insert => "insert",
        Type::Remove => "remove",
    };
    format!(
        "{{\"type\":\"{ty}\",\"rows\":{},\"path\":{},\"at\":{},\"value\":{}}}",
        steps_of(c.rows()),
        steps_of(c.path()),
        opt(c.at(), step),
        opt(c.value(), value_of),
    )
}

/// A record, as golden.rs prints one: bit 6 from its kind byte.
fn record(rec: &Record<'_>) -> String {
    let mut r = Reader::new(rec.bytes);
    r.varint().unwrap();
    let mark = r.u8().unwrap() & HAS_MARK != 0;
    let (numbers, body) = match rec.body {
        Body::Change { numbers, change: c } => (Some(numbers), format!("[\"change\",{}]", change(&c))),
        Body::Outcome { numbers, row, outcome: o } => {
            (Some(numbers), format!("[\"outcome\",{},{}]", steps_of(row), outcome(o)))
        }
        Body::Mark { numbers, slot } => (Some(numbers), format!("[\"mark\",{}]", num(slot))),
        Body::Skipped { kind } => (None, format!("[\"skipped\",{}]", num(kind))),
    };
    // The record's reader keeps bit 6 and the stream's bit 63 together;
    // a file whose two disagreed would print a mark its stream denies.
    if let Some(n) = numbers {
        assert_eq!(mark, n.is_mark(), "bit 6 against the stream's bit 63");
    }
    let numbers = opt(numbers, |n| {
        format!("{{\"stream\":{},\"number\":{},\"floor\":{}}}", num(n.stream), num(n.number), num(n.floor))
    });
    // An expiry's reason prints only on an expiry, so a file of before
    // reads as it did.
    let why = rec.reason().map_or_else(String::new, |r| format!(",\"reason\":{}", reason(r)));
    format!(
        "{{\"seq\":{},\"more\":{},\"numbers\":{numbers},\"mark\":{mark},\"body\":{body},\"tail\":{}{why}}}",
        num(rec.seq),
        hex(rec.more),
        hex(rec.tail),
    )
}

fn check_answer(c: &CheckAnswer<'_>) -> String {
    let layout =
        list(c.layout.map(|run| {
            format!("{{\"first\":{},\"len\":{},\"group\":{}}}", num(run.first), num(run.len), num(run.group))
        }));
    let groups = list(c.groups.map(|g| {
        let members =
            list(g.members.map(|m| {
                format!("{{\"peer\":{},\"id\":{},\"address\":{}}}", num(m.peer), hex(&m.id), text(m.address))
            }));
        format!(
            "{{\"number\":{},\"incarnation\":{},\"members\":{members},\"leader\":{}}}",
            num(g.number),
            num(g.incarnation),
            num(g.leader)
        )
    }));
    format!(
        "{{\"resource\":{},\"version\":{},\"incarnation\":{},\"layout\":{layout},\"groups\":{groups},\"shape\":{}}}",
        hex(&c.resource),
        num(c.version),
        num(c.incarnation),
        num(c.shape as u8),
    )
}

/// A whole message read, printed as its meaning line.
fn message_line(bytes: &[u8]) -> Result<String, Refused> {
    let mut r = Reader::new(bytes);
    let m = r.message()?;
    let mut keys = Keys::new();
    Ok(match m.verb {
        frame::HELLO => {
            let h = link::hello(m.body)?;
            let role = match h.role {
                Role::Member => "member",
                Role::Client => "client",
                Role::Directory => "directory",
            };
            let folds = list(h.folds.folds().map(|(s, f)| format!("{{\"schedule\":{},\"fold\":{}}}", num(s), num(f))));
            format!(
                "{{\"form\":\"hello\",\"project\":{},\"version\":{},\"lowest\":{},\"role\":\"{role}\",\"member\":{},\"disk\":{},\"nonce\":{},\"hashes\":{},\"folds\":{folds}}}",
                text(h.project),
                num(h.version),
                num(h.lowest),
                hex(&h.member),
                hex(&h.disk),
                hex(&h.nonce),
                list(h.hashes().map(hex))
            )
        }
        frame::PING => {
            let p = link::ping(m.flags, m.body)?;
            format!(
                "{{\"form\":\"ping\",\"clock\":{},\"draining\":{},\"retiring\":{}}}",
                num(p.clock),
                p.draining,
                p.retiring
            )
        }
        frame::ASK => {
            let a = ask::ask(m.flags, m.body, &mut keys)?;
            let kind = match a.kind {
                ask::AskKind::Write => "write",
                ask::AskKind::Call => "call",
                ask::AskKind::Hint => "hint",
            };
            let check = opt(a.check, |c| {
                format!(
                    "{{\"name\":{},\"version\":{},\"incarnation\":{}}}",
                    text(c.name),
                    num(c.version),
                    num(c.incarnation)
                )
            });
            let write = |w: &ask::Write<'_>| {
                format!(
                    "[\"write\",{{\"change\":{},\"guard\":{},\"mark\":{}{}{}{}{}}}]",
                    change(&w.change),
                    guard(w.guard),
                    w.marked,
                    // A ttl and a tie print only when given, so a file of
                    // before reads as it did.
                    if w.ttl == 0 || w.ttl == ask::TTL_KEPT {
                        String::new()
                    } else {
                        format!(",\"ttl\":{}", num(w.ttl))
                    },
                    if w.tie { ",\"tie\":true" } else { "" },
                    w.op.map_or_else(String::new, |o| format!(",\"op\":{}", op(o))),
                    if w.room { ",\"room\":true" } else { "" }
                )
            };
            // A batch's later writes sit beside its first (`Write::next`),
            // each read strictly with the ask.
            let items = list(a.item.into_iter().flat_map(|item| match item {
                Item::Write(w) => {
                    let more: Vec<String> = w.more().map(|m| write(&m.expect("read strictly with the ask"))).collect();
                    core::iter::once(write(&w)).chain(more).collect::<Vec<_>>()
                }
                Item::Mark(slot) => vec![format!("[\"mark\",{}]", num(slot))],
            }));
            let call = opt(a.call, |c| format!("{{\"method\":{},\"arg\":{}}}", text(c.method), value_of(c.arg)));
            format!(
                "{{\"form\":\"ask\",\"ask\":{},\"kind\":\"{kind}\",\"resource\":{},\"check\":{check},\"stream\":{},\"number\":{},\"floor\":{},\"copy\":{},\"call_id\":{},\"time_left\":{},\"before\":{},\"stage\":{},\"rows\":{},\"path\":{},\"count\":{},\"items\":{items},\"call\":{call}}}",
                num(a.ask),
                hex(&a.resource),
                num(a.stream),
                num(a.number),
                num(a.floor),
                num(a.copy),
                num(a.call_id),
                num(a.time_left),
                num(a.before),
                num(a.stage),
                steps_of(a.rows),
                steps_of(a.path),
                num(a.count),
            )
        }
        frame::ANSWER => {
            let (a, grant) = answer::granted(m.flags, m.body, &mut keys)?;
            // A grant, places and an item print only when given, so a file of
            // before reads as it did.
            let places = a.places.map(|p| slots(Reader::new(p).places().unwrap()));
            format!(
                "{{\"form\":\"answer\",\"ask\":{},\"stage\":{},\"code\":{},\"version\":{},\"skipped\":{},\"retry_after\":{},\"where\":{},\"current\":{},\"reason\":{},\"result\":{},\"check\":{},\"home\":{}{}{}{}}}",
                num(a.ask),
                num(a.stage),
                num(a.code),
                opt(a.version, version),
                a.skipped,
                opt(a.retry_after, num),
                opt(a.moved_to, text),
                opt(a.current, version),
                opt(a.reason, text),
                opt(a.result, value_of),
                opt(a.check, |c| check_answer(&c)),
                opt(a.home, num),
                grant.map_or_else(String::new, |g| format!(",\"grant\":{}", num(g))),
                places.map_or_else(String::new, |p| format!(",\"places\":{p}")),
                a.item.map_or_else(String::new, |n| format!(",\"item\":{}", num(n))),
            )
        }
        frame::CREDIT => {
            let (sub, bytes) = flow::sub_credit(m.body)?;
            format!("{{\"form\":\"credit\",\"sub\":{},\"bytes\":{}}}", num(sub), num(bytes))
        }
        frame::SUB => {
            let s = flow::sub(m.flags, m.body)?;
            // Fresh, the word, a past and a place in the group's log print only when
            // set, so a file of before reads as it did.
            let fresh = if s.fresh { ",\"fresh\":true" } else { "" };
            let word = if s.word { ",\"word\":true" } else { "" };
            let past = if s.past { ",\"past\":true" } else { "" };
            let at = s.at.map_or_else(String::new, |p| format!(",\"at\":{}", place(p)));
            // A log read's body prints only on a log read, so a file of
            // before reads as it did.
            let log = s.log.map(flow::LogBody::read).transpose()?.map_or_else(String::new, |l| {
                let start = match l.start {
                    Start::Place => "[\"place\"]".into(),
                    Start::Earliest => "[\"earliest\"]".into(),
                    Start::Version(v) => format!("[\"version\",{}]", version(v)),
                    Start::Back(n) => format!("[\"back\",{}]", num(n)),
                    Start::Time(t) => format!("[\"time\",{}]", num(t)),
                };
                let end = match l.end {
                    Until::Never => "[\"never\"]".into(),
                    Until::Place(At::Slots(p)) => format!("[\"place\",{}]", slots(p)),
                    Until::Place(At::Entry(p)) => format!("[\"entry\",{}]", place(p)),
                    Until::Version(v) => format!("[\"version\",{}]", version(v)),
                    Until::Time(t) => format!("[\"time\",{}]", num(t)),
                };
                let (rows, path) = (steps_of(l.rows), steps_of(l.path));
                format!(",\"log\":{{\"rows\":{rows},\"path\":{path},\"start\":{start},\"end\":{end}}}")
            });
            format!(
                "{{\"form\":\"sub\",\"sub\":{},\"resource\":{},\"selector\":{},\"mode\":{},\"group\":{},\"cursor\":{},\"key\":{}{log}{fresh}{word}{past}{at}}}",
                num(s.sub),
                hex(&s.resource),
                num(s.selector),
                num(s.mode),
                num(s.group),
                slots(s.cursor),
                opt(s.key, steps_of),
            )
        }
        frame::SNAP => {
            let s = flow::snap(m.flags, m.body, &mut keys)?;
            // A cut row shows its whole length and its first piece, not a
            // value; a part's cut and its leading piece show only when set,
            // so a part of whole rows reads as before the cut form.
            let rows = list(s.rows.map(|row| match row.whole {
                Some(whole) => format!(
                    "{{\"key\":{},\"version\":{},\"whole\":{},\"piece\":{}}}",
                    steps_of(row.key),
                    version(row.version),
                    num(whole),
                    hex(row.value)
                ),
                None => format!(
                    "{{\"key\":{},\"version\":{},\"value\":{}}}",
                    steps_of(row.key),
                    version(row.version),
                    value_of(row.value)
                ),
            }));
            format!(
                "{{\"form\":\"snap\",\"sub\":{},\"first\":{},\"last\":{}{},\"place\":{}{}{},\"rows\":{rows}}}",
                num(s.sub),
                s.first,
                s.last,
                if s.cut { ",\"cut\":true" } else { "" },
                opt(s.place, slots),
                s.at.map_or(String::new(), |at| format!(",\"at\":{}", entry(at))),
                s.piece.map_or(String::new(), |p| format!(",\"piece\":{}", hex(p))),
            )
        }
        frame::DELTA => {
            let d = flow::delta(m.flags, m.body, &mut keys)?;
            let runs = list(d.runs.map(|run| {
                let records = list(run.records().map(|rec| record(&rec)));
                assert_eq!(run.records().count(), usize::try_from(run.count).unwrap());
                let index = if d.whole { format!(",\"index\":{}", num(run.index)) } else { String::new() };
                format!("{{\"time_step\":{}{index},\"records\":{records}}}", num(run.time_step))
            }));
            // A run's index says whose it is; the word, of no run, says so.
            let whole = if d.whole && d.touched.left() == 0 { ",\"whole\":true" } else { "" };
            format!(
                "{{\"form\":\"delta\",\"sub\":{},\"touched\":{},\"runs\":{runs}{whole}}}",
                num(d.sub),
                slots(d.touched)
            )
        }
        _ => {
            let e = flow::end(m.flags, m.body)?;
            format!(
                "{{\"form\":\"end\",\"sub\":{},\"code\":{},\"where\":{},\"earliest\":{}{}}}",
                num(e.sub),
                num(e.code),
                opt(e.moved_to, text),
                opt(e.earliest, slots),
                e.at.map_or(String::new(), |at| format!(",\"at\":{}", entry(at))),
            )
        }
    })
}

/// A Raft message's kind, as its meaning line names it.
fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Entries => "entries",
        Kind::Heartbeat => "heartbeat",
        Kind::ReadIndex => "read-index",
    }
}

fn member_kind(c: MemberKind) -> &'static str {
    match c {
        MemberKind::Voter => "voter",
        MemberKind::Remove => "remove",
        MemberKind::Learner => "learner",
    }
}

/// A whole Raft message read under the bound `links.7` gives, printed as
/// its meaning line: the common four, then the verb's own fields.
fn raft_line(bytes: &[u8]) -> Result<String, Refused> {
    let mut r = Reader::new(bytes);
    let m = r.message()?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    let x = raft::read(m.verb, m.flags, m.body, raft::MOST)?;
    let h = x.head();
    let verb = match x {
        Raft::Vote(_) => "vote",
        Raft::Voted(_) => "voted",
        Raft::Append(_) => "append",
        Raft::Appended(_) => "appended",
        Raft::TimeoutNow(_) => "timeout-now",
    };
    let own = match x {
        Raft::Vote(v) => format!(
            ",\"last_term\":{},\"last_index\":{},\"pre\":{},\"transfer\":{}",
            num(v.last_term),
            num(v.last_index),
            v.pre,
            v.transfer
        ),
        Raft::Voted(v) => format!(",\"pre\":{},\"refused\":{}", v.pre, v.refused),
        Raft::Append(a) => {
            let entries = list(a.entries().map(|e| {
                let data = match e.data {
                    Data::Empty => "\"batch\":null".to_string(),
                    Data::Batch(b) => format!("\"batch\":{}", hex(b)),
                    Data::Member(Conf::Simple(m)) => {
                        format!("\"member\":{{\"change\":\"{}\",\"peer\":{}}}", member_kind(m.change), num(m.peer))
                    }
                    Data::Member(Conf::Enter([p, q])) => format!("\"joint\":[{},{}]", num(p), num(q)),
                    Data::Member(Conf::Leave) => "\"leave\":true".to_string(),
                };
                format!("{{\"index\":{},\"term\":{},{data}}}", num(e.index), num(e.term))
            }));
            let f = a.fields;
            format!(
                ",\"prev_term\":{},\"prev_index\":{},\"commit\":{},\"kind\":\"{}\",\"entries\":{entries},\"context\":{}",
                num(f.prev_term),
                num(f.prev_index),
                num(f.commit),
                kind(f.kind),
                opt(f.context, hex)
            )
        }
        Raft::Appended(a) => format!(
            ",\"index\":{},\"hint_index\":{},\"hint_term\":{},\"kind\":\"{}\",\"refused\":{},\"context\":{},\"unhealthy\":{}",
            num(a.index),
            num(a.hint_index),
            num(a.hint_term),
            kind(a.kind),
            a.refused,
            opt(a.context, hex),
            a.unhealthy
        ),
        Raft::TimeoutNow(t) => format!(",\"hand_back\":{}", t.hand_back),
    };
    Ok(format!(
        "{{\"form\":\"raft\",\"verb\":\"{verb}\",\"resource\":{},\"group\":{},\"incarnation\":{},\"from\":{},\"to\":{},\"term\":{}{own}}}",
        hex(&h.group.resource),
        num(h.group.group),
        num(h.incarnation),
        num(h.from),
        num(h.to),
        num(h.term)
    ))
}

/// A file's bytes read as `form`: its meaning line and its bytes written
/// again from what the read gave.
fn read(form: &str, bytes: &[u8]) -> Result<(String, Vec<u8>), Refused> {
    match form {
        "frame" | "raft-frame" => {
            let f = frame::read(bytes, CAP)?;
            let messages =
                list(f.messages().map(|m| {
                    format!("{{\"verb\":{},\"flags\":{},\"body\":{}}}", num(m.verb), num(m.flags), hex(m.body))
                }));
            let mut out = Vec::new();
            begin(&mut out);
            for m in f.messages() {
                let at = begin_message(&mut out, m.verb, m.flags);
                out.extend_from_slice(m.body);
                end_message(&mut out, at, 0)?;
            }
            seal(&mut out, f.head.version, &[])?;
            Ok((format!("{{\"form\":\"{form}\",\"version\":{},\"messages\":{messages}}}", num(f.head.version)), out))
        }
        "raft" => {
            let back = again(bytes)?;
            Ok((raft_line(bytes)?, back))
        }
        _ => {
            let back = again(bytes)?;
            Ok((message_line(bytes)?, back))
        }
    }
}

/// A meaning line's form, and the refusal it names for a bad file.
fn form_of(line: &str) -> (&str, Option<&str>) {
    let rest = line.strip_prefix("{\"form\":\"").expect("the meaning's first field is its form");
    let (form, rest) = rest.split_once('"').unwrap();
    let refused = rest.strip_prefix(",\"refused\":\"").map(|r| r.strip_suffix("\"}").expect("a refusal line"));
    (form, refused)
}

#[test]
fn every_link_file_reads_as_its_meaning_and_writes_back_or_is_refused_by_name() {
    let (mut good, mut bad) = (0, 0);
    for name in CASES {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        match check(name, meaning_of(name, &text), &bytes_of(name, &text)) {
            Ok(true) => good += 1,
            Ok(false) => bad += 1,
            Err(e) => panic!("{e}"),
        }
    }
    assert!(good > 40 && bad > 60, "{good} good and {bad} bad files");
}

/// The check of one file: its bytes read as its meaning line and are
/// written back, or are refused by the name the line gives, leaving a
/// cursor's reader where it was. Gives whether the file is a good one, or
/// what is wrong with it.
fn check(name: &str, line: &str, bytes: &[u8]) -> Result<bool, String> {
    let (form, refused) = form_of(line);
    if !["frame", "raft-frame", "raft", "hello", "ping", "ask", "answer", "sub", "snap", "delta", "end", "credit"]
        .contains(&form)
    {
        return Err(format!("{name}: the form `{form}`"));
    }
    match refused {
        None => {
            if name.starts_with("bad-") {
                return Err(format!("{name}: a bad file with a meaning"));
            }
            let (read_line, back) = read(form, bytes).map_err(|e| format!("{name}: refused as {e:?}"))?;
            if read_line != line {
                return Err(format!("{name}: the bytes are read as another meaning:\n{read_line}\n{line}"));
            }
            if back != bytes {
                return Err(format!("{name}: what was read is written as other bytes"));
            }
            if form != "frame" && !read_line.starts_with(&format!("{{\"form\":\"{form}\"")) {
                return Err(format!("{name}: another verb"));
            }
            Ok(true)
        }
        Some(why) => {
            if !name.starts_with("bad-") {
                return Err(format!("{name}: a refusal in a good file"));
            }
            let got = read(form, bytes).map(|_| ()).map_err(|e| format!("{e:?}"));
            if got != Err(why.to_string()) {
                return Err(format!("{name}: the bytes are not refused by that name, but {got:?}"));
            }
            Ok(false)
        }
    }
}

#[test]
fn every_link_file_has_a_case_and_every_case_a_file() {
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| is_link(name))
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
    let text = fs::read_to_string(golden_dir().join("msg-answer-hint.txt")).unwrap();
    let (line, bytes) = (meaning_of("msg-answer-hint", &text), bytes_of("msg-answer-hint", &text));
    assert_eq!(check("msg-answer-hint", line, &bytes), Ok(true));
    let off = line.replace("\"leader\":\"1\"", "\"leader\":\"2\"");
    assert_ne!(off, line);
    assert!(check("msg-answer-hint", &off, &bytes).is_err());
    for i in 0..bytes.len() {
        let mut b = bytes.clone();
        b[i] ^= 1;
        assert!(check("msg-answer-hint", line, &b).is_err(), "byte {i}");
    }
    assert!(check("bad-msg-answer-hint", line, &bytes).is_err());
    let text = fs::read_to_string(golden_dir().join("bad-msg-answer-leader.txt")).unwrap();
    let (line, bytes) = (meaning_of("bad-msg-answer-leader", &text), bytes_of("bad-msg-answer-leader", &text));
    assert_eq!(check("bad-msg-answer-leader", line, &bytes), Ok(false));
    assert!(check("bad-msg-answer-leader", &line.replace("BadCode", "BadLayout"), &bytes).is_err());
    assert!(check("msg-answer-leader", line, &bytes).is_err());
    assert_eq!(form_of("{\"form\":\"sub\",\"refused\":\"BadCode\"}"), ("sub", Some("BadCode")));
}

/// A directory's own `HELLO` and its caller's (SHAPES 7.3), as
/// `Hello::directory` and `Hello::caller` make them, byte for byte as the
/// golden files.
#[test]
fn the_directory_hellos_are_made_as_the_golden_files() {
    for (name, own) in [("msg-hello-directory", true), ("msg-hello-directory-caller", false)] {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let bytes = bytes_of(name, &text);
        let h = link::hello(&bytes[6..]).unwrap();
        let made = if own {
            Hello::directory(h.version, h.nonce)
        } else {
            Hello::caller(h.project, h.version, h.member, h.disk, h.nonce)
        };
        let mut out = Vec::new();
        put_hello(&mut out, &Hello { lowest: h.lowest, hashes: h.hashes, ..made }).unwrap();
        assert_eq!(out, bytes, "{name}");
    }
}
