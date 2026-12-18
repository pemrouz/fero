// A client process's live links on Node (spec/SHELL.md 2.12, "As built at H9", pick 3). The
// client is a step object (client DESIGN 2.1): it says which links to dial and which frames to
// send, and takes what comes back. Under a world the runner drives it; here, Node's sockets do,
// through node.ts, the one file that names a socket.
//
// `startClient(project)` makes the process's one `Client` and names it with `useClient`, so an
// open with no client of its own runs on it. After each wake it is drained once, in a microtask;
// each link it asks for is dialed, each socket's bytes are cut into frames by the length in
// their header, and it is ticked every 10 ms on the steady clock (its lease's renews and its
// deadlines). `stopClient()` closes every link and stops the tick.
import { Client } from './client.ts'
import { CAP, HEAD } from './codec/frame.ts'
import { useClient } from './index.ts'
import { dial, type Dialed } from './node.ts'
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

interface Live {
  readonly client: Client
  readonly links: Map<number, Dialed>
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
  const links = new Map<number, Dialed>()
  const wake = (): void => {
    if (queued) return
    queued = true
    queueMicrotask(drive)
  }
  const client = new Client({ project, wake, now: mono() })
  const opened = (id: number, address: string): void => {
    const cut = new Cutter()
    let down = false
    const ends = {
      up: () => { if (links.get(id) !== undefined) client.up(id) },
      data: (bytes: Uint8Array) => {
        for (const frame of cut.push(bytes)) {
          if (down) return
          client.deliver(id, frame)
        }
      },
      down: () => {
        if (down) return
        down = true
        links.delete(id)
        client.down(id)
      },
    }
    try {
      links.set(id, dial(address, ends))
    } catch {
      // A dial that cannot start (an address with no port) is a link down at once.
      queueMicrotask(ends.down)
    }
  }
  function drive (): void {
    queued = false
    if (live === null || live.client !== client) return
    const d = client.drain()
    for (const x of d.dial) opened(x.link, x.address)
    for (const f of d.frames) links.get(f.link)?.write(f.bytes)
    for (const x of d.close) {
      const l = links.get(x.link)
      links.delete(x.link)
      l?.close()
    }
  }
  const untick = every(TICK_MS, () => client.tick(mono()))
  live = {
    client,
    links,
    stop: () => {
      untick()
      for (const l of links.values()) l.close()
      links.clear()
    },
  }
  useClient(client)
  return client
}

/** Closes the live client's links and stops its tick; the process's client is named no more. */
export const stopClient = (): void => {
  const l = live
  if (l === null) return
  live = null
  l.stop()
  useClient(null)
}
