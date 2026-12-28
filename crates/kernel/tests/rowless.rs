//! A group that keeps no rows, a group of a resource opened with `rows:
//! false`, which API.md calls a stream (`stream-rows.1`; spec/SURFACE.md
//! 5.18; DESIGN 2.5, "A resource that keeps no rows"), its flag set by the
//! call Node makes at the open:
//!
//! - R1, a leader's judge: a whole-row set with no guard, op, ttl or tie is
//!   taken as a plain group takes it, a batch's, a marked write's and a bare
//!   mark's too; anything else is `no-rows`, final as any final refusal, and
//!   one past an empty batch `too-large`.
//! - R2, a leader and a follower after 10,000 keys, in steps of one record
//!   and of many: no place, no overlay row, no notice, an empty key index,
//!   a snapshot with no rows and the per-key room flat; and none after a
//!   gain's fold, a drop's or an install either. A session's end applied
//!   from bytes holds once the follower leads.
//! - R3, Node: it reads `rows` in call 8's options and in form 10's; the
//!   hub's half is in `tests/threads.rs`.
//!
//! With `stream-rows.1` off every group keeps rows, and each goes red (the
//! test at the end).

mod common;

use common::ask::{add, ask, batch, obj, op, remove, room, set, touch, v, Ask, What, DERIVER, G, O};
use common::bench::{refused, Bench, Said};
use kernel::judge::{LEFT_OUT, NO_ROWS, TOO_LARGE};
use kernel::snap::{Cut, Load, Piece, PIECE};
use kernel::{EndItem, Input, LineCall, Node, NodeIn, NodeOpts, NodeOut, TableItem, Tape, Threads};
use wire::answer::{Member, LAPSED};
use wire::batch::read;
use wire::file::Header;
use wire::record::{Body, Outcome};
use wire::snapshot::{put_snapshot, Row, Snapshot};
use wire::tape::{self, Hand};
use wire::value::Value;
use wire::{Keys, Reader};

/// The names these rows open, each founded in an earlier life, so each
/// opens at once (spec/HEAL.md 2.3, "Wired in Node and `io`").
const KNOWN: &[kernel::Known<'static>] = &[kept("orders")];

/// The id file of `name`, kept, its id the name's hash.
const fn kept(name: &'static str) -> kernel::Known<'static> {
    kernel::Known::kept(name, kernel::name_hash("shop", name))
}

/// A copy of a group that keeps no rows, told so as Node tells it at the
/// open, before anything else.
fn rowless_copy() -> Bench {
    let mut b = Bench::follower();
    b.g.keep_rows(false);
    b
}

/// The same, leading in term 1.
fn rowless() -> Bench {
    let mut b = rowless_copy();
    b.gain(1);
    b
}

/// A deriver's bare mark for output slot `slot`.
fn bare(slot: u16, number: u64) -> Ask {
    ask("", &[], What::Mark(slot)).stream(DERIVER).numbered(number).before(0)
}

/// Each record of a batch with its number and its sequence.
fn seqs(data: &[u8]) -> Vec<(u64, u64)> {
    let batch = read(data, &mut Keys::new()).expect("a sealed batch reads strictly");
    let of = |b: &Body<'_>| match *b {
        Body::Change { numbers, .. } | Body::Outcome { numbers, .. } | Body::Mark { numbers, .. } => numbers.number,
        _ => panic!("a record of a write or a mark: {b:?}"),
    };
    batch.records().map(|r| (of(&r.body), r.seq)).collect()
}

/// The log end's rows: a place's or an overlay key's.
fn end_rows(b: &Bench) -> usize {
    let mut n = 0;
    b.g.log_end(&b.c, &mut |e| n += usize::from(matches!(e, EndItem::Row { .. })));
    n
}

/// Whether a copy holds no row anywhere: no key in the index, no place or
/// overlay key at the log end (its walk reads every place given), none
/// applied, and none counted.
fn holds_no_row(b: &Bench) -> bool {
    b.g.key_index().is_empty() && end_rows(b) == 0 && b.rows().is_empty() && b.g.count() == 0
}

/// How many rows a snapshot cut of `b` holds, cut whole.
fn cut_rows(b: &Bench) -> u32 {
    let mut cut = Cut::open(&b.g);
    let mut piece = Piece::new();
    let mut rows = 0;
    loop {
        piece.clear();
        let done = cut.piece(&b.g, &b.c, PIECE, &mut piece);
        rows += piece.len();
        if done {
            return rows;
        }
    }
}

/// R1: a whole-row set, a batch of them, a deriver's marked write and a
/// bare mark are taken as on a plain group: the same answers, the same
/// records byte for byte, each answer's version its record's. The apply
/// makes no notice and no row, and the tables come out the same.
#[test]
fn r1_a_set_a_batch_a_marked_write_and_a_bare_mark_are_taken_as_a_plain_group_takes_them() {
    let asks = [
        set("x", &[], obj(&[("a", Value::Int(1))])),
        batch(&[set("y", &[], Value::Int(2)), set("z", &[], Value::Bytes(vec![1, 2]))]),
        set("x", &[], Value::Int(3)).derived(5 * 256 + 1).before(0),
        bare(1, 6 * 256 + 255),
        set("x", &[], Value::Int(4)),
    ];
    let (mut s, mut p) = (rowless(), Bench::lead(1));
    for a in &asks {
        assert_eq!(s.judge(a), p.judge(a), "{a:?}");
    }
    assert_eq!(s.waiting(), p.waiting());
    assert_eq!(s.g.open(), p.g.open(), "the records, byte for byte");
    let data = s.seal();
    assert_eq!(data, p.seal(), "the batch, byte for byte");
    let (i, j) = (s.place(), p.place());
    let sent = s.commit(i);
    assert_eq!(sent, p.commit(j));
    assert_eq!(sent.len(), 5, "an answer an ask: {sent:?}");
    let seqs = seqs(&data);
    assert_eq!(seqs.len(), 6, "five writes and a bare mark");
    for said in &sent {
        assert_eq!(said.code, 0, "{said:?}");
        if let Some(version) = said.version {
            assert_eq!(seqs.iter().rfind(|r| r.0 == said.ask).map(|r| r.1), Some(version), "{said:?}");
        }
    }
    assert_eq!((s.apply(i), s.rows()), (0, Vec::new()), "no notice and no row");
    assert_ne!(p.apply(j), 0, "a plain group's apply makes notices");
    assert_eq!(s.table(), p.table(), "the slots' sequences, the stream table and the writer time");
    assert!(holds_no_row(&s));
}

/// R1: anything but a whole-row set with no guard, op, ttl or tie is
/// `no-rows`, a final refusal whose first send leaves no record, though a
/// plain group's copy of the row is there to read: a remove, a field
/// write, each guard, each op, a touch with and without a ttl, a ttl, a
/// tie, a room write and a batch holding one such item. What any group
/// leaves out by the form alone (an insert, a set at an order step) is
/// left out first (DESIGN 2.5, step 6's first row).
#[test]
fn r1_anything_else_is_no_rows_final_with_no_record_on_a_first_send() {
    let one = || Value::Int(1);
    let cases: Vec<(&str, Ask)> = vec![
        ("a remove", remove("x", &[])),
        ("a field remove", remove("x", &["a"])),
        ("a field write", set("x", &["a"], one())),
        ("a version guard", set("x", &[], one()).guard(G::Version(1))),
        ("absent", set("x", &[], one()).guard(G::Absent)),
        ("present", set("x", &[], one()).guard(G::Present)),
        ("equals", set("x", &[], one()).guard(G::Equals(one()))),
        ("expired", set("x", &[], one()).guard(G::Expired)),
        ("a lock", set("x", &[], one()).under("l", v(1))),
        ("add", add("x", &["n"], one())),
        ("max", op("x", &["n"], O::Max, one())),
        ("min", op("x", &["n"], O::Min, one())),
        ("bounded", op("x", &["n"], O::Bounded(Some(Value::Int(0)), None), one())),
        ("merge", op("x", &[], O::Merge, obj(&[("b", one())]))),
        ("a touch", touch("x", 100)),
        ("a touch with no ttl", touch("x", 0)),
        ("a ttl", set("x", &[], one()).ttl(5_000)),
        ("a tie", set("x", &[], one()).stream(0x51).tied()),
        ("a room write", room(Some(obj(&[("x", one())])))),
        ("a room's remove", room(None)),
        ("a batch with a field write", batch(&[set("x", &[], one()), set("y", &["a"], one())])),
        ("a batch with a remove", batch(&[set("y", &[], one()), remove("x", &[])])),
        ("a batch with a guard", batch(&[set("y", &[], one()), set("z", &[], one()).guard(G::Absent)])),
    ];
    for (what, a) in cases {
        let mut s = rowless();
        s.ask(set("x", &[], obj(&[("a", one()), ("n", one())])));
        s.through();
        let n = s.ask(a);
        assert_eq!((s.answer(n), s.count()), (refused(n, NO_ROWS), 0), "{what}");
        assert!(holds_no_row(&s), "{what}");
    }
    for (what, a) in
        [("an insert", ask("x", &[], What::Insert(one()))), ("a set at an order step", ask("x", &[], What::At(one())))]
    {
        let mut s = rowless();
        let n = s.ask(a);
        assert_eq!((s.answer(n), s.count()), (refused(n, LEFT_OUT), 0), "{what}");
    }
}

/// The code of the open batch's one record, a refusal outcome.
fn outcome(s: &Bench) -> u8 {
    let (bytes, count) = s.g.open();
    assert_eq!(count, 1, "one record");
    let rec = Reader::new(bytes).record(&mut Keys::new()).expect("the record reads strictly");
    match rec.body {
        Body::Outcome { outcome: Outcome::Refusal(code), .. } => code,
        b => panic!("an outcome record: {b:?}"),
    }
}

/// R1: a resend's `no-rows` is an outcome record with the code, and so is
/// a deriver's marked write's on its first send (`client-sessions.7`,
/// `srchi-marks.6`); a batch's resend is refused whole, by one. A repeat
/// of a taken set is answered from the stream table: its kept answer, no
/// second record.
#[test]
fn r1_a_resend_s_no_rows_and_a_marked_write_s_are_logged_and_a_repeat_is_answered_from_the_table() {
    for (what, a) in [
        ("a resend of a remove", remove("x", &[]).again(1, 1)),
        ("a resend of a field write", set("x", &["a"], Value::Int(1)).again(1, 2)),
        ("a resend of a batch", batch(&[set("x", &[], Value::Int(1)), remove("y", &[])]).again(1, 1)),
        ("a marked field write", set("x", &["a"], Value::Int(1)).derived(5 * 256 + 1).before(0)),
    ] {
        let mut s = rowless();
        let n = s.ask(a);
        assert_eq!(outcome(&s), NO_ROWS, "{what}");
        let sent = s.through();
        assert_eq!(sent.iter().map(|a| (a.ask, a.code)).collect::<Vec<_>>(), [(n, NO_ROWS)], "{what}");
        assert!(holds_no_row(&s), "{what}");
    }
    let mut s = rowless();
    let n = s.ask(set("x", &[], Value::Int(1)));
    let sent = s.through();
    let again = s.judge(&set("x", &[], Value::Int(1)).again(n, 1));
    assert_eq!(again, [Said { copy: 1, link: 4, ..sent[0].clone() }], "the kept answer, at once");
    assert_eq!(s.count(), 0, "no second record");
}

/// R1: a whole-row set no empty batch could hold is `too-large`, as on a
/// plain group (`writer-judging.8`): a first send's leaves no record, a
/// resend's is an outcome record with the code.
#[test]
fn r1_a_set_past_an_empty_batch_s_room_is_too_large() {
    let large = || set("x", &[], Value::Bytes(vec![7; 1 << 20]));
    let mut s = rowless();
    s.ask(set("y", &[], Value::Int(1)));
    s.through();
    let n = s.ask(large());
    assert_eq!((s.answer(n), s.count()), (refused(n, TOO_LARGE), 0), "a first send's: no record");
    let n = s.ask(large().again(n, 1));
    assert_eq!(outcome(&s), TOO_LARGE, "a resend's is logged");
    let sent = s.through();
    assert_eq!(sent.iter().map(|a| (a.ask, a.code)).collect::<Vec<_>>(), [(n, TOO_LARGE)]);
    assert!(holds_no_row(&s));
}

/// R2: a leader and its follower, after 10,000 distinct keys in a mix of
/// sets, batches, marked writes, bare marks and a refusal now and then,
/// and no remove, in steps of one ask to 96, so that some batches hold one
/// record: no place, no overlay row, no notice, an empty key index, no row
/// counted and a snapshot with no rows, on both, the follower checked and
/// its tables matched to the leader's after each step; the per-key room
/// is what it was after the first 1,000 keys.
#[test]
fn r2_ten_thousand_keys_make_no_place_on_a_leader_or_a_follower() {
    let mut on = [rowless(), rowless_copy()];
    let mut marks = 5 * 256;
    #[cfg(feature = "tally")]
    let mut first = None;
    let mut k = 0u32;
    // Each step's size: one ask, a whole-row set and so one record, in
    // two steps of every four.
    for (step, n) in (0u32..).zip([1u32, 2, 1, 96].into_iter().cycle().take(400)) {
        let mut asks = Vec::new();
        for i in 0..n {
            let row = format!("k{k}");
            let value = Value::Int(i32::try_from(k).unwrap());
            asks.push(match if n == 1 { 4 } else { i % 25 } {
                0 => batch(&[set(&row, &[], value.clone()), set(&format!("{row}b"), &[], value)]),
                1 => {
                    marks += 256;
                    set(&row, &[], value).derived(marks + 1).before(0)
                }
                2 => {
                    marks += 256;
                    bare(1, marks + 255)
                }
                3 => set(&row, &["a"], value),
                _ => set(&row, &[], value),
            });
            k += 1;
        }
        on[0].asks(&asks);
        on[0].seal();
        let index = on[0].place();
        let entry = on[0].log.last().unwrap().clone();
        on[1].log.push(entry);
        on[0].commit(index);
        for b in &mut on {
            assert_eq!(b.apply(index), 0, "no notice, step {step}");
        }
        assert!(holds_no_row(&on[1]), "the follower holds no row, step {step} of {n} asks");
        assert_eq!(on[0].table(), on[1].table(), "the tables agree, step {step}");
        #[cfg(feature = "tally")]
        if k == 1_000 {
            first = Some(on.each_ref().map(|b| b.g.room()));
        }
    }
    assert_eq!(k, 10_000);
    for b in &on {
        assert!(holds_no_row(b), "no row");
        assert_eq!(cut_rows(b), 0, "a snapshot with no rows");
        #[cfg(feature = "tally")]
        {
            assert!(b.g.window().is_empty(), "no notice in the window");
            let t = b.g.tally().touched;
            assert_eq!(
                (t.index, t.places, t.overlay, t.big, t.window, t.saved),
                (0, 0, 0, 0, 0, 0),
                "no key read or kept"
            );
            assert!(t.seqs > 0 && t.streams > 0, "the slots' sequences and the stream table, as any group's");
        }
    }
    #[cfg(feature = "tally")]
    {
        let rooms = first.unwrap();
        for (b, was) in on.iter().zip(rooms) {
            let now = b.g.room();
            let keyed = |r: &kernel::tally::Room| (r.index, r.big, r.overlay, r.share, r.window, r.warm);
            assert_eq!(keyed(&now), keyed(&was), "the per-key room after 1,000 keys and after 10,000");
        }
    }
}

/// R2: a gain's fold of the log's tail, a drop's fold and an install make
/// no place either: the follower gains with a batch it has not applied as
/// its tail, Raft drops its next batch, and a third copy loads its
/// snapshot and applies the next entry from bytes.
#[test]
fn r2_a_gain_s_fold_a_drop_s_fold_and_an_install_make_no_place() {
    let mut on = [rowless(), rowless_copy()];
    let sets = |from: u32| (from..from + 50).map(|k| set(&format!("k{k}"), &[], Value::Int(1))).collect::<Vec<_>>();
    on[0].asks(&sets(0));
    on[0].through();
    let entry = on[0].log.last().unwrap().clone();
    on[1].log.push(entry);
    on[1].apply(1);
    on[0].asks(&sets(50));
    on[0].seal();
    on[0].place();
    let entry = on[0].log.last().unwrap().clone();
    on[1].log.push(entry);
    on[0].lose();
    // The gain folds entry 2, not applied, into the log end; the writer
    // goes on numbering where it was.
    on[1].gain(2);
    on[1].next = on[0].next;
    assert!(holds_no_row(&on[1]), "after the gain's fold");
    on[1].asks(&sets(100));
    on[1].seal();
    on[1].drop_batch(None);
    assert!(holds_no_row(&on[1]), "after the drop's fold");
    on[1].asks(&sets(150));
    let index = on[1].append();
    on[1].commit(index);
    for i in 2..=index {
        assert_eq!(on[1].apply(i), 0);
    }
    assert!(holds_no_row(&on[1]), "after the applies");
    // The install: a snapshot of the leader at its applied index.
    let l = &on[1];
    let cut = Cut::open(&l.g);
    assert_eq!(cut_rows(l), 0);
    let t = cut.tables();
    let streams = t.streams();
    let term = l.log.iter().find(|e| e.0 == cut.index()).unwrap().1;
    let s = Snapshot {
        header: Header { epoch: 1, member: [9; 16] },
        group: tape::Group { resource: l.g.opts().resource, group: l.g.opts().group },
        index: cut.index(),
        term,
        voters: &[1, 2, 3],
        learners: &[],
        cursor: t.cursor(),
        streams: &streams,
        writer_time: t.writer_time(),
        sessions: t.sessions(),
        lapsed: t.lapsed(),
        leases: t.leases(),
    };
    let mut file = Vec::new();
    put_snapshot(&mut file, &s, core::iter::empty::<Row<'_>>());
    let read = wire::snapshot::read(&file).expect("the snapshot reads");
    let mut x = rowless_copy();
    let mut load = Load::begin(&mut x.g, &read);
    let mut rows = read.rows();
    while !load.piece(&mut x.g, &mut x.c, &mut rows, PIECE) {}
    assert_eq!(load.rows(), 0);
    on[1].asks(&sets(200));
    let next = on[1].append();
    on[1].commit(next);
    x.log.push(on[1].log.last().unwrap().clone());
    assert_eq!((on[1].apply(next), x.apply(next)), (0, 0));
    assert!(holds_no_row(&x), "after the install and an apply from bytes");
    // The kept answers a snapshot carries are its own (HEAL); the slots'
    // sequences, the marks and the writer time agree.
    let tables = |b: &Bench| b.table().into_iter().filter(|t| !matches!(t, TableItem::Kept { .. })).collect::<Vec<_>>();
    assert_eq!(tables(&x), tables(&on[1]));
}

/// R2: a session's end (`client-sessions.5`): a fed session's set is
/// `lapsed`, the refusal logged as on any group; a follower never fed that
/// applies it from its bytes, beside another session's set, refuses the
/// session's next write once it leads, with no record, and holds no row.
#[test]
fn r2_a_session_s_end_applied_from_bytes_holds_once_the_follower_leads() {
    let mut on = [rowless(), rowless_copy()];
    on[0].step(Input::Lapsed { session: 1 });
    let n = on[0].ask(set("x", &[], Value::Int(1)));
    assert_eq!(outcome(&on[0]), LAPSED, "the end, logged");
    on[0].ask(set("z", &[], Value::Int(1)).stream(2).numbered(1));
    let index = on[0].append();
    on[1].log.push(on[0].log.last().unwrap().clone());
    let sent = on[0].commit(index);
    assert_eq!(sent.iter().map(|a| a.code).collect::<Vec<_>>(), [LAPSED, 0], "the end, and the other set");
    assert_eq!(sent[0], refused(n, LAPSED));
    on[1].apply(index);
    on[1].gain(2);
    on[1].next = on[0].next;
    let n = on[1].ask(set("y", &[], Value::Int(1)));
    assert_eq!((on[1].answer(n), on[1].count()), (refused(n, LAPSED), 0), "ended: no take, no second end");
    assert!(holds_no_row(&on[1]));
}

/// The cluster of R3's Node: this server and two peers.
const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: [9; 16], address: "peer:2" },
    Member { peer: 20, id: [8; 16], address: "other:3" },
];

/// A Node of `threads`, its tape and its effects.
fn node(threads: Threads) -> (Node, Tape, NodeOut) {
    common::arm();
    let o = NodeOpts {
        project: "shop",
        member: [1; 16],
        disk: [1; 16],
        seed: [7; 16],
        index_key: kernel::index::Key::FIXED,
        members: &MEMBERS,
        disks: &[],
        ids: KNOWN,
        one_box: true,
        dials: flow::Dials::default(),
        fresh_ms: 20,
        session_ms: 1_500,
        election_ms: 10,
        consensus: common::peers::DIALS,
        threads,
    };
    (Node::new(&o), Tape::new(&Header { epoch: 1, member: [1; 16] }, 1), NodeOut::default())
}

/// R3: Node reads `rows` in call 8's options and in form 10's, and nothing
/// else there: `false` makes each group it holds of the resource keep no
/// rows; `{}`, `true` or a value it does not read keeps them.
#[test]
fn r3_node_reads_rows_in_call_8_s_options_and_in_form_10_s() {
    let options = [
        (common::ask::enc(&obj(&[])), true),
        (common::ask::enc(&obj(&[("rows", Value::Bool(true))])), true),
        (common::ask::enc(&obj(&[("rows", Value::Bool(false))])), false),
        (common::ask::enc(&obj(&[("rows", Value::Bool(false)), ("other", Value::Int(1))])), false),
        (common::ask::enc(&obj(&[("other", Value::Int(1)), ("rows", Value::Bool(false))])), false),
        (common::ask::enc(&obj(&[("rows", Value::Int(0))])), true),
        (common::ask::enc(&Value::Bool(false)), true),
        (Vec::new(), true),
    ];
    for (bytes, keeps) in &options {
        let (mut n, mut tape, mut out) = node(Threads::One);
        n.step(NodeIn::Line(LineCall::Open { name: "orders", options: bytes }), &mut tape, &mut out);
        let number = out.line;
        for g in 0..2 {
            assert_eq!(n.group(number, g).map(|(g, _)| g.keeps_rows()), Some(*keeps), "call 8, group {g}, {bytes:?}");
        }
        for g in 0..2 {
            let (mut n, mut tape, mut out) = node(Threads::Group { thread: u64::from(g) });
            n.step(NodeIn::Tick { steady_ns: 1_000_000, wall_ms: 1_700_000_000_001 }, &mut tape, &mut out);
            let id = kernel::name_hash("shop", "orders");
            let open = Hand::Open { resource: 1, group: g, id, founds: false, name: "orders", options: bytes };
            n.step(NodeIn::Hand(open), &mut tape, &mut out);
            assert_eq!(n.group(1, g).map(|(g, _)| g.keeps_rows()), Some(*keeps), "form 10, group {g}, {bytes:?}");
        }
    }
}

#[cfg(feature = "switch")]
#[test]
fn stream_rows_1_switched_off_bites() {
    rule::copy::bites_each(
        "stream-rows.1",
        &[
            "r1_a_set_a_batch_a_marked_write_and_a_bare_mark_are_taken_as_a_plain_group_takes_them",
            "r1_anything_else_is_no_rows_final_with_no_record_on_a_first_send",
            "r1_a_resend_s_no_rows_and_a_marked_write_s_are_logged_and_a_repeat_is_answered_from_the_table",
            "r1_a_set_past_an_empty_batch_s_room_is_too_large",
            "r2_ten_thousand_keys_make_no_place_on_a_leader_or_a_follower",
            "r2_a_gain_s_fold_a_drop_s_fold_and_an_install_make_no_place",
            "r2_a_session_s_end_applied_from_bytes_holds_once_the_follower_leads",
            "r3_node_reads_rows_in_call_8_s_options_and_in_form_10_s",
        ],
    );
}
