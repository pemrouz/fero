# wire

The bytes of [SHAPES](../../spec/SHAPES.md), and nothing else. This crate
writes and reads the byte forms the page fixes: numbers and text, a
partition's slot, a version, a value, a change, a record, a batch and its
checksum, and the parts of an ask the judge reads. It also holds the edit
laws on value bytes: setting or removing a field inside a value.

It holds no state and makes no decision. The kernel decides and calls this
crate for bytes, so the rule markers live in the [kernel](../kernel), and
this crate needs no dependency at all.

It is empty today. The forms come in slice 1a, a few at a time, each with
golden bytes made by hand from the page.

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
