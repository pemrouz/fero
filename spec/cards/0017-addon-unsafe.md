# Question 17. Slice 1b's shell: where `unsafe` lives, and when its code may start

**Answered 2026-12-17 (see Answer); open from 2026-12-16.** Four questions, yours under V5-40: a second place with `unsafe` (questions 1 and 2), an answer of yours that names "before slice 1b" (question 3), and a model slices.json owes (question 4). Raised by the shell's design page, [spec/SHELL.md](../SHELL.md), written before any of its code.

1. **The addon.** Node must call the native kernel. Every way to do it puts `unsafe` somewhere, or keeps the kernel out of native code. Where should it live?
2. **The shell's outside crates.** The links need a readiness loop (epoll), and the journal's segments a `fallocate` (SHELL.md 2.3). Rust's standard library has neither. May the `io` crate use a well-used crate that has `unsafe` in its own code, so that `io`'s own code has none?
3. **When 1b's code starts.** V5-41 item 3, as V5-47 left it, and V5-42 item 4 put the floors, the timed lane, the rivals' numbers and P4's lines run again "before slice 1b". Since V5-47 these wait for your laptop. May 1b's untimed steps start before then?
4. **The row store's mark model.** slices.json owes it "before slice 1b's threads". The page's pick 6 keeps every read of the row store on the kernel thread, so slice 1 has no second thread that reads the store. May the model move to the slice whose threads first read it?

When it is due, and what waits:
- Question 3 is due before any 1b code: steps H1 on, and the kernel's cuts HK and the codec guard HC (SHELL.md 6). Until it is answered, only paper moves (steps H0 and H0b).
- Question 2 is due before step H5, the links, and before H3's one call that makes a journal segment on a real disk (`fallocate`, SHELL.md 2.3). Steps H1, H2 and H4 do not need it, and the rest of H3 runs on the test disk first.
- Question 1 is due before step H8, the addon. H1 to H7 do not need it: they run as a Rust process with no JavaScript.
- Question 4 is due before step H6, the first step with threads.
- If question 1 or 2 waits, the steps before them go on, and slice 1b cannot end.

Silence is never a yes.

## Background

**What `unsafe` is here.** Rust code that the compiler cannot check for memory safety. The rules ([CLAUDE.md](../../CLAUDE.md), BUILD 2.4) allow it only at the boundary with Node, in a counted, listed set, each block with its reason. Calling Node's C interface (Node-API) is `unsafe` by nature. So is calling the kernel's epoll *(checked: Rust's standard library has no readiness API)*.

**What the probes found.** P4's addon declared Node-API by hand: 18 `unsafe` uses, no outside crates *(checked: probes/p4/src/lib.rs)*. E-03 timed the crossings with napi-rs: an empty call 24 ns, and with one number in and out 109 ns, since napi-rs checks and converts each value. A request and reply over a Unix socket to a process beside Node took 33 µs. A ring in shared memory took 15 ns a record, but Node needs a small native addon to map it *(measured: E-03, on the study's box)*. E-04: the kernel in WASM ran 1.4 times native per event *(measured: E-04)*.

**What the line needs.** In 1a the main thread already calls the kernel through one function: a call's kind, its input in bytes, and a buffer to fill (`world/line.ts`, `LineStep`). The addon gives the same function, plus a wake from the kernel's thread into Node's event loop. So the addon is small: about 14 Node-API functions *(reasoned: SHELL.md 2.8)*.

## Question 1. The addon

### A (recommended): a crate of our own, `node`, that declares Node-API by hand

The only crate with Node-API's `unsafe`, as P4's probe was: about 14 functions, each `unsafe` block with its reason, counted by a gate, and the counted list written on the page. No outside crate. ASan runs its tests nightly (BUILD 4.2).

It restates nothing: BUILD 2.1 names the `node` crate, and CLAUDE.md puts `unsafe` at the boundary with Node.

The case for it: the fewest lines of `unsafe` we own and can read; no build-time macros; nothing to vet beyond the C interface Node documents; the calls cost what Node-API costs, with no checks we did not choose.

The case against: we own the declarations. A wrong one (a wrong type, a missed status check) is our bug, and only tests and ASan catch it. A threadsafe function's lifetime rules are subtle.

Cost: about 600 lines of Rust and 150 of tests *(a guess)*. Prebuilt binaries per platform as DEP-20 asks: our own CI job.

### B: napi-rs, a well-used crate that wraps Node-API

Our code holds no `unsafe` at all. napi-rs's macros write it.

It restates where `unsafe` lives: inside an outside crate and its macros, not in a listed set of our own.

The case for it: widely used; safe wrappers for threadsafe functions; its command-line tool builds prebuilt binaries for many platforms, which helps DEP-20.

The case against: about 20 crates come with it, among them the macro crates (syn and others) *(a guess: to count at the step)*. Its macros put `unsafe` into our crate's build, where we cannot read it in our source. Its checks and conversions cost 85 ns on a call with one number *(measured: E-03, 109 against 24)*. Its rules change with its major versions.

Cost: less code of ours, about 300 lines *(a guess)*, and a larger allow-list to keep up.

### C: no addon: the kernel in a process of its own, beside Node, over a pipe

Node runs as now. A Rust process holds the kernel, the journal and the links. They talk over a pipe or a Unix socket. No `unsafe` reaches Node.

It restates BUILD 2.1 (no `node` crate) and the server's shape: two processes a server.

The case for it: no native code inside Node; a crash in Rust does not take Node down; plain `npm install` needs only a binary to start, not to load.

The case against: the line's calls are synchronous (`data` reads rows in sync, SHAPES 10.1). Each would wait on a round trip: 33 µs on the study's box, against P4's line of 0.3 ms a batch for everything the main thread does. A ring in shared memory is fast, but Node can map one only through an addon, which brings A or B back. Six processes in the first example, not three.

Cost: a protocol of our own between the two, and P4's line likely missed *(reasoned: 10 % method calls each read rows)*.

### D: no addon: the kernel built as WASM, run inside Node, with the disk and the sockets in JavaScript

The simulator already runs the kernel as WASM (crates/wasm). Node's own `fs` and `net` do the I/O.

It restates BUILD 2.1 (`io` in Rust) and V5-23's native kernel. It reopens PERF-11's native bar (3 million deliveries a core-second) for JavaScript's sockets.

The case for it: no `unsafe` of ours anywhere; no prebuilt binaries, so DEP-20 is a plain tarball; one build for every platform.

The case against: the kernel runs about 1.4 times slower (E-04), and PK1 is already past its bar. Garbage collection on the I/O path. No second thread shares the kernel's memory without WASM threads, so the journal's flush and the links compete with app code on one event loop, or need workers that copy bytes. v4 measured 9,000 deliveries a second a core in JavaScript.

Cost: the `io` crate's work moves into TypeScript; PERF-08, PERF-09 and PERF-11 likely missed *(reasoned)*.

## Question 2. Outside crates with `unsafe` inside them

### A (recommended): yes, on an allow-list; `io`'s own code stays free of `unsafe`

`io` uses `mio` (and `libc` under it) for the readiness loop, and `rustix` (or `nix`) for `fallocate`, each through safe calls, and `#![forbid(unsafe_code)]` holds in `io` itself. Every outside crate is on an allow-list with its licence, checked by a gate, and an advisory check runs nightly. The early TLS number uses `rustls` in a timing build only, never in the packed addon.

It restates CLAUDE.md's "unsafe only at the boundary with Node" as "unsafe of our own".

The case for it: `mio` is the base of Tokio, used across the Rust world; its epoll calls are read by many more people than ours would be.

The case against: the `unsafe` is still in the process, in code we did not write.

Cost: the allow-list and its gate, about 150 lines.

### B: no; `io` declares the few epoll calls itself, counted like the addon's

About 7 functions: `epoll_create1`, `epoll_ctl`, `epoll_wait`, an `eventfd` to wake a loop, `read` and `write` on it, and `fallocate` for the journal's segments. A second counted place with `unsafe`.

The case for it: no outside crate at all; every `unsafe` line is ours and read.

The case against: a second place; Linux only, as the servers are.

Cost: about 250 lines and their tests *(a guess)*.

### C: no readiness loop: one blocking thread a socket, the standard library only

The case for it: no `unsafe` and no outside crate.

The case against: threads grow with links; BUILD 4.2's "1, 2 and 4 link threads" cannot be timed; PERF-11 with many links suffers *(reasoned)*. With no `fallocate`, the journal's segments are made by zeros written a little at a time, every byte written twice, the layout E-01 found slowest with three writers (SHELL.md 2.3).

## Question 3. When 1b's code starts

### A (recommended): the untimed steps start now; no timed pin of 1b is read before the laptop's first sheet

Steps H1 to H10, HK and HC are built and tested on the cloud box. Nothing they do is judged against a bar; H3 and H6 record two readings there, provisional (SHELL.md 2.3, 2.8). The laptop's first sheet (SHELL.md 5.5: the floors, P4's lines again in V5-42's form, and the rivals' numbers) runs when your laptop is free, before any timed pin of 1b is read.

It restates V5-41 item 3 and V5-42 item 4 from "before slice 1b" to "before slice 1b's timed pins".

The case for it: the floors set PERF-08's bar, and P4's lines judge the main thread. Neither changes what H1 to H10 build. Waiting holds back about 15,000 lines *(a guess, SHELL.md 6)*.

The case against: if the laptop's P4 run misses its line, P4 is killed by its own sheet and reopens (probes/README.md, P4 again: "If killed: P4 reopens"), and with it V5-42, the decision P4 led to: rows held as bytes in Rust, with the built-in checks there. Then much of what 1b built on V5-42 may need to change after it was built, not only the addon (H8).

Cost: none now. If P4 misses on the laptop, the cost is the case against: P4 killed, V5-42 reopened, and 1b's steps built on it at risk.

### B: wait for the laptop's first sheet

Cost: 1b's code waits for the laptop.

## Question 4. The mark model

### A (recommended): it moves to the slice whose threads first read the row store

That is slice 2, where a cut is read by the journal thread for a local snapshot (ROWSTORE part 3). In 1b every read is a kernel input on the kernel thread (SHELL.md pick 6), so there is no lock-free read to model.

It restates slices.json's "before slice 1b's threads" for the mark model, and its three planted mistakes move with it.

The case for it: a model of a design not built checks nothing that ships.

The case against: if pick 6 fails P4's line and the store gets read off the kernel thread in 1b, the model comes back into 1b.

### B: build the model in 1b anyway

Cost: about a day *(a guess)*, for code 1b does not build.

Changed after review (2026-12-16): question 3's case against and its cost now say plainly that a P4 miss on the laptop kills P4 and reopens V5-42, not only the addon. Question 2 now covers `fallocate` for the journal's segments as well as epoll: its text, options A to C, and when it is due (before H3's one real-disk segment call, as well as H5). Question 3's steps and its line count follow the shell page's new steps (H0b, HK, HC; about 15,000 lines). No question was added.

## Answer

**A on all four**, the owner's choice, 2026-12-17 ([V5-58](../../docs/DECISIONS.md)). The addon is our own `node` crate with Node-API declared by hand; `io` may use `mio`, `libc` and `rustix` (or `nix`) on an allow-list, its own code free of `unsafe`; 1b's untimed steps start now, and no timed pin of 1b is read before the laptop's first sheet; the mark model moves to slice 2.
