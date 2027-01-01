// Routing (client DESIGN 2.2; 2.4, "Routing"): which server an attempt goes to. A slot's
// group comes from the layout a check's answer brought (SHAPES 7.5 field 12); the group's
// leader from that answer's leader hint, then from a later check's answer or `moved`'s `where`
// (`route-smart.1`), else each member in turn. `no-leader` and a lost link turn to the next.
import { rule } from './rule.ts'
import { type CheckAnswer, type Member, NO_LEADER_HINT } from './codec/answer.ts'
import { NO_LEADER } from './codec/code.ts'
import { SLOTS } from './codec/slot.ts'

/**
 * One group as this client knows it: its members' addresses; `all`, each server's of those that share
 * a folder too; its leader if known; its turn; and the leader it turned from last, which the others
 * may still name for a while.
 */
interface Group { members: string[], all: string[], leader: string | null, turn: number, gone: string | null }

/**
 * The address an ask goes to for each member: of the servers of one folder, which are one member
 * (spec/DISK.md 2.14), the one that answered, `from`. Each knows which of them holds the group.
 */
const oneEach = (all: readonly Member[], from: string): string[] => {
  const mine = all.find((m) => m.address === from) ?? all.find((m, i) => all[i + 1]?.peer === m.peer)
  return all.filter((m) => m === mine || m.peer !== mine?.peer).map((m) => m.address)
}

/** A resource's routes: its layout and its groups' leaders. */
export class Routes {
  /** Told as its layout, its members or a leader it knows changes. */
  readonly #changed: () => void
  readonly #groupOf = new Uint16Array(SLOTS)
  readonly #groups = new Map<number, Group>()

  constructor(changed: () => void = () => {}) { this.#changed = changed }

  /**
   * Takes the answer to a check of the server at `from`: the layout, the members, and each leader hint
   * it gives. Gives the groups with a new leader, or with another server as their only member.
   */
  learn(check: CheckAnswer, from: string): number[] {
    const fresh: number[] = []
    for (const run of check.layout) this.#groupOf.fill(run.group, run.first, run.first + run.len)
    for (const g of check.groups) {
      const all = g.members.map((m) => m.address), members = oneEach(g.members, from)
      const known = this.#groups.get(g.number)
      const hint = g.leader === NO_LEADER_HINT ? null : (all[g.leader] ?? null)
      if ((hint !== null && hint !== known?.leader) || (known !== undefined && members.length === 1 && members[0] !== known.members[0])) fresh.push(g.number)
      const gone = known !== undefined && (hint ?? known.gone) === known.gone ? known.gone : null
      this.#groups.set(g.number, { members, all, leader: hint ?? known?.leader ?? null, turn: known?.turn ?? 0, gone })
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

  /** The only member of `group`, or null: of a folder's servers, the last that answered a check. */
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

  /** One address for each member of a group, each once: of a folder's servers, the last that answered a check. */
  each(): string[] { return [...new Set(this.groups().flatMap((g) => this.members(g)))] }

  /** Every server's address, each once, in the layout's order. */
  all(): string[] { return [...new Set(this.groups().flatMap((g) => this.#groups.get(g)?.all ?? []))] }

  /** The member after the one at `from`, or the first; null with none. */
  after(from: string): string | null {
    const all = this.all()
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

  /**
   * The server at `from` has not the table open. Gives whether one beside `refused`, which takes it, is
   * still to be asked: an app may open it later than the others', as after a removal, or close it
   * alone. What went to `from` goes to the member after it, or to another server of its folder.
   */
  refused(from: string, refused: Set<string>): boolean {
    refused.add(from)
    if (this.all().every((a) => refused.has(a))) return false
    for (const [group, g] of this.#groups) {
      const at = g.members.indexOf(from)
      const beside = at < 0 ? undefined : g.all.find((a) => !g.members.includes(a) && !refused.has(a))
      if (beside !== undefined) g.members[at] = beside
      if (at >= 0) this.next(group, from)
    }
    return true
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
