// The app's check in the world (spec/RULES.md 6): on `checked` each server life opens both resources
// with `worldCheck`, and the clients do what they do on `methods`, and also remove rows of `orders`.
// The check turns down about one change in five, by the row before and the row after together, so a
// row that moved between a look and its write shows. Its reason names both rows. One it turns down
// in five throws in place of giving its reason.
//
// `check-holds`, at the seed's end: each change in the committed log passes the check again, alone,
// on the row right before it. The two changes of a `twice` are one: the first alone may be one the
// check turns down.
//
// `check-saw`: a refusal by the check, as an app reads it, is the check's own word. The rows its reason
// names give that code and reason; and of a write, or a call on a row, the row before is one the log
// held at the last version told of the row before the app asked, or later.
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import type { Check } from '../server/check.ts'
import type { CallOp, History, WriteOp } from './history.ts'
import { type Fold, past } from './log.ts'
import { MonitorRed } from './monitor.ts'

const amount = (row: unknown): number => (typeof row === 'number' ? row : 0)

/** What the check says of a change it turns down, or null: about one in five, and one in five of those by a throw. */
export const turnsDown = (next: unknown, now: unknown): { readonly code: 'rule' | 'rule-threw', readonly reason: string } | null => {
  const sum = amount(next) + amount(now)
  return sum % 5 !== 4 ? null : { code: sum % 25 === 4 ? 'rule-threw' : 'rule', reason: `${now ?? 'none'} to ${next ?? 'none'}` }
}

/** The check both resources are opened with on `checked`. */
export const worldCheck: Check = (next, now) => {
  const no = turnsDown(next, now)
  if (no?.code === 'rule-threw') throw new Error(no.reason)
  return no?.reason ?? true
}

/** A refusal as an app reads it. */
interface Told { readonly code: string, readonly reason?: unknown }

/** Whether an error's code is one the check refuses by. */
export const isCheck = (e: Told): boolean => e.code === 'rule' || e.code === 'rule-threw'

/** Whether a refusal is the check's word on the two rows its reason names. A copy answered from the log has the code alone, and no reason (spec/RULES.md 3). */
export const byCheck = (e: Told): boolean => {
  if (!isCheck(e)) return false
  if (e.reason === '' || e.reason === undefined) return true
  const m = /^(none|\d+) to (none|\d+)$/.exec(String(e.reason))
  if (m === null) return false
  const [now, next] = [m[1], m[2]].map((x) => (x === 'none' ? undefined : Number(x)))
  const no = turnsDown(next, now)
  return no?.code === e.code && no.reason === e.reason
}

/** What the monitor held: changes in the log, and refusals of writes and of calls on a row. */
export interface Checked { changes: number, writes: number, calls: number }

/** `check-holds` over one resource's log. */
const holds = (resource: string, fold: Fold): number => {
  let held = 0
  for (const [row, versions] of fold.rows) {
    const passes = (from: number, to: number): boolean => {
      const [was, next] = [versions[from]?.value, versions[to]?.value]
      return Object.is(next, was) || turnsDown(next, was) === null
    }
    // Whether the changes up to the one before last, and up to the last, are each changes the check takes.
    let [two, one] = [false, true]
    versions.forEach((v, k) => {
      const b = versions[k - 1]
      // The two of a `twice`: one after the other in one batch, in the slot leader's stream.
      const pair = b !== undefined && b.rec.stream === 0n && v.rec.stream === 0n && b.rec.batch === v.rec.batch && b.seq + 1 === v.seq && v.value === (b.value as number) + 1
      const ok = (one && passes(k - 1, k)) || (pair && two && passes(k - 2, k))
      if (!ok && (!one || k === versions.length - 1)) {
        const at = one ? k : k - 1
        throw new MonitorRed('check-holds', null, null, `${resource} row ${row} went from ${turnsDown(versions[at]?.value, versions[at - 1]?.value)?.reason ?? 'one to the next'} at sequence ${versions[at]?.seq}, which its check turns down`)
      }
      ;[two, one] = [one, ok]
      held++
    })
  }
  return held
}

/** The value a write, or a call on a row, would have left of a row that held `was`; null for one that names none. */
const leaves = (op: WriteOp | CallOp, was: unknown): { readonly next: unknown } | null => {
  if (!('method' in op)) return { next: op.value }
  if (op.method === 'stamp') return { next: op.arg }
  if (op.method === 'twice') return { next: op.arg + 1 }
  return op.method === 'add' ? { next: 2000 + (amount(was) + op.arg) % 1000 } : null
}

/** Both monitors over a seed. */
export const checksHold = (v: { readonly folds: ReadonlyMap<string, Fold>, readonly history: History }): Checked => {
  const out: Checked = { changes: 0, writes: 0, calls: 0 }
  for (const [resource, fold] of v.folds) out.changes += holds(resource, fold)
  const saw = (op: WriteOp | CallOp, what: string): void => {
    const e = op.answer as Told
    const red = (why: string): never => { throw new MonitorRed('check-saw', op.process, op.answered, `${what} told ${e.code}, ${JSON.stringify(e.reason)}, ${why}`) }
    if (!byCheck(e)) red('which its check does not say')
    if (op.row === null) return
    // The last version told of the row before the op was asked.
    let floor: Parts | null = null
    for (const w of v.history.writes) {
      if (w.resource !== op.resource || w.row !== op.row || w.answer?.done !== true || (w.answered as number) > op.invoked) continue
      const at = readVersionText(w.answer.text)
      if (floor === null || past(at, floor)) floor = at
    }
    const versions = v.folds.get(op.resource)?.rows.get(op.row) ?? []
    const first = floor === null ? -1 : versions.findLastIndex((x) => x.seq <= (floor as Parts).seq)
    const there = [...(first < 0 ? [undefined] : []), ...versions.slice(Math.max(first, 0)).map((x) => x.value)]
    const said = there.some((was) => {
      const to = leaves(op, was), no = to === null ? null : turnsDown(to.next, was)
      return no?.code === e.code && (!e.reason || no.reason === e.reason)
    })
    if (!said) red(`and no row the log held since ${floor === null ? 'its start' : `sequence ${floor.seq}`} gives that`)
  }
  for (const w of v.history.writes) {
    if (w.answer === null || w.answer.done || !isCheck(w.answer)) continue
    saw(w, `a write to ${w.resource} row ${w.row}`)
    out.writes++
  }
  for (const c of v.history.calls) {
    if (c.answer === null || c.answer.ok || !isCheck(c.answer)) continue
    saw(c, `${c.method}(${c.arg}) on ${c.resource} row ${c.row ?? 'none'}`)
    out.calls++
  }
  return out
}
