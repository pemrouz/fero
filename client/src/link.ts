// One link: one connection from this client to one server, shared by every resource the two
// share (`links.1`; client DESIGN 2.12 pick 15).
//
// Its first message is the client's HELLO (SHAPES 7.3): the client's project, protocol 1,
// lowest 1, role 2, member id zero and 16 fresh nonce bytes (`links.2`'s client half). Each
// ASK put on it takes the link's next ask number (field 1), and an answer is taken only on the
// link its ask went out on. An ask is put only on a link that is up, in the drain that seals
// it, so no copy waits on a link: one that would outlive its attempt could leave after the
// attempt ended. The messages of one turn leave in one frame, or in more only past the frame
// cap (`write-surface.13`). The live link's `SUB`s and `END`s go the same way, each `SUB`
// numbered by the link from 0 (SHAPES 7.6 field 1). A frame the codec refuses, by its checksum or any read, closes the
// link (`links.3`); client.ts closes it.
import { rule } from './rule.ts'
import { randomBytes } from './world.ts'
import { Writer } from './codec/num.ts'
import { CAP, HEAD, VERSION, beginFrame, endMessage, readFrame, sealFrame, type Message } from './codec/frame.ts'
import { crc32, crcUpdate } from './codec/crc.ts'
import { type Hello, putHello } from './codec/link.ts'
import { type AskBody, type AskHead, beginAsk, putAskBody } from './codec/ask.ts'
import { type Attempt } from './session.ts'

/** What one ask on a link is: a copy of an attempt, or an open's hint. */
export type Sent = { attempt: Attempt, copy: number, left: boolean, hint: null } | { attempt: null, copy: number, left: boolean, hint: object }

/** A link's state: asked for and not up yet, up, or closed for good. */
export type LinkState = 'dialing' | 'up' | 'closed'

const ZERO16 = new Uint8Array(16)

/** One link to one server. */
export class Link {
  readonly id: number
  readonly address: string
  state: LinkState = 'dialing'
  /** The server's HELLO, once it came. */
  peer: Hello | null = null
  /** The next ask number (SHAPES 7.5 field 1). */
  next = 0
  /** Each ask out on it with no answer yet, by ask number. */
  readonly asks = new Map<number, Sent>()
  /** The resources whose check rode an ASK here (2.2: "a check on another link"). */
  readonly checked = new Set<string>()
  /** The resources whose check was answered here: a `SUB` goes only on such a link (2.2; 2.14 pick 6). */
  readonly known = new Set<string>()
  /** The next subscription number (SHAPES 7.6 field 1): from 0, and none is named twice. */
  nextSub = 0
  /**
   * The subscriptions this link names now, by number, and a subscription's number before its
   * present one while a late frame for it may still come (select.ts). An ended subscription's
   * number is forgotten; `nextSub` tells a number it forgot from one it never named.
   */
  readonly subs = new Map<number, object>()
  /** The messages not sealed yet, one after another, and where each ends. */
  readonly #out = new Writer(256)
  readonly #ends: number[] = []
  /** The asks put since the last seal, which leave with its frames. */
  #pending: Sent[] = []

  /**
   * `hello`: whether its first message is the client's HELLO. The line, a server life's own
   * link to its Node, has none, since it is no socket (the server page's 2.10, as built at S5a).
   */
  constructor(id: number, address: string, project: string, hello = true) {
    this.id = id
    this.address = address
    if (!hello) return
    putHello(this.#out, { project, version: VERSION, lowest: VERSION, role: 'client', member: ZERO16, nonce: randomBytes(16) })
    this.#ends.push(this.#out.n)
  }

  /**
   * Puts one ASK, a fresh head before a body encoded once (`write-surface.2`), and records it.
   * Only on a link that is up: the drain that puts it seals it.
   */
  ask(head: Omit<AskHead, 'ask'>, body: AskBody | null, sent: Sent): number {
    if (this.state !== 'up') throw new Error(`fero: an ask put on link ${this.id}, which is not up`)
    const ask = this.next
    const at = beginAsk(this.#out, { ...head, ask }, body)
    if (body !== null) putAskBody(this.#out, body)
    endMessage(this.#out, at)
    this.next++
    this.#ends.push(this.#out.n)
    this.asks.set(ask, sent)
    this.#pending.push(sent)
    return ask
  }

  /**
   * Puts one message of the live link, a `SUB` or an `END`, written whole by `put` (select.ts).
   * Only on a link that is up: the drain that puts it seals it.
   */
  message(put: (w: Writer) => void): void {
    if (this.state !== 'up') throw new Error(`fero: a message put on link ${this.id}, which is not up`)
    put(this.#out)
    this.#ends.push(this.#out.n)
  }

  /** Whether messages wait to leave. */
  waiting(): boolean { return this.#ends.length > 0 }

  /**
   * The turn's frames: its messages in one frame, or in more only where one more message would
   * pass the cap. Each ask put since the last seal has left once its frame is given out.
   */
  seal(): Uint8Array[] {
    const frames: Uint8Array[] = []
    const b = this.#out.bytes()
    const fw = new Writer(0)
    // Off, each message leaves in a frame of its own.
    const one = rule('write-surface.13', () => true, false)
    let from = 0
    for (let i = 0; i < this.#ends.length; i++) {
      const end = this.#ends[i] as number
      const next = this.#ends[i + 1]
      // The frame ends here at the last message, or where the next would pass the cap.
      if (!one || next === undefined || next - from > CAP) {
        beginFrame(fw)
        fw.raw(b.subarray(from, end))
        sealFrame(fw)
        frames.push(fw.copy())
        from = end
      }
    }
    this.#out.clear()
    this.#ends.length = 0
    for (const s of this.#pending) {
      s.left = true
      if (s.attempt !== null) s.attempt.left = true
    }
    this.#pending = []
    return frames
  }

  /** Forgets every message not sealed: the link closed before they left. */
  forget(): void {
    this.#out.clear()
    this.#ends.length = 0
    this.#pending = []
  }

  /** A frame from the server, its checksum checked, then its messages walked (`links.3`). */
  read(bytes: Uint8Array): Message[] {
    // Off, the checksum is not checked: the frame is read as if it held the right one.
    const checked = rule('links.3', () => true, false)
    return readFrame(checked ? bytes : withCrc(bytes)).messages
  }
}

/** A copy of a frame with the checksum its bytes give, for `links.3`'s off form. */
const withCrc = (bytes: Uint8Array): Uint8Array => {
  if (bytes.length < HEAD) return bytes
  const c = bytes.slice()
  const crc = crcUpdate(crc32(c, 0, 8), c, HEAD, c.length)
  c[8] = crc & 0xff; c[9] = (crc >>> 8) & 0xff; c[10] = (crc >>> 16) & 0xff; c[11] = (crc >>> 24) & 0xff
  return c
}
