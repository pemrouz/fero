// The opens (client DESIGN 2.2): each resource this client has opened, with its routes and its
// handles, and the hints that learn those routes. A hint is an ASK of kind 5 with the resource
// check, sent to a seed. The first open brings `#sessions`' hint beside its own, and an open
// resolves once both are answered (`open.2`). Where a hint goes is the resource's seeds (find.ts):
// its `hosts`, or what a directory lists; a hint waits while there is none.
import { rule } from './rule.ts'
import { DONE, MOVED, NO_LEADER, RETRY, WRONG_CLUSTER, codeName } from './codec/code.ts'
import { type Answer, type CheckAnswer, hasRetry } from './codec/answer.ts'
import { type AskHead } from './codec/ask.ts'
import { VERSION } from './codec/frame.ts'
import { sameBytes } from './codec/num.ts'
import { fromWire, refused } from './error.ts'
import { type Link, LinkFault, type Links, ZERO16 } from './link.ts'
import { Routes } from './route.ts'
import { AGAIN_MS, type Net } from './net.ts'
import { type Selections } from './select.ts'
import { type Finder, Seeds } from './find.ts'

/** The system resource whose hint rides beside a client's first open. */
export const SESSIONS = '#sessions'

/** What happens to an open as its hints are answered. Only `open.2`'s off form hears `reached`. */
export type OpenEvent = { kind: 'reached' } | { kind: 'learned' } | { kind: 'failed', error: Error }

/** One resource this client has opened: its seeds, its check's answer and its routes. */
export interface Resource {
  readonly name: string
  readonly seeds: Seeds
  /** The resource id (SHAPES 7.5 field 3), from its first check's answer: `ZERO16` until then. */
  id: Uint8Array
  /** Its home group's incarnation, from its check's answer: 0 until then. */
  incarnation: number
  routes: Routes | null
  /** Its hint was answered. */
  learned: boolean
  /** Its open was told `learned` or `failed`. */
  told: boolean
  /** Its handles not closed: the resource ends at its last (`open.6`). */
  handles: number
  closed: boolean
  /**
   * Its method table's names, empty while none is known: a client's plain write and bare mark
   * are refused `methods-only` while it is not (spec/SURFACE.md 5.10 pick 9). The open's answer
   * fills it once A9 draws the table's bytes (`methods.6`).
   */
  methods: readonly string[]
  readonly listeners: ((e: OpenEvent) => void)[]
}

/** One handle of a resource, as each open gives one: its close() closes it alone (`open.6`). */
export interface Holder { readonly res: Resource, closed: boolean }

/**
 * One hint. Its states are an attempt's: made, waiting on a link that is dialing, out, to go again
 * at `at`, done; and waiting for its resource's seeds, while a lookup finds none (find.ts).
 */
export interface Hint {
  readonly res: Resource
  turn: number
  copies: number
  state: 'new' | 'wait' | 'out' | 'again' | 'done' | 'find'
  at: number
  wait: number | null
  /** Where a `moved` answer sent it, until that link is lost; else its seeds, by turn. */
  to: string | null
  /**
   * A link's own hint, for a `SUB` that waits on that link for its resource's check (2.2, "A check
   * on every link"): it goes on that link alone, its answer refuses no open, and it ends with the
   * link.
   */
  readonly fixed: Link | null
}

/** The resources open, by name, and their hints not answered. */
export class Opens {
  readonly #net: Net
  readonly #links: Links
  readonly #reads: Selections
  readonly #finder: Finder
  readonly #learned: (res: Resource, fresh: readonly number[]) => void
  readonly #over: () => void
  readonly #resources = new Map<string, Resource>()
  #hints: Hint[] = []

  /**
   * `learned` is told each check's answer taken: the resource, whose routes are known now, and its
   * groups with a new leader. `over` is told when the last app's resource ended or failed.
   */
  constructor(net: Net, links: Links, reads: Selections, finder: Finder, learned: (res: Resource, fresh: readonly number[]) => void, over: () => void) {
    this.#net = net
    this.#links = links
    this.#reads = reads
    this.#finder = finder
    this.#learned = learned
    this.#over = over
  }

  get(name: string): Resource | undefined { return this.#resources.get(name) }

  /** Every app's resource, `#sessions` left out. */
  apps(): Resource[] { return [...this.#resources.values()].filter((r) => r.name !== SESSIONS) }

  /** Opens `name` on its `hosts`, or, with none, through `rendezvous`: its hint goes at the next drain. */
  add(name: string, hosts: readonly string[], rendezvous: readonly string[]): Resource {
    const seeds = new Seeds(name, hosts, rendezvous, this.#net.now)
    const res: Resource = { name, seeds, id: ZERO16, incarnation: 0, routes: null, learned: false, told: false, handles: 0, closed: false, methods: [], listeners: [] }
    this.#resources.set(name, res)
    this.#finder.add(seeds)
    this.#hint(res, null)
    return res
  }

  /**
   * `res` has seeds to ask, a listing's or its `hosts` once each member failed: its hints that waited
   * for seeds go. Once its open has resolved, a hint goes with the check after `ms`, to learn the
   * resource from them (`soft-directory.9`).
   */
  found(res: Resource, ms: number): void {
    let waits = false
    for (const h of this.#hints) {
      if (h.res !== res || h.fixed !== null || h.state === 'done') continue
      waits = true
      if (h.state === 'find') this.#again(h, 0)
    }
    if (!waits && res.learned) this.#again(this.#hint(res, null), ms)
    this.#net.poke()
  }

  /** A hint with `res`'s check on `link` alone, unless one is out there. */
  check(res: Resource, link: Link): void {
    if (this.#hints.some((h) => h.fixed === link && h.res === res && h.state !== 'done')) return
    this.#hint(res, link)
    this.#net.poke()
  }

  #hint(res: Resource, fixed: Link | null): Hint {
    const h: Hint = { res, turn: 0, copies: 0, state: 'new', at: this.#net.now, wait: null, to: null, fixed }
    this.#hints.push(h)
    return h
  }

  /** `fn` is told as the open's hints are answered: at once, if its open has resolved. */
  listen(res: Resource, fn: (e: OpenEvent) => void): void {
    res.listeners.push(fn)
    if (res.told && res.learned) fn({ kind: 'learned' })
  }

  #emit(res: Resource, e: OpenEvent): void {
    if (res.told) return
    if (e.kind !== 'reached') res.told = true
    for (const fn of res.listeners) fn(e)
  }

  /** Whether an open is neither resolved nor refused. */
  waiting(): boolean {
    for (const res of this.#resources.values()) if (res.name !== SESSIONS && !res.told) return true
    return false
  }

  /** Whether a hint is due: new, its wait passed, or its copy out with no answer in the resend span. */
  due(): boolean { return this.#hints.some((h) => this.#isDue(h)) }

  /** The earliest time a hint that waits out the line wait goes again, or null. */
  nextWait(): number | null {
    let at: number | null = null
    for (const h of this.#hints) if (this.#net.lineWait > 0 && h.state === 'again' && (at === null || h.at < at)) at = h.at
    return at
  }

  #isDue(h: Hint): boolean { return h.state === 'new' || ((h.state === 'again' || h.state === 'out') && h.at <= this.#net.now) }

  /** Puts each hint that is due on its link. */
  send(): void {
    for (const h of this.#hints) if (this.#isDue(h)) this.#send(h)
    this.#hints = this.#hints.filter((h) => h.state !== 'done')
  }

  #send(h: Hint): void {
    const res = h.res
    if (h.fixed !== null && h.fixed.state === 'closed') {
      h.state = 'done'
      return
    }
    const address = h.fixed === null ? h.to ?? res.seeds.pick(h.turn) : null
    if (h.fixed === null && address === null) {
      h.state = 'find'
      return
    }
    const link = h.fixed ?? this.#links.to(address as string)
    if (link.state !== 'up') {
      h.state = 'wait'
      h.wait = link.id
      return
    }
    const { now, span, session } = this.#net
    const head: Omit<AskHead, 'ask'> = {
      kind: 'hint', resource: ZERO16, check: { name: res.name, version: VERSION, incarnation: 0 },
      numbers: { stream: session, number: 0, floor: 0, before: 0 },
      copy: h.copies++, callId: 0, timeLeft: span, stage: 0, rows: [], path: [],
    }
    link.ask(head, null, { attempt: null, copy: head.copy, left: false, hint: h })
    link.checked.add(res.name)
    h.state = 'out'
    h.at = now + span
  }

  /** A link is up: the hints that wait on it go at the next drain. */
  up(link: Link): void {
    for (const h of this.#hints) if (h.state === 'wait' && h.wait === link.id) this.#again(h, 0)
  }

  /** A server's HELLO came on `link`: each open with a hint out there has reached a server. */
  reached(link: Link): void {
    for (const s of link.asks.values()) if (s.hint !== null) this.#emit(s.hint.res, { kind: 'reached' })
  }

  /** `h` goes again after `ms`. */
  #again(h: Hint, ms: number): void {
    h.state = 'again'
    h.wait = null
    h.at = this.#net.now + ms
  }

  /** The answer to `h` on `link`, by 2.2's table. A LinkFault leaves it out on the link, which is then lost. */
  answer(link: Link, h: Hint, ans: Answer): void {
    if (ans.code === DONE && ans.check === null) throw new LinkFault('a hint\'s done with no check')
    // Of fero's own codes (block 140) a hint takes no-leader, retry and moved: any other is a
    // fault, so none ends an open.
    if (ans.code >= NO_LEADER && !hasRetry(ans.code)) throw new LinkFault(`a hint answered ${codeName(ans.code) ?? ans.code}`)
    link.asks.delete(ans.ask)
    if (h.state === 'done') return
    const res = h.res
    // A check of another id than the first check gave is the address's refusal (`soft-directory.13`).
    const other = ans.code === DONE && ans.check !== null && this.otherId(res, ans.check)
    if (ans.code === DONE && ans.check !== null && !other) {
      h.state = 'done'
      this.learn(res, link, ans.check)
      res.learned = true
      this.#tellLearned()
      // A SUB that waited for this check may go.
      if (this.#reads.due()) this.#net.poke()
      return
    }
    // The check did not pass here, so the next copy on this link carries it (2.2, "A check on every
    // link"): an id alone would be told `wrong-cluster` for ever, with no verdict.
    link.checked.delete(res.name)
    if (hasRetry(ans.code)) {
      // A link's own hint told moved: what waits for it goes to the server named, and asks there.
      if (h.fixed !== null && ans.code === MOVED && ans.where !== null) {
        h.state = 'done'
        this.#reads.movedCheck(res, link, ans.where)
        return
      }
      // A moved names who answers the check: the hint goes there next. A retry's goes to the next
      // seed, and comes back round to this one in turn (spec/HEAL.md 2.13, V5-84).
      if (ans.code === MOVED && ans.where !== null) h.to = ans.where
      else if (h.fixed === null && ans.code === RETRY) {
        h.to = null
        h.turn++
      }
      this.#again(h, Math.max(ans.retryAfter ?? 0, h.fixed === null ? this.#net.lineWait : AGAIN_MS))
      if (h.at <= this.#net.now) this.#net.poke()
      return
    }
    const code = other ? WRONG_CLUSTER : ans.code
    // A link's own hint, refused: each subscription waiting on it stops.
    if (h.fixed !== null) {
      h.state = 'done'
      this.#reads.refusedCheck(res, link, code)
      return
    }
    // `wrong-cluster` drops the address, and the next is tried; once each is dropped, `hosts`
    // end the open and a listing's look up again. Off, the open ends with it.
    const seeds = res.seeds
    if (code === WRONG_CLUSTER && rule('soft-directory.8', () => true, false)) {
      if (seeds.members) {
        // A member's refusal is its failure (`soft-directory.9`): the next member, as at a lost link.
        seeds.fail(link.address, this.#net.now)
        this.#next(h)
      } else if (seeds.drop(link.address, this.#net.now)) {
        // The address after it, which takes its turn now.
        h.to = null
        this.#again(h, 0)
        this.#net.poke()
      } else if (seeds.finds) h.state = 'find'
      else this.#refused(h, code)
      return
    }
    seeds.fail(link.address, this.#net.now)
    this.#refused(h, code)
  }

  /** `h` is refused for good: its open fails, unless it had resolved, as a hint to learn again has. */
  #refused(h: Hint, code: number): void {
    h.state = 'done'
    if (!h.res.told) this.#failed(h.res, code)
  }

  /** Whether `check` names another id than the resource's first check gave (`soft-directory.13`). Off, any id is taken. */
  otherId(res: Resource, check: CheckAnswer): boolean {
    return rule('soft-directory.13', () => res.id !== ZERO16 && !sameBytes(res.id, check.resource), false)
  }

  /**
   * Takes a check's answer, a hint's or an attempt's: the resource id, its incarnation, the layout
   * and the leaders. Gives the groups with a new leader.
   */
  learn(res: Resource, link: Link, check: CheckAnswer): readonly number[] {
    res.id = check.resource
    res.incarnation = check.incarnation
    res.seeds.answered(check)
    res.routes ??= new Routes()
    const fresh = res.routes.learn(check)
    link.known.add(res.name)
    this.#learned(res, fresh)
    return fresh
  }

  /** Tells each open whose hint and `#sessions`' are both answered (`open.2`'s half). */
  #tellLearned(): void {
    if (this.#resources.get(SESSIONS)?.learned !== true) return
    for (const res of this.#resources.values()) if (res.learned && res.name !== SESSIONS) this.#emit(res, { kind: 'learned' })
  }

  /**
   * The check of `res` was refused for good: its open fails and is forgotten, so a later open of
   * the name starts again. `#sessions`' failure fails every open that waits on it.
   */
  #failed(res: Resource, code: number): void {
    const error = fromWire(code, { outcome: 'refused', resource: res.name, detail: 'the open\'s check' })
    for (const r of [...this.#resources.values()]) {
      if (r !== res && !(res.name === SESSIONS && !r.told)) continue
      this.#forget(r)
      if (r.name !== SESSIONS) this.#emit(r, { kind: 'failed', error })
    }
    this.#last()
  }

  /**
   * With no app's resource left, `#sessions` is forgotten too, and the next open starts as the
   * first did, maybe at other `hosts` (2.2, "The handle").
   */
  #last(): void {
    if (this.apps().length > 0) return
    this.#resources.clear()
    this.#finder.clear()
    for (const h of this.#hints) h.state = 'done'
    this.#hints = []
    this.#over()
  }

  #forget(res: Resource): void {
    this.#resources.delete(res.name)
    this.#finder.remove(res.seeds)
    this.#hints = this.#hints.filter((h) => h.res !== res)
  }

  /**
   * `link` is lost. A hint out or waiting there goes to the next seed after 200 ms; a link's own
   * hint ends with it.
   */
  lost(link: Link): void {
    for (const h of this.#hints) {
      if (h.fixed === link) h.state = 'done'
      else if (h.state === 'wait' && h.wait === link.id) this.#next(h)
    }
    for (const { hint } of link.asks.values()) if (hint?.state === 'out') this.#next(hint)
  }

  #next(h: Hint): void {
    h.to = null
    h.turn++
    this.#again(h, AGAIN_MS)
  }

  /** Ends `res`, its open refused `closed` if it had not resolved. */
  end(res: Resource): void {
    res.closed = true
    this.#forget(res)
    this.#emit(res, { kind: 'failed', error: refused('closed', res.name, { detail: 'close() before the open resolved' }) })
    this.#last()
  }
}
