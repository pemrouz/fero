// A client process's live links (spec/SHELL.md 2.12). The client is a step object
// (client DESIGN 2.1): it says which links to dial and which frames to send, and takes what
// comes back. Under a world the runner drives it; here, real sockets do, by the `Half` whoever
// starts it gives: Node's (node.ts) or a page's (web.ts), the two files that name a socket.
//
// `startClient(half, project)` makes the process's one `Client` and names it with `useClient`, so each
// open of the process runs on it. The first open calls it, and once the last resource opened on
// it has ended it stops by itself, so the next open may start another. After each wake it is
// drained once, in a microtask; each link it asks for is dialed, each socket's bytes are cut into
// frames by the length in their header, and it is ticked every 10 ms on the steady clock (its
// lease's renews and its deadlines). A tick and a socket hold nothing. While app code waits on
// the client (an open, a write, a call, a held `done`, a `get()`) or a `connect()` link is open,
// the client holds the process with `hold()`, read after each drain and each tick, and lets go
// once nothing waits (spec/SHELL.md 2.12). `stopClient()` closes every link, stops the tick and lets go.
import { Client } from './client.ts'
import { CAP, HEAD } from './codec/frame.ts'
import { useClient } from './index.ts'
import { type Room } from './memory.ts'
import { TICK_MS } from './net.ts'
import { WAITS } from './silence.ts'
import { every, mono, onlyLive } from './world.ts'

/** What a link's owner gives `dial`: the link is up, bytes came, the link is down (once). */
export interface Ends {
  up(): void
  data(bytes: Uint8Array): void
  down(): void
}

/** A link `dial` made: bytes go out on it, and `close` ends it. */
export interface Dialed {
  write(bytes: Uint8Array): void
  close(): void
}

/** What a live client has of the place it runs in. */
export interface Half {
  /** Dials `address` (`host:port`). `ends.down` is called when the link ends for any reason, a failed dial and `close` included. */
  dial(address: string, ends: Ends): Dialed
  /** Keeps the process alive until what it gives back is called. */
  hold(): () => void
  /** What the process uses (memory.ts): a page is told nothing of it. */
  readonly room?: Room
}

/**
 * How long a dial may take, in ms: a host that is off or behind a wall answers nothing, and the
 * system would wait for minutes, before the next address is tried and while the process ends.
 */
export const DIAL_MS = 5000

/**
 * Cuts a link's bytes into whole frames by the body length at bytes 4 to 8 of each header. A
 * header whose length is 0 or past the cap is given alone, so the client's reader refuses it
 * and closes the link; nothing after it is given.
 */
export class Cutter {
  #held: Uint8Array = new Uint8Array(0)
  #broken = false

  /** Takes `bytes`, and gives each frame they end, each in its own buffer. */
  push(bytes: Uint8Array): Uint8Array[] {
    if (this.#broken) return []
    let held: Uint8Array
    if (this.#held.length === 0) held = bytes
    else {
      held = new Uint8Array(this.#held.length + bytes.length)
      held.set(this.#held)
      held.set(bytes, this.#held.length)
    }
    const out: Uint8Array[] = []
    let at = 0
    while (held.length - at >= HEAD) {
      const len = new DataView(held.buffer, held.byteOffset + at + 4, 4).getUint32(0, true)
      if (len === 0 || len > CAP) {
        out.push(held.slice(at, at + HEAD))
        this.#broken = true
        this.#held = new Uint8Array(0)
        return out
      }
      if (held.length - at < HEAD + len) break
      out.push(held.slice(at, at + HEAD + len))
      at += HEAD + len
    }
    this.#held = held.slice(at)
    return out
  }
}

/** What the links tell the client: a link is up, a whole frame came or a part of one, a link is down. */
export interface SocketSink {
  up(link: number): void
  deliver(link: number, frame: Uint8Array): void
  /** Bytes came that end no frame: a sign of life. */
  heard(link: number): void
  down(link: number): void
}

/**
 * The client's links on a dialer: each link opened by number and address, its bytes cut into
 * frames, and its end said to the client once. A test gives its own `dial`.
 */
export class Sockets {
  readonly #sink: SocketSink
  readonly #dial: Half['dial']
  readonly #links = new Map<number, Dialed>()

  constructor(sink: SocketSink, dialer: Half['dial']) {
    this.#sink = sink
    this.#dial = dialer
  }

  /** The links that are open now. */
  get size(): number { return this.#links.size }

  /** Dials `address` as link `id`. */
  open(id: number, address: string): void {
    const cut = new Cutter()
    let down = false
    const ends = {
      // An `up` from a link that is gone (closed, or down) is the client's no more.
      up: () => { if (this.#links.get(id) !== undefined) this.#sink.up(id) },
      data: (bytes: Uint8Array) => {
        const frames = cut.push(bytes)
        if (frames.length === 0 && !down) this.#sink.heard(id)
        for (const frame of frames) {
          if (down) return
          this.#sink.deliver(id, frame)
        }
      },
      // Said once, however often the socket says it.
      down: () => {
        if (down) return
        down = true
        this.#links.delete(id)
        this.#sink.down(id)
      },
    }
    try {
      this.#links.set(id, this.#dial(address, ends))
    } catch {
      // A dial that cannot start (an address with no port) is a link down at once.
      queueMicrotask(ends.down)
    }
  }

  /** Sends `bytes` on link `id`, if it is open. */
  write(id: number, bytes: Uint8Array): void {
    this.#links.get(id)?.write(bytes)
  }

  /** Ends link `id`, if it is open: its socket is closed. */
  close(id: number): void {
    const l = this.#links.get(id)
    this.#links.delete(id)
    l?.close()
  }

  /** Ends every link. */
  closeAll(): void {
    for (const l of this.#links.values()) l.close()
    this.#links.clear()
  }
}

interface Live {
  readonly client: Client
  stop: () => void
}

let live: Live | null = null

/**
 * Makes this process's client for `project` and drives it on `half`'s sockets, until the last
 * resource opened on it ends. Throws if one is already running, and under a world with a runner.
 * `development`: whether the app is in development (`link-ends.6`). `ended` is told of its stop.
 * `memory`: the key, in bytes.
 */
export const startClient = (half: Half, project: string, development = false, ended: () => void = () => {}, memory: number | null = null): Client => {
  onlyLive('no client runs in this process; its runner gives it one', true)
  if (live !== null) throw new Error('fero: a live client already runs in this process')
  let queued = false
  const wake = (): void => {
    if (queued) return
    queued = true
    queueMicrotask(drive)
  }
  const { room } = half
  const client = new Client({ project, wake, clock: mono, development, silence: WAITS, ...(room === undefined ? {} : { memory: { room, most: memory } }) })
  const sockets = new Sockets(client, half.dial)
  // What lets the process go, while the client holds it.
  let release: (() => void) | null = null
  const sync = (): void => {
    if (client.waits()) release ??= half.hold()
    else if (release !== null) { release(); release = null }
  }
  const flush = (): void => {
    const d = client.drain()
    for (const x of d.dial) sockets.open(x.link, x.address)
    for (const f of d.frames) sockets.write(f.link, f.bytes)
    for (const x of d.close) sockets.close(x.link)
  }
  function drive (): void {
    queued = false
    if (live === null || live.client !== client) return
    flush()
    if (client.over) stopClient()
    else sync()
  }
  const held = (): void => { if (live?.client === client) sync() }
  client.unread.onWait = held
  const untick = every(TICK_MS, () => { client.tick(mono()); held() }, () => client.due())
  live = {
    client,
    stop: () => {
      untick()
      // The session's end goes out in this turn: at the process's exit there is no other.
      flush()
      sockets.closeAll()
      client.unread.end()
      if (release !== null) { release(); release = null }
      ended()
    },
  }
  useClient(client)
  return client
}

/**
 * Ends the live client: what is in flight on it is told `closed`, its links close, its tick stops,
 * and the process may go. The process's client is named no more.
 */
export const stopClient = (): void => {
  const l = live
  if (l === null) return
  l.client.end()
  live = null
  l.stop()
  useClient(null)
}

/** The live client, or null while none runs. */
export const liveClient = (): Client | null => live?.client ?? null
