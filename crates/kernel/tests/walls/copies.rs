//! A change is copied from its ask once (CP2, DESIGN 5.5), by `wire`'s
//! record writer in `batch.rs`. The take's files (`TAKE_FILES`: the
//! judge's, a call's take, the open batch and the tail) name a word that
//! copies bytes or makes a buffer to copy them into (`COPY_WORDS`) only
//! at the sites `COPY_SITES` lists, each
//! with how many times and why it makes no second copy. So a change
//! copied first into a buffer of its own, which the tally's counters
//! cannot see, turns the scan red. It cannot see a copy made through a
//! call it does not name.

use std::fs;
use std::path::Path;

use scan::{is_ident, shipped, Line};

/// The files the take runs an ask's change through (CP2): the judge and the
/// files it is split into (`end_value.rs`, `reckon.rs`, `rowless.rs`,
/// `warm.rs`, `whole.rs`), the open batch it writes each record into, and
/// the tail, whose row holds where the change's path and value sit in the
/// batch, never their bytes.
/// A call's take (`calls.rs`) is one too: a call holds no change, and its
/// take record copies its row key once, by the same writer. So is a step
/// (`step.rs`): it hands each write to the judge as an ask of one write,
/// read in place, and copies none of its bytes. So is the check for
/// a live run (`run_stream.rs`): it reads an ask's row key in place, and
/// copies only the partition's name of a call taken. The walk of the log
/// end (`shape.rs`) reads a key's records in the batches, folding them into
/// buffers of its own to read, never into the batch, and the seal's
/// expiries (`expiry.rs`) write records that hold a row key and no change,
/// and the side tables (`side.rs`) the judge sets a row's ends and tie in
/// hold numbers: all three are listed so a new site is seen. `group.rs`
/// only hands the asks on; every other file gets from the judge a key, a
/// hash or numbers, never the change.
const TAKE_FILES: [&str; 14] = [
    "batch.rs",
    "calls.rs",
    "end_value.rs",
    "expiry.rs",
    "judge.rs",
    "reckon.rs",
    "rowless.rs",
    "run_stream.rs",
    "shape.rs",
    "side.rs",
    "step.rs",
    "tail.rs",
    "warm.rs",
    "whole.rs",
];

/// Words that copy bytes, or make or fill a buffer to copy them into: a
/// call that copies a slice, a collection built, a value pushed, a type
/// that holds a buffer, a conversion that may build one, and the kernel's
/// own `put` and `pack`. Every word that starts `put_`, `wire`'s writers,
/// is one too.
const COPY_WORDS: [&str; 37] = [
    "to_vec",
    "to_owned",
    "into_owned",
    "to_string",
    "format",
    "String",
    "Box",
    "Vec",
    "vec",
    "VecDeque",
    "extend",
    "extend_from_slice",
    "extend_from_within",
    "copy_from_slice",
    "clone_from_slice",
    "clone_from",
    "copy_within",
    "clone",
    "cloned",
    "copied",
    "collect",
    "concat",
    "join",
    "repeat",
    "push",
    "insert",
    "resize",
    "append",
    "splice",
    "into",
    "try_into",
    "From",
    "Into",
    "put",
    "pack",
    "set_at",
    "set_each",
];

/// Each copy word the take's files name: the file, the word, how many
/// times, and why none of them is a second copy of a change. A word named
/// more or fewer times than this, or one not listed, turns the scan red, so
/// a new copy is seen, and is given its reason here or taken out.
const COPY_SITES: [(&str, &str, usize, &str); 99] = [
    ("batch.rs", "Vec", 3, "the open batch's bytes, brought in and held, and the steps that looked, numbers"),
    ("batch.rs", "vec", 1, "the path that brings `Vec` in"),
    ("batch.rs", "put", 1, "`Open::put` itself, which writes one record"),
    ("batch.rs", "put_change_record", 2, "the one copy of a change, brought in and called"),
    (
        "batch.rs",
        "put_set_record",
        2,
        "an op's record, brought in and called: it copies the change's key once, and the \
         result the judge made, never the operand",
    ),
    (
        "batch.rs",
        "put_change_record_ending",
        2,
        "a whole-row set's record with a ttl, brought in and called: the one copy of its \
         change, as `put_change_record`'s, and the row's end after it, a number",
    ),
    (
        "batch.rs",
        "put_set_record_ending",
        2,
        "a whole-row set's record with a ttl whose value the judge gave apart (an op's, a merge's or a touch's), \
         brought in and called: as `put_set_record`'s, and the row's end after it, a number",
    ),
    (
        "batch.rs",
        "put_expiry_record",
        2,
        "an expiry record, brought in and called: it copies a row key once, and holds no \
         change, only its numbers, a path of one byte and the reason",
    ),
    ("batch.rs", "put_outcome_record", 2, "a record with no change, which copies its row key, brought in and called"),
    ("batch.rs", "put_more", 1, "`Open::put_more` itself, which writes one record, a write's first under a lock or a tied one"),
    (
        "batch.rs",
        "put_change_record_more",
        3,
        "a write's first record under a lock, brought in and called with and without the row's end: the one copy of \
         its change, as `put_change_record`'s, and the lock's name and token after it, no change's bytes",
    ),
    (
        "batch.rs",
        "put_set_record_more",
        3,
        "the same for a value the judge gave apart, brought in and called with and without the row's end: as \
         `put_set_record`'s, and the lock after it",
    ),
    (
        "batch.rs",
        "put_outcome_record_locked",
        2,
        "a remove of nothing under a lock, brought in and called: as `put_outcome_record`'s, and the lock after it",
    ),
    (
        "batch.rs",
        "put_mark_record",
        2,
        "a bare mark, which copies no change and no key, only its numbers and slot, brought in and called",
    ),
    (
        "batch.rs",
        "put_u32",
        2,
        "the seal's checksum, brought in and written after the records: four bytes, not a change",
    ),
    (
        "batch.rs",
        "put_system",
        1,
        "`Group::put_system` itself, the home group's first entry (spec/HEAL.md 2.3): system records, no change",
    ),
    (
        "batch.rs",
        "extend_from_slice",
        1,
        "the first entry's system records into the empty open batch, once in a group's life: no change",
    ),
    (
        "calls.rs",
        "Vec",
        6,
        "brought in; the value kept for an end that waits; the running calls; the list of such buffers that no call \
         holds; and the names of the running calls' partitions",
    ),
    ("calls.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "calls.rs",
        "push",
        5,
        "a running call, a call handed up, the `unknown` of a loss and of a drop, and a value's buffer given back: \
         tokens and numbers",
    ),
    (
        "calls.rs",
        "extend_from_slice",
        1,
        "the value of an end that waits, kept until its commit: a call's return value or its refusal's reason, \
         never a change",
    ),
    (
        "calls.rs",
        "put",
        1,
        "the take record into the open batch, which copies the call's row key: a call holds no change",
    ),
    (
        "calls.rs",
        "copy_within",
        1,
        "the name of a running call's partition moved down when a call before it leaves: a row key's first step, \
         never a change",
    ),
    ("expiry.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "expiry.rs",
        "Vec",
        4,
        "brought in; the buffer a row's key is copied into for its expiry record, and the room a key kept in the \
         big table is read into: a key, never a change; the places whose pairs a rebuild of the heap drops: numbers",
    ),
    (
        "expiry.rs",
        "put",
        1,
        "the expiry record into the open batch: a record that copies a row key and no change",
    ),
    ("expiry.rs", "put_end", 1, "a row's ends cleared in the side table as its expiry record is written: numbers"),
    ("expiry.rs", "put_overlay", 1, "an overlay key's end cleared as its expiry record is written: a number"),
    (
        "expiry.rs",
        "push",
        3,
        "an end and its row into the heap, as it is put, or as it is made again, and a place whose pair it drops: \
         numbers",
    ),
    ("expiry.rs", "extend", 1, "the heap made again from the side table's ends: numbers"),
    (
        "expiry.rs",
        "extend_from_slice",
        2,
        "the key of a row that goes, from its place or from the overlay, into the expiry's own buffer, which the \
         record writer copies once into the batch: a key, not a change, copied so the batch may be borrowed",
    ),
    (
        "end_value.rs",
        "extend_from_slice",
        1,
        "a touch's value, read at the log end, into the judge's room, which the record writer copies once into the \
         batch: a touch holds no value, so this is no copy of an ask's change, but the row's value is copied twice \
         (spec/SURFACE.md 5.13)",
    ),
    (
        "end_value.rs",
        "set_at",
        2,
        "brought in and called: the row after an op's result, made only to measure it when it might pass 64 MiB \
         (`writer-judging.8`), into the judge's own room, never into the batch",
    ),
    (
        "end_value.rs",
        "set_each",
        2,
        "brought in and called: the row after a merge's keys, made only to measure it when it might pass 64 MiB \
         (`writer-judging.8`), into the judge's own room, never into the batch",
    ),
    (
        "judge.rs",
        "push",
        15,
        "the step's answers and judgements, which hold numbers; the tail rows of a record and of a session's end, \
         which hold numbers and where the change sits in the batch; and what a batch's item changed and gave \
         (`whole.rs`): log-end facts and versions, numbers and at most 9 bytes each",
    ),
    (
        "judge.rs",
        "put",
        10,
        "records into the open batch, one an ask (a take, an op's or a given set, one with an end, a logged refusal, \
         a session's end, a remove of nothing, a bare mark), and a new key into the overlay and its entry into the \
         key index",
    ),
    ("judge.rs", "put_end", 1, "a row's two ends set in the side table as a write moves them: numbers"),
    ("judge.rs", "put_overlay", 1, "an overlay key's end set as a write moves it: a number"),
    (
        "judge.rs",
        "put_number",
        2,
        "an op's result, brought in and called: a number of at most 9 bytes made from the bits the judge worked out, \
         into the judge's own room, which the record and the tail row copy: no change's bytes",
    ),
    (
        "judge.rs",
        "put_under",
        2,
        "the judge's own `put_under`, defined and called: a take's first record under a lock or tied, through `put_more`",
    ),
    (
        "judge.rs",
        "put_more",
        2,
        "records into the open batch under a lock or tied, one an ask: a take's first (in `put_under`) and a remove \
         of nothing's",
    ),
    ("judge.rs", "pack", 1, "the row key packed into words on the stack, to compare: the key, not the change"),
    (
        "judge.rs",
        "repeat",
        3,
        "the judge's own `repeat`, for an ask at or below its mark, defined and called for a write and for a bare mark",
    ),
    ("run_stream.rs", "Vec", 2, "brought in, and the buffer of the running calls' partition names a name is put into"),
    ("run_stream.rs", "vec", 1, "the path that brings `Vec` in"),
    ("run_stream.rs", "push", 1, "the tag of a taken call's partition name: a byte"),
    (
        "run_stream.rs",
        "extend_from_slice",
        1,
        "the payload of a taken call's partition name, the first step of its row key: a call holds no change, \
         and a write's key is only compared",
    ),
    ("shape.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "shape.rs",
        "VecDeque",
        2,
        "brought in, and the index's links: beside each row it holds, the row before of its key, its key's code \
         and its batch's number, pushed at the back as a row is indexed and let go at the front as it is applied: \
         numbers, no change's bytes",
    ),
    (
        "shape.rs",
        "Vec",
        11,
        "brought in; the index's open table, the read's chain, the kept folds, each one's value, the spare buffers \
         (a list of them, each a `Vec`), the fold's second buffer, the table made again twice the size, a new \
         spare buffer made with it, and the type a buffer's room is read from: numbers, and buffers a read folds \
         into",
    ),
    (
        "shape.rs",
        "push",
        5,
        "a row onto the read's chain, a kept fold into its list, a let-go fold's buffer onto the spares, twice \
         (the index made again, and a key let go as its rows are applied), and a new spare buffer made as the \
         table grows: numbers and buffers, no change's bytes",
    ),
    (
        "shape.rs",
        "extend_from_slice",
        2,
        "a read's start value, the applied row, and a whole-row record's value met by the fold: a read of the log \
         end at the judge (DESIGN 2.5), never into the batch, so no second copy of the take; its room is CP1's",
    ),
    ("shape.rs", "resize", 1, "the open table made again twice the size, with empty slots"),
    ("shape.rs", "set_at", 2, "the read's fold of a field write, brought in and called"),
    (
        "shape.rs",
        "set_each",
        2,
        "the read's fold of a run of field sets one step deep, a merge's, in one pass into the fold's second \
         buffer (spec/SURFACE.md 5.12), brought in and called",
    ),
    ("step.rs", "vec", 1, "the path that brings `Vec` in"),
    ("step.rs", "Vec", 3, "brought in, and the room a row is written to: the answer's own, or a look's for a check"),
    (
        "step.rs",
        "push",
        9,
        "the step's answer: whether it stands, a refusal's place and code, a row's kind; and a watched slot: numbers",
    ),
    (
        "step.rs",
        "put_varint",
        4,
        "brought in, and a refusal's place, a partition's count of rows and the steps left of a place's path written",
    ),
    ("step.rs", "put_position", 3, "brought in, and a refusal's version and a row's"),
    ("step.rs", "put_row", 4, "a row a step or a check looks at, written into the answer: defined and called"),
    ("step.rs", "put_whole", 1, "defined: `put_row` of a whole row, as a check reads it"),
    (
        "step.rs",
        "extend_from_slice",
        4,
        "into the answer, never the batch: an op's result, at most 9 bytes, and what the step looked at, a row's key \
         in a partition, and a row's value at the log end or what a place in it holds",
    ),
    ("step.rs", "pack", 1, "a looked row's key packed into words on the stack, to find its end"),
    (
        "tail.rs",
        "VecDeque",
        10,
        "the tail rows and batch rows, brought in, held, and read by three helpers; the results ops made whose \
         answers wait, held and taken out by two helpers (the first entry, then a search); and the place of each \
         list that waits, in the order put",
    ),
    (
        "tail.rs",
        "copy_from_slice",
        3,
        "an op's result, at most 9 bytes, kept with its answer until the commit: a number the judge made, \
         not a change's bytes; and the key of a batch's list written into a result's room and \
         read out of it, 8 bytes",
    ),
    (
        "tail.rs",
        "Vec",
        4,
        "the rests, brought in and held, and the room a drop builds them again in; and the lists of client \
          batches' answers that wait, in one buffer",
    ),
    (
        "tail.rs",
        "put",
        2,
        "a client batch's answer list kept until its commit, defined and called: versions \
         and op results the judge made, never a change",
    ),
    (
        "tail.rs",
        "extend_from_slice",
        1,
        "that list into the one buffer the lists that wait share, its room kept: versions and op results, never \
         a change",
    ),
    ("tail.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "tail.rs",
        "push",
        6,
        "`Tail::push` itself, which takes a tail row; an answer sent at once when nothing is left to wait for, in \
         `give` and in the two ways an end's answer goes; and a rest kept, in `hold`, in `as_call` and in the list \
         a drop builds again: tokens and numbers",
    ),
    (
        "tail.rs",
        "copy_within",
        1,
        "the lists that wait packed to the front of their one buffer, in order, once \
         the bytes let go pass theirs: versions and op results the judge made, never a change, and at most as \
         many bytes moved as were let go",
    ),
    (
        "side.rs",
        "copied",
        2,
        "a row's value read out of the table of applied values by place, the table of the log end's own, or \
         the one by overlay id: numbers, an end and its length or a session",
    ),
    (
        "side.rs",
        "insert",
        8,
        "a row's applied value into the table by place, its log end's own into the second table, and an \
         overlay key's value into the one by id: numbers",
    ),
    ("side.rs", "vec", 2, "the path that brings `Vec` in, and the second table's slots made: numbers"),
    (
        "side.rs",
        "Vec",
        3,
        "brought in; the second table's slots, and its default: a row number and a value each, numbers",
    ),
    ("side.rs", "resize", 3, "the second table made again at another size: its row numbers and values, numbers"),
    ("side.rs", "put_end", 1, "`Side::put_end` made, which sets a row's value at the log end: numbers"),
    ("side.rs", "put_overlay", 1, "`Side::put_overlay` made, which sets an overlay key's value: a number"),
    (
        "rowless.rs",
        "put",
        1,
        "a set's record into the open batch, a group's that keeps no rows: the one copy, by `Open::put`",
    ),
    ("tail.rs", "copied", 2, "a batch row read out of its deque: numbers"),
    (
        "warm.rs",
        "Vec",
        6,
        "the warming's four lists (the asks' hashes, the same sorted with their places, the finds, and in a step with \
         a bare mark the places of the asks with a key), and the rooms of an op's result and of the row measured \
         after it",
    ),
    ("warm.rs", "vec", 6, "the path that names each of those `Vec`s"),
    ("warm.rs", "extend", 1, "the places of a step's asks with a key, numbers, into the warming's last list"),
    ("warm.rs", "push", 2, "the asks' hashes and their finds into the warming's lists: numbers"),
    ("whole.rs", "vec", 1, "the path that brings `Vec` in"),
    (
        "whole.rs",
        "Vec",
        16,
        "brought in; a batch's log-end facts, stream notes and versions, kept while it is judged; its answer list, \
         and the two helpers that write one: numbers, never a change; the room of one record's key a merge or a room \
         write makes; a room write's given rows' steps, where each sits, and the keys of the rows it removes; and the \
         walk's and its closure's arguments that name two of those, which a step's look walks with too",
    ),
    (
        "whole.rs",
        "push",
        12,
        "a client batch's answer list: an array's tag for it and for each item, an item's count, and a bytes tag \
         and its length; the counts in a \
         merge's, a push's and a room write's records' keys, and where a given row's step sits; and what a batch's \
         item gave, its stream note and its version: numbers",
    ),
    ("whole.rs", "put_index", 2, "brought in, and a push's item's index as a step into the room of its key: a number"),
    ("whole.rs", "put_number", 2, "brought in, and an array's new length, a push's answer, into the judge's room"),
    ("whole.rs", "put_varint", 2, "brought in, and the list's length written"),
    ("whole.rs", "put_list", 2, "the head of a client batch's answer list, defined and called: a count"),
    ("whole.rs", "put_item", 2, "an entry of that list, defined and called: a version and an op's result"),
    ("whole.rs", "put_position", 2, "brought in, and an item's version made a position"),
    (
        "whole.rs",
        "put_step",
        3,
        "brought in and called: a merge's record's path step, one key of the operand, into the room of its key, and \
         a room write's given row's step, into its list of steps",
    ),
    (
        "whole.rs",
        "extend_from_slice",
        8,
        "an op's result the judge made, at most 9 bytes, into the answer list; and the key of a merge's, a push's or a \
         room write's record, made in a room of its own (spec/SURFACE.md 5.9): the row key of a merge or a push, \
         and the path it is written at; a set's room step and \
         its row's step; a remove's key; and a removed key's length and bytes into the walk's list. Only the key is \
         copied twice (7.3 item 23), never a value: a set's value is the ask's own bytes, given apart, which the \
         record writer copies once, as it copies a plain write's change",
    ),
    ("whole.rs", "put_end", 2, "a row's ends and its tie put back in the side tables with the batch: numbers"),
    ("whole.rs", "put_overlay", 2, "an overlay key's end and its tie put back with the batch: numbers"),
    (
        "whole.rs",
        "pack",
        1,
        "a refused item's key packed into words on the stack, to find it again once its batch is put back",
    ),
];

/// Where a file of the take names a copy word other than `COPY_SITES`
/// says, as `file: word`, with how many times and how many it should. Read
/// in its shipped code, with strings and comments blanked.
fn copy_broken(name: &str, text: &str) -> Vec<String> {
    let lines = match shipped(text) {
        Ok(lines) => lines,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for Line { bare, .. } in &lines {
        for word in bare.split(|c: char| !is_ident(c)) {
            if COPY_WORDS.contains(&word) || word.starts_with("put_") {
                match seen.iter_mut().find(|(w, _)| *w == word) {
                    Some((_, n)) => *n += 1,
                    None => seen.push((word, 1)),
                }
            }
        }
    }
    let sites: Vec<(&str, usize)> = COPY_SITES.iter().filter(|s| s.0 == name).map(|s| (s.1, s.2)).collect();
    let mut out = Vec::new();
    for &(word, n) in &seen {
        let want = sites.iter().find(|(w, _)| *w == word).map_or(0, |s| s.1);
        if n != want {
            out.push(format!("{name}: `{word}` {n} times, not {want}"));
        }
    }
    for &(word, want) in &sites {
        if !seen.iter().any(|(w, _)| *w == word) {
            out.push(format!("{name}: `{word}` 0 times, not {want}"));
        }
    }
    out
}

#[test]
fn the_take_copies_a_change_once() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut broken = Vec::new();
    for name in TAKE_FILES {
        broken.extend(copy_broken(name, &fs::read_to_string(src.join(name)).unwrap()));
    }
    assert!(
        broken.is_empty(),
        "the take names a copy COPY_SITES does not give a reason for (CP2):\n{}",
        broken.join("\n")
    );
    for (file, word, _, why) in COPY_SITES {
        assert!(TAKE_FILES.contains(&file) && !why.is_empty(), "{file}: `{word}` is no site of the take");
        assert!(COPY_WORDS.contains(&word) || word.starts_with("put_"), "{file}: `{word}` is no copy word");
    }
}

#[test]
fn the_copy_scan_can_fail() {
    // A change copied into a buffer of its own before the batch's write
    // passes the tally's counters: the batch still copies it once. The scan
    // must see each; the same text in a comment, a string or a unit test
    // module, it must not.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |name: &str| fs::read_to_string(src.join(name)).unwrap();
    let planted = |text: &str, from: &str, to: &str| {
        assert!(text.contains(from), "the plant's anchor is gone: {from}");
        text.replacen(from, to, 1)
    };
    let (judge, batch) = (read("judge.rs"), read("batch.rs"));
    let take = "self.open.put(&mut self.seq, slot, &numbers, Put::Change(&ch))";
    let write = "put_change_record(&mut self.bytes, s, &n, c);";
    let bad = [
        ("judge.rs", planted(&judge, "Put::Change(&ch)", "Put::Change(&Change::read(&ch.bytes().to_vec()))")),
        (
            "judge.rs",
            planted(
                &judge,
                take,
                &format!("self.held.clear();\n        self.held.extend_from_slice(ch.bytes());\n        {take}"),
            ),
        ),
        (
            "judge.rs",
            planted(
                &judge,
                take,
                &format!("for &b in ch.bytes() {{\n            self.held.push(b);\n        }}\n        {take}"),
            ),
        ),
        ("judge.rs", planted(&judge, take, &format!("let held: Held = ch.bytes().into();\n        {take}"))),
        ("judge.rs", planted(&judge, take, &format!("{take}\n        {take}"))),
        ("batch.rs", planted(&batch, write, &format!("let held = c.bytes().to_owned();\n                {write}"))),
        (
            "batch.rs",
            planted(&batch, write, &format!("self.bytes.extend_from_slice(c.bytes());\n                {write}")),
        ),
        (
            "batch.rs",
            planted(
                &batch,
                write,
                &format!("wire::text::put_bytes(&mut self.held, c.bytes());\n                {write}"),
            ),
        ),
        ("batch.rs", planted(&batch, write, &format!("{write}\n                {write}"))),
    ];
    for (k, (name, text)) in bad.iter().enumerate() {
        assert!(!copy_broken(name, text).is_empty(), "plant {k} in {name} not seen");
    }
    let copy = "self.bytes.extend_from_slice(c.bytes());";
    let fine = [
        planted(&batch, write, &format!("// {copy}\n                {write}")),
        planted(&batch, write, &format!("let why = \"{copy}\";\n                {write}")),
        format!("{batch}\n#[cfg(test)]\nmod tests {{\n    fn f(b: &mut Vec<u8>) {{\n        b.extend_from_slice(&[1]);\n    }}\n}}\n"),
    ];
    for (k, text) in fine.iter().enumerate() {
        assert!(
            copy_broken("batch.rs", text).is_empty(),
            "fine text {k} reported: {:?}",
            copy_broken("batch.rs", text)
        );
    }
    // A word counted where no site is listed, and a listed site gone.
    assert_eq!(copy_broken("end.rs", "let k = key.to_vec();"), ["end.rs: `to_vec` 1 times, not 0"]);
    assert_eq!(
        copy_broken("batch.rs", ""),
        [
            "batch.rs: `Vec` 0 times, not 3",
            "batch.rs: `vec` 0 times, not 1",
            "batch.rs: `put` 0 times, not 1",
            "batch.rs: `put_change_record` 0 times, not 2",
            "batch.rs: `put_set_record` 0 times, not 2",
            "batch.rs: `put_change_record_ending` 0 times, not 2",
            "batch.rs: `put_set_record_ending` 0 times, not 2",
            "batch.rs: `put_expiry_record` 0 times, not 2",
            "batch.rs: `put_outcome_record` 0 times, not 2",
            "batch.rs: `put_more` 0 times, not 1",
            "batch.rs: `put_change_record_more` 0 times, not 3",
            "batch.rs: `put_set_record_more` 0 times, not 3",
            "batch.rs: `put_outcome_record_locked` 0 times, not 2",
            "batch.rs: `put_mark_record` 0 times, not 2",
            "batch.rs: `put_u32` 0 times, not 2",
            "batch.rs: `put_system` 0 times, not 1",
            "batch.rs: `extend_from_slice` 0 times, not 1",
        ]
    );
}
