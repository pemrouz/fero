// What a call did as it ran (debug/DESIGN.md 2.2): each try of a method on a row with what it read
// and wrote, each thing a method on the whole table asked, and what came of it all. It is read from
// the call as it was cut out of a recording or saved (cut.ts).
import type { Answer } from '../client/src/codec/answer.ts'
import type { AskWrite } from '../client/src/codec/ask.ts'
import type { Step } from '../client/src/codec/change.ts'
import { codeName } from '../client/src/codec/code.ts'
import { Reader } from '../client/src/codec/num.ts'
import { type Parts, readPosition, versionText } from '../client/src/codec/version.ts'
import type { Call } from './cut.ts'
import type { Question, RowRead, Said } from './questions.ts'

/** What a change was asked as where its writer did not say the value itself: `incr`, 2, and with what it makes no less than `min`. A bound is null where there is none. */
export interface Op { readonly name: 'incr' | 'max' | 'min' | 'merge' | 'push' | 'now' | 'touch', readonly value: unknown, readonly min: unknown, readonly max: unknown }

/** A change of a row: as the log has it, or, where it was not kept, as it was asked. */
export interface Change {
  readonly row: readonly Step[]
  readonly type: 'update' | 'insert' | 'remove'
  /** Where in the row; no step for all of it. */
  readonly path: readonly Step[]
  /** Undefined where `op` is there. */
  readonly value: unknown
  /** The operation it was asked as, what came of it not said here; null in the log, which has the value. */
  readonly op: Op | null
  /** The row's version after it; null where it was not kept, or is not said. */
  readonly version: string | null
}

/** How a call or a write ended. A code is a refusal's, and `reason` the app's or fero's own word with it. */
export interface End { readonly code: string | null, readonly reason: string | null, readonly returned: unknown }

/** What a method read: a row, or a place in it. The version is null where the try wrote the row itself, and where there is none. */
export interface Read { readonly row: readonly Step[], readonly path: readonly Step[], readonly value: unknown, readonly version: string | null }

/** A call of a method, its name null where no recording has it. */
export interface Called { readonly method: string | null, readonly arg: unknown }

/** One run of a method on a row. On a clash, another write came between, and it runs again. */
export interface Try extends Pick<End, 'code' | 'reason'> {
  readonly reads: readonly Read[]
  readonly changes: readonly Change[]
  readonly end: 'stands' | 'clash' | 'refused' | null
}

/** One thing a method on the whole table asked, and how it went: null where it was not told. */
export interface Made extends End {
  readonly row: readonly Step[]
  readonly call: Called | null
  readonly changes: readonly Change[]
  readonly end: 'done' | 'refused' | null
}

export const DONE: End = { code: null, reason: null, returned: undefined }
export const textOf = (p: Parts | null): string | null => (p === null ? null : versionText(p.epoch, p.seq))

/** How something ended by its code and what came with it: what was returned, or why it was refused. */
export const endOf = (code: number, value: unknown): End =>
  code === 0 ? { ...DONE, returned: value } : { ...DONE, code: codeName(code) ?? String(code), reason: typeof value === 'string' && value !== '' ? value : null }

export const opOf = ({ change: { value }, op }: AskWrite): Op | null =>
  op === undefined ? null
    : op.kind === 'bounded' ? { name: 'incr', value, min: op.min?.value ?? null, max: op.max?.value ?? null }
      : { name: op.kind === 'add' ? 'incr' : op.kind, value, min: null, max: null }

/** What writes ask for, none of it kept yet. */
export const askedFor = (writes: readonly AskWrite[]): Change[] => writes.map((w) => {
  const { change: c } = w, op = opOf(w)
  return { row: c.rows, type: c.type, path: c.path, value: op === null ? c.value : undefined, op, version: null }
})

const readIn = (row: readonly Step[], path: readonly Step[], got: RowRead): Read =>
  ({ row, path, value: got === null || got.left > 0 ? undefined : got.value, version: got === null ? null : textOf(got.at) })

/** What `q` read, by what was said to it. */
const readsIn = (q: Question, said: Said & { readonly said: 'stands' }): Read[] => q.reads.flatMap(({ key, path }, i) => {
  const got = said.rows[i] ?? null
  return Array.isArray(got) ? (got as readonly (readonly [readonly Step[], RowRead])[]).map(([row, is]) => readIn(row, [], is)) : [readIn(key, path, got as RowRead)]
})

/** The tries of a method on a row, the first first. */
export const triesOf = (call: Call): Try[] => {
  const tries: { -readonly [K in keyof Try]: Try[K] }[] = [], asked: Question[] = []
  for (const turn of call.turns) {
    for (const t of turn.told) {
      const q = t.kind === 'said' ? asked.shift() : undefined, now = tries.at(-1)
      if (t.kind !== 'said' || q === undefined || now === undefined) continue
      const { said } = t
      if (said.said === 'clash') now.end = 'clash'
      // Asked ahead, behind another call that then ran again: it read nothing, and begins anew.
      else if (said.said === 'skipped') tries.pop()
      else if (said.said === 'stands' && q.end === null) now.reads = [...now.reads, ...readsIn(q, said)]
      else if (q.end !== null && (said.said === 'stands' || said.said === 'refused')) {
        const { code, reason } = said.said === 'refused' ? endOf(said.code, null) : endOf(q.end.code, q.end.value)
        Object.assign(now, { code, reason, end: code === null ? 'stands' : 'refused' })
      }
    }
    for (const d of turn.did) if (d.kind === 'question') {
      const q = d.question
      if (q.first || tries.length === 0) tries.push({ reads: [], changes: [], end: null, code: null, reason: null })
      const now = tries.at(-1) as (typeof tries)[number]
      now.changes = askedFor(q.writes)
      asked.push(q)
    }
  }
  return tries
}

/** What a batch's answer gives each of its writes (client/src/batch.ts): the version it left, if any; and what its op came to, if it was one. */
export const perWrite = ({ result }: Answer): { readonly version: Parts | null, readonly result: { readonly value: unknown } | null }[] =>
  (result?.value as readonly (readonly [Uint8Array, unknown?])[] | undefined ?? []).map((w) => ({ version: w[0].length === 0 ? null : readPosition(new Reader(w[0])), result: w.length === 2 ? { value: w[1] } : null }))

/** What a method on the whole table asked, in order, each once however often it was sent. */
export const madeBy = (call: Call): Made[] => {
  const made = new Map<number, { -readonly [K in keyof Made]: Made[K] }>()
  for (const turn of call.turns) {
    for (const t of turn.told) {
      const m = t.kind === 'answer' ? made.get(t.to) : undefined
      if (t.kind !== 'answer' || m === undefined) continue
      const { code, reason, result, version } = t.answer, each = m.changes.length > 1 && code === 0 ? perWrite(t.answer) : null
      const value = each === null ? result?.value : each.some((w) => w.result !== null) ? each.map((w) => w.result?.value) : undefined
      Object.assign(m, endOf(code, code === 0 ? value : reason), { end: code === 0 ? 'done' : 'refused' })
      if (code === 0) m.changes = m.changes.map((c, i) => ({ ...c, version: textOf(each === null ? version : each[i]?.version ?? null) }))
    }
    for (const d of turn.did) if (d.kind === 'ask' && !made.has(d.ask.callId)) {
      const { ask } = d, writes = [ask.item, ...ask.more ?? []].flatMap((i) => (i?.kind === 'write' ? [i.write] : []))
      made.set(ask.callId, { ...DONE, row: ask.call === null ? writes[0]?.change.rows ?? [] : ask.rows, call: ask.call === null ? null : { method: ask.call.method, arg: ask.call.arg }, changes: askedFor(writes), end: null })
    }
  }
  return [...made.values()]
}

/** What a call did, as steps of its story: each in its order, none with a time. `moved` gives what came between a try and the next. */
export const stepsOf = (call: Call, server: string | null, moved: (t: Try, next: Try | undefined) => readonly string[] = () => []) => [
  ...(call.on.length > 0 ? [] : madeBy(call)).map((m) => ({ what: 'made' as const, server, time: null, ...m })),
  // The main thread's clock is not the one the ask and its end are told by.
  ...triesOf(call).map((t, i, all) => ({ what: 'try' as const, server, time: null, n: i + 1, ...t, moved: moved(t, all[i + 1]) })),
]

/** What a call came to: what it changed, what it asked where it was on the whole table, and how it ended; `end` is null where it came to none. */
export interface Did extends End { readonly changes: readonly Change[], readonly made: readonly Made[], readonly end: 'done' | 'refused' | null }

/** What `call` came to. No change says its version: a call run again has others. */
export const didOf = (call: Call): Did => {
  const last = triesOf(call).at(-1), ends = call.turns.flatMap((t) => t.did.flatMap((d) => (d.kind === 'end' ? [d.end] : d.kind === 'question' && d.question.end !== null ? [d.question.end] : [])))
  const made = madeBy(call).map((m) => ({ ...m, changes: m.changes.map((c) => ({ ...c, version: null })) })), end = ends.at(-1)
  if (last === undefined) return { changes: [], made, ...(end === undefined ? { ...DONE, end: null } : { ...endOf(end.code, end.value), end: end.code === 0 ? 'done' : 'refused' }) }
  const { code, reason } = last, stands = last.end === 'stands'
  return { changes: stands ? last.changes : [], made, code, reason, returned: stands ? end?.value : undefined, end: stands ? 'done' : last.end === 'refused' ? 'refused' : null }
}
