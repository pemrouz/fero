// `base`'s scripted frames (server/DESIGN.md 2.1, "The scripted frames"; 5.1): once a seed,
// client 1 sends six frames a server must refuse or must take in their legal form, each at a tick
// drawn from 50 to 299: a byte flipped, another project's HELLO, a long varint, a key named
// twice, a whole i32 as a float and a NaN in another form. The product client writes none of
// them, so each goes on a link of its own on the client's endpoint, numbered from 2^31, which the
// client's own numbers never reach. Each dials a server drawn; at its up it sends its HELLO frame
// (another project's for that one), then the frame. The ASKs are made by the client's codec, then
// changed in place. A dial that fails goes again at the next tick, to the next server. What comes
// back is read as a frame and dropped.
//
// Under `group` one plan more (spec/SHELL.md 2.15), `Reuse`: a client that uses a sub number
// again on its link, across a resource's two groups and so across two kernel threads. At its tick
// it dials a server drawn; at its up it sends its HELLO and a `SUB` numbered 1 of `orders`' group
// 0, state mode, in one frame; 5 to 40 ticks after, a `SUB` numbered 1 of `orders`' group 1; and
// the link stays open to the seed's end. A link down before the second goes again at the next
// tick, to the next server.
import { Writer } from '../client/src/codec/num.ts'
import { beginFrame, endMessage, readFrame, sealFrame } from '../client/src/codec/frame.ts'
import { putHello } from '../client/src/codec/link.ts'
import { putValue } from '../client/src/codec/value.ts'
import { type AskHead, beginAsk, encodeAskItem, putAskBody } from '../client/src/codec/ask.ts'
import { STATE, WHOLE, putSub } from '../client/src/codec/flow.ts'
import { ADDRESSES, PROJECT, type Sim } from './wasm.ts'
import { type Draw } from './app.ts'

/** The first link number of the scripted frames' links. */
export const SCRIPTED_LINK = 2 ** 31

/** The kinds of bad frame; the sixth, 5, holds a NaN of other bits. */
const FLIP = 0, OTHER = 1, LONG = 2, TWICE = 3, AS_FLOAT = 4
const ZERO16 = new Uint8Array(16)

/** One scripted frame: when it is due, what it is, the server it goes to once drawn, its link while dialed. */
interface Plan { at: number, what: number, server: number | null, link: number | null, sent: boolean }

/** The reuse of a sub number: when it is due, its server once drawn, its link while dialed, the tick of its second `SUB`, and whether that went. */
interface Reuse { at: number, server: number, link: number | null, second: number | null, done: boolean }

/** A frame holding `messages`, sealed. */
const frameOf = (messages: Uint8Array): Uint8Array => {
  const w = new Writer(messages.length + 16)
  beginFrame(w)
  w.raw(messages)
  sealFrame(w)
  return w.copy()
}

/** The index of `needle` in `hay`, the only one, or a throw. */
const only = (hay: Uint8Array, needle: readonly number[]): number => {
  let found = -1
  for (let i = 0; i + needle.length <= hay.length; i++) {
    if (needle.every((b, k) => hay[i + k] === b)) {
      if (found !== -1) throw new Error('world: a scripted frame\'s bytes to change are not one place')
      found = i
    }
  }
  if (found === -1) throw new Error('world: a scripted frame\'s bytes to change are not there')
  return found
}

export class Scripted {
  readonly #sim: Sim
  readonly #endpoint: number
  readonly #servers: number
  readonly #draw: Draw
  readonly #plans: Plan[] = []
  #next = SCRIPTED_LINK
  /** The reuse: under `group` alone. */
  readonly #reuse: Reuse | null
  #tick = 0
  /** The frames sent, for the runner's counts. */
  sent = 0

  /**
   * Its ticks are drawn from the app's stream, `draw`, which it goes on drawing from; the reuse's
   * after them, when `reuse`.
   */
  constructor(sim: Sim, endpoint: number, servers: number, draw: Draw, reuse = false) {
    this.#sim = sim
    this.#endpoint = endpoint
    this.#servers = servers
    this.#draw = draw
    for (let what = 0; what < 6; what++) this.#plans.push({ at: 50 + this.#draw.below(250), what, server: null, link: null, sent: false })
    this.#plans.sort((a, b) => a.at - b.at || a.what - b.what)
    this.#reuse = !reuse ? null : { at: 50 + this.#draw.below(250), server: this.#draw.below(this.#servers), link: null, second: null, done: false }
  }

  /** At a tick before the heal: each frame due and not dialed dials its link. */
  tick(tick: number, healing: boolean): void {
    this.#tick = tick
    if (healing) return
    const r = this.#reuse
    if (r !== null && !r.done) {
      if (r.link === null && r.at <= tick) {
        r.link = this.#next++
        this.#sim.dial(this.#endpoint, r.link, ADDRESSES[r.server] as string)
      } else if (r.link !== null && r.second !== null && r.second <= tick) {
        this.#sim.send(this.#endpoint, r.link, frameOf(this.#sub(1)))
        this.sent++
        r.done = true
      }
    }
    for (const p of this.#plans) {
      if (p.sent || p.link !== null || p.at > tick) continue
      p.server ??= this.#draw.below(this.#servers)
      p.link = this.#next++
      this.#sim.dial(this.#endpoint, p.link, ADDRESSES[p.server] as string)
    }
  }

  /**
   * The reuse's `SUB`: number 1, `orders`' group `group` whole, in state mode, from now, by the id
   * the world's store holds for it (all zeros, which no copy holds, before one is created).
   */
  #sub(group: number): Uint8Array {
    const w = new Writer(64)
    const resource = this.#sim.id('orders') ?? new Uint8Array(16)
    putSub(w, { sub: 1, resource, selector: WHOLE, mode: STATE, group, cursor: [], key: null })
    return w.copy()
  }

  /** An event on the reuse's link: at its up, its `HELLO` and its first `SUB`; down before the second, again at the next server. */
  #reused(r: Reuse, kind: number, frame: Uint8Array): void {
    if (kind === 3) {
      readFrame(frame)
      return
    }
    if (kind === 1) {
      const w = new Writer(128)
      this.#helloInto(w, PROJECT)
      w.raw(this.#sub(0))
      this.#sim.send(this.#endpoint, r.link as number, frameOf(w.copy()))
      r.second = this.#tick + 5 + this.#draw.below(36)
      return
    }
    if (r.done) return
    r.link = null
    r.second = null
    r.server = (r.server + 1) % this.#servers
  }

  /** An event on one of its links: 1 up, 2 down, 3 a frame. */
  event(kind: number, link: number, frame: Uint8Array): void {
    if (this.#reuse !== null && this.#reuse.link === link) {
      this.#reused(this.#reuse, kind, frame)
      return
    }
    const p = this.#plans.find((x) => x.link === link)
    if (p === undefined) return
    if (kind === 3) {
      readFrame(frame)
      return
    }
    if (kind === 2) {
      // Down before the frame went: it goes again at the next tick, to the next server.
      if (!p.sent) {
        p.link = null
        p.server = ((p.server ?? 0) + 1) % this.#servers
      }
      return
    }
    if (p.sent) return
    p.sent = true
    this.sent++
    this.#sim.send(this.#endpoint, link, this.#hello(p.what === OTHER ? 'other' : PROJECT))
    if (p.what !== OTHER) this.#sim.send(this.#endpoint, link, this.#frame(p.what))
  }

  #hello(project: string): Uint8Array {
    const w = new Writer(64)
    this.#helloInto(w, project)
    return frameOf(w.copy())
  }

  #helloInto(w: Writer, project: string): void {
    const nonce = new Uint8Array(16)
    for (let k = 0; k < 16; k++) nonce[k] = this.#draw.below(256)
    putHello(w, { project, version: 1, lowest: 1, role: 'client', member: ZERO16, disk: ZERO16, nonce, hashes: [], folds: [] })
  }

  /** The bad frame of kind `what`. */
  #frame(what: number): Uint8Array {
    const stream = (1n << 40n) | BigInt(16 + what)
    const head: AskHead = {
      ask: 0, kind: 'hint', resource: ZERO16, check: { name: 'orders', version: 1, incarnation: 0 },
      numbers: { stream, number: 0, floor: 0, before: 0 }, copy: 0, callId: 0, timeLeft: 40, stage: 0, rows: [], path: [],
    }
    const w = new Writer(128)
    if (what === FLIP || what === LONG) {
      endMessage(w, beginAsk(w, head, null))
      if (what === FLIP) {
        const f = frameOf(w.copy())
        f[f.length - 1] = (f[f.length - 1] as number) ^ 0x40
        return f
      }
      // The ask number, field 1, first in the body, one byte longer than it needs; the length
      // made right.
      const m = Array.from(w.copy())
      let last = 6
      while (((m[last] as number) & 0x80) !== 0) last++
      m[last] = (m[last] as number) | 0x80
      m.splice(last + 1, 0, 0)
      const len = ((m[2] as number) | ((m[3] as number) << 8) | ((m[4] as number) << 16) | ((m[5] as number) << 24)) + 1
      m[2] = len & 0xff; m[3] = (len >>> 8) & 0xff; m[4] = (len >>> 16) & 0xff; m[5] = (len >>> 24) & 0xff
      return frameOf(Uint8Array.from(m))
    }
    // A write of a stream of its own, number 1.
    const value = what === TWICE ? { a: 1, b: 2 } : what === AS_FLOAT ? 2.5 : NaN
    const body = encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: ['p0'], path: [], at: null, value }, guard: { kind: 'none' } } })
    const write: AskHead = { ...head, kind: 'write', numbers: { stream, number: 1, floor: 1, before: 0 }, callId: 1 }
    const begun = beginAsk(w, write, body)
    putAskBody(w, body)
    endMessage(w, begun)
    const m = w.copy()
    const v = new Writer(16)
    putValue(v, value)
    const at = only(m, Array.from(v.copy()))
    if (what === TWICE) {
      // The second key, `b`, named `a`: the object names `a` twice.
      const b = at + Array.from(v.copy()).lastIndexOf(0x62)
      m[b] = 0x61
    } else if (what === AS_FLOAT) {
      // 2.5's bits made 2.0's: a whole i32 as a float.
      m[at + 7] = 0
    } else {
      // The NaN's one form made another: 0x7ff8000000000001.
      m[at + 1] = 1
    }
    return frameOf(m)
  }
}
