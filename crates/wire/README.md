# wire

The bytes of [SHAPES](../../spec/SHAPES.md), and nothing else. This crate
writes and reads the byte forms the page fixes: numbers and text, a
partition's slot, a version, a value, a change, a record, a batch and its
checksum, and the parts of an ask the judge reads. It also holds the edit
laws on value bytes: setting or removing a field inside a value.

It holds no state and makes no decision. The kernel decides and calls this
crate for bytes, so the rule markers live in the [kernel](../kernel), and
this crate needs no dependency at all.

The forms come in slice 1a, a few at a time, in the order of the kernel's
[design](../kernel/DESIGN.md) (section 6, stage A). Built so far:

| File | SHAPES | Holds |
|---|---|---|
| `src/num.rs` | 1 | `u16`, `u32`, `u64`, `varint` (the shortest form only), zigzag; the strict `Reader`; the one bridge to `usize` |
| `src/text.rs` | 1 | `bytes` and `text`: a length, then the bytes; text must be UTF-8 |
| `src/crc.rs` | 1, 5.3 | CRC-32/IEEE, slice-by-8, its tables built at compile time |
| `src/version.rs` | 3.1, 3.2 | a version: as a position (two varints) and as a number below 2^63; the epoch and sequence split as one constant, `SEQ_BITS` (question 7, the owner's) |
| `src/slot.rs` | 2 | a partition's slot: FNV-1a 64 over its payload, masked |
| `src/value.rs` | 1, 4 | a value: tags 1 to 5 and 7 to 10, written, read strictly (one legal form: an int within `i32`, no key twice, at most 60 deep), stepped over, walked one level at a time, compared deeply, and searched for a tag at any depth (`find_tag`, for the judge's refusal of tags 9 and 10 until B11); the float (tag 6) is refused by name until step B11 |
| `src/edit.rs` | 4 | `set_at` and `remove_at`: a field set or removed inside a value's bytes, each giving `Changed` or `Same`, by `data` 5's laws (NOTES 50) and its three edges (the kernel's design, 3.6); a step that names what a value inherits is refused |

Tags 9 and 10 (an array and bytes) came in step A3, ahead of the
design's B11, because the edits' laws need values that hold them.

Still to come: changes, records, batches and the ask's parts.

## The edits and `data` 5

A server applies a field write to a row's bytes; a client applies the
same record through `data`'s lane, to objects. Both must give the same row
(`fold-all.1`), so `src/edit.rs` copies `data` 5's `write` and `remove`:
a write that leaves the leaf as it was changes nothing (`Object.is`), so a
write of undefined to a missing field writes nothing; a remove of a field
that holds undefined removes nothing; a parent that is not an object
becomes a clean `{}`; a new key goes last. It copies two of `data` 5's
edges: a whole row that is a text spreads into keys `0`, `1`, ..., and
bytes spread into keys holding their numbers, for a step that is an index
or `length`. The third edge is a named split: below an array, `data` 5
keeps the array, and a write here makes a clean `{}` (the kernel's design,
7.2).

Names a value inherits in JavaScript are refused (`Inherited`). `data` 5
reads a step as a property, so on a prototype's name it finds a function,
or a number a getter gives, and the two sides split both ways: a write of
undefined to `toString` changes the row there, and a write of 0 to
`toString.length`, or of 3 to three bytes' `byteLength`, does not. So the
edits refuse, at any step of a write or a remove, the twelve names every
value inherits from `Object.prototype` (`names_inherited`, from the path
alone, so the judge can refuse the ask before it is logged); and, in a
write, a step below bytes that is not an index or `length`, since every
other name reads a `Uint8Array`'s prototype, which differs between
engines. Below a number or a text, the names their own prototypes add
(`toFixed`, `charAt`, ...) still split on a write of undefined; the shape
rule refuses such a parent from slice 4 (`shape-rule.2`).

`tests/edit.rs` pins each law, edge and refusal with rows written by hand
from `data` 5's code, naming the lines. Then it checks 40,000 seeded edits
against a model of `data` 5's `leafAt`, `pathCopy` and `pathDelete`, with
the array split and the refusals marked, and checks that a write's leaf
reads back as the value written.

Every read is strict. It never panics and never reads past the end: it
gives a `Refused` that names what was wrong (`PastEnd`, `LongVarint`,
`NotUtf8` and so on), and leaves the reader where it was. `tests/strict.rs`
checks this over seeded random bytes, and that an accepted read took
exactly the bytes the writer gives for what it read: a value has one legal
form.

## Golden files

`golden/*.txt` holds one case a file. Each line is hex bytes, then `#` and
the SHAPES field they hold. They are written by hand from the page's
tables, never by an encoder, so a mistake this crate's writer and reader
share still shows. `tests/golden.rs` encodes each case's meaning and
compares the bytes, and decodes the bytes and compares the meaning; a file
whose name starts `bad-` holds bytes the page makes illegal, which must be
refused by name. Every file has a case there, and every case a file. The
simulator's plain codec (step A5) and, later, the TypeScript client will
read the same files with readers of their own.

The slot's two files carry the page's check values (SHAPES 2). The
simulator's world takes its slot from the same hash, and
`crates/sim/tests/slot.rs` checks the two agree.

## Rules the crate keeps

- `#![no_std]`, with `alloc`. No dependency of any kind and no build script.
  Its root is `src/lib.rs`: the manifest names no other path for it, nor
  any other target.
- No `unsafe`.
- No `HashMap` or `HashSet`.
- No floats, not even a float literal such as `1.5`.
- No `usize` or `isize` outside `src/num.rs`, the one bridge to slice
  positions. The WASM build is 32-bit and the native build is 64-bit, and
  both must write the same bytes.
- No build-time setting and no file read while building (`env!`,
  `option_env!`, `include!`, `include_bytes!`, `include_str!`). The
  kernel's fold calls this crate's edits and takes a partition's slot from
  it, and the fold never reads local settings (`fold-all.3`).
- No `#[path = ...]` on a module: like `include!`, it brings in a file the
  check never reads.
- No code picked by the target or the build, in any file: a `cfg` reads
  only a feature or `test`. So no `cfg` on `target_pointer_width`,
  `target_arch`, the target's other settings, `unix`, `windows`, `panic`
  (it differs between the two builds) or `debug_assertions`, and no
  `cfg_select!`. So both builds should run the same code and write the
  same bytes.

These scans make a split between the two builds less likely, not
impossible: a scan of words cannot see a `usize` the compiler infers, such
as `v.len()`. The backstop is a compare of the two builds with the kernel
inside, which can run once the simulator runs the kernel; it is not a gate
yet (the kernel's [design](../kernel/DESIGN.md), 7.1, risk 10).

`tests/rules.rs` reads the source and the manifest and fails if a rule is
broken. It also plants a bad line of each kind and checks that the scan
sees it.

## Run the tests

    cargo test --release -p wire
