# node

The addon: the boundary between a server's JavaScript and its Rust
([spec/SHELL.md](../../spec/SHELL.md) 2.8). It is
a `cdylib`, built as `target/release/libfero_node.so`, which a Node
process loads by `process.dlopen` through `server/line.ts`, the one file
of the server's TypeScript that loads native code. Packed, it is
`native/linux-x64/fero.node`, built for that with link-time optimisation:
`cargo build --profile ship -p node`, `target/ship/libfero_node.so`
(V5-73). Linux only, as `io` is: off Linux x64 the
loader refuses `no-server-here` (126) before any load.

## What it gives

| Function | What it does |
|---|---|
| `start(settings, wake)` | starts the process's one server from one SHAPES 4 object of `project`, `hosts`, `me` and `dir`, each of its type and no other key, and the function a kernel thread wakes the main thread with (a Node-API threadsafe function with no data and no bound on its queue). Its groups share a fixed set of kernel threads, one for each processor the process may use, beside a front thread that holds none (SHELL 2.15); `stop()` lets the wake go only once every one has ended. The Node environment that calls it (the main thread's or a worker's) owns the server: it alone may call `step`, `room()`, `why()` and `stop()` while the server runs. The addon adds a cleanup hook for that environment, so when Node tears it down (a worker that ends) the server is stopped cleanly and the wake let go before Node frees it |
| `step(kind, input, buf)` | `LineStep`: one line call, its tape kind (8, 11, 12, 13, 14, 16, 19 or 22; a whole number from 0 to 255, else refused, never cut) and its input in SHAPES 10.1's bytes, the buffer it fills or `null`; its result is a number below 2^53. Kind 15, the drain, is refused: the tape goes to its writer thread |
| `room()` | one external `ArrayBuffer` over the take room (1 MiB, made once for the process and never freed), the first time the process asks; a take into a view of it is filled in place. `null` after that, and when V8 refuses an external buffer (SHELL 7.1, risk 9); every take is then copied. `server/line.ts` keeps the view it got across its stops and starts |
| `why(name)` | why the open of a table waits, its name given as a `Uint8Array` of UTF-8: `null`, or one text of four lines (SHELL 2.8), for the server's log and health |
| `stop()` | stops the server cleanly, then lets the wake go and removes the cleanup hook |

A refusal throws an `Error` whose `code` is its SHAPES 11.7 name
(`config` among them). The disk's or the system's error at the start
throws one with no `code` (SHELL 1.1). These are refused with a plain `Error`
before the call is an input: a call from a Node environment other than
the one that started the server, a buffer that overlaps part of the take
room, and a `Uint8Array` over a `SharedArrayBuffer` (settings, an input or
a buffer), which another thread could write during the call (SHELL 2.8).

## Where the code is

- `src/lib.rs` is safe Rust: it keeps the process's one server between
  calls, with the environment that started it and its wake, refuses a
  call from any other, reads a kind from its bits, and turns `io`'s
  answers into faults with a name. Everything that can be safe lives one
  crate down, in `io`'s `line.rs` (the settings, the start and stop, each
  call read by `wire`'s tape reader, the take room made once for the
  process and the read room), where its tests need no Node.
- `src/napi.rs` is the one file with `unsafe` (card 0017, V5-58): Node-API
  declared by hand, 16 functions, with 18 `unsafe` blocks and impls (one
  Node-API call or one raw read each) and the two `#[no_mangle]` names Node
  looks up, each with a `// SAFETY:` line that gives its reason. It is
  built only outside this crate's own unit tests, since Node gives its
  functions only when it loads the addon.
- The crate depends on `io` alone and takes no outside crate, so
  `node → io → kernel` holds.

## Its gates

- `cargo test --release -p node`: the unit tests of where a buffer lies
  against the take room and of a kind read from its bits, and
  `tests/rules.rs`, the wall. The wall reads
  SHELL 2.8's `unsafe` line for the count and holds `napi.rs` to it; it finds no
  `unsafe`, `#[no_mangle]`, `#[export_name]`, `#[link_section]`,
  `allow(unsafe_code)`, `extern` block or `#[link]` outside `napi.rs`, and
  no `#[path]` or `include!` anywhere; it holds the manifest to `io` alone,
  with no build script and with `unsafe_code`, `unsafe_op_in_unsafe_fn` and
  `undocumented_unsafe_blocks` denied. Its `the_checks_can_fail` plants
  each break.
- `tests/idle.rs`, ignored in the suite: PERF-12's reading (spec/HEAL.md
  5.3), here since this build runs the kernel as it ships, with no
  `tally` and no `switch`. It takes `io`'s test helpers whole. Run it
  alone with `cargo test --release -p node --test idle -- --ignored
  --nocapture`, `IO_IDLE=1000 IO_IDLE_HOSTS=3 IO_THREADS=shared`.
- The addon itself runs in the server's suite:
  `node --test --experimental-strip-types server/test/addon.test.ts`
  builds it by cargo (unless `FERO_ADDON` names a built one) and runs one
  real server outside a world, each test with a 60 s limit. Its last row
  runs `tests/envs.mjs` in a child process: a worker (`tests/envs-worker.mjs`)
  starts the server and ends, the main thread's calls on it are refused
  and then find none, and the main thread runs a server of its own on the
  same dir with no take room, every take copied; the child must end by
  itself, so a wake not let go fails the row.
- `node tools/crates-gate.mjs` must end `ok crates-gate`, and its
  `--selftest` must end ok; `node tools/pack.mjs --test --addon
  target/release/libfero_node.so` packs it and starts a server through the
  packed loader.
