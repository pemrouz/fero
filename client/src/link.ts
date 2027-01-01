// A client's links (client DESIGN 2.1): one link is one connection to one server, shared by every
// resource the two share (`links.1`).
//
// Its first message is the client's HELLO (SHAPES 7.3): the client's project, protocol 1,
// lowest 1, role 2, member id zero and 16 fresh nonce bytes (`links.2`'s client half). Each
// ASK put on it takes the link's next ask number (field 1), and an answer is taken only on the
// link its ask went out on. An ask is put only on a link that is up, in the drain that seals
// it, so no copy waits on a link: one that would outlive its attempt could leave after the
// attempt ended. The messages of one turn leave in one frame, or in more only past the frame
// cap (`write-surface.13`). The live link's `SUB`s and `END`s go the same way, each `SUB`
// numbered by the link from 1, since sub 0 names the link (SHAPES 7.6 field 1). A frame the codec
// refuses, by its checksum or any read, closes the link (`links.3`); client.ts closes it.
//
// **Its credit** (spec/SURFACE.md 5.19 picks 1 and 6). Before its first `SUB` a link sends its
// window, a `CREDIT` of W bytes, and then a `CREDIT` of the bytes of `flow`'s messages freed since
// its last, once a quarter of W waits or at a tick that finds no free since the one before;
// client.ts frees them. A link that ends takes its count with it.
//
// A directory link (spec/HEAL.md 2.13, "Finding") is one to a `rendezvous` address, apart from the
// servers' links: its HELLO has role 3, and it carries only the client's LOOKUPs and the
// directory's LISTINGs (find.ts).
import { rule } from './rule.ts'
import { randomBytes } from './world.ts'
import { Writer } from './codec/num.ts'
import { CAP, HEAD, VERSION, beginFrame, endMessage, readFrame, sealFrame, type Message } from './codec/frame.ts'
import { WRONG_CLUSTER } from './codec/code.ts'
import { crc32, crcUpdate } from './codec/crc.ts'
import { type Hello, type Role, putHello, putQuestion } from './codec/link.ts'
import { putCredit } from './codec/flow.ts'
import { putDropAsk } from './codec/heal.ts'
import { type AskBody, type AskHead, beginAsk, type Check, putAskBody } from './codec/ask.ts'
import { type Hint } from './opens.ts'
import { type Attempt } from './attempt.ts'
import { type Sub } from './subs.ts'

/** A copy of an attempt on a link; `check`: it carried the resource check. */
export interface SentCopy { attempt: Attempt, copy: number, left: boolean, hint: null, check: boolean, table: Uint8Array }

/** What one ask on a link is: a copy of an attempt, or an open's hint. */
export type Sent = SentCopy | { attempt: null, copy: number, left: boolean, hint: Hint }

/** A link's state: asked for and not up yet, up, or closed for good. */
export type LinkState = 'dialing' | 'up' | 'closed'

export const ZERO16 = new Uint8Array(16)

/**
 * A link's window, W (spec/SURFACE.md 5.19 pick 1): 2 MiB, `flow`'s `FRAME_BUDGET`, the most of its
 * messages a frame holds, so a frame always fits an empty window. Fixed, with no key (V5-93).
 */
export const WINDOW = 2 * 1024 * 1024

/**
 * What a drain's `CREDIT` waits for (pick 6): a quarter of W freed, so the server keeps three
 * quarters to send into while a `CREDIT` is on its way, and a busy link sends a few a second, not
 * one a frame. Below it the frees go at a tick that finds no free since the one before, so a
 * quiet link frees all and a message past the rest of W waits two ticks at most. Fixed: it
 * follows W (V5-93).
 */
export const CREDIT_AT = WINDOW / 4

/** One link to one server, or to a directory. */
export class Link {
  readonly id: number
  readonly address: string
  /** A link to a directory, whose HELLO has role 3 (find.ts). */
  readonly directory: boolean
  state: LinkState = 'dialing'
  /** The server's HELLO, once it came. */
  peer: Hello | null = null
  /** The next ask number (SHAPES 7.5 field 1). */
  next = 0
  /** Each ask out on it with no answer yet, by ask number. */
  readonly asks = new Map<number, Sent>()
  /** The resources whose check rode an ASK here and was not refused (2.2, "A check on every link"). */
  readonly checked = new Set<string>()
  /** The resources whose last check here was refused `wrong-cluster`: so is what rode behind it. */
  readonly refused = new Set<string>()
  /** The resources whose check was answered here: a `SUB` goes only on such a link (2.2, 2.8). */
  readonly known = new Set<string>()
  /** The next subscription number (SHAPES 7.6 field 1): from 1, sub 0 being the link's, and none is named twice. */
  nextSub = 1
  /** Whether its window went (`subscribe.33`). */
  #windowed = false
  /** The bytes of `flow`'s messages freed since its last `CREDIT` (`subscribe.17`). */
  freed = 0
  /** `freed` at the last tick; a tick that finds it the same sends it (pick 6). */
  #ticked = 0
  /** A tick found frees waiting and none since the tick before: the next drain sends them. */
  #quiet = false
  /**
   * The subscriptions this link names now, by number, and a subscription's number before its
   * present one while a late frame for it may still come (subs.ts). An ended subscription's
   * number is forgotten; `nextSub` tells a number it forgot from one it never named.
   */
  readonly subs = new Map<number, Sub>()
  /** When something was last read on it, or it came up, or nothing waited on it (silence.ts). */
  heard = 0
  /** When it was asked for a sign of life and none has come, and the next ask's number at the last such question. */
  asked: number | null = null
  askedAt = 0
  /** A tick found it past its time: the next one ends it. */
  late = false
  /** The messages not sealed yet, one after another, and where each ends. */
  readonly #out = new Writer(256)
  readonly #ends: number[] = []
  /** The asks put since the last seal, which leave with its frames. */
  #pending: Sent[] = []

  /** `role`: the role its first message, the client's HELLO, names; null for the line, which has none. */
  constructor(id: number, address: string, project: string, role: Role | null = 'client') {
    this.id = id
    this.address = address
    this.directory = role === 'directory'
    if (role === null) return
    putHello(this.#out, { project, version: VERSION, lowest: VERSION, role, member: ZERO16, disk: ZERO16, nonce: randomBytes(16), hashes: [], folds: [] })
    this.#ends.push(this.#out.n)
  }

  /**
   * Puts one ASK, a fresh head before a body encoded once (`write-surface.2`), and records it.
   * Only on a link that is up: the drain that puts it seals it.
   */
  ask(head: Omit<AskHead, 'ask'>, body: AskBody | null, sent: Sent): number {
    return this.#ask(sent, (ask) => {
      const at = beginAsk(this.#out, { ...head, ask }, body)
      if (body !== null) putAskBody(this.#out, body)
      endMessage(this.#out, at)
    })
  }

  /** Puts the ask that removes the table whose id is `of`, or that has a check's told (spec/DROP.md 2), as `ask` puts any. */
  drop(of: Uint8Array | Check, timeLeft: number, sent: Sent): void { this.#ask(sent, (ask) => { putDropAsk(this.#out, ask, of, timeLeft) }) }

  #ask(sent: Sent, put: (ask: number) => void): number {
    if (this.state !== 'up') throw new Error(`fero: an ask put on link ${this.id}, which is not up`)
    const ask = this.next
    put(ask)
    this.next++
    this.#ends.push(this.#out.n)
    this.asks.set(ask, sent)
    this.#pending.push(sent)
    return ask
  }

  /**
   * Puts one message of the live link, a `SUB` or an `END`, written whole by `put` (subs.ts), or
   * a directory link's `LOOKUP` (find.ts). Only on a link that is up: the drain that puts it seals it.
   */
  message(put: (w: Writer) => void): void {
    if (this.state !== 'up') throw new Error(`fero: a message put on link ${this.id}, which is not up`)
    put(this.#out)
    this.#ends.push(this.#out.n)
  }

  /** Something was read on it at `now`: a sign of life. */
  sign(now: number): void {
    this.heard = now
    this.asked = null
    this.late = false
  }

  /** The check of `name` rides an ask here: the asks behind it go without. */
  check(name: string): void {
    this.checked.add(name)
    this.refused.delete(name)
  }

  /** The check of `name` did not pass here, with `code`, so the next ask carries it again (2.2, "A check on every link"). */
  unchecked(name: string, code: number): void {
    this.checked.delete(name)
    if (code === WRONG_CLUSTER) this.refused.add(name)
  }

  /** Asks the server for a sign of life. Only on a link that is up. */
  ping(now: number): void {
    this.asked = now
    this.askedAt = this.next
    this.message(putQuestion)
  }

  /** Puts its window, once, before its first `SUB` (`subscribe.33`). Only on a link that is up. */
  putWindow(): void {
    if (this.#windowed) return
    this.#windowed = true
    this.#credit(WINDOW)
  }

  /**
   * A tick (pick 6): whether it finds frees waiting and none since the tick before, which the
   * next drain sends.
   */
  tick(): boolean {
    if (this.freed > 0 && this.freed === this.#ticked) this.#quiet = true
    this.#ticked = this.freed
    return this.#quiet
  }

  /**
   * Puts a `CREDIT` of what it freed once a quarter of W waits, or a tick found its frees stopped
   * (pick 6); none on a link that put no window, so `subscribe.33` off sends no `CREDIT` at all.
   * Only on a link that is up.
   */
  credit(): void {
    if (this.#windowed && this.freed < CREDIT_AT && !this.#quiet) return
    if (this.#windowed && this.freed > 0) this.#credit(this.freed)
    this.freed = 0
    this.#ticked = 0
    this.#quiet = false
  }

  /** Whether frees wait here for a tick to find that they stopped. */
  get owes(): boolean { return this.#windowed && this.freed > 0 && this.state === 'up' }

  /** One `CREDIT`, written in place among the turn's messages. */
  #credit(bytes: number): void {
    putCredit(this.#out, 0, bytes)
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

/** A link's fault: a message the client cannot take. Its link closes. */
export class LinkFault extends Error {
  constructor(what: string) {
    super(`fero: ${what}`)
    this.name = 'LinkFault'
  }
}

/** What a drain gives the driver: links to dial, frames to send, links to close. */
export interface Drained {
  dial: { link: number, address: string }[]
  frames: { link: number, bytes: Uint8Array }[]
  close: { link: number }[]
}

/** The line link's address: it names no server. */
const LINE = 'line'

/** A client's links, one an address (`links.1`), and what the driver is to dial and to close. */
export class Links {
  readonly project: string
  /**
   * The line (the server page's 2.10), for a server life's own asks; null on a client of sockets.
   * It is up from its start, with no HELLO either way; every address leads to it, since Node
   * routes each own ask; and it never closes, since it is no socket.
   */
  readonly line: Link | null
  #next = 0
  readonly #all = new Map<number, Link>()
  readonly #byAddress = new Map<string, Link>()
  /** The directory links, by address: apart from the servers' (spec/HEAL.md 2.13). */
  readonly #dirs = new Map<string, Link>()
  #dial: Drained['dial'] = []
  #frames: Drained['frames'] = []
  #close: Drained['close'] = []

  constructor(project: string, line: boolean) {
    this.project = project
    this.line = line ? this.#add(LINE, null) : null
    if (this.line !== null) this.line.state = 'up'
  }

  #add(address: string, role: Role | null): Link {
    const link = new Link(this.#next++, address, this.project, role)
    this.#all.set(link.id, link)
    ;(link.directory ? this.#dirs : this.#byAddress).set(address, link)
    return link
  }

  get(id: number): Link | undefined { return this.#all.get(id) }

  /** Every link not closed. */
  all(): Iterable<Link> { return this.#all.values() }

  /** The link to `address`: the one there is, or a new one the driver is asked to dial; the line, on the line. */
  to(address: string): Link {
    const had = this.line ?? this.#byAddress.get(address)
    if (had !== undefined) return had
    const link = this.#add(address, 'client')
    this.#dial.push({ link: link.id, address })
    return link
  }

  /** The directory link to `address`: the one there is, or a new one the driver is asked to dial. */
  directoryTo(address: string): Link {
    const had = this.#dirs.get(address)
    if (had !== undefined) return had
    const link = this.#add(address, 'directory')
    this.#dial.push({ link: link.id, address })
    return link
  }

  /** The servers a link is up to, the first made first. */
  peers(): string[] { return [...this.#byAddress.values()].filter((l) => l !== this.line && l.state === 'up').map((l) => l.address) }

  /** Whether a link to `address` is up. */
  isUp(address: string): boolean { return this.#byAddress.get(address)?.state === 'up' }

  /**
   * The address of the first link made that is up and leads to a server of resource `name`: one
   * whose check was answered there, else one of `members`. Null with none. A server that refused
   * the check, a member among them, or holds other resources alone, may have its link up too
   * (`soft-directory.8`).
   */
  anyOf(name: string, members: readonly string[]): string | null {
    let member: string | null = null
    for (const link of this.#all.values()) {
      if (link.state !== 'up') continue
      if (link.known.has(name)) return link.address
      if (member === null && members.includes(link.address)) member = link.address
    }
    return member
  }

  /** `link` is gone, and what it had not sent with it. */
  drop(link: Link): void {
    link.state = 'closed'
    link.forget()
    this.#all.delete(link.id)
    const by = link.directory ? this.#dirs : this.#byAddress
    if (by.get(link.address) === link) by.delete(link.address)
  }

  /** The driver is to close `link`'s socket. */
  close(link: Link): void { this.#close.push({ link: link.id }) }

  /** A tick of each link that is up (pick 6): whether one has frees for the next drain to send. */
  tick(): boolean {
    let quiet = false
    for (const link of this.#all.values()) if (link.state === 'up' && link.tick()) quiet = true
    return quiet
  }

  /** Whether a link waits for ticks to send the `CREDIT` of its last frees. */
  owes(): boolean {
    for (const link of this.#all.values()) if (link.owes) return true
    return false
  }

  /** Every link but the line goes, and its socket closes once what the link was given has gone. */
  closeAll(): void {
    this.#dial = []
    for (const link of this.#all.values()) {
      if (link === this.line) continue
      this.#seal(link)
      this.drop(link)
      this.close(link)
    }
  }

  #seal(link: Link): void {
    if (link.state === 'up' && link.waiting()) for (const bytes of link.seal()) this.#frames.push({ link: link.id, bytes })
  }

  /**
   * The turn's output: each link that is up puts the `CREDIT` it owes, if any, then seals its
   * messages into its frame.
   */
  drain(): Drained {
    for (const link of this.#all.values()) {
      if (link.state === 'up') link.credit()
      this.#seal(link)
    }
    const out: Drained = { dial: this.#dial, frames: this.#frames, close: this.#close }
    this.#dial = []
    this.#frames = []
    this.#close = []
    return out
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
