// Routing (client DESIGN 2.2; 2.4, "Routing"): which server an attempt goes to. A slot's
// group comes from the layout a check's answer brought (SHAPES 7.5 field 12); the group's
// leader from that answer's leader hint, then from a later check's answer or `moved`'s `where`
// (`route-smart.1`), else each member in turn. `no-leader` and a lost link turn to the next.
import { rule } from './rule.ts'
import { type CheckAnswer, NO_LEADER_HINT } from './codec/answer.ts'
import { NO_LEADER } from './codec/code.ts'
import { SLOTS } from './codec/slot.ts'

/**
 * One group as this client knows it: its members' addresses, its leader if known, its turn, and the
 * leader it turned from last, which the others may still name for a while.
 */
interface Group { members: string[], leader: string | null, turn: number, gone: string | null }

/** A resource's routes: its layout and its groups' leaders. */
export class Routes {
  /** Told as its layout, its members or a leader it knows changes. */
  readonly #changed: () => void
  readonly #groupOf = new Uint16Array(SLOTS)
  readonly #groups = new Map<number, Group>()

  constructor(changed: () => void = () => {}) { this.#changed = changed }

  /**
   * Takes a check's answer: the layout, the members, and each leader hint it gives. Gives the groups
   * with a new leader, or with another server as their only member.
   */
  learn(check: CheckAnswer): number[] {
    const fresh: number[] = []
    for (const run of check.layout) this.#groupOf.fill(run.group, run.first, run.first + run.len)
    for (const g of check.groups) {
      const members = g.members.map((m) => m.address)
      const known = this.#groups.get(g.number)
      const hint = g.leader === NO_LEADER_HINT ? null : (members[g.leader] ?? null)
      if ((hint !== null && hint !== known?.leader) || (known !== undefined && members.length === 1 && members[0] !== known.members[0])) fresh.push(g.number)
      const gone = known !== undefined && (hint ?? known.gone) === known.gone ? known.gone : null
      this.#groups.set(g.number, { members, leader: hint ?? known?.leader ?? null, turn: known?.turn ?? 0, gone })
    }
    this.#changed()
    return fresh
  }

  /** The group that holds `slot`. */
  groupOf(slot: number): number { return this.#groupOf[slot] as number }

  /** Where an attempt of `group` goes: its leader, else its next member in turn. */
  target(group: number): string {
    const g = this.#groups.get(group)
    if (g === undefined || g.members.length === 0) throw new Error(`fero: the layout names group ${group} with no member`)
    return g.leader ?? (g.members[g.turn % g.members.length] as string)
  }

  /**
   * The only member of `group`, or null. Servers that share a folder are one member, and each that
   * answers a check names itself as it, and knows which of them holds the group (spec/DISK.md 2.14).
   */
  only(group: number): string | null {
    const members = this.members(group)
    return members.length === 1 ? members[0] as string : null
  }

  /** The leader an app is shown: none while it is the one turned from, with no connection to it among `up`. */
  shown(group: number, up: readonly string[]): string | null {
    const g = this.#groups.get(group)
    return g === undefined || (g.leader === g.gone && !up.includes(g.leader ?? '')) ? null : g.leader
  }

  /** A write of `group` was taken, so one leads it now, whoever was turned from. Gives whether this client knows which. */
  led(group: number): boolean {
    const g = this.#groups.get(group)
    if (g !== undefined) g.gone = null
    return g?.leader != null
  }

  /** The groups the layout names, rising. */
  groups(): number[] { return [...this.#groups.keys()].sort((a, b) => a - b) }

  /** A group's members' addresses, in the layout's order. */
  members(group: number): readonly string[] { return this.#groups.get(group)?.members ?? [] }

  /** Every group's members' addresses. */
  all(): string[] { return this.groups().flatMap((g) => this.members(g)) }

  /** The member after the one at `from`, or the first; null with none. */
  after(from: string): string | null {
    const all = [...new Set(this.all())]
    return all[(all.indexOf(from) + 1) % all.length] ?? null
  }

  /**
   * `moved`: the server it names leads the group now (a `moved` with no row, `writer-judging.11`).
   * Gives whether that is a new leader.
   */
  moved(group: number, where: string): boolean {
    const g = this.#groups.get(group)
    if (g === undefined || g.leader === where) return false
    // Off, the same guess is tried again.
    return rule('route-smart.1', () => {
      g.leader = where
      if (g.gone !== where) g.gone = null
      this.#changed()
      return true
    }, false)
  }

  /**
   * The guess `from` failed (null: the group's leader is not known): try the member after it.
   * A newer guess, learned since, stays.
   */
  next(group: number, from: string | null): void {
    const g = this.#groups.get(group)
    if (g === undefined) return
    if (from !== null && g.leader !== null && g.leader !== from) return
    const now = g.leader ?? from
    const i = now === null ? -1 : g.members.indexOf(now)
    g.gone = g.leader ?? g.gone
    g.leader = null
    g.turn = (i >= 0 ? i : g.turn) + 1
    this.#changed()
  }
}

/**
 * Off the line, a copy refused `retry` or `no-leader` whose retry after is 0, the kernel's, or
 * a write's told `unknown` goes again this long after, or at once when the client learns a new
 * leader of its group: the line's wait (client DESIGN 2.4, "The wait after not now" and "The
 * wait after `unknown`"; spec/SHELL.md 2.8).
 */
export const NOT_NOW_MS = 50

/**
 * `retry` or `no-leader` from the server at `from` on an attempt of `group` (`route-smart.2`):
 * never final; the attempt goes again after the retry-after, and `no-leader` sends it to the
 * member after `from`. Gives whether it goes again.
 */
export const notNow = (routes: Routes | null, group: number | null, code: number, from: string): boolean =>
  // Off, the answer is final, with the inside code.
  rule('route-smart.2', () => {
    if (code === NO_LEADER && routes !== null && group !== null) routes.next(group, from)
    return true
  }, false)
