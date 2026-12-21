// A client process's live links on Node (spec/SHELL.md 2.12, "As built at H9", pick 3). The
// client is a step object (client DESIGN 2.1): it says which links to dial and which frames to
// send, and takes what comes back. Under a world the runner drives it; here, Node's sockets do,
// through node.ts, the one file that names a socket.
//
// `startClient(project)` makes the process's one `Client` and names it with `useClient`, so an
// open with no client of its own runs on it. After each wake it is drained once, in a microtask;
// each link it asks for is dialed, each socket's bytes are cut into frames by the length in
// their header, and it is ticked every 10 ms on the steady clock (its lease's renews and its
// deadlines). The tick holds nothing; while app code waits on the client (an open, a write, a
// call, a held `done`, a `get()`) or a `connect()` link is open, the client holds the process with `hold()`, read after each
// drain and each tick, and lets go once nothing waits (spec/SHELL.md 2.12, "A client started
// before its servers"). `stopClient()` closes every link, stops the tick and lets go.
import { Client } from './client.ts'
import { CAP, HEAD } from './codec/frame.ts'
import { useClient } from './index.ts'
import { dial, hold, type Dialed } from './node.ts'
import { every, mono } from './world.ts'

/** How often the live client is ticked, in milliseconds. */
export const TICK_MS = 10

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

/** What the links tell the client: a link is up, a whole frame came, a link is down. */
export interface Sink {
  up(link: number): void
  deliver(link: number, frame: Uint8Array): void
  down(link: number): void
}

/**
 * The client's links on a dialer: each link opened by number and address, its bytes cut into
 * frames, and its end said to the client once. A test gives its own `dial`.
 */
export class Links {
  readonly #sink: Sink
  readonly #dial: typeof dial
  readonly #links = new Map<number, Dialed>()

  constructor(sink: Sink, dialer: typeof dial = dial) {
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
        for (const frame of cut.push(bytes)) {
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
  readonly links: Links
  stop: () => void
}

let live: Live | null = null

/**
 * Makes this process's client for `project` and drives it on Node's sockets. Throws if one is
 * already running, under a world, and off Node.
 */
export const startClient = (project: string): Client => {
  if (live !== null) throw new Error('fero: a live client already runs in this process')
  let queued = false
  const wake = (): void => {
    if (queued) return
    queued = true
    queueMicrotask(drive)
  }
  const client = new Client({ project, wake, now: mono() })
  const links = new Links(client)
  // What lets the process go, while the client holds it.
  let release: (() => void) | null = null
  const sync = (): void => {
    if (client.waits()) release ??= hold()
    else if (release !== null) { release(); release = null }
  }
  function drive (): void {
    queued = false
    if (live === null || live.client !== client) return
    const d = client.drain()
    for (const x of d.dial) links.open(x.link, x.address)
    for (const f of d.frames) links.write(f.link, f.bytes)
    for (const x of d.close) links.close(x.link)
    sync()
  }
  const untick = every(TICK_MS, () => {
    client.tick(mono())
    if (live !== null && live.client === client) sync()
  })
  live = {
    client,
    links,
    stop: () => {
      untick()
      links.closeAll()
      if (release !== null) { release(); release = null }
    },
  }
  useClient(client)
  return client
}

/** Closes the live client's links, stops its tick and lets the process go; the process's client is named no more. */
export const stopClient = (): void => {
  const l = live
  if (l === null) return
  live = null
  l.stop()
  useClient(null)
}

/** What `fero.connect` resolves to (spec/SHELL.md 2.12, "As built at N1"): the link's end. */
export interface LinkHandle {
  /** Closes the live client's links and stops its tick. Twice, or after another link began, does nothing. */
  close(): void
}

/**
 * `fero.connect(project)`: links this process's client to `project` and resolves to its handle.
 * What `startClient` threw rejects. The handle belongs to this link: once it is closed, or
 * another began, it never touches the other.
 */
export const connect = async (project: string): Promise<LinkHandle> => {
  const mine = startClient(project)
  return { close: () => { if (live !== null && live.client === mine) stopClient() } }
}
