//! The link half of the guard: what `wire`'s strict readers say of a
//! message's bytes, for `world/test/link-names.test.ts` to compare with
//! what the client's codec says of the same bytes (client DESIGN 3.3,
//! "Refusals"). Each line of the input is one message in hex; each line
//! of the output is `ok` or the refusal's name.

use std::io::{self, BufRead, BufWriter, Write};

use wire::frame::{ANSWER, ASK, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::{answer, ask, flow, link, link_heal, Keys, Reader, Refused};

/// One message, its head and then its body by its verb's reader.
fn read(b: &[u8], keys: &mut Keys) -> Result<(), Refused> {
    let mut r = Reader::new(b);
    let m = r.message()?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    match m.verb {
        HELLO => link::hello(m.body).map(|_| ()),
        PING => link::ping(m.flags, m.body).map(|_| ()),
        ASK => ask::ask(m.flags, m.body, keys).map(|_| ()),
        ANSWER => answer::answer(m.flags, m.body, keys).map(|_| ()),
        SUB => flow::sub(m.flags, m.body).map(|_| ()),
        SNAP => flow::snap(m.flags, m.body, keys).map(|_| ()),
        DELTA => flow::delta(m.flags, m.body, keys).map(|_| ()),
        END => flow::end(m.flags, m.body).map(|_| ()),
        v => link_heal::read(v, m.flags, m.body).map(|_| ()),
    }
}

/// A line's bytes, or none when it is not whole bytes in hex.
fn bytes(line: &str) -> Option<Vec<u8>> {
    line.as_bytes()
        .chunks(2)
        .map(|c| match c {
            [_, _] => core::str::from_utf8(c).ok().and_then(|c| u8::from_str_radix(c, 16).ok()),
            _ => None,
        })
        .collect()
}

/// Reads every line of the input and prints what each message's read says.
pub fn names() -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    let mut keys = Keys::new();
    for line in io::stdin().lock().lines() {
        let b = bytes(&line?).ok_or(io::ErrorKind::InvalidData)?;
        match read(&b, &mut keys) {
            Ok(()) => writeln!(out, "ok")?,
            Err(why) => writeln!(out, "{why:?}")?,
        }
    }
    out.flush()
}
