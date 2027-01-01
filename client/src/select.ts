// A client's selections (client DESIGN 2.8, 2.9): what it holds live or reads once, over every
// resource. Each resource's read side is reads.ts; the subscriptions on their links, subs.ts.
import { type Message } from './codec/frame.ts'
import { type Step } from './codec/change.ts'
import { type Parts } from './codec/version.ts'
import { WRONG_CLUSTER } from './codec/code.ts'
import { type OpenAt } from './cluster.ts'
import { type Callback, type LinkArgs, type LiveLink } from './connect.ts'
import { type FeroError } from './error.ts'
import { type Link } from './link.ts'
import { type Net } from './net.ts'
import { type Resource } from './opens.ts'
import { type Positions } from './positions.ts'
import { type GetOpts, PLAIN } from './get.ts'
import { Reads } from './reads.ts'
import { Subs } from './subs.ts'
import { Logs } from './logs.ts'

export class Selections {
  readonly #net: Net
  readonly #subs: Subs
  readonly #reads = new Map<string, Reads>()
  /** The reads of the log, `changes()` and `past()` (logs.ts). */
  readonly logs: Logs

  constructor(net: Net) {
    this.#net = net
    this.#subs = new Subs(net)
    this.logs = new Logs(net, this.#subs, (res) => this.positions(res))
  }

  /** The read side of `res`, made at its first use. */
  #of(res: Resource): Reads {
    let r = this.#reads.get(res.name)
    if (r === undefined || r.res !== res) {
      r = new Reads(this.#net, this.#subs, res)
      this.#reads.set(res.name, r)
    }
    return r
  }

  // ---- One resource's (reads.ts says what each does) ----

  connect(res: Resource, rows: readonly string[], path: readonly Step[], fn: Callback | null, ends?: LinkArgs): LiveLink {
    return this.#of(res).connect(rows, path, fn, ends)
  }

  get(res: Resource, rows: readonly string[], path: readonly Step[], opts: GetOpts = PLAIN): Promise<unknown> {
    return this.#of(res).get(rows, path, opts)
  }

  /** A check of `res` was answered, so its layout is known, and `fresh` as `Routes.learn` gives them. */
  learned(res: Resource, fresh: readonly number[]): void {
    this.#reads.get(res.name)?.learned()
    this.#subs.learned(res, fresh)
  }

  /** An open that held `res` closed: what its closed selections keep fits the sizes left (`share.3`). */
  fit(res: Resource): void { this.#reads.get(res.name)?.fit() }

  /** Every resource lets go of the rows no link uses: gives their bytes. */
  spare(): number { return [...this.#reads.values()].reduce((n, r) => n + r.spare(), 0) }

  /** The positions seen of `res`. */
  positions(res: Resource): Positions { return this.#of(res).positions }

  /** The positions seen of the resource named, or null while nothing here has read or written it. */
  seen(name: string): Positions | null { return this.#reads.get(name)?.positions ?? null }

  /** Who holds `key`'s row in `slot` on this client, as `Reads.holding` says; a pending picture holds a write too. */
  heldAt(res: string, slot: number, key: string, lingering = false): { at: Parts | null } | null {
    return this.#reads.get(res)?.holding(key, slot, lingering) ?? null
  }

  /**
   * The resource ended, or, with `why`, its check was refused for good; or with `over` false, what
   * was asked of it is refused and it goes on.
   */
  closed(res: Resource, why: FeroError | null = null, over = true): void {
    // A stream's log is read as any (`stream-rows.2`), but it has no past.
    this.logs.closed(res, why, !over && why?.code === 'no-rows')
    const reads = this.#reads.get(res.name)
    if (reads === undefined || reads.res !== res) return
    reads.end(why, over)
    if (over) this.#reads.delete(res.name)
  }

  /** Whether a one-time read waits for its answer. */
  waiting(): boolean {
    for (const r of this.#reads.values()) if (r.waiting) return true
    return false
  }

  /** Whether a `connect()` link or a `changes()` reader is open on any resource (spec/SHELL.md 2.12). */
  watching(): boolean {
    if (this.logs.live) return true
    for (const r of this.#reads.values()) if (r.watching) return true
    return false
  }

  /** The links and readers open on `res`, for `f.cluster`: an open's `hold: 'all'` by that word. */
  * opened(res: Resource): Generator<OpenAt> {
    const held = new Set([...res.holds].map((h) => h.all))
    for (const { path, link } of this.#reads.get(res.name)?.opened() ?? []) yield { path, kind: held.has(link) ? 'hold' : 'connect', since: link.since }
    for (const r of this.logs.opened(res)) yield { path: [...r.rows, ...r.path], kind: 'changes', since: r.since }
  }

  // ---- The links ----

  /** Whether the next drain has a `SUB`, an `END` or a log reader's `CREDIT` to send. */
  due(): boolean { return this.#subs.due() || this.logs.due() }

  /** When a subscription next goes again, or null. */
  next(): number | null { return this.#subs.next() }

  /** The drain's part. */
  send(): void {
    this.#subs.send()
    this.logs.send()
  }

  /** A `SNAP`, `DELTA` or `END` on `link`; false for a late one, dropped. A throw closes the link. */
  message(link: Link, m: Message): boolean {
    const s = this.#subs.find(link, m)
    if (s === null) return false
    s.sel.reads.frame(s, m)
    // An END to send, or a subscription to send again at once, asks for a drain.
    if (this.#subs.due()) this.#net.poke()
    return true
  }

  /** A link is lost: each subscription on it, or waiting on it, goes elsewhere. */
  lost(link: Link): void {
    for (const s of this.#subs.lost(link)) s.sel.reads.lost(s)
  }

  /**
   * The check on `link` for `res` was refused for good, with the wire's `code`: each subscription
   * waiting on it stops, and a one-time read rejects with that code; or, its table not open there,
   * goes to another server, as at an `END retry`, until each has refused it.
   */
  refusedCheck(res: Resource, link: Link, code: number): void {
    for (const s of this.#subs.waitingFor(res, link)) {
      if (code === WRONG_CLUSTER && res.routes?.refused(link.address, s.refused) === true) this.#subs.again(s, null, false)
      else s.sel.reads.checkRefused(s, link.address, code)
    }
  }

  /** The check on `link` for `res` was told moved: each subscription waiting on it goes to `where`, as at an `END moved`. */
  movedCheck(res: Resource, link: Link, where: string): void {
    for (const s of this.#subs.waitingFor(res, link)) this.#subs.again(s, where, false)
  }

  // ---- For the tests ----

  /** How many subscriptions are not ended. */
  get live(): number { return this.#subs.size }

  /** The keys of the rows the store of `res` holds. */
  held(res: string): string[] { return this.#reads.get(res)?.keys() ?? [] }
}
