# fero v5

**Being built.** Three servers and their clients run on real sockets and disks today: start with [the first example](examples/01/README.md). Healing, moving data between servers and the full API are not finished. fero v4, the current release, is on [`main`](https://github.com/pemrouz/fero/tree/main).

fero is distributed, replicated, reactive data for apps. You name a resource, and every server and client that opens it sees the same rows, kept in step as they change. v5 is a rewrite. Its core is in Rust: the disk, the log, agreement between servers, the links between them, a server's rows and the checks on each write, and sending changes out. Above that line [`data`](https://github.com/pemrouz/data) runs the views, in JavaScript, and holds a client's rows, and the app talks to fero through a TypeScript surface.

## Where things are

- **This branch** holds only v5's spec and code. The spec comes first: one page for the whole system, a ledger with every rule as one sentence, and the shapes in bytes.
- **The design record** is on the [`design`](https://github.com/pemrouz/fero/tree/design) branch: every decision and why ([DECISIONS.md](https://github.com/pemrouz/fero/blob/design/docs/DECISIONS.md), V5-1 to V5-24), the study pages and the experiments behind them, the last review before building ([READY.md](https://github.com/pemrouz/fero/blob/design/docs/v5-space/READY.md)) and the build plan ([BUILD.md](https://github.com/pemrouz/fero/blob/design/docs/v5-space/BUILD.md)).
- **Where the build stands** is in [STATUS.md](STATUS.md). **How each part works** is on its design page; [CLAUDE.md](CLAUDE.md) lists the parts.
