// The opens (client DESIGN 2.2): each resource this client has opened, with its routes and its
// handles, and the hints that learn those routes. A hint is an ASK of kind 5 with the resource
// check, sent to a seed. The first open brings `#sessions`' hint beside its own, and an open
// resolves once both are answered (`open.2`). Where a hint goes is the resource's seeds (find.ts):
// its `hosts`, or what a directory lists; a hint waits while there is none. With no such answers
// within `connect.wait` the open says who is missing and resolves all the same (`open.4`): what
// is asked of it waits for the layout.
//
// A table's removal (spec/DROP.md 2 and 3) is a hint of its own: it learns the table's id as an open
// does, and the server that gave it is then asked to remove the table, and answers once it is gone.
import { on, rule } from './rule.ts'
import { DONE, DROPPED, MOVED, NO_LEADER, RETRY, WRONG_CLUSTER, codeName } from './codec/code.ts'
import { type Answer, type CheckAnswer, hasRetry } from './codec/answer.ts'
import { type AskHead } from './codec/ask.ts'
import { VERSION } from './codec/frame.ts'
import { hexOf, sameBytes } from './codec/num.ts'
import { FeroError, fromWire, refused } from './error.ts'
import { noRows } from './get.ts'
import { clean } from './fault.ts'
import { type LiveLink } from './connect.ts'
import { type Link, LinkFault, type Links, ZERO16 } from './link.ts'
import { Routes } from './route.ts'
import { AGAIN_MS, type Net, soonest } from './net.ts'
import { type Selections } from './select.ts'
import { type Finder, Seeds } from './find.ts'
import { type Keys } from './opening.ts'
import { type Rows, depthOf, otherRows, rowsAt } from './shape.ts'

/** The system resource whose hint rides beside a client's first open. */
export const SESSIONS = '#sessions'

/**
 * What happens to an open: its hints are answered, or `connect.wait` passed first (`late`), or it
 * is refused. Only `open.2`'s off form hears `reached`.
 */
export type OpenEvent = { kind: 'reached' } | { kind: 'learned' } | { kind: 'late' } | { kind: 'failed', error: Error }

/** One resource this client has opened: its seeds, its check's answer and its routes. */
export interface Resource {
  readonly name: string
  readonly seeds: Seeds
  /** The resource id (SHAPES 7.5 field 3), from its first check's answer: `ZERO16` until then. */
  id: Uint8Array
  /** Its home group's incarnation, from its check's answer: 0 until then. */
  incarnation: number
  routes: Routes | null
  /** The servers of the layout that refused its check since they last passed it: one each, and it is given up (`elsewhere`). */
  readonly refusers: Set<string>
  /** Settled as its routes are learned, by `knows`: a log reader made before waits for it. */
  readonly known: Promise<void>
  readonly knows: () => void
  /**
   * How its rows are kept (shape.ts): as an open `said`, and from its first check's answer as its
   * log says (`resource-shape.1`). Null before both, until a key is read: then it is taken for
   * plain rows, and what was asked so is refused where the log says another.
   */
  rows: Rows | null
  said: boolean
  /** How many steps of a key are its row. */
  readonly depth: number
  /** Its hint was answered. */
  learned: boolean
  /** Its open was told `learned`, `late` or `failed`. */
  told: boolean
  /** The drop of `connect.wait`'s timer, while its open waits. */
  late: (() => void) | null
  /** Its handles not closed: the resource ends at its last (`open.6`). */
  handles: number
  /** When a server was last asked who leads for an app that listens (cluster.ts). */
  asked: number
  /** Its reading keys, in ms, from its first open (opening.ts): `linger.ms` and `connect.wait`. */
  readonly linger: number
  readonly wait: number
  closed: boolean
  /** What refused its check for good, after its open had gone on without a server: what is asked of it later is refused so too. */
  failed: FeroError | null
  /** The handles whose open gave a `hold`, each to its close(). */
  readonly holds: Set<Holder>
  readonly listeners: ((e: OpenEvent) => void)[]
}

/**
 * One handle of a resource, as each open gives one: its close() closes it alone (`open.6`). `all`:
 * the whole its open holds, `hold: 'all'` (`open.3`). `size`: its hold as a size, in bytes, else 0
 * (`share.3`).
 */
export interface Holder { readonly res: Resource, closed: boolean, readonly all: LiveLink | null, readonly size: number }

/** Whether `res`'s open was answered: a refusal ends it no more. One that went on without a server is not. */
const answered = (res: Resource): boolean => res.told && res.learned

/** The refusal of an open its client ended first. */
export const shut = (name: string): FeroError => refused('closed', name, { detail: 'close() before the open resolved' })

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
  /** The removal of its table, on a hint that is one. */
  readonly drop: Drop | null
}

/** A table's removal: its id, from the first server that gave it on, so one call removes one table; whether one was asked to remove it; and how it ends, told once, with why it was not done or null. */
interface Drop { id: Uint8Array | null, asked: boolean, readonly named: () => void, readonly over: (why: FeroError | null) => void }

/** The resources open, by name, and their hints not answered. */
export class Opens {
  readonly #net: Net
  readonly #links: Links
  readonly #reads: Selections
  readonly #finder: Finder
  readonly #learned: (res: Resource, fresh: readonly number[]) => void
  readonly #failure: (res: Resource, error: FeroError, over: boolean) => void
  readonly #over: () => void
  readonly #resources = new Map<string, Resource>()
  #hints: Hint[] = []
  /** The removals under way. */
  #drops = 0
  /** The id of each table this client heard was removed: none is opened again. */
  readonly #gone = new Set<string>()

  /**
   * `learned` is told each check's answer taken: the resource, whose routes are known now, and its
   * groups with a new leader. `failure` is told each resource whose check was refused for good, and
   * with `over` false one that goes on, where what was asked of it is refused (`resource-shape.1`).
   * `over` is told when the last app's resource ended or failed.
   */
  constructor(net: Net, links: Links, reads: Selections, finder: Finder, learned: (res: Resource, fresh: readonly number[]) => void, failure: (res: Resource, error: FeroError, over: boolean) => void, over: () => void) {
    this.#net = net
    this.#links = links
    this.#reads = reads
    this.#finder = finder
    this.#learned = learned
    this.#failure = failure
    this.#over = over
  }

  get(name: string): Resource | undefined { return this.#resources.get(name) }

  /** Every app's resource, `#sessions` left out. */
  apps(): Resource[] { return [...this.#resources.values()].filter((r) => r.name !== SESSIONS) }

  /** Opens `name` on its `hosts`, or, with none, through `rendezvous`: its hint goes at the next drain. */
  add(name: string, hosts: readonly string[], rendezvous: readonly string[], keys: Keys, rows: Rows | null): Resource {
    const seeds = new Seeds(name, hosts, rendezvous, this.#net.now)
    let knows = (): void => {}
    const known = new Promise<void>((ok) => { knows = ok })
    const res: Resource = { name, seeds, id: ZERO16, incarnation: 0, routes: null, refusers: new Set(), known, knows, rows, said: rows !== null, get depth() { return depthOf(this.rows ??= true) }, learned: false, told: false, late: null, handles: 0, closed: false, failed: null, holds: new Set(), listeners: [], linger: keys.linger, wait: keys.wait, asked: -Infinity }
    this.#resources.set(name, res)
    this.#finder.add(seeds)
    this.#hint(res, null)
    return res
  }

  /**
   * `res` has seeds to ask, a listing's or its `hosts` once each member failed, `lost` the last: its
   * hints that waited for seeds go. Once its open has resolved, a hint goes with the check, to learn
   * the resource from them (`soft-directory.9`), the one after `lost` first.
   */
  found(res: Resource, lost: string | null): void {
    let waits = false
    for (const h of this.#hints) {
      if (h.res !== res || h.fixed !== null || h.state === 'done') continue
      if (h.drop === null) waits = true
      if (h.state === 'find') this.#again(h, 0)
    }
    if (!waits && res.learned) this.#hint(res, null).turn = lost === null ? 0 : res.seeds.after(lost)
    this.#net.poke()
  }

  /** A hint with `res`'s check on `link` alone, unless one is out there. */
  check(res: Resource, link: Link): void {
    if (this.#hints.some((h) => h.fixed === link && h.res === res && h.state !== 'done')) return
    this.#hint(res, link)
    this.#net.poke()
  }

  /**
   * Each member of `s`'s resource has failed: every server whose link is up is asked its check. One
   * that answered before is asked again only where each names itself alone, as the servers that share
   * a folder do.
   */
  around(s: Seeds): void {
    const res = this.#resources.get(s.name)
    if (res?.seeds !== s) return
    const alone = new Set(res.routes?.all()).size === 1
    for (const link of this.#links.all()) if (link.state === 'up' && !link.directory && (alone || !link.known.has(s.name))) this.check(res, link)
  }

  #hint(res: Resource, fixed: Link | null, drop: Drop | null = null): Hint {
    const h: Hint = { res, turn: 0, copies: 0, state: 'new', at: this.#net.now, wait: null, to: null, fixed, drop }
    this.#hints.push(h)
    return h
  }

  /**
   * Has the table of `res` removed: `over` is told once, with why it was not within `timeout` ms, or
   * null. It outlives `res`, which ends here as soon as a server says that its table goes.
   */
  drop(res: Resource, timeout: number, named: () => void, over: (why: FeroError | null, id: Uint8Array | null) => void): void {
    this.#drops++
    const drop: Drop = { id: null, asked: false, named, over: (why) => {
      if (h.state === 'done') return
      h.state = 'done'
      if (why === null && drop.id !== null) this.gone(drop.id)
      late()
      over(why, drop.id)
      this.#drops--
      this.#last()
    } }
    const h = this.#hint(res, null, drop)
    const late = this.#net.after(timeout, () => {
      drop.over(drop.asked
        ? new FeroError({ code: 'timeout', outcome: 'unknown', resource: res.name, detail: `the table was not gone within ${timeout} ms`, hint: 'The removal goes on once most of its servers are up. Call fero.drop() again to wait for its end.' })
        : refused('timeout', res.name, { detail: `no server that has the table open answered within ${timeout} ms. ${res.seeds.missing}`, hint: 'Nothing was removed. Call fero.drop() while a server has the table open, or in the server\'s own program.' }))
    })
    this.#net.poke()
  }

  /** The table `id` was removed. */
  gone(id: Uint8Array): void { this.#gone.add(hexOf(id)) }

  /** The client ends: each removal under way is told `closed`. What a server was asked goes on there. */
  stop(what: string): void {
    for (const h of this.#hints) h.drop?.over(new FeroError({ code: 'closed', outcome: h.drop.asked ? 'unknown' : 'refused', resource: h.res.name, detail: `${what} while fero.drop() waited` }))
  }

  /** `fn` is told what happens to the open: at once, if one of `res` has resolved. The first to wait starts `connect.wait`. */
  listen(res: Resource, fn: (e: OpenEvent) => void): void {
    if (res.told) return fn({ kind: res.learned ? 'learned' : 'late' })
    res.listeners.push(fn)
    res.late ??= this.#net.after(res.wait, () => { this.#late(res) })
  }

  /**
   * No server answered `res`'s open within `connect.wait`: it says who is missing, once, and
   * resolves with no layout (`open.4`). Off, it waits for good.
   */
  #late(res: Resource): void {
    rule('open.4', () => {
      this.#net.say(clean(`fero: no server of ${res.learned ? SESSIONS : res.name} in the project ${this.#links.project} answered in ${res.wait / 1000} s, so open() goes on without one, and what needs one waits for it. ${res.seeds.missing}`))
      this.#emit(res, { kind: 'late' })
    })
  }

  #emit(res: Resource, e: OpenEvent): void {
    if (res.told) return
    if (e.kind !== 'reached') {
      res.told = true
      res.late?.()
    }
    for (const fn of res.listeners) fn(e)
  }

  /** Whether an open is neither resolved nor refused, or a removal goes on. */
  waiting(): boolean {
    if (this.#drops > 0) return true
    for (const res of this.#resources.values()) if (res.name !== SESSIONS && !res.told) return true
    return false
  }

  /** Whether a hint is due: new, its wait passed, or its copy out with no answer in the resend span. */
  due(): boolean { return this.#hints.some((h) => this.#isDue(h)) }

  #isDue(h: Hint): boolean { return h.state === 'new' || (this.#goesAgain(h) && h.at <= this.#net.now) }

  #goesAgain(h: Hint): boolean { return h.state === 'again' || h.state === 'out' }

  /** When a hint next goes again, or null. */
  next(): number | null { return soonest(...this.#hints.map((h) => (this.#goesAgain(h) ? h.at : null))) }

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
    h.state = 'out'
    h.at = now + span
    const check = { name: res.name, version: VERSION, incarnation: 0 }
    if (h.drop !== null) {
      h.drop.asked = h.drop.id !== null
      link.drop(h.drop.id ?? check, span, { attempt: null, copy: h.copies++, left: false, hint: h })
      return
    }
    const head: Omit<AskHead, 'ask'> = {
      kind: 'hint', resource: res.id, check,
      numbers: { stream: session, number: 0, floor: 0, before: 0 },
      copy: h.copies++, callId: 0, timeLeft: span, stage: 0, rows: [], path: [],
    }
    link.ask(head, null, { attempt: null, copy: head.copy, left: false, hint: h })
    link.checked.add(res.name)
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
    const { drop } = h
    if (ans.code === DONE && ans.check === null && drop?.asked !== true) throw new LinkFault('a hint\'s done with no check')
    // Of fero's own codes (block 140) a hint takes no-leader, retry, moved and dropped: any other is
    // a fault, so none ends an open.
    if (ans.code >= NO_LEADER && !hasRetry(ans.code) && ans.code !== DROPPED) throw new LinkFault(`a hint answered ${codeName(ans.code) ?? ans.code}`)
    link.asks.delete(ans.ask)
    if (h.state === 'done') return
    const res = h.res
    // The table this client had of the name was removed, wherever it is asked after (spec/DROP.md 3).
    if (ans.code === DROPPED) {
      h.state = 'done'
      return this.#net.dropped(res)
    }
    // A server that still has one open this client knows was removed is behind the others.
    if (ans.code === DONE && ans.check !== null && this.#gone.has(hexOf(ans.check.resource))) {
      link.checked.delete(res.name)
      res.seeds.again()
      return this.#next(h)
    }
    if (drop !== null && ans.code === DONE) {
      if (ans.check === null) return drop.over(null)
      // The table's id: the server that gave it is asked next.
      drop.id = ans.check.resource
      drop.named()
      h.to = link.address
      this.#again(h, 0)
      this.#net.poke()
      return
    }
    // A check of another id than the first check gave is the address's refusal (`soft-directory.13`).
    const other = ans.code === DONE && ans.check !== null && this.otherId(res, ans.check)
    if (ans.code === DONE && ans.check !== null && !other) {
      h.state = 'done'
      this.learn(res, link, ans.check)
      if (res.failed !== null) return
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
        res.seeds.again()
      }
      this.#again(h, Math.max(ans.retryAfter ?? 0, drop !== null ? this.#net.lineWait || AGAIN_MS : h.fixed === null ? this.#net.lineWait : AGAIN_MS))
      if (h.at <= this.#net.now) this.#net.poke()
      return
    }
    const code = other ? WRONG_CLUSTER : ans.code
    // A link's own hint, refused: each subscription waiting on it stops.
    if (h.fixed !== null) {
      h.state = 'done'
      this.#reads.refusedCheck(res, link, code, code === WRONG_CLUSTER && this.elsewhere(res, link.address))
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

  /** `h` is refused for good: its open fails, unless it was answered, as a hint to learn again has been. A table no server has is removed. */
  #refused(h: Hint, code: number): void {
    if (h.drop !== null) return h.drop.over(code === WRONG_CLUSTER ? null : fromWire(code, { outcome: 'refused', resource: h.res.name, detail: 'fero.drop()' }) as FeroError)
    h.state = 'done'
    if (!answered(h.res)) this.#failed(h.res, code)
  }

  /**
   * The server at `address` refused the check of `res` as no table of its own. Gives whether another
   * server of the layout is still to be asked: this one's app may open it later than the others', as
   * after a removal, or have closed it alone. Once each has refused it, it is given up.
   */
  elsewhere(res: Resource, address: string): boolean {
    const { refusers } = res
    refusers.add(address)
    if (res.routes?.all().some((a) => !refusers.has(a)) === true) return true
    refusers.clear()
    return false
  }

  /** Whether `check` names another id than the resource's first check gave (`soft-directory.13`). Off, any id is taken. */
  otherId(res: Resource, check: CheckAnswer): boolean {
    return rule('soft-directory.13', () => res.id !== ZERO16 && !sameBytes(res.id, check.resource), false)
  }

  /**
   * Takes a check's answer, a hint's or an attempt's: the resource id, its incarnation, the layout
   * and the leaders. Gives the groups with a new leader: none where its word on the rows ended the
   * resource.
   */
  learn(res: Resource, link: Link, check: CheckAnswer): readonly number[] {
    this.#shape(res, rowsAt(check.shape))
    if (res.failed !== null) return []
    res.id = check.resource
    res.incarnation = check.incarnation
    res.seeds.answered(check)
    res.refusers.delete(link.address)
    res.routes ??= new Routes(() => { this.#net.pulse.beat() })
    const fresh = res.routes.learn(check)
    res.knows()
    link.known.add(res.name)
    this.#learned(res, fresh)
    return fresh
  }

  /**
   * How its log says `res`'s rows are kept, which holds from its first answer on
   * (`resource-shape.1`). An open that said another word fails, and its resource with it. One that
   * said none went on before the answer with plain rows: each ask of a key made so is refused, as
   * is any read where the log keeps no rows.
   */
  #shape(res: Resource, holds: Rows): void {
    const { rows, said, name } = res
    // Off, an open's own word stands.
    if (rows === holds || !rule('resource-shape.1', on, rows === null)) return
    if (said) return this.#fail(res, otherRows(name, rows as Rows, holds))
    if (holds === false) this.#failure(res, noRows(name, 'a read'), false)
    else if (rows !== null) this.#failure(res, otherRows(name, rows, holds), false)
    res.rows = holds
  }

  /** Tells each open whose hint and `#sessions`' are both answered (`open.2`'s half). */
  #tellLearned(): void {
    if (this.#resources.get(SESSIONS)?.learned !== true) return
    for (const res of this.#resources.values()) if (res.learned && res.name !== SESSIONS) this.#emit(res, { kind: 'learned' })
  }

  /**
   * The check of `res` was refused for good: its open fails and is forgotten, so a later open of
   * the name starts again. `#sessions`' failure fails every open that waits on it. One that went on
   * without a server has a handle: what waits on that, and what comes later, is refused so too.
   */
  #failed(res: Resource, code: number): void {
    this.#fail(res, fromWire(code, { outcome: 'refused', resource: res.name, detail: 'the open\'s check' }) as FeroError)
  }

  #fail(res: Resource, error: FeroError): void {
    for (const r of [...this.#resources.values()]) {
      if (r !== res && !(res.name === SESSIONS && !answered(r))) continue
      this.#forget(r)
      if (r.name === SESSIONS) continue
      r.closed = true
      r.failed = error
      this.#failure(r, error, true)
      this.#emit(r, { kind: 'failed', error })
    }
    this.#last()
  }

  /**
   * With no app's resource left, `#sessions` is forgotten too, and the next open starts as the
   * first did, maybe at other `hosts` (2.2, "The handle").
   */
  #last(): void {
    if (this.apps().length > 0 || this.#drops > 0) return
    this.#over()
    this.#resources.clear()
    this.#finder.clear()
    for (const h of this.#hints) h.state = 'done'
    this.#hints = []
  }

  #forget(res: Resource): void {
    this.#resources.delete(res.name)
    this.#finder.remove(res.seeds)
    this.#hints = this.#hints.filter((h) => h.res !== res || h.drop !== null)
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
    this.#emit(res, { kind: 'failed', error: shut(res.name) })
    this.#last()
  }
}
