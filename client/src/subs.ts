// The subscriptions on their links (client DESIGN 2.8): which server each goes to, its `SUB`
// with its cursor, its number there, the `END` that lets it go, and when it goes again. What a
// subscription is for, and what its frames do, is its selection's (reads.ts).
//
// A subscription keeps one place in a selection for as long as that needs it: sent elsewhere, it
// is the same object under a new number. `END retry`, `backpressure` and `moved`, a lost link and
// a gap send it elsewhere with its cursor (`subscribe.18`, `.20`); any other end stops it.
import { rule } from './rule.ts'
import { Reader } from './codec/num.ts'
import { type Message, SNAP } from './codec/frame.ts'
import { END_CODE } from './codec/code.ts'
import { LOG, LOG_READ, ONE_READ, PARTITION, STATE, WHOLE, putCredit, putEnd, putSub } from './codec/flow.ts'
import { type EntryAt, type SlotAt } from './codec/cursor.ts'
import { type Link, LinkFault } from './link.ts'
import { AGAIN_MS, type Net } from './net.ts'
import { type Resource } from './opens.ts'
import { type Picture } from './picture.ts'
import { type Routes } from './route.ts'
import type { Served } from './served.ts'
import { type LogPart } from './log.ts'

/** `out`: its `SUB` went, with no whole picture and no `DELTA` yet. `wait`: for its link's dial or check. */
type State = 'new' | 'wait' | 'out' | 'live' | 'again' | 'ended' | 'stopped'

/** One subscription to one group. */
export class Sub {
  /** What it serves: a selection, or a one-time read. */
  readonly sel: Served | LogPart
  /** Its group; -1 while the layout is not known (`open.4`). */
  group: number
  state: State = 'new'
  link: Link | null = null
  /** Its number on its link, or -1. */
  no = -1
  /** It asked for a hint on the link it waits on. */
  asked = false
  /** When it goes again. */
  at = 0
  /** The link it waits on: dialing, or for its check. */
  waitOn: Link | null = null
  /** The servers it left (`subscribe.18`). */
  readonly left = new Set<string>()
  /** The servers that refused its check since its `SUB` last went: once each has, it stops (`Routes.refused`). */
  readonly refused = new Set<string>()
  /** Where `END moved` sent it. */
  next: string | null = null
  /** Its picture must come before any `DELTA`: it went with an empty cursor. */
  awaiting = false
  /** Its picture on its way in, from the first part to the last. */
  picture: Picture | null = null
  /**
   * It goes with an empty cursor, for one fresh picture: again for a must-understand item, or a
   * partition not ready yet that the whole left. A must-understand item in that picture stops it.
   */
  fresh: boolean
  /**
   * It serves rows that went back into the store (`share.3`), and no server has said yet that they
   * are all it has: its `SUB` asks for that word, and no read is answered from them until it, or a
   * picture, is in.
   */
  unsaid = false
  /** Its last run's writer time. */
  lastTime: number | null = null
  /**
   * The number it held before its present one, on a link still up: its link keeps that entry
   * too, so a late frame for it finds this subscription (`subscribe.10`'s off form takes it so).
   * A link keeps no other number of it, and none once it ends.
   */
  prev: { link: Link, no: number } | null = null

  constructor(sel: Served | LogPart, group: number, fresh: boolean) {
    this.sel = sel
    this.group = group
    this.fresh = fresh
  }

  /** Whether its `SUB` is out on a link, or served there. */
  get on(): boolean { return this.state === 'out' || this.state === 'live' }

  /** Whether only its group's leader serves it: a fresh read (`get.3`). */
  get leads(): boolean { return this.sel.kind === 'read' && this.sel.opts.fresh }

  /** Whether it ended, or stopped, for good. */
  get over(): boolean { return this.state === 'ended' || this.state === 'stopped' }

  /** Whether `slot` is its own: its group's by the layout, or its partition's. */
  covers(slot: number): boolean {
    const { sel } = this
    return sel.kind === 'whole' || (sel.kind === 'log' && sel.slot < 0) ? sel.reads.res.routes?.groupOf(slot) === this.group : slot === sel.slot
  }
}

/** A `SUB` with no place: for a picture, or now. */
const NOW = { cursor: [], at: null }

/** A frame's sub number: its body's first varint. */
const subNumber = (body: Uint8Array): number => new Reader(body).varintOrBig()

/** Every subscription of a client not ended. */
export class Subs {
  readonly #net: Net
  readonly #all = new Set<Sub>()
  /** `END`s to send at the next drain. */
  #ends: { link: Link, no: number }[] = []

  constructor(net: Net) { this.#net = net }

  get size(): number { return this.#all.size }

  /** A new subscription, which goes at the next drain. `fresh`: for one fresh picture. */
  open(sel: Served | LogPart, group: number, fresh = false): Sub {
    const s = new Sub(sel, group, fresh)
    this.#all.add(s)
    return s
  }

  // ---- Sending ----

  /** Whether one is due to go, or an `END` waits. */
  due(): boolean {
    if (this.#ends.length > 0) return true
    for (const s of this.#all) if (this.#isDue(s)) return true
    return false
  }

  /** When one next goes again, its wait over, or null. */
  next(): number | null {
    let at: number | null = null
    for (const s of this.#all) if (s.state === 'again' && (at === null || s.at < at)) at = s.at
    return at
  }

  #isDue(s: Sub): boolean {
    switch (s.state) {
      // With no layout there is no copy to ask (`open.4`).
      case 'new': return s.sel.reads.res.routes !== null
      case 'again': return s.at <= this.#net.now
      // Its link is up, and the check was answered there or no hint was asked for yet.
      case 'wait': return s.waitOn !== null && s.waitOn.state === 'up' && (!s.asked || s.waitOn.known.has(s.sel.reads.name))
      default: return false
    }
  }

  /** The drain's part: each `END` waiting, then each subscription due, put on its link. */
  send(): void {
    for (const { link, no } of this.#ends) {
      if (link.state === 'up') link.message((w) => { putEnd(w, { sub: no, code: END_CODE, where: null, earliest: null }) })
    }
    this.#ends = []
    for (const s of [...this.#all]) if (this.#isDue(s)) this.#go(s)
  }

  /**
   * The copy a subscription goes to: its group's members turned by the session id, a linked one
   * first, none that refused it while another is there, and none it left. A fresh read's is an
   * attempt's: the leader, else the next in turn.
   */
  #target(s: Sub): string {
    const routes = s.sel.reads.res.routes as Routes
    if (s.leads) return routes.target(s.group)
    const members = routes.members(s.group)
    if (members.length === 0) throw new LinkFault(`the layout names group ${s.group} with no member`)
    const start = Number(this.#net.session % BigInt(members.length))
    const order = [...members.slice(start), ...members.slice(0, start)]
    const open = order.filter((a) => !s.refused.has(a))
    let free = open.filter((a) => !s.left.has(a))
    if (free.length === 0) {
      s.left.clear()
      free = open.length > 0 ? open : order
    }
    return free.find((a) => this.#net.isUp(a)) ?? (free[0] as string)
  }

  /** Puts a subscription's `SUB` on its link, or leaves it waiting on the link's dial or check. */
  #go(s: Sub): void {
    const { sel } = s
    const { res } = sel.reads
    if (s.group < 0) s.group = (res.routes as Routes).groupOf((sel as { slot: number }).slot)
    const link = this.#net.linkTo(s.next ?? this.#target(s))
    if (link.state !== 'up' || !link.known.has(res.name)) {
      // A SUB goes only where the resource's check was answered: a hint first (2.2).
      if (s.waitOn !== link) s.asked = false
      if (link.state === 'up' && !s.asked) {
        this.#net.hint(res, link)
        s.asked = true
      }
      s.state = 'wait'
      s.waitOn = link
      return
    }
    // A log reader's cursor and body are its own (log.ts).
    const log = sel.kind === 'log' ? sel.body() : null
    const { cursor, at } = log ?? this.#cursor(s)
    // The link's window goes before its first SUB (spec/SURFACE.md 5.19 pick 1). Off, the link
    // sends no CREDIT, its frees neither (link.ts): the server holds it to its byte cap alone
    // (`subscribe.31`).
    rule('subscribe.33', () => { link.putWindow() })
    const no = link.nextSub++
    link.subs.set(no, s)
    const selector = sel.kind === 'whole' ? WHOLE : sel.kind === 'part' ? PARTITION : sel.kind === 'log' ? LOG_READ : ONE_READ
    const key = sel.kind === 'whole' || sel.kind === 'log' ? null : sel.kind === 'read' ? sel.rows : [sel.key]
    link.message((w) => { putSub(w, { sub: no, resource: res.id, selector, mode: log === null ? STATE : LOG, group: s.group, cursor, at, key, log: log?.log, fresh: s.leads, word: s.unsaid && (cursor.length > 0 || at !== null), past: log?.past }) })
    // A log reader's own window, its credit, goes after its SUB (spec/LOG.md pick 8).
    if (log !== null) link.message((w) => { putCredit(w, no, log.credit) })
    s.link = link
    s.no = no
    s.state = 'out'
    s.refused.clear()
    s.waitOn = null
    s.asked = false
    s.next = null
    s.awaiting = (cursor.length === 0 && at === null) || sel.kind === 'read'
    s.lastTime = null
    // A partition taken back behind the floor as it went again: it went elsewhere with its cursor
    // (`subscribe.18`, `.20`), and now takes its fresh picture there, since no `DELTA` comes for
    // another row of its slot. Both go in this drain: were the link lost between them, its next
    // `SUB` would go with no cursor.
    if (sel.kind === 'part' && !sel.ready && !s.awaiting) {
      this.refresh(s)
      this.send()
    }
  }

  /** A `SUB`'s cursor: its partition's place, or a whole's in its group's log, the server's positions (`selection.2`); a read's floor. */
  #cursor(s: Sub): { cursor: readonly SlotAt[], at: EntryAt | null } {
    const { sel } = s
    if (sel.kind === 'read') return { cursor: sel.reads.positions.floor(sel.slot), at: null }
    // Off, it subscribes again with no cursor.
    if (sel.kind === 'log' || s.fresh || rule('subscribe.20', () => false, true)) return NOW
    // Off, a place is the client's own count of commits.
    const own = rule('selection.2', () => null, sel.commits)
    if (sel.kind === 'whole') {
      const at = sel.cursor.find((x) => x.group === s.group) ?? null
      return { cursor: [], at: at === null || own === null ? at : { ...at, index: own } }
    }
    const at = sel.places.get(sel.slot)
    return at === undefined ? NOW : { cursor: [{ slot: sel.slot, at: own === null ? at : { epoch: at.epoch, seq: own } }], at: null }
  }

  // ---- Its frames, and its end ----

  /**
   * The subscription a message on `link` is for, or null for a late one, dropped: of a
   * subscription this client ended, or sent elsewhere. A number the link never named is a fault.
   */
  find(link: Link, m: Message): Sub | null {
    const no = subNumber(m.body)
    const s = link.subs.get(no)
    if (s === undefined) {
      if (no > 0 && no < link.nextSub) return null
      throw new LinkFault(`a frame for subscription ${no}, which this link never named`)
    }
    if (s.on && s.link === link && s.no === no) return s
    // Off, a picture is taken by the subscription that took its place (`subscribe.10`).
    return m.verb === SNAP && s.on && !rule('subscribe.10', () => true, false) ? s : null
  }

  /**
   * It ends, or stops, for good. `tell`: with an `END` to its server, if its `SUB` is out there;
   * false where the server ended it. Its links forget its numbers, so a link keeps no
   * subscription it no longer serves, nor the selection and store behind it: a late frame for a
   * number it forgot is told from one it never named by the link's count. A handle the app keeps
   * after its disconnect reaches the subscription, so its picture so far goes now.
   */
  close(s: Sub, state: 'ended' | 'stopped', tell: boolean): void {
    if (tell) this.#tell(s)
    s.state = state
    this.#all.delete(s)
    if (s.link !== null && s.no >= 0 && s.link.subs.get(s.no) === s) s.link.subs.delete(s.no)
    this.#forget(s)
    s.picture = null
  }

  /** Puts `END` for its number, if it is out on a link that is up. */
  #tell(s: Sub): void {
    if (s.link !== null && s.link.state === 'up' && s.on) this.#ends.push({ link: s.link, no: s.no })
  }

  /** Its link forgets the number before its present one. */
  #forget(s: Sub): void {
    if (s.prev !== null && s.prev.link.subs.get(s.prev.no) === s) s.prev.link.subs.delete(s.prev.no)
    s.prev = null
  }

  /**
   * It leaves its number, to go on under another: its link keeps that number for a late frame,
   * and forgets the one before it; on a link that is down, it keeps none.
   */
  #leave(s: Sub): void {
    if (s.link !== null && s.no >= 0) {
      this.#forget(s)
      if (s.link.state === 'up') s.prev = { link: s.link, no: s.no }
      else if (s.link.subs.get(s.no) === s) s.link.subs.delete(s.no)
    }
    s.link = null
    s.no = -1
    s.picture = null
  }

  /**
   * Sends it elsewhere with its cursor (`subscribe.18`, `.20`): `where` if `END moved` named
   * one, else a member it did not leave, after `AGAIN_MS`; or, its link lost, at once where another
   * server whose link is up is its group's only member since. A fresh read's end teaches the routes
   * its group's leader, as an attempt's does. `tell` as [`close`] has it.
   */
  again(s: Sub, where: string | null, tell: boolean): void {
    if (tell) this.#tell(s)
    const link = s.link ?? s.waitOn
    const from = link?.address
    // Leave that server. Off, it may go back there.
    if (from !== undefined) rule('subscribe.18', () => { s.left.add(from) })
    const { routes } = s.sel.reads.res
    if (s.leads && routes !== null) where === null ? routes.next(s.group, from ?? null) : routes.moved(s.group, where)
    s.next = where
    this.#leave(s)
    s.waitOn = null
    s.state = 'again'
    const only = link?.state === 'closed' && where === null ? routes?.only(s.group) ?? null : null
    s.at = this.#net.now + (only !== null && only !== from && this.#net.isUp(only) ? 0 : AGAIN_MS)
  }

  /** What waits to go to `res`'s groups `fresh` goes at once, to one that has another server as its only member (`Routes.learn`). */
  learned(res: Resource, fresh: readonly number[]): void {
    for (const s of this.#all) {
      if (s.state === 'again' && s.sel.reads.res === res && fresh.includes(s.group) && res.routes?.only(s.group) != null) s.at = this.#net.now
    }
  }

  /** Subscribes it again at once, at the same server, with an empty cursor, for a fresh picture. */
  refresh(s: Sub): void {
    this.#tell(s)
    s.next = s.link?.address ?? null
    s.fresh = true
    this.#leave(s)
    s.state = 'new'
  }

  /** A link is lost, and the `END`s for it with it. Gives each subscription on it, or waiting on it. */
  lost(link: Link): Sub[] {
    this.#ends = this.#ends.filter((x) => x.link !== link)
    return [...this.#all].filter((s) => s.waitOn === link || (s.link === link && s.on))
  }

  /** Each subscription of `res` that waits for its check on `link`. */
  waitingFor(res: Resource, link: Link): Sub[] {
    return [...this.#all].filter((s) => s.state === 'wait' && s.waitOn === link && s.sel.reads.res === res)
  }
}
