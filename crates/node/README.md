# node

The addon: the boundary between a server's JavaScript and its Rust (step
H8 of [spec/SHELL.md](../../spec/SHELL.md), 2.8, "As built at H8"). It is
a `cdylib`, built as `target/release/libfero_node.so`, which a Node
process loads by `process.dlopen` through `server/line.ts`, the one file
of the server's TypeScript that loads native code. Packed, it is
`native/linux-x64/fero.node`. Linux only, as `io` is: off Linux x64 the
loader refuses `no-server-here` (126) before any load.

## What it gives

| Function | What it does |
|---|---|
| `start(settings, wake)` | starts the process's one server from one SHAPES 4 object of `project`, `hosts`, `me` and `dir`, each of its type and no other key, and the function the kernel thread wakes the main thread with (a Node-API threadsafe function with no data and no bound on its queue) |
| `step(kind, input, buf)` | `LineStep`: one line call, its tape kind (8, 11, 12, 13, 14, 16, 19 or 22) and its input in SHAPES 10.1's bytes, the buffer it fills or `null`; its result is a number below 2^53. Kind 15, the drain, is refused: the tape goes to its writer thread |
| `room()` | one external `ArrayBuffer` over the take room (1 MiB, kept for the process and never freed), once a start; a take into a view of it is filled in place. `null` when V8 refuses an external buffer (SHELL 7.1, risk 9); every take is then copied |
| `stop()` | stops the server cleanly, then lets the wake go |

A refusal throws an `Error` whose `code` is its SHAPES 11.7 name
(`config`, `dir-held` and the like). A fault with no name yet (boot's, or
the disk's or the system's error at the start) throws one with no `code`
(SHELL 7.3 items 10 and 17). A buffer that overlaps part of the take room
is refused before the call is an input.

## Where the code is

- `src/lib.rs` is safe Rust: it keeps the process's one server between
  calls and turns `io`'s answers into faults with a name. Everything that
  can be safe lives one crate down, in `io`'s `line.rs` (the settings, the
  start and stop, each call read by `wire`'s tape reader, the two rooms),
  where its tests need no Node.
- `src/napi.rs` is the one file with `unsafe` (card 0017, V5-58): Node-API
  declared by hand, 13 functions, with 15 `unsafe` blocks and impls (one
  Node-API call or one raw read each) and the two `#[no_mangle]` names Node
  looks up, each with a `// SAFETY:` line that gives its reason. It is
  built only outside this crate's own unit tests, since Node gives its
  functions only when it loads the addon.
- The crate depends on `io` alone and takes no outside crate, so
  `node → io → kernel` holds.

## Its gates

- `cargo test --release -p node`: the unit test of where a buffer lies
  against the take room, and `tests/rules.rs`, the wall. The wall reads
  SHELL 2.8's pick 8 for the count and holds `napi.rs` to it; it finds no
  `unsafe`, `#[no_mangle]`, `#[export_name]`, `#[link_section]`,
  `allow(unsafe_code)`, `extern` block or `#[link]` outside `napi.rs`, and
  no `#[path]` or `include!` anywhere; it holds the manifest to `io` alone,
  with no build script and with `unsafe_code`, `unsafe_op_in_unsafe_fn` and
  `undocumented_unsafe_blocks` denied. Its `the_checks_can_fail` plants
  each break.
- The addon itself runs in the server's suite:
  `node --test --experimental-strip-types server/test/addon.test.ts`
  builds it by cargo (unless `FERO_ADDON` names a built one) and runs one
  real server outside a world.
- `node tools/crates-gate.mjs` must end `ok crates-gate`, and its
  `--selftest` must end ok; `node tools/pack.mjs --test --addon
  target/release/libfero_node.so` packs it and starts a server through the
  packed loader.
