// Why the leader turned a write down (debug/DESIGN.md 2.3). Its word leaves no line, and no
// recording has it: what a server tells its clients is not on its tape. But the leader went by the
// row as its log had it, and so does this.
import { isDeepStrictEqual } from 'node:util'
import type { AskWrite } from '../client/src/codec/ask.ts'
import type { Step } from '../client/src/codec/change.ts'
import type { Was } from './log.ts'

export const isObject = (v: unknown): v is Readonly<Record<string, unknown>> => typeof v === 'object' && v !== null && !Array.isArray(v) && !(v instanceof Uint8Array)

const fails = (guard: AskWrite['guard'], seq: number, held: unknown): boolean => {
  switch (guard.kind) {
    case 'version': return guard.version.seq !== seq
    case 'equals': return !isDeepStrictEqual(held, guard.value)
    case 'absent': return held !== undefined
    case 'present': return held === undefined
    default: return false
  }
}

/** Whether the leader takes `w` whatever the row holds. */
export const isFree = ({ change: { type, path }, guard, op }: AskWrite): boolean => guard.kind === 'none' && op === undefined && (path.length === 0 || type === 'remove')

/** What is at `path` in `row`; null where a step goes into what is no object or array. */
const placeIn = (row: unknown, path: readonly Step[]): { readonly is: unknown } | null => {
  let is = row
  for (const s of path) {
    if (is === undefined) return { is }
    if (!isObject(is) && !Array.isArray(is)) return null
    is = Object.hasOwn(is, s) ? (is as Readonly<Record<Step, unknown>>)[s] : undefined
  }
  return { is }
}

/** The code `w` is refused with on a row that is so, in the leader's own order (kernel `judge.rs`); null where it is taken, or goes by more than the row. */
export const whyNot = ({ change: { type, path, value }, guard, op }: AskWrite, { seq, row }: Pick<Was, 'seq' | 'row'>): string | null => {
  const place = placeIn(row, path), sets = path.length > 0 && type !== 'remove'
  if (place === null) return null
  const { is } = place
  if ((sets || op?.kind === 'touch') && row === undefined) return 'absent-row'
  if (sets && placeIn(row, path.slice(0, -1))?.is === undefined) return 'absent-path'
  if (fails(guard, seq, is)) return 'conflict'
  switch (op?.kind) {
    case 'merge': return is === undefined || isObject(is) ? null : 'conflict'
    case 'push': return is === undefined || Array.isArray(is) ? null : 'conflict'
    case 'add': case 'max': case 'min': return is === undefined || typeof is === 'number' ? null : 'conflict'
    case 'bounded': {
      if (is !== undefined && typeof is !== 'number') return 'conflict'
      // Nothing is less or more than a bound that is not there.
      const made = (is ?? 0) + (value as number), min = op.min?.value as number, max = op.max?.value as number
      return max < min || made < min || made > max ? 'conflict' : null
    }
    default: return null
  }
}

/** The code the writes of one ask were refused with; null where that is not sure, or they may have been taken. `was` gives the states a row may have had then. */
export const turnedDown = (writes: readonly AskWrite[], was: (key: readonly Step[]) => readonly Was[]): string | null => {
  const met = new Set<string>()
  for (const w of writes) {
    const key = JSON.stringify(w.change.rows)
    // What an earlier write of the same ask did to the row is in no line.
    if (w.room === true || met.has(key)) continue
    met.add(key)
    const codes = new Set(was(w.change.rows).map((s) => whyNot(w, s))), [code = null] = codes
    if (codes.size === 1 && code !== null) return code
  }
  return null
}
