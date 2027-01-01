//! A leader's apply from its tail rows hashes no key and reads no record
//! (CP4, DESIGN 5.5): its files (`APPLY_FILES`) name a word that does
//! either only where `HASH_READ_SITES` says, with why.

use std::fs;
use std::path::Path;

use scan::{is_ident, names, shipped, Line};

/// The files the leader's apply from tail rows runs through (CP4): the
/// door that hands the entry on, the apply and its half for a group that
/// keeps no rows, the tail rows it reads, the fold, and the tables and
/// buffers it writes, the key index, the fence table and the window among
/// them.
/// The judge's files hash each ask's key by design, and the apply reaches
/// none of them.
const APPLY_FILES: [&str; 17] = [
    "group.rs",
    "apply.rs",
    "apply/run.rs",
    "rowless.rs",
    "tail.rs",
    "fold.rs",
    "streams.rs",
    "overlay.rs",
    "index.rs",
    "place.rs",
    "big.rs",
    "chunks.rs",
    "rooms.rs",
    "seq.rs",
    "time.rs",
    "window.rs",
    "fences.rs",
];

/// Words that hash a key or read a record: the kernel's key hash and the
/// SipHash-1-3 under it, the stream table's hash of a stream and a slot
/// and the fence table's of a slot and a lock's name under the same key, `wire`'s FNV-1a, the slot's hash, `wire`'s two batch readers
/// and the walk of a read batch's records, and its reader of records,
/// changes and steps. A word counts where it is called (`read(`, or
/// `read::<` with its types named), where a function is made under it
/// (`fn read`), where a `use` brings it in, and where a path names it as
/// its last step (`Room::read`, `crate::index::hash`), so a function
/// taken as a value under another name counts too. In a file whose `use`
/// brings a word in, the word counts wherever it stands but after a `.`,
/// so `let rd = read;` counts. Elsewhere a field, a variable or a type of
/// the same name does not, since `open`, `read` and `slot` are also the
/// tail's and the tables' own names. `Reader` counts wherever it stands:
/// it is called through `Reader::new`.
const HASH_READ_WORDS: [&str; 11] =
    ["hash", "sip13", "stream_hash", "lock_hash", "fnv1a64", "slot_of", "slot", "read", "open", "records", "Reader"];

/// Each hash or read word the apply's files name: the file, the word, how
/// many times, and why none is a hash or a read on the leader's apply from
/// its tail rows. A word named more or fewer times than this, or one not
/// listed, turns the scan red, so a new hash or read is seen, and is given
/// its reason here or taken out (CP4). The counters inside the key index's
/// hash and the apply's read see a hash or a read made through them; this
/// scan sees one made around them, with `wire`'s own functions or the
/// index's free hash.
const HASH_READ_SITES: [(&str, &str, usize, &str); 18] = [
    (
        "apply.rs",
        "read",
        4,
        "`wire`'s batch read, brought in and called once, inside `Room::read`, which counts each record it reads; `Room::read` made, and called once, by the apply from bytes",
    ),
    (
        "apply.rs",
        "open",
        4,
        "`wire`'s batch open, brought in and called once, inside `Room::open`; `Room::open` made, and called once, by the apply from bytes of a batch the link's read read strictly and marked (`Input::Opened`): it runs no checksum and reads no record, and the records it then walks are counted as `records` is",
    ),
    (
        "apply.rs",
        "records",
        2,
        "the apply from bytes walks its read batch's records twice: their keys hashed first, then applied; a run's later records (spec/SURFACE.md 5.14) are read for its one pass from a copy of the second walk, which then goes on past them, so each is still read twice, but for the run's second, read once more to know a run starts, and, on a row that is not an object, each, read once more to be folded alone",
    ),
    ("apply.rs", "hash", 2, "the key index's counted hash, by the apply from bytes; and the overlay's kept hash, which moves a key's index entry with no new hash"),
    ("apply.rs", "slot", 1, "the slot from the partition's step, by the apply from bytes; the tail row carries it for the apply from tail rows"),
    ("apply.rs", "slot_of", 1, "`record-key.1`'s off form, by the apply from bytes"),
    (
        "apply.rs",
        "Reader",
        3,
        "brought in, and the field path read over its tail row's span, once, for the fold: the one read the apply from tail rows makes, of a path, not a record; and a whole-row set's end read as one number right after its value's span, only for a tail row that has one (`Kind::Ending`): a number, not a record",
    ),
    (
        "rowless.rs",
        "records",
        1,
        "the apply from bytes of a group that keeps no rows walks its read batch's records once, for its tables",
    ),
    (
        "apply/run.rs",
        "Reader",
        2,
        "brought in, and the field path read in `path_of`, of a run's later rows' paths (spec/SURFACE.md 5.14), each once as the run's one pass takes its set, or, on a row that is not an object, as each is folded alone: a path, not a record",
    ),
    (
        "chunks.rs",
        "Reader",
        2,
        "brought in, and the partition's step found in a new key of two steps as it is given its place, which no known key's record reaches: a key's first step, not a record",
    ),
    (
        "rooms.rs",
        "hash",
        2,
        "a room's hash, of its partition's step: made once as a new key of two steps is given its place, by every apply, and once as a room is read; no known key's record reaches it",
    ),
    ("overlay.rs", "hash", 1, "the hash the judge kept for an overlay key, given back, not made"),
    (
        "index.rs",
        "hash",
        3,
        "the free hash made, for the tests and the bench; and `Index::hash` made, which counts each hash and then calls the free one: the one hash of a key the kernel's code makes, called by the judge and the apply from bytes",
    ),
    (
        "index.rs",
        "sip13",
        4,
        "SipHash-1-3 made, and called once inside the free hash; and twice inside `Key::group`, which Node calls once for each group it makes, never the apply",
    ),
    (
        "index.rs",
        "stream_hash",
        1,
        "made: the stream table's keyed start, SipHash-1-3 of a stream's id and a slot, which hashes no key; called only by `streams.rs`",
    ),
    (
        "index.rs",
        "lock_hash",
        1,
        "made: the fence table's keyed start, SipHash-1-3 of a slot and a lock's name, which hashes no key; called only by `fences.rs`",
    ),
    (
        "fences.rs",
        "lock_hash",
        2,
        "brought in, and called once inside `start`, which the fence table's probe and its growth call: the judge's test and raise, a follower's apply from bytes of a record that carries a lock, and a gain's fold; the apply from tail rows holds each raise's fence number and probes no lock",
    ),
    (
        "streams.rs",
        "stream_hash",
        2,
        "brought in, and called once inside `start`, which the stream table's find and its growth call: the judge's find, a follower's apply from bytes, and a gain's and a drop's fold; the apply from tail rows holds each record's stream number and finds no stream (CP3)",
    ),
];

/// How many times each hash or read word is called, made, brought in by
/// a `use` or named by a path, in a file's shipped code, and in a file
/// whose `use` brings it in, named anywhere but after a `.`; with strings
/// and comments blanked.
fn hash_read_words(text: &str) -> Result<Vec<(&'static str, usize)>, usize> {
    let lines = shipped(text)?;
    // Each hash or read word, with the code before it and after it on its
    // line, and whether it stands in a `use`.
    let mut found: Vec<(&'static str, &str, &str, bool)> = Vec::new();
    let mut in_use = false;
    for Line { bare, .. } in &lines {
        let head = bare.trim_start();
        let head = head.strip_prefix("pub(crate) ").or_else(|| head.strip_prefix("pub ")).unwrap_or(head);
        in_use = in_use || head.starts_with("use ");
        for (start, name) in names(bare) {
            if let Some(&w) = HASH_READ_WORDS.iter().find(|w| **w == name) {
                let end = start + name.len();
                found.push((w, bare[..start].trim_end(), bare[end..].trim_start(), in_use));
            }
        }
        if bare.contains(';') {
            in_use = false;
        }
    }
    // A step on the way to a path's last name: a module, not what it holds.
    let step = |after: &str| after.starts_with("::") && !after.starts_with("::<");
    let brought: Vec<&str> = found.iter().filter(|f| f.3 && !step(f.2)).map(|f| f.0).collect();
    let mut seen: Vec<(&'static str, usize)> = Vec::new();
    for &(w, before, after, used) in &found {
        let called = after.starts_with('(') || after.starts_with("::<");
        let made = before.strip_suffix("fn").is_some_and(|b| !b.ends_with(is_ident));
        let path = before.ends_with("::") && !step(after);
        let named = brought.contains(&w) && !before.ends_with('.');
        if !(called || made || path || (used && !step(after)) || named || w == "Reader") {
            continue;
        }
        match seen.iter_mut().find(|(x, _)| *x == w) {
            Some((_, n)) => *n += 1,
            None => seen.push((w, 1)),
        }
    }
    Ok(seen)
}

/// Where a file of the apply names a hash or read word other than
/// `HASH_READ_SITES` says, as `file: word`, with how many times and how
/// many it should.
fn hash_read_broken(name: &str, text: &str) -> Vec<String> {
    let seen = match hash_read_words(text) {
        Ok(seen) => seen,
        Err(n) => return vec![format!("{name}:{n}: a string or a comment that never closes")],
    };
    let sites: Vec<(&str, usize)> = HASH_READ_SITES.iter().filter(|s| s.0 == name).map(|s| (s.1, s.2)).collect();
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

/// The CP4 scan over every file of the apply, as the source holds it, but
/// for one file whose text `plant` gives in place of its own.
fn apply_broken(plant: Option<(&str, &str)>) -> Vec<String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut broken = Vec::new();
    for name in APPLY_FILES {
        let text = match plant {
            Some((file, text)) if file == name => text.to_string(),
            _ => fs::read_to_string(src.join(name)).unwrap(),
        };
        broken.extend(hash_read_broken(name, &text));
    }
    broken
}

#[test]
fn the_apply_hashes_and_reads_only_where_named() {
    let broken = apply_broken(None);
    assert!(
        broken.is_empty(),
        "the apply names a hash or a read HASH_READ_SITES does not give a reason for (CP4):\n{}",
        broken.join("\n")
    );
    for (file, word, _, why) in HASH_READ_SITES {
        assert!(APPLY_FILES.contains(&file) && !why.is_empty(), "{file}: `{word}` is no file of the apply");
        assert!(HASH_READ_WORDS.contains(&word), "{file}: `{word}` is no hash or read word");
    }
}

#[test]
fn the_hash_and_read_scan_can_fail() {
    // A hash or a read planted in the leader's apply from tail rows with
    // `wire`'s or the index's own functions passes the counters, which sit
    // inside the kernel's counted hash and read. So does one made in a file
    // the apply runs through, as a new function of the key index that
    // calls its free hash, and one taken as a value under another name.
    // The scan, run over the apply's files with one of them planted, must
    // see each; the same text in a comment, a string or a unit test module,
    // it must not.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |name: &str| fs::read_to_string(src.join(name)).unwrap();
    let planted = |text: &str, from: &str, to: &str| {
        assert!(text.contains(from), "the plant's anchor is gone: {from}");
        text.replacen(from, to, 1)
    };
    let (apply, tail, index) = (read("apply.rs"), read("tail.rs"), read("index.rs"));
    let at = "let value = (ty == Type::Update).then(|| span(e, r.value));";
    let plant = |code: &str| planted(&apply, at, &format!("{code}\n            {at}"));
    let made = "impl Index {\n";
    let bad = [
        ("apply.rs", plant("core::hint::black_box(crate::index::hash(span(e, r.value)));")),
        (
            "apply.rs",
            plant("if let Ok(b) = read(e.data, &mut room.keys) { for rec in b.records() { core::hint::black_box(&rec.body); } }"),
        ),
        ("apply.rs", plant("core::hint::black_box(wire::slot::fnv1a64(span(e, r.value)));")),
        ("apply.rs", plant("core::hint::black_box(wire::slot::slot_of(span(e, r.path), 1));")),
        ("apply.rs", plant("core::hint::black_box(wire::batch::open(e.data, checked));")),
        ("apply.rs", plant("core::hint::black_box(Reader::new(e.data).record(&mut room.keys));")),
        ("apply.rs", plant("let whole = path.slot(1);")),
        ("apply.rs", planted(&apply, "use wire::num::ix;", "use wire::num::ix;\nuse wire::batch::read as whole;")),
        ("tail.rs", planted(&tail, "let (mut read, mut kept) = (0, 0);", "let (mut read, mut kept) = (wire::batch::read(e, k).is_ok(), 0);")),
        // A function taken as a value, then called under another name.
        ("apply.rs", plant("let rd = read;\n            core::hint::black_box(rd(e.data, &mut room.keys).is_ok());")),
        ("apply.rs", plant("let h = crate::index::hash;\n            core::hint::black_box(h(span(e, r.value)));")),
        ("apply.rs", plant("let h = Index::hash;\n            core::hint::black_box(h(index, span(e, r.value)));")),
        // A new function of the key index that hashes with no count, which
        // the apply could call by a name no list holds.
        (
            "index.rs",
            planted(&index, made, &format!("{made}    pub(crate) fn rehash(&self, key: &[u8]) -> u32 {{\n        hash(key)\n    }}\n\n")),
        ),
        ("index.rs", planted(&index, made, &format!("{made}    pub(crate) fn mix(key: &[u8]) -> u64 {{\n        fnv1a64(key)\n    }}\n\n"))),
        ("index.rs", planted(&index, made, &format!("{made}    pub(crate) fn mix(&self, key: &[u8]) -> u64 {{\n        sip13(self.key.k, key)\n    }}\n\n"))),
    ];
    for (k, (name, text)) in bad.iter().enumerate() {
        assert!(!apply_broken(Some((name, text))).is_empty(), "plant {k} in {name} not seen");
    }
    let call = "core::hint::black_box(crate::index::hash(span(e, r.value)));";
    let fine = [
        plant(&format!("// {call}")),
        plant(&format!("let why = \"{call}\";")),
        format!("{apply}\n#[cfg(test)]\nmod more {{\n    fn f(e: &[u8]) -> u32 {{\n        crate::index::hash(e)\n    }}\n}}\n"),
        // A field or a variable of a word's name, where no `use` brings in
        // a function of that name.
        plant("let slot = r.slot;\n            core::hint::black_box(slot);"),
    ];
    for (k, text) in fine.iter().enumerate() {
        assert!(
            apply_broken(Some(("apply.rs", text))).is_empty(),
            "fine text {k} reported: {:?}",
            apply_broken(Some(("apply.rs", text)))
        );
    }
    // The tail's own names are no reads: its count of rests read, its
    // open batch number.
    assert!(hash_read_broken("tail.rs", &tail).is_empty());
    // A word counted where no site is listed, and a listed site gone.
    assert_eq!(hash_read_broken("fold.rs", "let h = crate::index::hash(key);"), ["fold.rs: `hash` 1 times, not 0"]);
    assert_eq!(hash_read_broken("overlay.rs", ""), ["overlay.rs: `hash` 0 times, not 1"]);
}
