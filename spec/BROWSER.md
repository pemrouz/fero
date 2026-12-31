# A web page as a client (A12)

This page is the plan of step A12 of slice 4 ([SURFACE.md](SURFACE.md) section 6): a page in a browser opens a resource and reads and writes it live, over a WebSocket. Its bars and its tables were set here before any code; section 7 says what is built. Section 8 is the owner's.

## 1. What a user writes

```ts
// server.ts, on Node
await fero('board', { server: true, project: 'board' })

// page.ts, in the browser
import { fero } from 'fero'

const board = await fero('board', { project: 'board' })
board.data.connect((rows) => draw(rows))
await board.data.n1.set({ text: 'milk' })
```

- **The same call, the same handle.** Every read, write, op, batch and method call is what a Node client has. What differs is under it: a WebSocket in place of a TCP socket.
- **`project` is named.** On Node it comes from the folder of the code. A page has no folder, so without `project` the open is refused `config`, and the hint says what to add.
- **With no `hosts` it finds its servers** as a Node client does, by the address book at `127.0.0.1:3376`. `hosts` names them by hand.
- **`server: true` is refused** `config`: a page can't serve. `fero.spawn` and `fero.derive` are not there.
- `import { fero } from 'fero'` gives a bundler this build by the package's own entries. Nothing is set for it.

## 2. The listener

A WebSocket is a wrap around the bytes a link has already. So it is one layer under the link, where TLS is ([sock.rs](../crates/io/src/sock.rs)), in a file of its own, `ws.rs`. The link threads, the credit, the closes and the kernel don't know of it. The address book's listener ([dirhost.rs](../crates/io/src/dirhost.rs)) takes the same layer.

1. **Told apart by the first 8 bytes.** A frame's length is at bytes 4 to 8 and is at most 4 MiB, so its 8th byte is 0. In `GET / HT` it is a letter. So no frame is ever taken for an upgrade, nor the reverse. This server's own `HELLO`, which goes first on a link today, waits for those 8 bytes. The dialer's `HELLO` comes with them, so no trip is added: the acceptor learns of a link when the dialer may already send.
2. **The upgrade** is a `GET` of HTTP/1.1, ended by an empty line within 8 KiB. It has `Upgrade: websocket`, `Connection` with `upgrade` in it, version 13, one key of 16 bytes, and the protocol `fero` among those it asks for. Its path and its `Host` pick nothing.
3. **Its time** is the link's own: the peer's `HELLO` within 10 pings of the start, 1 s, or the link closes. The upgrade is inside it, so no second clock is made. *(This replaces the 2 s that SURFACE guessed.)*
4. **Which pages** (section 3).
5. **The answer** is `101` with the accept key and the protocol, and this server's `HELLO` right behind it, in one write. Anything else is answered with one line of text, so that a person who typed the address into a browser reads what it is, and closed: `400` for what is no upgrade of fero's, `403` for a page not let in.
6. **After it, one binary message is one whole frame**, each way. A page's message that is text, not masked, of a kind the standard doesn't know, or not one whole frame closes the link. One in several fragments is joined: a browser may cut a long one. A ping is answered, a pong dropped, a close ends the link.
7. **It is a client's link only.** A member's `HELLO` on it, or a directory's on the member port, closes it.

The upgrade's SHA-1 and base 64 are written in `ws.rs`, about 60 lines with the standard's own test values. So no outside crate is added.

**What a frame costs.** 2, 4 or 10 bytes ahead of it, never copied into it: they go in the same vectored write. The layer reads the frame's own length to make them. So a frame that many links share stays one piece of memory, and no code above learns a second length. A page's bytes are unmasked in place, 8 at a time.

## 3. Which pages are let in

A browser lets any site's page open a WebSocket to `127.0.0.1`. With no check, a site a developer visits could read and write the rows of every project that runs on that computer.

So the listener reads the `Origin` header, which a page can't set or leave out:

| `Origin` | |
|---|---|
| `http` or `https`, host `localhost`, `127.0.0.1` or `[::1]`, any port | let in |
| any other, `null` too (a file, a frame with no origin) | refused `403` |
| twice | refused `403` |
| none | let in: a program, not a page, and one on this computer can dial TCP as well |

There is no key to let others in, and none is needed yet: a server listens on this computer alone until slice 7's door ([SHELL.md](SHELL.md) 2.7). The key comes with the door, where who may read what is settled too.

## 4. The client

- **`client/src/web.ts`** is the package's entry for all but Node: `fero`, `FeroError`, `op`. It is the browser's half beside `node.ts`: its `dial` makes a `WebSocket` to `ws://<address>/`, protocol `fero`; its `hold` does nothing, since a page's life is its tab's.
- **`live.ts` takes its half** from whoever starts it, and imports neither. So a page never loads `node:net`. Wall 6 starts at `web.ts`, and wall 7 lets it alone name a `WebSocket`.
- **A message is a frame**, each way. `live.ts` cuts what comes by the length in the header, as it does a stream's, and finds each message whole.
- **One client a page**, on one project: the first open starts it, and one that names another project is refused `config`.
- **It dials as a Node client does**: the first address it has, then each server its rows' leaders are on. One address for all, for a page outside this computer, comes with the door: it needs a server that passes on reads, not writes alone.
- **A page that goes away ends its session at once**, as a program that stops does (V5-111): on `pagehide`, unless the browser may bring the page back. A tab that crashes is found out when its lease lapses, as a killed process is.
- **A hidden page's timers slow down** to one a second, so what waits for the client's tick waits up to a second there. Its session stays: Chrome slows them to one a minute after five minutes, but not in a page with a WebSocket open (read with that wait cut to 5 s: a page hidden 65 s ticked every second and kept its tied row).
- **A phone stops a page it does not show.** After a lease, 10 s, its session has lapsed and its tied rows are gone. Shown again, it dials and reads on in a new session, and the app writes such a row again, as after any lapse.

## 5. The bars

Set before the first run. On the cloud box they are provisional (V5-41).

| | The bar | How |
|---|---|---|
| B1. Fan-out | at least 0.7 times TCP's deliveries per second of server CPU, and 0.9 is aimed at | one server, 1,000 links on one row, the same run over each, A B B A |
| B2. A TCP client | unmoved: its fan-out and its write rate within the noise of the tip before | the same tool |
| B3. A page's first write | an open and its first acknowledged write within 50 ms of a loaded page | 10 runs in headless Chromium |
| B4. The size | recorded, no bar (SURFACE 7.3 item 7): the page's code minified and gzipped, with `data` and without | esbuild, in scratch |

**Read on the cloud box**, quiet for B1 and B2:
- **B1 met.** 200,000 deliveries a second to 1,000 links: a second of the server's CPU delivers 128,459 and 131,484 to pages against 132,537 and 133,009 over TCP, 0.98 times. The deliveries' ages read alike, 8 ms at the middle.
- **B2 met.** Over TCP the tip before delivers 132,420 and 128,914. Writes a second over eight runs in turn, before 76,064 to 106,496 and after 82,000 to 132,624: the box drifts more than they differ.
- **B3 met,** on a busy box: 21 to 41 ms over 10 runs, of which the open is 15 to 30.
- **B4,** 129 KB gzipped (110 with brotli): fero's own part is 64 KB, and `data` the rest.

## 6. The tables

**The listener** (`ws.rs`, unit rows and rows on real sockets):

| Row | What it holds |
|---|---|
| w1 | the standard's own example gives its accept key; SHA-1 and base 64 against known values |
| w2 | an upgrade cut at every byte, one byte a read, is the same link |
| w3 | 8 KiB and no empty line: closed; a peer that sends nothing, or half an upgrade, is closed at 1 s |
| w4 | each thing missing or wrong, one at a time: method, version of HTTP, upgrade, connection, version 13, key (none, two, 15 bytes), protocol: `400` |
| w5 | section 3's table, with the look-alikes: `localhost.evil.com`, `127.0.0.1.evil.com`, `evil.com/localhost`, `localhost@evil.com`, `LOCALHOST` |
| w6 | frames whose lengths are at each edge of the three heads, and one of 4 MiB, both ways, over a socket that takes a few bytes at a time |
| w7 | text, no mask, a reserved bit, an unknown kind, a frame and a half, two frames in one message, a control message over 125 bytes or in fragments: closed. Fragments with a ping between them: joined, and the ping answered |
| w8 | a member's `HELLO`: closed. A directory's on the member port: closed. On the address book: answered |
| w9 | seeded: any bytes at all, after a good upgrade or in place of one: never a panic, never a frame that was not sent whole |
| w10 | a TCP link as before, and one whose first 8 bytes come one at a time |

**The page** (Node's own `WebSocket`, then headless Chromium): an open with `hosts` and one without; a live read; a write, an op, a batch, a method call; a killed server and the page goes on; a page closed takes its tied row at once; a page of another site is refused, and the refusal says so; two tabs.

**Planted mistakes**, each caught by the row beside it: no origin check (w5), an origin matched by its start (w5), the 8th byte not looked at (w10), a mask dropped (w6), a length off by one edge (w6), a message's end not checked (w7), fragments not joined (w7), a member let in (w8).

**The example**, `examples/15-page`: a page and a server, live in two tabs, with a small file server of its own.

## 7. What is built

- **The listener**, `ws.rs`, on the member port and the address book, with its table. Its three rules have switches: `ws-listener.1` (a message is one whole frame), `.2` (a page's link is a client's alone), `.3` (only an upgrade for fero, by a page let in).
- **The page**, `web.ts`, and the package's entry. [page.test.ts](../server/test/page.test.ts) runs it over Node's own `WebSocket`; `examples/15-page` runs in a browser.
- **`load --watch --ws`**, subscribers as pages, for B1.

Run by hand in headless Chromium: the example, two tabs live, and a closed tab's row gone in 25 ms.

`browser.1`, the same client in a page, has no switch: wall 6 holds that a page can load it, and page.test.ts and the example that it works.

**Left:** B1 and B2 on the laptop.

## 8. The owner's

- **A page must name its `project`** (section 1). The other way: with none, the address book gives the one project on this computer that has the resource, and refuses when two do. Shorter for a first page; a page then says less about what it is for.
- **Other sites' pages** (section 3): refused, with no key until the door.
