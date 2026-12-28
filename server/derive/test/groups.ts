// The hand-made `#groups` the deriver's tests share (the deriver's page, 2.4 and
// 6.3): a store behind the client's scripted server that answers each `#groups` write and
// keeps a local copy that stands as of the last take, as call 6's reads do.
import { Script, opened, settle, settled } from '../../../client/test/script.ts'
import { GROUPS } from '../../../client/src/key.ts'
import { type Opened } from '../../../client/src/index.ts'
import { type Parts } from '../../../client/src/codec/version.ts'
import { type GroupRow, type Local, type MarkAt } from '../marks.ts'

export const key = (p: string, row: string): string => `${p}\n${row}`

/**
 * `#groups` behind the scripted server: it answers each write by applying it, a version guard
 * judged against the row's version (a row never written is at 0.0), and keeps a local copy that
 * stands as of the last `take()`, as call 6's reads do.
 */
export class Groups {
  readonly s: Script
  readonly committed: Map<string, GroupRow>
  applied = new Map<string, GroupRow>()
  /** The target's marks, as call 6's marks form would give them. */
  marks: MarkAt[] = []
  /** What happened, in order: `marks`, `write <row>`, `take`. */
  readonly log: string[] = []
  /** Codes the next writes are refused with, in order, before any guard is judged; a 0 is judged as usual. */
  codes: number[] = []
  /** What each fresh point gives, in order, reached or not; a function runs at the point first, as a copy that catches up, and may throw, as a point the main thread refuses, or wait. Reached once none is left. */
  points: (boolean | (() => boolean | Promise<boolean>))[] = []
  /** Where the versions stand. */
  readonly #at: { epoch: number, seq: number }
  #waiters: (() => void)[] = []

  /** With `twin`, another server's: both write the same rows, and each reads its own copy. */
  constructor(s: Script, twin?: Groups) {
    this.s = s
    this.committed = twin?.committed ?? new Map()
    this.#at = twin === undefined ? { epoch: 0, seq: 0 } : twin.#at
  }

  get local(): Local {
    return {
      marks: (h) => {
        // The reader's own marks, or its done streams': the name part with bit 50 set.
        this.log.push((h & (1n << 50n)) === 0n ? 'marks' : 'dones')
        return this.marks.filter((m) => (m.stream >> 12n) === ((1n << 51n) | h))
      },
      row: (p, row) => this.applied.get(key(p, row)) ?? null,
      rows: (p) => [...this.applied].filter(([k]) => k.startsWith(`${p}\n`)).map(([k, r]) => [k.slice(p.length + 1), r.value] as const),
      taken: () => new Promise<void>((resolve) => { this.#waiters.push(resolve) }),
      point: () => {
        this.log.push('point')
        const p = this.points.shift() ?? true
        return Promise.resolve(typeof p === 'function' ? p() : p)
      },
    }
  }

  /** Commits a row as another process would. */
  put(p: string, row: string, value: unknown): Parts {
    const version = { epoch: this.#at.epoch, seq: ++this.#at.seq }
    this.committed.set(key(p, row), { version, value })
    return version
  }

  /** A new leader's term: versions go on in the next epoch, their sequences from 1 again. */
  newEpoch(): void {
    this.#at.epoch++
    this.#at.seq = 0
  }

  /** Answers each `#groups` write not yet answered, in the order sent. */
  answer(): void {
    const groups = this.s.idOf(GROUPS)
    for (const g of this.s.got) {
      const item = g.ask.item
      if (g.answered || g.ask.kind !== 'write' || item?.kind !== 'write') continue
      if (!g.ask.resource.every((b, i) => b === groups[i])) continue
      const [p, row] = item.write.change.rows as [string, string]
      this.log.push(`write ${row}`)
      const code = this.codes.shift() ?? 0
      if (code !== 0) {
        this.s.reply(g, { code })
        continue
      }
      const guard = item.write.guard
      if (guard.kind === 'version') {
        const at = this.committed.get(key(p, row))?.version ?? { epoch: 0, seq: 0 }
        if (at.epoch !== guard.version.epoch || at.seq !== guard.version.seq) {
          this.s.reply(g, { code: 50 })
          continue
        }
      }
      this.s.reply(g, { code: 0, version: this.put(p, row, item.write.change.value) })
    }
    this.s.flush()
  }

  /** A take: the local copy catches up with what is committed, up to sequence `upTo` only when given, as a copy that lags. */
  take(upTo = Infinity): void {
    this.applied = new Map([...this.committed].filter(([, r]) => r.version.seq <= upTo))
    this.log.push('take')
    const w = this.#waiters
    this.#waiters = []
    for (const f of w) f()
  }
}

/** A server's client, its `#groups` learned, and the store behind it: its own, or the one `twin` has. */
export const server = async (twin?: Groups): Promise<{ s: Script, g: Groups, t: Opened }> => {
  const s = new Script()
  const t = await opened(s, 'totals')
  s.auto.writes = false
  s.client.resource(GROUPS, ['a'])
  for (let i = 0; i < 4; i++) {
    s.pump()
    await settle()
  }
  return { s, g: new Groups(s, twin), t }
}

/** Rounds of the client, the store's answers and, unless told not to, a take, until `ps` settle. */
export const drive = async (s: Script, g: Groups, ps: readonly Promise<unknown>[], o: { takes?: boolean, rounds?: number } = {}): Promise<void> => {
  for (let i = 0; i < (o.rounds ?? 30); i++) {
    if ((await Promise.all(ps.map((p) => settled(p)))).every((x) => x)) return
    s.pump()
    await settle()
    g.answer()
    await settle()
    if (o.takes !== false) g.take()
    await settle()
  }
}
