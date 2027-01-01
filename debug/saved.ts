// A saved call (debug/DESIGN.md 2.5): one call in a text file, JSON a person can read and a test can
// keep. It holds what the call did and was told, and nothing else of its server: no other call,
// no row the call did not read, no key, no address.
//
// It is kept plain: what its handler did, without what its client added to send that, so a file
// stands when a later fero sends the same in another way.
import { isDeepStrictEqual } from 'node:util'
import { type Answer, type CheckAnswer, GROUPED, NO_LEADER_HINT, ROWS, STREAM } from '../client/src/codec/answer.ts'
import type { Ask, AskItem, AskWrite } from '../client/src/codec/ask.ts'
import { type Change, type Step, putSteps, readSteps } from '../client/src/codec/change.ts'
import { VERSION } from '../client/src/codec/frame.ts'
import { Reader, Writer } from '../client/src/codec/num.ts'
import { SLOTS } from '../client/src/codec/slot.ts'
import { putValue, readValue } from '../client/src/codec/value.ts'
import { type Parts, putPosition, readPosition } from '../client/src/codec/version.ts'
import type { Rows } from '../client/src/shape.ts'
import type { ReadQuery } from '../server/line.ts'
import { type Call, type Cut, type Did, NOBODY, SOME_ID, SOME_STREAM, type Told, type Turn, plainAsk, plainEnd } from './cut.ts'
import type { RootEnd } from './entries.ts'
import { hide } from './hide.ts'
import { type Code, type Host, type Played, play } from './play.ts'
import type { Question, Said } from './questions.ts'

/** A row as a handler on the root read it: its key, its version and its value. */
export interface RowIs { readonly key: readonly Step[], readonly at: Parts, readonly value: unknown }

/** What a handler on the root read of its server's rows, after `takes` takes: one row, or all of a partition's, or of the resource's where `of` has no step. */
interface Looked { readonly takes: number, readonly one: boolean, readonly of: readonly Step[], readonly found: RowIs[] }

/** A call, and every row it read. */
export interface Saved extends Call { readonly looked: readonly Looked[] }

/** The file's first word, and its form. A later fero reads each one before its own. */
const SAYS = 'a saved call', FORM = 1

const THERE = 1, GONE = 0

const keyOf = (b: Uint8Array): readonly Step[] => readSteps(new Reader(b))
const same = (a: readonly Step[], b: readonly Step[]): boolean => a.length === b.length && a.every((x, i) => x === b[i])

/** What a read asks for, as a saved call names it; null for a form no handler reads by. */
const askedBy = (q: ReadQuery): { one: boolean, of: readonly Step[] } | null =>
  q.form === 'key' ? { one: true, of: keyOf(q.keys[0] as Uint8Array) } : q.form === 'pass' ? { one: false, of: q.partition === null ? [] : keyOf(q.partition) } : null

/** The rows call 6 gave for `q` (SHAPES 10.1). */
const rowsIn = (q: ReadQuery, b: Uint8Array): RowIs[] => {
  const r = new Reader(b), rows: RowIs[] = []
  for (let more = r.u8() === THERE; more; more = q.form === 'pass' && r.u8() === THERE) {
    const key = q.form === 'pass' ? readSteps(r) : keyOf((q as { keys: readonly Uint8Array[] }).keys[0] as Uint8Array)
    r.varint()
    rows.push({ key, at: readPosition(r), value: readValue(r) })
  }
  return rows
}

/** The bytes call 6 gives for `rows`, all in one: a row's number is not kept, since no handler sees it. */
const bytesFor = (one: boolean, rows: readonly RowIs[]): Uint8Array => {
  const w = new Writer(64)
  for (const { key, at, value } of rows) {
    w.u8(THERE)
    if (!one) putSteps(w, key)
    w.varint(0)
    putPosition(w, at.epoch, at.seq)
    putValue(w, value)
  }
  if (!one || rows.length === 0) w.u8(GONE)
  if (!one) w.varint(0)
  return w.copy()
}

/** `call`, and a saved one that has each row it reads from now on: whole once it has run. */
export const keep = (call: Cut): { readonly call: Cut, readonly saved: Saved } => {
  const { read, ...rest } = call, looked: Looked[] = [], parts = new Set<string>()
  return {
    saved: { ...rest, looked },
    call: {
      ...rest,
      read: (from, to, q) => {
        const got = read(from, to, q), what = askedBy(q)
        if (got === undefined || what === null) return got
        const { takes } = got
        let has = looked.find((x) => x.takes === takes && x.one === what.one && same(x.of, what.of))
        if (has === undefined) looked.push(has = { takes, ...what, found: [] })
        // A pass comes in parts, and a handler may read the same twice.
        const part = `${looked.indexOf(has)}/${q.form === 'pass' ? q.cursor : 0}`
        if (!parts.has(part)) has.found.push(...rowsIn(q, got.bytes))
        parts.add(part)
        return got
      },
    },
  }
}

/** A saved call, to run again. */
export const cutOf = ({ looked, ...rest }: Saved): Cut => ({
  ...rest,
  read: (from, to, q) => {
    const what = askedBy(q)
    const has = what === null ? undefined : looked.find((x) => x.takes >= from && x.takes <= to && x.one === what.one && same(x.of, what.of))
    return has && { takes: has.takes, bytes: bytesFor(has.one, has.found) }
  },
})

// ---- Plain ----

/** What a client learns of a resource, made up for a plain call: one group, led by nobody it knows. */
const someCheck = (rows: Rows): CheckAnswer => ({
  resource: SOME_ID, version: VERSION, incarnation: 1, layout: [{ first: 0, len: SLOTS, group: 0 }],
  groups: [{ number: 0, incarnation: 1, members: [NOBODY], leader: NO_LEADER_HINT }], shape: rows === true ? ROWS : rows === false ? STREAM : GROUPED,
})

/**
 * `s` with its handler's own acts alone, none of which is its client's clock's. Of its client's
 * copies of an ask the first stays, and of their answers the last; the takes are counted from the
 * call's first, and a step with nothing left in it goes.
 */
export const plain = (s: Cut): Cut => {
  const base = s.turns[0]?.from ?? 0
  const last = new Map<number, Told>()
  for (const t of s.turns) for (const x of t.told) if (x.kind === 'answer') last.set(x.to, x)
  const check = someCheck(s.rows), me = { link: 1, ask: 1 }
  const told = (x: Told): Told[] => {
    if (x.kind === 'learned') return [{ kind: 'learned', check }]
    return x.kind !== 'answer' ? [x] : x === last.get(x.to) ? [{ ...x, copy: 0 }] : []
  }
  const did = (x: Did): Did[] => {
    if (x.kind === 'question') return [{ kind: 'question', question: { ...x.question, ...me } }]
    if (x.kind === 'end') return [{ kind: 'end', end: plainEnd({ ...x.end, ...me }) }]
    return x.ask.copy > 0 ? [] : [{ kind: 'ask', ask: plainAsk(x.ask) }]
  }
  const turns = s.turns.map((t): Turn => ({ time: t.time, told: t.told.flatMap(told), did: t.did.flatMap(did), from: t.from - base, takes: t.takes - base, input: 0, event: 0 }))
  return {
    ...s, ...me, plain: true, span: null, learned: s.learned && check,
    given: s.given.map((g) => (g.kind === 'stream' ? { kind: 'stream', stream: SOME_STREAM } : g.kind === 'ended' ? { ...g, trips: 0 } : g)),
    turns: turns.filter((t, i) => i === 0 || t.told.length + t.did.length > 0),
    read: (from, to, q) => {
      const got = s.read(from + base, to + base, q)
      return got && { ...got, takes: got.takes - base }
    },
  }
}

/** Runs `call`, and gives it with what it then read. */
export const runs = async (call: Cut, code: Code, host: Host): Promise<{ readonly saved: Saved, readonly differs: Played['differs'] }> => {
  const kept = keep(call), { differs } = await play(kept.call, code, host)
  return { saved: kept.saved, differs }
}

/**
 * Runs `call` with the code it ran with and keeps it, with each value under one of `names` hidden:
 * plain, or whole where it does not run the same so. `hidden` is the first thing that then goes
 * another way for want of a hidden value, which so matters to what the call did; else null.
 */
export const save = async (call: Cut, code: Code, host: Host, names: readonly string[] = []): Promise<{ readonly saved: Saved, readonly hidden: Played['differs'] }> => {
  const short = await runs(plain(call), code, host), { saved, differs } = short.differs === null ? short : await runs(call, code, host)
  if (differs !== null) throw new Error(`the call does not run the same with this code, so it is not saved: ${short.differs?.what}`)
  if (names.length === 0) return { saved, hidden: null }
  const less = hide(saved, names)
  return { saved: less, hidden: (await play(cutOf(less), code, host)).differs }
}

// ---- The file ----

/** What each part says when the file does not: a field left out is the usual one. */
const ASK: Ask = plainAsk({ ask: 0, kind: 'write', resource: SOME_ID, check: null, numbers: { stream: SOME_STREAM, number: 0, floor: 0, before: 0 }, copy: 0, callId: 0, timeLeft: 0, stage: 0, rows: [], path: [], item: null, call: null })
const ANSWER: Answer = { ask: 0, stage: 0, code: 0, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check: null, home: null }
const WRITE = { type: 'update', rows: [], path: [], at: null, value: undefined, guard: { kind: 'none' }, marked: false }
const QUESTION: Question = { link: 1, ask: 1, first: false, behind: false, end: null, writes: [], reads: [] }
const END: RootEnd = { link: 1, ask: 1, code: 0, value: undefined, places: null }
const TURN = { time: 0, from: 0, takes: 0, input: 0, event: 0, told: [], did: [] }
const CALL = { link: 1, ask: 1, table: '', rows: true, on: [], path: [], method: '', arg: undefined, plain: true, span: null, learned: null, given: [], turns: [], looked: [] }

/** `x` but for what is as usual, in the usual order, whoever made it. */
const less = (x: object, usual: object): object =>
  Object.fromEntries(Object.entries({ ...usual, ...x }).filter(([k, v]) => !(k in usual && isDeepStrictEqual(v, (usual as Record<string, unknown>)[k]))))

/** A write as the file has it: its change's fields beside its own; and back. */
const writeOut = ({ change, ...w }: AskWrite): object => less({ ...change, ...w }, WRITE)
const writeIn = (x: object): AskWrite => {
  const { type, rows, path, at, value, ...w } = { ...WRITE, ...x } as unknown as Change & Omit<AskWrite, 'change'>
  return { change: { type, rows, path, at, value }, ...w }
}
const itemOut = (i: AskItem): object => (i.kind === 'write' ? { write: writeOut(i.write) } : { mark: i.slot })
const itemIn = (x: { write?: object, mark?: number }): AskItem => (x.write === undefined ? { kind: 'mark', slot: x.mark as number } : { kind: 'write', write: writeIn(x.write) })

/** One thing told or done as the file has it, under the name of its kind; and back. */
const eventOut = (x: Told | Did, check: CheckAnswer): object => {
  switch (x.kind) {
    case 'said': return { said: x.said }
    case 'answer': return { answer: less({ to: x.to, copy: x.copy, ...x.answer }, { to: 0, copy: 0, ...ANSWER }) }
    case 'learned': return { learned: isDeepStrictEqual(x.check, check) || x.check }
    case 'ended': return { ended: { read: x.read, code: x.code } }
    case 'question': return { question: less({ ...x.question, writes: x.question.writes.map(writeOut) }, QUESTION) }
    case 'ask': return { ask: less({ ...x.ask, item: x.ask.item && itemOut(x.ask.item), ...(x.ask.more && { more: x.ask.more.map(itemOut) }) }, ASK) }
    case 'end': return { end: less(x.end, END) }
  }
}
const eventIn = (x: object, check: CheckAnswer): Told | Did => {
  const [[kind, v]] = Object.entries(x) as [[string, never]]
  switch (kind) {
    case 'said': return { kind, said: v as Said }
    case 'answer': {
      const { to, copy = 0, ...answer } = v as { to: number, copy?: number }
      return { kind, to, copy, answer: { ...ANSWER, ...answer } }
    }
    case 'learned': return { kind, check: v === true ? check : v }
    case 'ended': return { kind, ...v as { read: number, code: number } }
    case 'question': {
      const q = { ...QUESTION, ...v as object }
      return { kind, question: { ...q, writes: q.writes.map(writeIn) } }
    }
    case 'ask': {
      const a = { ...ASK, ...v as object }
      return { kind, ask: { ...a, item: a.item && itemIn(a.item as object), ...(a.more && { more: a.more.map((i) => itemIn(i as object)) }) } }
    }
    case 'end': return { kind, end: { ...END, ...v as object } }
    default: throw new Error(`a saved call with a ${kind}, which this fero does not know`)
  }
}

// JSON has no bigint, no bytes, no -0 and no undefined, so each goes as an object of one key that
// begins with `$`; an object of the app's that has such a key itself goes as its entries.
const toJson = (x: unknown): unknown => {
  if (x === undefined) return { $undefined: true }
  if (typeof x === 'bigint') return { $int: String(x) }
  if (typeof x === 'number' && (!Number.isFinite(x) || Object.is(x, -0))) return { $number: Object.is(x, -0) ? '-0' : String(x) }
  if (x instanceof Uint8Array) return { $bytes: Buffer.from(x).toString('base64') }
  if (Array.isArray(x)) return x.map(toJson)
  if (x === null || typeof x !== 'object') return x
  const all = Object.entries(x).map(([k, v]) => [k, toJson(v)] as const)
  return all.some(([k]) => k.startsWith('$')) ? { $object: all } : Object.fromEntries(all)
}

const fromJson = (x: unknown): unknown => {
  if (Array.isArray(x)) return x.map(fromJson)
  if (x === null || typeof x !== 'object') return x
  const all = Object.entries(x), [k, v] = all[0] ?? ['', null]
  switch (k) {
    case '$undefined': return undefined
    case '$int': return BigInt(v as string)
    case '$number': return Number(v)
    case '$bytes': return new Uint8Array(Buffer.from(v as string, 'base64'))
    case '$object': return Object.fromEntries((v as [string, unknown][]).map(([k, v]) => [k, fromJson(v)]))
    default: return Object.fromEntries(all.map(([k, v]) => [k, fromJson(v)]))
  }
}

/** What fits on one line of the file is not spread over many. */
const WIDE = 100
const lay = (x: unknown, pad: string): string => {
  const line = JSON.stringify(x)
  if (x === null || typeof x !== 'object' || pad.length + line.length <= WIDE) return line
  const in_ = `${pad}  `, all = Array.isArray(x) ? x.map((v) => lay(v, in_)) : Object.entries(x).map(([k, v]) => `${JSON.stringify(k)}: ${lay(v, in_)}`)
  const [open, close] = Array.isArray(x) ? '[]' : '{}'
  return `${open}\n${all.map((l) => in_ + l).join(',\n')}\n${pad}${close}`
}

/** The file's text. */
export const textOf = (s: Saved): string => {
  const check = someCheck(s.rows)
  const turns = s.turns.map((t) => less({ ...t, told: t.told.map((x) => eventOut(x, check)), did: t.did.map((x) => eventOut(x, check)) }, TURN))
  return `${lay({ fero: SAYS, form: FORM, ...toJson({ ...less({ ...s, learned: isDeepStrictEqual(s.learned, check) || s.learned }, CALL), turns }) as object }, '')}\n`
}

/** The saved call a file's text holds, or an Error that says why there is none. */
export const savedIn = (text: string): Saved => {
  let x: Record<string, unknown>
  try { x = JSON.parse(text) as Record<string, unknown> } catch (e) { throw new Error(`not a saved call: ${(e as Error).message}`) }
  const { fero, form, ...rest } = x ?? {}
  if (fero !== SAYS) throw new Error('not a saved call: it does not say it is one')
  if (form !== FORM) throw new Error(`a saved call of form ${String(form)}, and this fero reads form ${FORM}`)
  const s = { ...CALL, ...fromJson(rest) as object } as unknown as Saved
  const check = someCheck(s.rows)
  return {
    ...s, learned: s.learned as unknown === true ? check : s.learned,
    turns: s.turns.map((t) => ({ ...TURN, ...t, told: (t.told ?? []).map((x) => eventIn(x, check) as Told), did: (t.did ?? []).map((x) => eventIn(x, check) as Did) })),
  }
}
