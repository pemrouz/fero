//! Varints and values as spec/SHAPES.md sections 1 and 4, and the one edit
//! the probe's fold needs: set or delete one field of an object.

use std::vec::Vec;

/// A value may nest at most this deep (SHAPES 4).
pub const DEPTH: u32 = 60;

/// Value tags (SHAPES 4 and 11.2).
pub const OBJECT: u8 = 8;

/// A varint as SHAPES 1: seven bits a byte, low bits first, shortest form
/// only. Returns the number and the position after it. (As P4's.)
pub fn varint(buf: &[u8], pos: usize) -> Option<(u64, usize)> {
    let mut v = 0u64;
    let mut shift = 0u32;
    let mut i = pos;
    loop {
        let b = *buf.get(i)?;
        i += 1;
        if shift == 63 && b > 1 {
            return None;
        }
        v |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            if b == 0 && i - pos > 1 {
                return None; // not the shortest form
            }
            return Some((v, i));
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// A varint whose number must fit a `usize` (a length or a count).
pub fn size(buf: &[u8], pos: usize) -> Option<(usize, usize)> {
    let (v, p) = varint(buf, pos)?;
    Some((usize::try_from(v).ok()?, p))
}

/// Appends `v` as a varint.
pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(u8::try_from(v & 0x7f).unwrap_or(0) | 0x80);
        v >>= 7;
    }
    out.push(u8::try_from(v).unwrap_or(0));
}

/// Appends `b` as SHAPES `text` or `bytes`: its length, then the bytes.
pub fn put_text(out: &mut Vec<u8>, b: &[u8]) {
    put_varint(out, b.len() as u64);
    out.extend_from_slice(b);
}

/// The end of a `text` that starts at `pos`.
pub fn text_end(buf: &[u8], pos: usize) -> Option<(usize, usize)> {
    let (n, p) = size(buf, pos)?;
    let e = p.checked_add(n)?;
    (e <= buf.len()).then_some((p, e))
}

/// The end of the value that starts at `pos`, or `None` when it is malformed
/// or nests deeper than [`DEPTH`].
pub fn skip(buf: &[u8], pos: usize, depth: u32) -> Option<usize> {
    if depth > DEPTH {
        return None;
    }
    let tag = *buf.get(pos)?;
    let p = pos + 1;
    match tag {
        1..=4 => Some(p),
        5 => Some(varint(buf, p)?.1),
        6 => {
            let e = p.checked_add(8)?;
            (e <= buf.len()).then_some(e)
        }
        7 | 10 => Some(text_end(buf, p)?.1),
        8 => {
            let (n, mut q) = varint(buf, p)?;
            for _ in 0..n {
                q = text_end(buf, q)?.1;
                q = skip(buf, q, depth + 1)?;
            }
            Some(q)
        }
        9 => {
            let (n, mut q) = varint(buf, p)?;
            for _ in 0..n {
                q = skip(buf, q, depth + 1)?;
            }
            Some(q)
        }
        _ => None,
    }
}

/// Whether a value compares by value in JavaScript (`Object.is`): null,
/// undefined, booleans, numbers and text. Objects, arrays and bytes compare
/// by identity, so writing one is always a change.
pub fn by_value(v: &[u8]) -> bool {
    matches!(v.first(), Some(1..=7))
}

/// Where one field sits in an object's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// How many fields the object has.
    pub count: u64,
    /// Where the fields start (just after the count).
    pub body: usize,
    /// When the field is there: where its name starts, where its value
    /// starts and where its value ends.
    pub found: Option<(usize, usize, usize)>,
}

/// Finds field `name` in `obj`, the whole bytes of one object value. `None`
/// when `obj` is not exactly one well-formed object.
pub fn field(obj: &[u8], name: &[u8]) -> Option<Field> {
    if *obj.first()? != OBJECT {
        return None;
    }
    let (count, body) = varint(obj, 1)?;
    let mut q = body;
    let mut found = None;
    for _ in 0..count {
        let ks = q;
        let (s, e) = text_end(obj, q)?;
        let ve = skip(obj, e, 1)?;
        if found.is_none() && &obj[s..e] == name {
            found = Some((ks, e, ve));
        }
        q = ve;
    }
    (q == obj.len()).then_some(Field { count, body, found })
}

/// Writes into `out` the object `obj` with field `name` set to `val`. A new
/// field goes last, as a JavaScript object puts a new key that is not a
/// number. `f` is `field(obj, name)`.
pub fn with_field(obj: &[u8], f: &Field, name: &[u8], val: &[u8], out: &mut Vec<u8>) {
    match f.found {
        Some((_, vs, ve)) => {
            out.extend_from_slice(&obj[..vs]);
            out.extend_from_slice(val);
            out.extend_from_slice(&obj[ve..]);
        }
        None => {
            out.push(OBJECT);
            put_varint(out, f.count + 1);
            out.extend_from_slice(&obj[f.body..]);
            put_text(out, name);
            out.extend_from_slice(val);
        }
    }
}

/// Writes into `out` the object `obj` without the field `f` found. Returns
/// false, writing nothing, when the field is not there.
pub fn without_field(obj: &[u8], f: &Field, out: &mut Vec<u8>) -> bool {
    let Some((ks, _, ve)) = f.found else { return false };
    out.push(OBJECT);
    put_varint(out, f.count - 1);
    out.extend_from_slice(&obj[f.body..ks]);
    out.extend_from_slice(&obj[ve..]);
    true
}

/// The probe's row, as JavaScript's encoder writes `{ name: 'user', n, tags:
/// ['a', 'b'] }` (the keys in that order).
pub fn put_row(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&[OBJECT, 3, 4, b'n', b'a', b'm', b'e', 7, 4, b'u', b's', b'e', b'r', 1, b'n']);
    put_int(out, n);
    out.extend_from_slice(&[4, b't', b'a', b'g', b's', 9, 2, 7, 1, b'a', 7, 1, b'b']);
}

/// A whole number from 0 to 2^31 - 1, as tag 5 (zigzag).
pub fn put_int(out: &mut Vec<u8>, n: u32) {
    out.push(5);
    put_varint(out, u64::from(n) << 1);
}

// ── The JSON form (SHAPES question 2), for the probe's timing only ─────────

/// The end of the JSON value that starts at `pos` (no space between tokens,
/// as `JSON.stringify` writes), or `None` when it is malformed.
pub fn json_skip(b: &[u8], pos: usize, depth: u32) -> Option<usize> {
    if depth > DEPTH {
        return None;
    }
    match *b.get(pos)? {
        b'"' => {
            let mut i = pos + 1;
            loop {
                match *b.get(i)? {
                    b'"' => return Some(i + 1),
                    b'\\' => i += 2,
                    _ => i += 1,
                }
            }
        }
        b'{' | b'[' => {
            let close = if b[pos] == b'{' { b'}' } else { b']' };
            let mut i = pos + 1;
            if *b.get(i)? == close {
                return Some(i + 1);
            }
            loop {
                if close == b'}' {
                    i = json_skip(b, i, depth + 1)?; // the key
                    if *b.get(i)? != b':' {
                        return None;
                    }
                    i += 1;
                }
                i = json_skip(b, i, depth + 1)?;
                match *b.get(i)? {
                    b',' => i += 1,
                    c if c == close => return Some(i + 1),
                    _ => return None,
                }
            }
        }
        _ => {
            // A number, true, false or null: up to the next delimiter.
            let mut i = pos;
            while let Some(&c) = b.get(i) {
                if c == b',' || c == b'}' || c == b']' {
                    break;
                }
                i += 1;
            }
            (i > pos).then_some(i)
        }
    }
}

/// Where field `name` (plain ASCII, no escapes) sits in a JSON object:
/// (start of its value, end of its value), or `None` when absent.
pub fn json_field(obj: &[u8], name: &[u8]) -> Option<(usize, usize)> {
    if *obj.first()? != b'{' {
        return None;
    }
    let mut i = 1;
    if *obj.get(i)? == b'}' {
        return None;
    }
    loop {
        let ks = i;
        let ke = json_skip(obj, i, 1)?;
        if obj.get(ke) != Some(&b':') {
            return None;
        }
        let vs = ke + 1;
        let ve = json_skip(obj, vs, 1)?;
        if ke - ks == name.len() + 2 && &obj[ks + 1..ke - 1] == name {
            return Some((vs, ve));
        }
        match *obj.get(ve)? {
            b',' => i = ve + 1,
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(n: u32) -> Vec<u8> {
        let mut v = Vec::new();
        put_row(&mut v, n);
        v
    }

    #[test]
    fn a_row_skips_whole() {
        let r = row(300);
        assert_eq!(skip(&r, 0, 0), Some(r.len()));
        assert_eq!(skip(&r[..r.len() - 1], 0, 0), None);
    }

    #[test]
    fn a_field_is_found_set_and_deleted() {
        let r = row(7);
        let f = field(&r, b"n").unwrap();
        assert_eq!(f.count, 3);
        let (_, vs, ve) = f.found.unwrap();
        assert_eq!(&r[vs..ve], &[5, 14]);
        let mut out = Vec::new();
        let mut v = Vec::new();
        put_int(&mut v, 100_000);
        with_field(&r, &f, b"n", &v, &mut out);
        assert_eq!(out, row(100_000));
        let mut gone = Vec::new();
        assert!(without_field(&r, &f, &mut gone));
        assert_eq!(field(&gone, b"n").unwrap().found, None);
        assert_eq!(field(&gone, b"n").unwrap().count, 2);
        let mut back = Vec::new();
        with_field(&gone, &field(&gone, b"n").unwrap(), b"n", &[5, 14], &mut back);
        // A new field goes last.
        assert_eq!(field(&back, b"n").unwrap().count, 3);
        assert_eq!(skip(&back, 0, 0), Some(back.len()));
    }

    #[test]
    fn not_an_object_is_not_edited() {
        assert_eq!(field(&[5, 2], b"n"), None);
        assert_eq!(field(&[8, 1], b"n"), None); // one field promised, none there
    }

    #[test]
    fn too_deep_is_refused() {
        let mut v = Vec::new();
        for _ in 0..=DEPTH + 1 {
            v.extend_from_slice(&[9, 1]);
        }
        v.push(1);
        assert_eq!(skip(&v, 0, 0), None);
    }

    #[test]
    fn a_json_field_is_found() {
        let r = br#"{"name":"user","n":7,"tags":["a","b"]}"#;
        assert_eq!(json_field(r, b"n"), Some((19, 20)));
        assert_eq!(json_field(r, b"tags").map(|(s, e)| &r[s..e]), Some(&br#"["a","b"]"#[..]));
        assert_eq!(json_field(r, b"x"), None);
        let e = br#"{"a":"q\"x","n":12}"#;
        assert_eq!(json_field(e, b"n").map(|(s, e2)| &e[s..e2]), Some(&b"12"[..]));
    }

    /// The Rust side of SHAPES question 2: finding one field and setting it,
    /// tagged against JSON, on the probe's row and on a row of about 2 KB
    /// whose field `n` comes after a long text. Run with
    /// `cargo test --release -- --ignored --nocapture encodings`.
    #[test]
    #[ignore]
    #[allow(clippy::print_stderr, clippy::cast_precision_loss, clippy::float_arithmetic)]
    fn encodings() {
        use std::time::Instant;
        let big_body = "the quick brown fox jumps over the lazy dog ".repeat(43);
        // Tagged rows: {name, n, tags} and {id, title, body, n, score}.
        let mut small_t = Vec::new();
        put_row(&mut small_t, 123_456);
        let mut big_t = vec![OBJECT, 4];
        put_text(&mut big_t, b"id");
        big_t.push(7);
        put_text(&mut big_t, b"r12345");
        put_text(&mut big_t, b"title");
        big_t.push(7);
        put_text(&mut big_t, b"a title of about forty characters, ok");
        put_text(&mut big_t, b"body");
        big_t.push(7);
        put_text(&mut big_t, big_body.as_bytes());
        put_text(&mut big_t, b"n");
        put_int(&mut big_t, 123_456);
        let small_j = br#"{"name":"user","n":123456,"tags":["a","b"]}"#.to_vec();
        let big_j = format!(
            r#"{{"id":"r12345","title":"a title of about forty characters, ok","body":"{big_body}","n":123456}}"#
        )
        .into_bytes();
        let mut val_t = Vec::new();
        put_int(&mut val_t, 654_321);
        let val_j = b"654321".to_vec();
        let iters = 2_000_000u32;
        for (what, row_t, row_j) in [("small", &small_t, &small_j), ("2 KB", &big_t, &big_j)] {
            let mut out = Vec::with_capacity(4096);
            let t = Instant::now();
            for _ in 0..iters {
                out.clear();
                let f = field(std::hint::black_box(row_t), b"n").unwrap_or(Field { count: 0, body: 0, found: None });
                with_field(row_t, &f, b"n", &val_t, &mut out);
                std::hint::black_box(&out);
            }
            let tagged = t.elapsed().as_nanos() as f64 / f64::from(iters);
            let t = Instant::now();
            for _ in 0..iters {
                out.clear();
                if let Some((vs, ve)) = json_field(std::hint::black_box(row_j), b"n") {
                    out.extend_from_slice(&row_j[..vs]);
                    out.extend_from_slice(&val_j);
                    out.extend_from_slice(&row_j[ve..]);
                }
                std::hint::black_box(&out);
            }
            let json = t.elapsed().as_nanos() as f64 / f64::from(iters);
            eprintln!("{{\"probe\":\"p4-perf-reads\",\"mode\":\"rust-encodings\",\"row\":\"{what}\",\"bytes\":{{\"tagged\":{},\"json\":{}}},\"nsAFieldSet\":{{\"tagged\":{tagged:.1},\"json\":{json:.1}}}}}", row_t.len(), row_j.len());
        }
    }
}
