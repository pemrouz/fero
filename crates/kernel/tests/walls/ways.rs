//! Each way to a stream's layers counts the streams it hands out (PK7,
//! DESIGN 5.5). The table's streams and their spills sit in two fields
//! private to `streams.rs` (`STREAM_FIELDS`), so every function of that
//! file that names one either counts, as `STREAM_WAYS` lists, and is
//! called by the file's unit test of each way's count, or is named in
//! `STREAM_UNCOUNTED` with why it hands out no layer. So a new way that
//! counts nothing turns the scan red, and PK7's tests no longer rest on a
//! list of ways by name. It cannot see a way that counts fewer streams
//! than it hands out; the unit test checks each listed way's count. Nor
//! does it read a `{:?}` of the table, which the derived `Debug` walks
//! uncounted and which no step makes.

use std::fs;
use std::path::Path;

use scan::{lex, names, shipped, span, Joined};

/// The stream table's fields that hold its streams and their spills (PK7,
/// DESIGN 5.5). Both are private to `streams.rs`, so outside that file a
/// stream's layers, their kept answers and their spills are reached only
/// through a function of the file that names one of them.
const STREAM_FIELDS: [&str; 2] = ["list", "spills"];

/// Each function of `streams.rs` that counts the streams it hands out
/// (PK7): the type its `impl` is for, its name, and what it counts, as
/// its call of `hand` is written: one stream for a way to one stream,
/// every stream for a walk. A function that counts must be here, with this
/// count, and `streams.rs`'s unit test
/// `each_way_to_a_layer_counts_the_streams_it_hands_out` must call it, so
/// each way is listed, counted and run.
const STREAM_WAYS: [(&str, &str, &str); 12] = [
    ("Streams", "get", "1"),
    ("Streams", "layers", "1"),
    ("Streams", "stream_of", "1"),
    ("Streams", "note", "1"),
    ("Streams", "kept", "1"),
    ("Streams", "settle", "1"),
    ("Streams", "reset_end", "1"),
    ("Streams", "each", "1"),
    ("Streams", "mark", "1"),
    ("Streams", "all", "self.every()"),
    ("Streams", "reset_ends", "self.every()"),
    ("Streams", "marks_of", "self.every()"),
];

/// Each function of `streams.rs` that names a field of `STREAM_FIELDS`
/// and counts nothing, with why it hands out no stream's layers. Any other
/// such function turns the scan red, so a new way to a stream's layers
/// that counts nothing is seen, as `each` was not until the review of step
/// B9a's cuts, and a `layer_of` planted at the check of that review's
/// fixes was not either.
const STREAM_UNCOUNTED: [(&str, &str, &str); 9] = [
    ("SpillOf", "get", "a layer's spill, reached only through a `SpillOf`, which only a counted way makes"),
    ("SpillAt", "get", "a layer's spill, reached only through a `SpillAt`, which only a counted way makes"),
    ("Streams", "room", "the tally's own measure of room (CP1), built only with it: the room the spills hold, not their answers"),
    ("Streams", "new", "the empty table"),
    ("Streams", "every", "how many streams the table holds, the count of a walk"),
    (
        "Streams",
        "find",
        "its probe reads streams' names, not their layers, and counts as a find (CP3); a new stream's layers are made empty",
    ),
    ("Streams", "grow", "puts each stream's name in the doubled index again, called only by `find`"),
    (
        "Streams",
        "id_of",
        "`find`'s probe, read only: it reads streams' names, not their layers, and makes no stream; a cut's `keep` calls it",
    ),
    ("Streams", "count", "how many streams the table holds, no layer"),
];

/// Where the brackets that open at the `<` that starts `text` close, any
/// kind counted: the byte after the closing one, or the text's end.
fn after_angles(text: &str) -> usize {
    let mut depth = 0u32;
    for (k, c) in text.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return k + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// Each function with a body in `text`, bare code, as (the type of the
/// `impl` it stands in, or "" for one in none; its name; its body, from
/// its `{` to the brace that closes it). An `impl` counts as a block only
/// where an item starts, so an `impl Trait` in a return type is none; its
/// type is the one after `for`, or else the first name after its own
/// generics. A `fn` with a bracket right after it is a pointer type.
fn functions(text: &str) -> Vec<(&str, &str, &str)> {
    let words = names(text);
    let mut impls: Vec<(&str, usize, usize)> = Vec::new();
    for &(at, word) in &words {
        let item = matches!(text[..at].trim_end().chars().next_back(), None | Some('}' | ';' | ']' | '{'));
        if word != "impl" || !item {
            continue;
        }
        let Some(open) = text[at..].find('{').map(|i| at + i) else { continue };
        let head = &text[at + "impl".len()..open];
        let head = match names(head).iter().rev().find(|&&(_, w)| w == "for") {
            Some(&(i, _)) => &head[i + "for".len()..],
            None => head,
        };
        let head = head.trim_start();
        let head = if head.starts_with('<') { &head[after_angles(head)..] } else { head };
        let ty = names(head).first().map_or("", |&(_, w)| w);
        impls.push((ty, open, open + span(text, open).len()));
    }
    let mut out = Vec::new();
    for (k, &(at, word)) in words.iter().enumerate() {
        let Some(&(name_at, name)) = words.get(k + 1) else { continue };
        if word != "fn" || !text[at + "fn".len()..name_at].trim().is_empty() {
            continue;
        }
        // The body opens at the first `{` outside a bracket, unless a `;`
        // ends a declaration with none first.
        let mut depth = 0u32;
        let mut open = None;
        for (i, c) in text[name_at..].char_indices() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                '{' | ';' if depth == 0 => {
                    open = (c == '{').then_some(name_at + i);
                    break;
                }
                _ => {}
            }
        }
        let Some(open) = open else { continue };
        let ty =
            impls.iter().filter(|&&(_, s, e)| s < at && at < e).max_by_key(|&&(_, s, _)| s).map_or("", |&(t, _, _)| t);
        out.push((ty, name, span(text, open)));
    }
    out
}

/// What each call of `hand` in a function's body counts, as written, with
/// no blanks.
fn hands(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, word) in names(body) {
        let rest = &body[at + word.len()..];
        let open = at + word.len() + (rest.len() - rest.trim_start().len());
        if word == "hand" && body[open..].starts_with('(') {
            let call = span(body, open);
            out.push(call[1..call.len() - 1].split_whitespace().collect());
        }
    }
    out
}

/// Where `streams.rs` hands out a stream's layers, their kept answers or a
/// spill with no count, or with a count `STREAM_WAYS` does not give, and
/// each way its unit test of PK7's count does not call (PK7). Read in the
/// file's shipped code, with strings and comments blanked; the unit test
/// in the whole file.
fn stream_ways_broken(text: &str) -> Vec<String> {
    let (shipped, all) = match (shipped(text), lex(text)) {
        (Ok(shipped), Ok(all)) => (shipped, all),
        (Err(n), _) | (_, Err(n)) => return vec![format!("streams.rs:{n}: a string or a comment that never closes")],
    };
    let joined = Joined::new(&shipped);
    let mut out = Vec::new();
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for (ty, name, body) in functions(&joined.text) {
        let counted = hands(body);
        let reaches = names(body).iter().any(|(_, w)| STREAM_FIELDS.contains(w));
        let way = STREAM_WAYS.iter().find(|w| (w.0, w.1) == (ty, name));
        let uncounted = STREAM_UNCOUNTED.iter().any(|u| (u.0, u.1) == (ty, name));
        match way {
            Some(&(_, _, n)) if counted != [n] => {
                out.push(format!("streams.rs: `{ty}::{name}` counts {counted:?}, not [{n:?}] as STREAM_WAYS lists"));
            }
            Some(_) => {}
            None if !counted.is_empty() => {
                out.push(format!("streams.rs: `{ty}::{name}` counts {counted:?}, and STREAM_WAYS does not list it"));
            }
            None if reaches && !uncounted => out.push(format!(
                "streams.rs: `{ty}::{name}` reaches the streams or their spills and counts nothing, with no reason in STREAM_UNCOUNTED"
            )),
            None => {}
        }
        if way.is_some() || (reaches && uncounted && counted.is_empty()) {
            seen.push((ty, name));
        }
    }
    for (ty, name) in STREAM_WAYS.iter().map(|w| (w.0, w.1)).chain(STREAM_UNCOUNTED.iter().map(|u| (u.0, u.1))) {
        if !seen.contains(&(ty, name)) {
            out.push(format!("streams.rs: `{ty}::{name}` is listed, but no such function reaches the streams"));
        }
    }
    // The unit test that counts each way calls each, as `.name(` or
    // `Streams::name`.
    let whole = Joined::new(&all);
    let test = "each_way_to_a_layer_counts_the_streams_it_hands_out";
    match functions(&whole.text).into_iter().find(|f| f.1 == test) {
        None => out.push(format!("streams.rs: the unit test `{test}` is gone")),
        Some((_, _, body)) => {
            let called = names(body);
            for (_, name, _) in STREAM_WAYS {
                if !called.iter().any(|&(at, w)| w == name && (body[..at].ends_with('.') || body[..at].ends_with("::")))
                {
                    out.push(format!("streams.rs: `{test}` does not call `{name}`"));
                }
            }
        }
    }
    out
}

#[test]
fn every_way_to_a_streams_layers_counts_it() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let broken = stream_ways_broken(&fs::read_to_string(src.join("streams.rs")).unwrap());
    assert!(
        broken.is_empty(),
        "the stream table hands out a stream with no count STREAM_WAYS lists or reason STREAM_UNCOUNTED gives (PK7):\n{}",
        broken.join("\n")
    );
    for (ty, name, why) in STREAM_UNCOUNTED {
        assert!(!why.is_empty(), "`{ty}::{name}` has no reason");
    }
}

#[test]
fn the_stream_ways_scan_can_fail() {
    // A way to a stream's layers that counts nothing passes PK7's tests
    // when no test calls it: `each` did until the review of step B9a's
    // cuts, and a `layer_of`, planted at the check of that review's fixes
    // and walked at the loss, passed PK7's test and the unit test that
    // takes each listed way. The scan must see each plant; the same text
    // in a comment, a string or a unit test module, it must not.
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/streams.rs")).unwrap();
    let planted = |from: &str, to: &str| {
        assert!(text.contains(from), "the plant's anchor is gone: {from}");
        text.replacen(from, to, 1)
    };
    let walk = "    /// Every stream, in the order they were made.\n";
    let free = "/// Whether a kept answer's record has committed";
    let layer_of = "pub(crate) fn layer_of(&self, id: u32, side: Side) -> &Layer {\n        let s = &self.list[ix(id)];\n        \
                    match side {\n            Side::End => &s.end,\n            Side::Applied => &s.applied,\n        }\n    }";
    let each = "        self.hand(1);\n        let (s, spill) = (&self.list[ix(id)], SpillAt { spills: &self.spills, id, side });\n        let l = ";
    let bad = [
        // `each` as it stood before the review of B9a's cuts.
        planted(each, &each.replacen("        self.hand(1);\n", "", 1)),
        // The check's plant.
        planted(walk, &format!("    {layer_of}\n\n{walk}")),
        // A free function, a spill handed out, and a way with no count.
        planted(free, &format!("pub(crate) fn first(s: &Streams) -> Option<&Stream> {{\n    s.list.first()\n}}\n\n{free}")),
        planted(
            walk,
            &format!("    pub(crate) fn spill(&self, id: u32) -> SpillAt<'_> {{\n        SpillAt {{ spills: &self.spills, id, side: Side::End }}\n    }}\n\n{walk}"),
        ),
        planted("        self.hand(self.every());\n        for (s, spill)", "        for (s, spill)"),
        // A walk counted as one stream, and a new way counted but not listed.
        planted("        self.hand(self.every());\n        &self.list", "        self.hand(1);\n        &self.list"),
        planted(
            walk,
            &format!("    pub(crate) fn applied_mark(&self, id: u32) -> u64 {{\n        self.hand(1);\n        self.list[ix(id)].applied.mark\n    }}\n\n{walk}"),
        ),
        // The unit test no longer calls a way.
        planted("            (\"mark\", |s| assert_eq!(s.mark(2), 0), 1),\n", ""),
    ];
    for (k, text) in bad.iter().enumerate() {
        assert!(!stream_ways_broken(text).is_empty(), "plant {k} not seen");
    }
    let fine = [
        planted(walk, &format!("    /* {layer_of} */\n\n{walk}")),
        planted(walk, &format!("    const WHY: &str = \"{}\";\n\n{walk}", layer_of.replace('"', "\\\""))),
        format!("{text}\n#[cfg(test)]\nmod more {{\n    use super::*;\n\n    fn first(s: &Streams) -> &Layer {{\n        &s.list[0].end\n    }}\n}}\n"),
        // A function pointer type is no function. (An `impl` in a return
        // type, which is no block, the file holds already, in `each`.)
        planted(free, &format!("type Walk = fn(&Streams) -> u64;\n\n{free}")),
    ];
    for (k, text) in fine.iter().enumerate() {
        assert!(stream_ways_broken(text).is_empty(), "fine text {k} reported: {:?}", stream_ways_broken(text));
    }
    assert_eq!(
        stream_ways_broken(&planted(each, &each.replacen("        self.hand(1);\n", "", 1))),
        ["streams.rs: `Streams::each` counts [], not [\"1\"] as STREAM_WAYS lists"]
    );
    assert_eq!(
        stream_ways_broken(&planted(walk, &format!("    {layer_of}\n\n{walk}"))),
        [
            "streams.rs: `Streams::layer_of` reaches the streams or their spills and counts nothing, with no reason in STREAM_UNCOUNTED"
        ]
    );
}
