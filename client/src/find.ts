// Where a resource's hints go (spec/HEAL.md 2.13, "Finding" and "The client's numbers"): the
// `hosts` its open names, or, with none, what a directory lists for it and then the members its
// check names. Each resource has its seeds (`Seeds`); the client's `Finder` puts each lookup on a
// directory link (link.ts) to a `rendezvous` address and reads each `LISTING`.
//
// A lookup goes at once; after a listing that names nothing, or a lost link, the next waits
// 100 ms, then twice the last, at most 5 s, and a listing with an address starts the wait again
// (`soft-directory.10`). Each lookup after one that failed goes to the next `rendezvous` address.
// A directory link closes once no lookup waits on it, and is taken for lost when a lookup has
// waited 5 s there: the box of a stopped process still takes the link, and nothing comes back.
//
// An address whose check is answered `wrong-cluster`, or names another id than the first check
// gave, is dropped and the next tried (`soft-directory.8`, `.13`): once each of `hosts` is
// dropped, with no `retry` among their answers, the open ends `wrong-cluster`. A listed address whose dial fails or whose link is lost
// has failed, and is still tried; once each listed address is dropped or has failed, the resource
// looks up again after the wait a listing that names nothing gives. Once a check is answered, the
// members it names are the seeds, a lookup not yet sent is called off and the wait starts again,
// and a listing still out changes nothing; a lookup goes again, at once, only once each member
// has failed since a check was last answered, its link lost, its dial failed or its check
// refused, and they are still tried (`soft-directory.9`). `hosts` stay the seeds, in the order
// the app gave: once each member has failed, a hint goes to them, if one of them is no member.
import { rule } from './rule.ts'
import { type Listing, putLookup } from './codec/heal.ts'
import { type Link, LinkFault, type Links } from './link.ts'
import type { Routes } from './route.ts'

/** The `rendezvous` a client with no `hosts` asks unless given (spec/HEAL.md 2.13). */
export const RENDEZVOUS = '127.0.0.1:3376'
/** The `rendezvous` of an open with `hosts`: none. */
const NONE: readonly string[] = []
/** The wait after the first lookup that names nothing, and the longest wait. */
export const LOOK_MS = 100
export const LOOK_MOST_MS = 5000

/** Where one resource's hints go, and its lookups. */
export class Seeds {
  readonly name: string
  /** The `rendezvous` addresses, empty when its open named `hosts`: those are never looked up. */
  readonly rendezvous: readonly string[]
  /** The addresses tried in turn: the hosts, a listing's, or the members a check named; then the other servers of a folder. */
  list: readonly string[]
  /** The `hosts` of its open. */
  readonly #hosts: readonly string[]
  /** The addresses a check dropped (`soft-directory.8`), made at the first. */
  #dropped: Set<string> | null = null
  /** The list is the members a check named (`.9`). */
  #members = false
  /** The resource's routes, once a check was answered: they have the members. */
  #routes: Routes | null = null
  /** The addresses that failed since the list was set or a check answered. */
  #failed: Set<string> | null = null
  /** A check was answered while a lookup was out: its listing changes nothing. */
  #stale = false
  /** When the next lookup goes; null while none is to go. */
  at: number | null
  /** The last wait: 0 until a lookup named nothing or failed. */
  wait = 0
  /** The rendezvous address the next lookup goes to, by turn. */
  turn = 0
  /** The directory link its lookup is out or waits on, and its number once sent. */
  on: Link | null = null
  number = -1
  /** When the lookup that is out has waited long enough. */
  until = 0

  /** With no `hosts`, it finds through `rendezvous`, or [`RENDEZVOUS`] when that is empty. */
  constructor(name: string, hosts: readonly string[], rendezvous: readonly string[], now: number) {
    this.name = name
    this.list = this.#hosts = hosts.slice()
    this.rendezvous = hosts.length > 0 ? NONE : rendezvous.length > 0 ? rendezvous.slice() : [RENDEZVOUS]
    this.at = hosts.length === 0 ? now : null
  }

  /** Whether it finds through a directory. */
  get finds(): boolean { return this.rendezvous.length > 0 }

  /** The address of turn `turn` that is not dropped, or null while there is none. */
  pick(turn: number): string | null {
    const dropped = this.#dropped
    const live = dropped === null || dropped.size === 0 ? this.list : this.list.filter((a) => !dropped.has(a))
    return live.length === 0 ? null : live[turn % live.length] as string
  }

  /** The turn of the address after `address`. */
  after(address: string): number { return this.list.indexOf(address) + 1 }

  /** Who has not answered, for `connect.wait`'s line: each address asked, or the directory that gave none. */
  get missing(): string {
    return this.list.length > 0 ? `Missing: ${this.list.join(', ')}.` : `No address came from the directory at ${this.rendezvous.join(' or ')}: check that its server runs, and is in that project.`
  }

  /**
   * The members a check named, whose failures count: with `hosts`, while one is not among them, since
   * with each host a member, a copy that goes round the members asks every host.
   */
  get #known(): readonly string[] {
    const members = this.#routes?.each() ?? NONE
    return !this.finds && this.list.every((a) => members.includes(a)) ? NONE : members
  }

  /** Whether other servers than the members are asked once those failed: `hosts`, or the others of a folder. */
  get beside(): boolean { return !this.finds || this.list.length > this.#known.length }

  /** Whether the seeds are the members a check named (`.9`): a refusal there is a failure, not a drop. */
  get members(): boolean { return this.#members }

  /**
   * The check at `address` is refused, or named another id (`.8`, `.13`). Gives whether an
   * address is left: with none left, a resource that finds looks up again after the wait a
   * listing that names nothing gives.
   */
  drop(address: string, now: number): boolean {
    if (this.list.includes(address)) (this.#dropped ??= new Set()).add(address)
    if (this.pick(0) !== null) return true
    if (this.finds && this.at === null && this.on === null) this.#later(now)
    return false
  }

  /**
   * A server at one of `hosts` has the name and not the table yet: another that was dropped may
   * have opened it since, so each is asked again in its turn.
   */
  again(): void { if (!this.finds) this.#dropped?.clear() }

  /**
   * A check was answered: no lookup is owed, so one not yet sent is called off and the wait starts
   * again, and one out changes nothing when its listing comes. The members it named, `routes` has
   * them, are the seeds, or with `hosts` stand beside them (`.9`), and the servers that share a folder
   * with one are asked after them. Off, none is learned.
   */
  answered(routes: Routes): void {
    this.wait = 0
    if (this.on === null) this.at = null
    else this.#stale = true
    rule('soft-directory.9', () => {
      const members = routes.each(), first = this.finds ? members : this.#hosts
      this.list = [...first, ...routes.all().filter((a) => !members.includes(a) && !first.includes(a))]
      this.#routes = routes
      this.#failed?.clear()
      if (!this.finds) return
      this.#dropped?.clear()
      this.#members = true
    })
  }

  /**
   * The seed at `address` failed: its link lost, its dial failed or, a member's, its check refused.
   * Once each seed, or each member, is dropped or has failed, a lookup goes: at once for members, else
   * after the wait a listing that names nothing gives. Gives whether each member a check named has failed, so that
   * the hosts are asked, none of them dropped, or the other servers linked beside that lookup.
   */
  fail(address: string, now: number): boolean {
    const list = this.finds && !this.#members ? this.list : this.#known
    if (!list.includes(address)) return false
    const failed = (this.#failed ??= new Set()).add(address)
    if (this.at !== null || this.on !== null) return false
    for (const a of list) if (!failed.has(a) && !(this.finds && this.#dropped?.has(a) === true)) return false
    if (this.#members) this.at = now
    else if (this.finds) this.#later(now)
    else this.#dropped?.clear()
    return this.#members || !this.finds
  }

  /**
   * A listing: its addresses are the seeds, the members still tried behind them, and the wait
   * starts again. Gives whether it named an address that is taken. One that names none looks up
   * again later; one a check answered past changes nothing.
   */
  listed(addresses: readonly string[], now: number): boolean {
    this.on = null
    this.number = -1
    if (this.#stale) {
      this.#stale = false
      return false
    }
    if (addresses.length === 0) {
      this.#later(now)
      return false
    }
    const kept = this.#members ? this.list.filter((a) => !addresses.includes(a)) : []
    this.list = [...addresses, ...kept]
    this.#dropped?.clear()
    this.#members = false
    this.#failed?.clear()
    this.wait = 0
    return true
  }

  /**
   * Its directory link is lost: the next lookup goes to the next address, after the wait, unless
   * a check was answered since this one went.
   */
  lost(now: number): void {
    this.on = null
    this.number = -1
    if (this.#stale) {
      this.#stale = false
      this.turn++
    } else this.#later(now)
  }

  /**
   * The next lookup after the growing wait, at the next `rendezvous` address: one directory may list
   * only addresses this client cannot use. Off, none goes again, and the open waits for good.
   */
  #later(now: number): void {
    this.turn++
    this.wait = this.wait === 0 ? LOOK_MS : Math.min(this.wait * 2, LOOK_MOST_MS)
    this.at = rule('soft-directory.10', () => now + this.wait, null)
  }
}

/** The client's lookups: each resource that finds, and each directory link's lookups out. */
export class Finder {
  readonly #links: Links
  readonly #seeds = new Set<Seeds>()
  /** The lookups out, by directory link and number. */
  readonly #out = new Map<Link, Map<number, Seeds>>()
  #number = 0

  constructor(links: Links) { this.#links = links }

  /** `s`'s resource is open; with `hosts` it is never looked up. */
  add(s: Seeds): void { this.#seeds.add(s) }

  /** `s`'s resource ended: a lookup it has out is let go. */
  remove(s: Seeds): void {
    this.#seeds.delete(s)
    if (s.on !== null) this.#letGo(s.on, s)
  }

  /** Whether a lookup is due at `now`, or has waited long enough. */
  due(now: number): boolean {
    const next = this.next()
    return next !== null && next <= now
  }

  /** Whether a lookup is due or out. */
  finding(): boolean {
    for (const s of this.#seeds) if (s.at !== null || s.on !== null) return true
    return false
  }

  /** When the next lookup is due or has waited long enough, or null. */
  next(): number | null {
    let next: number | null = null
    for (const s of this.#seeds) {
      const at = s.on === null ? s.at : s.until
      if (at !== null && (next === null || at < next)) next = at
    }
    return next
  }

  /**
   * Puts each lookup that is due, and each that waited on a link now up, on its directory link.
   * A link where one has waited long enough goes first.
   */
  send(now: number): void {
    for (const s of this.#seeds) {
      if (s.on !== null && s.until <= now) {
        const silent = s.on
        this.#links.drop(silent)
        this.#links.close(silent)
        this.lost(silent, now)
      }
      if (s.on !== null && s.number < 0 && s.on.state === 'up') this.#put(s.on, s)
      if (s.at === null || s.at > now || s.on !== null) continue
      s.at = null
      const link = this.#links.directoryTo(s.rendezvous[s.turn % s.rendezvous.length] as string)
      s.on = link
      s.until = now + LOOK_MOST_MS
      if (link.state === 'up') this.#put(link, s)
    }
  }

  #put(link: Link, s: Seeds): void {
    const number = this.#number++
    link.message((w) => { putLookup(w, number, s.name) })
    s.number = number
    let out = this.#out.get(link)
    if (out === undefined) {
      out = new Map()
      this.#out.set(link, out)
    }
    out.set(number, s)
  }

  /**
   * A `LISTING` on directory link `link`: the seeds it gave addresses, or null. One for no lookup
   * out there is a fault.
   */
  listing(link: Link, l: Listing, now: number): Seeds | null {
    const out = this.#out.get(link)
    const s = out?.get(l.number)
    if (out === undefined || s === undefined) {
      if (l.number < this.#number) return null
      throw new LinkFault(`a listing for lookup ${l.number}, never asked`)
    }
    out.delete(l.number)
    const taken = s.listed(l.addresses, now)
    this.#closeIdle(link)
    return taken ? s : null
  }

  /** `s`'s lookup on `link` is let go, and the link closes if none waits there. */
  #letGo(link: Link, s: Seeds): void {
    const out = this.#out.get(link)
    if (out !== undefined && s.number >= 0) out.delete(s.number)
    s.on = null
    s.number = -1
    this.#closeIdle(link)
  }

  /** A directory link no lookup waits on closes. */
  #closeIdle(link: Link): void {
    if ((this.#out.get(link)?.size ?? 0) > 0) return
    for (const s of this.#seeds) if (s.on === link) return
    this.#out.delete(link)
    if (link.state === 'closed') return
    this.#links.drop(link)
    this.#links.close(link)
  }

  /** Directory link `link` is lost: each lookup out or waiting there goes again later. */
  lost(link: Link, now: number): void {
    this.#out.delete(link)
    for (const s of this.#seeds) if (s.on === link) s.lost(now)
  }

  /** The seed at `address` failed, for each resource. Gives those whose every member has. */
  failed(address: string, now: number): Seeds[] {
    return [...this.#seeds].filter((s) => s.fail(address, now))
  }

  /** Every resource ended: every lookup is let go; the client closes every link. */
  clear(): void {
    this.#seeds.clear()
    this.#out.clear()
  }
}
