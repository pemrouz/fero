//! The read that encodes again (`links.5`; `src/again.rs`): its golden
//! files, the link messages' `ASK` files read through it, and a seeded loop
//! of changed asks.
//!
//! A golden file `again-*.txt` holds an `ASK` message as sent, in a form
//! the read takes; its meaning names the whole legal message it writes and
//! what the strict read says of that: `null` when it reads, else the
//! refusal's name. A file `bad-again-*.txt` holds one the read refuses,
//! and names the refusal. The legal bytes in each meaning are a link
//! message's golden file with one field changed by hand, so they do not
//! come from this crate's writers.

mod draw;
mod golden_common;

use std::fs;

use draw::Rng;
use golden_common::{bytes_of, golden_dir, json, meaning_of};
use wire::again;
use wire::ask;
use wire::frame::{begin_message, end_message, ASK};
use wire::{Keys, Reader, Refused};

/// The names of the golden files a prefix starts, sorted.
fn files(prefix: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(prefix))
        .map(|n| n.trim_end_matches(".txt").to_string())
        .collect();
    names.sort();
    names
}

/// A golden file's meaning and bytes.
fn golden(name: &str) -> (String, Vec<u8>) {
    let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
    (meaning_of(name, &text).to_string(), bytes_of(name, &text))
}

/// The one message a golden file holds: its flags and body, checked to be
/// a whole `ASK`.
fn message(name: &str, bytes: &[u8]) -> (u8, Vec<u8>) {
    let mut r = Reader::new(bytes);
    let m = r.message().unwrap_or_else(|e| panic!("{name}: not a message: {e:?}"));
    assert!(r.is_done(), "{name}: bytes after the message");
    assert_eq!(m.verb, ASK, "{name}: not an ASK");
    (m.flags, m.body.to_vec())
}

/// The whole message of an `ASK` body.
fn whole(flags: u8, body: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    let at = begin_message(&mut m, ASK, flags);
    m.extend_from_slice(body);
    end_message(&mut m, at, 0).unwrap();
    m
}

/// What the read that encodes again and the strict read after it say of a
/// body, as a meaning line.
fn meaning(flags: u8, body: &[u8]) -> String {
    let mut out = Vec::new();
    match again::ask(flags, body, &mut out) {
        Ok(()) => {
            let strict = match ask::ask(flags, &out, &mut Keys::new()) {
                Ok(_) => "null".to_string(),
                Err(e) => format!("\"{e:?}\""),
            };
            format!("{{\"form\":\"again\",\"legal\":{},\"strict\":{strict}}}", json::hex(&whole(flags, &out)))
        }
        Err(e) => format!("{{\"form\":\"again\",\"refused\":\"{e:?}\"}}"),
    }
}

/// The three refusals of the strict read that a form with one meaning
/// gives (SHAPES 1 and 4).
const ONE_MEANING: [Refused; 3] = [Refused::LongVarint, Refused::IntAsFloat, Refused::OtherNan];

#[test]
fn every_again_file_reads_as_its_meaning() {
    let (good, bad) = (files("again-"), files("bad-again-"));
    assert!(good.len() >= 30 && bad.len() >= 15, "{} good files and {} bad", good.len(), bad.len());
    let mut changed = 0;
    for name in good.iter().chain(&bad) {
        let (line, bytes) = golden(name);
        let (flags, body) = message(name, &bytes);
        assert_eq!(meaning(flags, &body), line, "{name}: the read gives another meaning");
        let mut out = Vec::new();
        if again::ask(flags, &body, &mut out).is_err() {
            assert!(name.starts_with("bad-"), "{name}: refused, but not a bad file");
            continue;
        }
        assert!(!name.starts_with("bad-"), "{name}: read, but a bad file");
        assert!(out.len() <= body.len(), "{name}: the legal form is longer than the bytes sent");
        // The legal form read again comes out the same.
        let mut again_out = Vec::new();
        again::ask(flags, &out, &mut again_out).unwrap();
        assert_eq!(again_out, out, "{name}: the legal form read again is not the same");
        // The bytes sent are kept exactly when the strict read takes them,
        // and otherwise the strict read refused one of the three forms
        // with one meaning, or a fault that stays in the legal form.
        match ask::ask(flags, &body, &mut Keys::new()) {
            Ok(_) => assert_eq!(out, body, "{name}: legal bytes were changed"),
            Err(e) => {
                assert_ne!(out, body, "{name}: refused {e:?}, and kept as sent");
                assert!(ONE_MEANING.contains(&e), "{name}: the strict read refused {e:?} before the form");
                changed += 1;
            }
        }
    }
    assert!(changed >= 25, "only {changed} files hold a form the read changes");
}

#[test]
fn every_ask_file_of_the_link_messages_reads_the_same_through_it() {
    // A good `ASK` comes out the same, byte for byte; a refused one stays
    // refused, by this read or by the strict read of what it writes, but
    // one the strict read refuses as sent for a form with one meaning,
    // which the read writes in its legal form.
    let (mut seen, mut one_meaning) = (0, 0);
    for name in files("msg-ask-").iter().chain(&files("bad-msg-ask-")) {
        let (line, bytes) = golden(name);
        let mut r = Reader::new(&bytes);
        let Ok(m) = r.message() else { continue };
        let mut out = Vec::new();
        let got = again::ask(m.flags, m.body, &mut out);
        if name.starts_with("bad-") {
            let strict = got.and_then(|()| ask::ask(m.flags, &out, &mut Keys::new()).map(|_| ()));
            let sent = ask::ask(m.flags, m.body, &mut Keys::new()).err();
            if sent.is_some_and(|e| ONE_MEANING.contains(&e)) {
                assert_eq!(got, Ok(()), "{name}: a form with one meaning ({line}), refused by the read");
                if let Err(e) = strict {
                    assert!(!ONE_MEANING.contains(&e), "{name}: its legal form still holds a form with one meaning");
                }
                one_meaning += 1;
            } else {
                assert!(strict.is_err(), "{name}: refused as sent ({line}), taken through the read");
            }
        } else {
            assert_eq!(got, Ok(()), "{name}");
            assert_eq!(out, m.body, "{name}: a legal ASK was changed");
        }
        seen += 1;
    }
    assert!(seen >= 30, "only {seen} ASK files read");
    // The call id in two bytes (field 19) is such a form: its legal form
    // reads, with the call id it said.
    assert!(one_meaning >= 1, "no ASK file holds a form with one meaning");
    let (_, bytes) = golden("bad-msg-ask-call-id-long");
    let (flags, body) = message("bad-msg-ask-call-id-long", &bytes);
    let mut out = Vec::new();
    again::ask(flags, &body, &mut out).unwrap();
    assert_eq!(ask::ask(flags, &out, &mut Keys::new()).map(|a| a.call_id), Ok(7));
    assert_eq!(out.len() + 1, body.len());
}

#[test]
fn every_op_the_strict_read_takes_goes_through_it() {
    // Over a write with an op (SHAPES 7.5 field 16), its kind made each
    // byte with nothing after it: this read refuses only what the strict
    // read refuses, by its name.
    let (flags, body) = message("msg-ask-write-op", &golden("msg-ask-write-op").1);
    let upto = &body[..body.len() - 4];
    assert_eq!(body[upto.len()..], [4, 1, 5, 0], "the file ends in its op: a min of 0");
    let mut taken = 0;
    for kind in 0..=u8::MAX {
        let b = [upto, &[kind]].concat();
        let strict = ask::ask(flags, &b, &mut Keys::new()).err();
        match again::ask(flags, &b, &mut Vec::new()) {
            Ok(()) => taken += 1,
            Err(e) => assert_eq!(Some(e), strict, "op kind {kind}"),
        }
    }
    assert!(taken >= 5, "only {taken} kinds taken");
}

#[test]
fn the_check_can_fail() {
    // The meaning check passes a file as it stands and fails it with its
    // legal bytes one bit off, with its refusal renamed, and with a byte of
    // its body flipped.
    let (line, bytes) = golden("again-float-three");
    let (flags, body) = message("again-float-three", &bytes);
    assert_eq!(meaning(flags, &body), line);
    let off = line.replacen("0506\"", "0507\"", 1);
    assert_ne!(off, line);
    assert_ne!(meaning(flags, &body), off);
    let (line, bytes) = golden("bad-again-tag-11");
    let (flags, body) = message("bad-again-tag-11", &bytes);
    assert_eq!(meaning(flags, &body), line);
    assert_ne!(meaning(flags, &body), line.replace("MustUnderstand", "BadTag"));
    let mut b = body.clone();
    // The argument's tag, four bytes from the end: tag 11 made null.
    let tag = b.len() - 4;
    assert_eq!(b[tag], 0x0b);
    b[tag] = 0x01;
    assert_ne!(meaning(flags, &b), line);
}

#[test]
fn changed_asks_keep_the_read_s_laws() {
    // Each good ASK file's body, changed: a byte set, a byte put in or
    // taken out, or a byte below 0x80 made a varint one byte too long.
    // Whatever the change, the read never panics, and when it reads:
    // what it writes is no longer than what went in, reads again the same,
    // and, when the strict read takes it, the strict read of what went in
    // took it as it was or refused one of the three forms with one meaning
    // first.
    let bodies: Vec<(u8, Vec<u8>)> =
        files("msg-ask-").iter().chain(&files("again-")).map(|name| message(name, &golden(name).1)).collect();
    let mut s = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut read, mut legal_after, mut made_legal) = (0, 0, 0);
    for _ in 0..40_000 {
        let (flags, base) = &bodies[s.index(bodies.len())];
        let mut b = base.clone();
        let at = s.index(b.len());
        match s.index(4) {
            0 => b[at] = u8::try_from(s.next() & 0xff).unwrap(),
            1 => b.insert(at, u8::try_from(s.next() & 0xff).unwrap()),
            2 => {
                b.remove(at);
            }
            _ => {
                if b[at] < 0x80 {
                    b[at] |= 0x80;
                    b.insert(at + 1, 0);
                }
            }
        }
        let mut out = Vec::new();
        if again::ask(*flags, &b, &mut out).is_err() {
            continue;
        }
        read += 1;
        assert!(out.len() <= b.len(), "longer: {b:02x?}");
        let mut twice = Vec::new();
        again::ask(*flags, &out, &mut twice).unwrap();
        assert_eq!(twice, out, "not the same read again: {b:02x?}");
        if ask::ask(*flags, &out, &mut Keys::new()).is_ok() {
            legal_after += 1;
            match ask::ask(*flags, &b, &mut Keys::new()) {
                Ok(_) => assert_eq!(out, b, "legal bytes changed: {b:02x?}"),
                Err(e) => {
                    assert!(ONE_MEANING.contains(&e), "the strict read refused {e:?} first: {b:02x?}");
                    made_legal += 1;
                }
            }
        }
    }
    // The loop meets each case, not only refusals.
    assert!(
        read > 10_000 && legal_after > 5_000 && made_legal > 1_000,
        "{read} read, {legal_after} legal, {made_legal} made legal"
    );
}
