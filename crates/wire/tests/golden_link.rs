//! The link messages' golden files, in `golden/`: a frame (`frame-`), a
//! whole message (`msg-`) and a cursor (`cursor-`), each also after `bad-`
//! for bytes the page makes illegal. A file's first line is `= ` and its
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

use golden_common::json::{guard, hex, num, outcome, step, steps, text, value, version};
use golden_common::{bytes_of, golden_dir, is_link, meaning_of};
use link_common::again;
use wire::answer::{self, CheckAnswer};
use wire::ask::{self, Item};
use wire::change::{Change, Step, Steps, Type};
use wire::cursor::{put_cursor, Slots};
use wire::flow;
use wire::frame::{self, begin, begin_message, end_message, seal, CAP};
use wire::link::{self, Role};
use wire::record::{Body, Record, HAS_MARK};
use wire::{Keys, Reader, Refused};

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
    "cursor-one",
    "cursor-three",
    "bad-cursor-format-2",
    "bad-cursor-empty",
    "bad-cursor-falls",
    "bad-cursor-slot-4096",
    "bad-cursor-count-4097",
    "bad-cursor-short",
    "msg-hello-client",
    "msg-hello-member",
    "bad-msg-hello-role-3",
    "bad-msg-hello-client-member",
    "bad-msg-hello-flags",
    "bad-msg-hello-trailing",
    "msg-ping",
    "msg-ping-draining-retiring",
    "msg-ping-draining",
    "msg-ping-retiring",
    "bad-msg-ping-flag-2",
    "bad-msg-ping-trailing",
    "msg-ask-write",
    "msg-ask-marked-write",
    "msg-ask-mark",
    "msg-ask-call",
    "msg-ask-call-root",
    "msg-ask-hint",
    "msg-ask-write-received",
    "bad-msg-ask-kind-3",
    "bad-msg-ask-kind-4",
    "bad-msg-ask-stage-3",
    "bad-msg-ask-write-count-2",
    "bad-msg-ask-write-path",
    "bad-msg-ask-mark-plain-stream",
    "bad-msg-ask-write-deriver-unmarked",
    "bad-msg-ask-trace-flag",
    "bad-msg-ask-trailing",
    "bad-msg-ask-call-count-1",
    "bad-msg-ask-call-no-row",
    "bad-msg-ask-call-root-number",
    "bad-msg-ask-hint-no-check",
    "bad-msg-ask-hint-resource",
    "bad-msg-ask-hint-number",
    "bad-msg-ask-hint-floor",
    "bad-msg-ask-hint-before",
    "bad-msg-ask-hint-row",
    "bad-msg-ask-hint-path",
    "bad-msg-ask-hint-count-1",
    "bad-msg-ask-call-root-floor",
    "bad-msg-ask-call-root-before",
    "bad-msg-ask-call-arg-key-twice",
    "bad-msg-ask-mark-stage-2",
    "bad-msg-ask-call-stage-1",
    "bad-msg-ask-hint-stage-1",
    "msg-answer-done",
    "msg-answer-skipped",
    "msg-answer-result",
    "msg-answer-received",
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
    "msg-answer-invalid",
    "msg-answer-schema",
    "msg-answer-wrong-cluster",
    "msg-answer-unknown",
    "msg-answer-timeout",
    "msg-answer-hint",
    "msg-answer-conflict-check",
    "bad-msg-answer-skipped-refused",
    "bad-msg-answer-version-refused",
    "bad-msg-answer-skipped-version",
    "bad-msg-answer-result-version",
    "bad-msg-answer-check-wrong-cluster",
    "bad-msg-answer-stage-3",
    "bad-msg-answer-trailing",
    "bad-msg-answer-result-key-twice",
    "bad-msg-answer-code-27",
    "bad-msg-answer-code-69",
    "bad-msg-answer-code-147",
    "bad-msg-answer-code-255",
    "bad-msg-answer-code-76",
    "bad-msg-answer-code-89",
    "bad-msg-answer-check-methods",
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
    "bad-msg-answer-groups-fall",
    "bad-msg-answer-groups-twice",
    "bad-msg-answer-leader",
    "msg-sub-cursor",
    "msg-sub-from-now",
    "msg-sub-one-read",
    "msg-sub-log",
    "bad-msg-sub-partition",
    "bad-msg-sub-selector-4",
    "bad-msg-sub-mode-3",
    "bad-msg-sub-one-read-log",
    "bad-msg-sub-key-empty",
    "bad-msg-sub-flag",
    "bad-msg-sub-cursor-twice",
    "bad-msg-sub-trailing",
    "msg-snap-whole",
    "msg-snap-first",
    "msg-snap-middle",
    "msg-snap-last",
    "bad-msg-snap-format-2",
    "bad-msg-snap-last-no-slot",
    "bad-msg-snap-row-two-values",
    "bad-msg-snap-row-no-key",
    "bad-msg-snap-flag",
    "bad-msg-snap-trailing",
    "bad-msg-snap-row-key-twice",
    "msg-delta",
    "msg-delta-one",
    "bad-msg-delta-no-slot",
    "bad-msg-delta-no-run",
    "bad-msg-delta-run-empty",
    "bad-msg-delta-record-kind-3",
    "bad-msg-delta-runs-past",
    "bad-msg-delta-trailing",
    "msg-end",
    "msg-end-backpressure",
    "msg-end-moved",
    "msg-end-expired",
    "msg-end-retry",
    "msg-end-bad-cursor",
    "msg-end-redeployed",
    "msg-end-view-too-big",
    "bad-msg-end-code-50",
    "bad-msg-end-code-0",
    "bad-msg-end-code-103",
    "bad-msg-end-code-108",
    "bad-msg-end-code-144",
    "bad-msg-end-expired-no-slot",
    "bad-msg-end-trailing",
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
    let numbers = opt(numbers, |n| {
        format!("{{\"stream\":{},\"number\":{},\"floor\":{}}}", num(n.stream), num(n.number), num(n.floor))
    });
    format!(
        "{{\"seq\":{},\"more\":{},\"numbers\":{numbers},\"mark\":{mark},\"body\":{body},\"tail\":{}}}",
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
        "{{\"resource\":{},\"version\":{},\"incarnation\":{},\"layout\":{layout},\"groups\":{groups}}}",
        hex(&c.resource),
        num(c.version),
        num(c.incarnation),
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
            let role = if h.role == Role::Member { "member" } else { "client" };
            format!(
                "{{\"form\":\"hello\",\"project\":{},\"version\":{},\"lowest\":{},\"role\":\"{role}\",\"member\":{},\"nonce\":{}}}",
                text(h.project),
                num(h.version),
                num(h.lowest),
                hex(&h.member),
                hex(&h.nonce)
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
            let items = list(a.item.map(|item| match item {
                Item::Write(w) => format!(
                    "[\"write\",{{\"change\":{},\"guard\":{},\"mark\":{}}}]",
                    change(&w.change),
                    guard(w.guard),
                    w.marked
                ),
                Item::Mark(slot) => format!("[\"mark\",{}]", num(slot)),
            }));
            let call = opt(a.call, |c| format!("{{\"method\":{},\"arg\":{}}}", text(c.method), value_of(c.arg)));
            format!(
                "{{\"form\":\"ask\",\"ask\":{},\"kind\":\"{kind}\",\"resource\":{},\"check\":{check},\"stream\":{},\"number\":{},\"floor\":{},\"copy\":{},\"time_left\":{},\"before\":{},\"stage\":{},\"rows\":{},\"path\":{},\"count\":{},\"items\":{items},\"call\":{call}}}",
                num(a.ask),
                hex(&a.resource),
                num(a.stream),
                num(a.number),
                num(a.floor),
                num(a.copy),
                num(a.time_left),
                num(a.before),
                num(a.stage),
                steps_of(a.rows),
                steps_of(a.path),
                num(a.count),
            )
        }
        frame::ANSWER => {
            let a = answer::answer(m.flags, m.body, &mut keys)?;
            format!(
                "{{\"form\":\"answer\",\"ask\":{},\"stage\":{},\"code\":{},\"version\":{},\"skipped\":{},\"retry_after\":{},\"where\":{},\"current\":{},\"reason\":{},\"result\":{},\"methods\":{},\"check\":{}}}",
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
                num(a.methods),
                opt(a.check, |c| check_answer(&c)),
            )
        }
        frame::SUB => {
            let s = flow::sub(m.body)?;
            format!(
                "{{\"form\":\"sub\",\"sub\":{},\"resource\":{},\"selector\":{},\"mode\":{},\"group\":{},\"cursor\":{},\"key\":{}}}",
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
            let rows = list(s.rows.map(|row| {
                format!(
                    "{{\"key\":{},\"version\":{},\"value\":{}}}",
                    steps_of(row.key),
                    version(row.version),
                    value_of(row.value)
                )
            }));
            format!(
                "{{\"form\":\"snap\",\"sub\":{},\"first\":{},\"last\":{},\"place\":{},\"rows\":{rows}}}",
                num(s.sub),
                s.first,
                s.last,
                opt(s.place, slots),
            )
        }
        frame::DELTA => {
            let d = flow::delta(m.body, &mut keys)?;
            let runs = list(d.runs.map(|run| {
                let records = list(run.records().map(|rec| record(&rec)));
                assert_eq!(run.records().count(), usize::try_from(run.count).unwrap());
                format!("{{\"time_step\":{},\"records\":{records}}}", num(run.time_step))
            }));
            format!("{{\"form\":\"delta\",\"sub\":{},\"touched\":{},\"runs\":{runs}}}", num(d.sub), slots(d.touched))
        }
        _ => {
            let e = flow::end(m.body)?;
            format!(
                "{{\"form\":\"end\",\"sub\":{},\"code\":{},\"where\":{},\"earliest\":{}}}",
                num(e.sub),
                num(e.code),
                opt(e.moved_to, text),
                opt(e.earliest, slots),
            )
        }
    })
}

/// A file's bytes read as `form`: its meaning line and its bytes written
/// again from what the read gave.
fn read(form: &str, bytes: &[u8]) -> Result<(String, Vec<u8>), Refused> {
    match form {
        "frame" => {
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
            Ok((format!("{{\"form\":\"frame\",\"version\":{},\"messages\":{messages}}}", num(f.head.version)), out))
        }
        "cursor" => {
            let mut r = Reader::new(bytes);
            let c = r.cursor()?;
            if !r.is_done() {
                return Err(Refused::Trailing);
            }
            let mut out = Vec::new();
            put_cursor(&mut out, &c.resource, c.incarnation, &c.slots.collect::<Vec<_>>());
            Ok((
                format!(
                    "{{\"form\":\"cursor\",\"resource\":{},\"incarnation\":{},\"slots\":{}}}",
                    hex(&c.resource),
                    num(c.incarnation),
                    slots(c.slots)
                ),
                out,
            ))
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
        let bytes = bytes_of(name, &text);
        let line = meaning_of(name, &text);
        let (form, refused) = form_of(line);
        assert!(
            ["frame", "cursor", "hello", "ping", "ask", "answer", "sub", "snap", "delta", "end"].contains(&form),
            "{name}: the form `{form}`"
        );
        match refused {
            None => {
                assert!(!name.starts_with("bad-"), "{name}: a bad file with a meaning");
                let (read_line, back) = read(form, &bytes).unwrap_or_else(|e| panic!("{name}: refused as {e:?}"));
                assert_eq!(read_line, line, "{name}: the bytes are read as another meaning");
                assert_eq!(back, bytes, "{name}: what was read is written as other bytes");
                if form != "frame" && form != "cursor" {
                    assert!(read_line.starts_with(&format!("{{\"form\":\"{form}\"")), "{name}: another verb");
                }
                good += 1;
            }
            Some(why) => {
                assert!(name.starts_with("bad-"), "{name}: a refusal in a good file");
                let got = read(form, &bytes).map(|_| ()).map_err(|e| format!("{e:?}"));
                assert_eq!(got, Err(why.to_string()), "{name}: the bytes are not refused by that name");
                if form == "cursor" {
                    let mut r = Reader::new(&bytes);
                    let _ = r.cursor();
                    assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
                }
                bad += 1;
            }
        }
    }
    assert!(good > 40 && bad > 60, "{good} good and {bad} bad files");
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
    // A meaning line one field off, and bytes one bit off, are seen.
    let text = fs::read_to_string(golden_dir().join("msg-answer-hint.txt")).unwrap();
    let bytes = bytes_of("msg-answer-hint", &text);
    let (line, back) = read("answer", &bytes).unwrap();
    assert_eq!(line, meaning_of("msg-answer-hint", &text));
    assert_ne!(line.replace("\"leader\":\"1\"", "\"leader\":\"2\""), line);
    assert_eq!(back, bytes);
    let mut b = bytes.clone();
    let last = b.len() - 1;
    b[last] = 2;
    assert_eq!(read("answer", &b).map(|_| ()), Err(Refused::BadCode));
    assert_eq!(form_of("{\"form\":\"sub\",\"refused\":\"BadCode\"}"), ("sub", Some("BadCode")));
    assert_eq!(form_of(meaning_of("msg-answer-hint", &text)).1, None);
}
