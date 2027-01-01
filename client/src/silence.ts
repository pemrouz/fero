// A server that says nothing (client DESIGN 2.4; `link-pings.5`). A frozen server, or one whose
// machine left the network without a word, keeps its socket open, so nothing fails. At each tick
// the client looks at every link that something waits on: one silent for a while is asked for a
// sign of life with a `PING`, and one still silent after the patience, or up as long with no
// HELLO, is lost.
import { rule } from './rule.ts'
import { type Link } from './link.ts'
import { TICK_MS, soonest } from './net.ts'

/** The times, in milliseconds. */
export interface Waits {
  /** The silence before a `PING` on a link with an ask out that left since the last one. */
  readonly ask: number
  /** The silence before one on any other link that something waits on. */
  readonly live: number
  /** The silence after a `PING`, or after the link came up, that ends the link. */
  readonly patience: number
}

/** The live client's. A key's candidate is `live` (V5-93): what a quiet page's sign of life costs its server. */
export const WAITS: Waits = { ask: 1000, live: 5000, patience: 2000 }

/** The most the patience doubles to. */
const MOST_MS = 32_000

/** How long a doubled patience lasts before it halves. */
const HALF_MS = 60_000

export class Silence {
  readonly #waits: Waits
  /** The addresses whose last link ended here, and gave no HELLO since. */
  readonly #silent = new Set<string>()
  /** How often the patience doubled, and when it last did or halved. */
  #doubled = 0
  #since = 0

  constructor(waits: Waits) { this.#waits = waits }

  /** The patience at `now`: doubled each time a server left for silent was only slow, halved each minute. */
  #patience(now: number): number {
    while (this.#doubled > 0 && now - this.#since >= HALF_MS) {
      this.#doubled--
      this.#since += HALF_MS
    }
    return Math.min(this.#waits.patience * 2 ** this.#doubled, MOST_MS)
  }

  /** `link`'s HELLO came at `now`: were its address's last link left for silent, the patience was too short. */
  hello(link: Link, now: number): void {
    if (!this.#silent.delete(link.address)) return
    if (this.#patience(now) < MOST_MS) this.#doubled++
    this.#since = now
  }

  /** When `link` is next asked, or ends if nothing comes; null while nothing waits on it. */
  #at(link: Link, now: number): number | null {
    if (link.state !== 'up') return null
    if (link.asked !== null || link.peer === null) return (link.asked ?? link.heard) + this.#patience(now)
    if (link.asks.size === 0 && link.subs.size === 0) return null
    return link.heard + (link.asks.size > 0 && link.next > link.askedAt ? this.#waits.ask : this.#waits.live)
  }

  /**
   * A tick at `now` for `link`: a `PING` put on it, `'asked'`, or it is over, `'lost'`; or neither.
   * It is over at the second tick that finds it past its time: a program that slept reads its
   * sockets between the two.
   */
  tick(link: Link, now: number): 'asked' | 'lost' | null {
    const at = this.#at(link, now)
    // Nothing waits: its silence begins when something does.
    if (at === null) {
      link.heard = now
      return null
    }
    if (now < at) return null
    if (link.asked === null && link.peer !== null) {
      link.ping(now)
      return 'asked'
    }
    if (!link.late) {
      link.late = true
      return null
    }
    // Off, a silent link is kept, as if its server had answered.
    if (!rule('link-pings.5', () => true, false)) {
      link.sign(now)
      return null
    }
    this.#silent.add(link.address)
    return 'lost'
  }

  /** When one of `links` next needs a tick, or null. */
  next(links: Iterable<Link>, now: number): number | null {
    let at: number | null = null
    for (const link of links) at = soonest(at, link.late ? now + TICK_MS : this.#at(link, now))
    return at
  }
}
