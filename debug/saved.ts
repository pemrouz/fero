// A saved call (debug/DESIGN.md 2.5): one call, with what it did and was told, and nothing else of its
// server: no other call, no row the call did not read, no key, no address. file.ts is its file.
//
// It is kept plain: what its handler did, without what its client or its server added to ask that,
// so a file stands when a later fero asks the same in another way.
import { type Step, putSteps, readSteps } from '../client/src/codec/change.ts'
import { Reader, Writer } from '../client/src/codec/num.ts'
import { putValue, readValue } from '../client/src/codec/value.ts'
import { type Parts, putPosition, readPosition } from '../client/src/codec/version.ts'
import type { ReadQuery } from '../server/line.ts'
import { type Call, type Cut, type Did, type Told, type Turn, plainAsk, plainEnd, someCheck } from './cut.ts'
import { type File, callOf, fileIn, fileOf, textOf } from './file.ts'
import { hide } from './hide.ts'
import { type Code, type Host, type Played, play } from './play.ts'
import type { Said } from './questions.ts'

/** A row as a handler on the root read it: its key, its version and its value. */
export interface RowIs { readonly key: readonly Step[], readonly at: Parts, readonly value: unknown }

/** What a handler on the root read of its server's rows, after `takes` takes: one row, or all of a partition's, or of the resource's where `of` has no step. */
export interface Looked { readonly takes: number, readonly one: boolean, readonly of: readonly Step[], readonly found: RowIs[] }

/** A call, and every row it read. */
export interface Saved extends Call { readonly looked: readonly Looked[] }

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

/** More takes than any call is here for. A plain call's are counted from this many for each turn before, so that a read says which turn it was made in. */
const TURN = 2 ** 26

/** The turns of a call on a row, a question each, or two for its table's check: one that was only asked again, for want of room or behind a call that ran again, is as if it never was. */
const rounds = (turns: readonly Turn[]): Turn[] => {
  const out: Turn[] = []
  /** How many of the try's writes its handler has been told stand. */
  let stood = 0
  for (const t of turns) {
    const was = out.at(-1), said = t.told.flatMap((x) => (x.kind === 'said' ? [x.said] : []))
    if (was !== undefined && (said[0]?.said === 'skipped' || said.some((s) => s.said === 'short'))) {
      out[out.length - 1] = { ...was, did: t.did }
      continue
    }
    // Its server leads no more, and tells it nothing.
    if (said.some((s) => s.said === 'late')) break
    // A write that stood and is then refused is a clash to its handler.
    const now = said.map((s): Said => (s.said === 'refused' && s.write < stood ? { said: 'clash' } : s)), asked = was?.did.at(-1)
    if (now.some((s) => s.said === 'clash')) stood = 0
    else if (now.at(-1)?.said === 'stands' && asked?.kind === 'question') stood = asked.question.writes.length
    out.push({ ...t, time: turns[0]?.time ?? 0, told: now.map((said) => ({ kind: 'said', said })) })
  }
  return out
}

/**
 * `s` with its handler's own acts alone, none of which is its client's clock's. Of its client's
 * copies of an ask the first stays, and of their answers the last; the takes are counted from the
 * call's first, and a step with nothing left in it goes.
 */
export const plain = (s: Cut): Cut => {
  if (s.plain) return s
  const base = s.turns[0]?.from ?? 0, root = s.on.length === 0, takesAt = (turn: number, takes: number): number => turn * TURN + takes - base
  const last = new Map<number, Told>()
  for (const t of s.turns) for (const x of t.told) if (x.kind === 'answer') last.set(x.to, x)
  const me = { link: 1, ask: 1 }
  const told = (x: Told): Told[] => (x.kind === 'learned' ? [] : x.kind !== 'answer' ? [x] : x === last.get(x.to) ? [{ ...x, copy: 0 }] : [])
  const did = (x: Did, i: number): Did[] => {
    if (x.kind === 'question') return [{ kind: 'question', question: { ...x.question, ...me, behind: i > 0 } }]
    if (x.kind === 'end') return [{ kind: 'end', end: plainEnd({ ...x.end, ...me }) }]
    return x.ask.copy > 0 ? [] : [{ kind: 'ask', ask: plainAsk(x.ask) }]
  }
  const turns = (root ? s.turns : rounds(s.turns)).map((t) => ({ ...t, told: t.told.flatMap(told), did: t.did.flatMap(did) })).filter((t, i) => i === 0 || t.told.length + t.did.length > 0)
  return {
    ...s, ...me, plain: true, span: null, learned: root ? someCheck(s.rows) : null,
    given: s.given.filter((g) => g.kind !== 'stream').map((g) => (g.kind === 'ended' ? { ...g, trips: 0 } : g)),
    turns: turns.map(({ time, told, did, from, takes }, i): Turn => ({ time, told, did, from: takesAt(Math.max(0, i - 1), from), takes: takesAt(i, takes), input: 0, event: 0 })),
    read: (from, to, q) => {
      const got = s.read(from % TURN + base, to % TURN + base, q)
      return got && { ...got, takes: takesAt(Math.floor(from / TURN), got.takes) }
    },
  }
}

/** Runs `call`, and gives it with what it then read. */
export const runs = async (call: Cut, code: Code, host: Host): Promise<{ readonly saved: Saved, readonly differs: Played['differs'] }> => {
  const kept = keep(call), { differs } = await play(kept.call, code, host)
  return { saved: kept.saved, differs }
}

/** The saved call a file's text holds, or an Error that says why there is none. */
export const savedIn = (text: string): Saved => callOf(fileIn(text))

/**
 * Runs `call` with the code it ran with and keeps it, with each value under one of `names` hidden.
 * `differs` is the first thing that goes another way once it is run from the file, for want of a
 * hidden value, which so matters to what the call did; else null. With other code, `same` null, a
 * call on a row is kept too, since it was told each thing it read; of one on the root the rows it
 * read are known only as it reads them again.
 */
export const save = async (call: Cut, code: Code, host: Host, names: readonly string[] = []): Promise<{ readonly file: File, readonly same: boolean | null, readonly differs: Played['differs'] }> => {
  const { saved, differs } = await runs(plain(call), code, host)
  if (differs !== null && call.on.length === 0) {
    const why = (await play(call, code, host)).differs === null ? 'a file can not keep this call, which would run another way out of one'
      : 'the call does not run the same with this code, and what one on the whole table read is known only from the code it ran with'
    throw new Error(`${why}: ${differs.what}`)
  }
  const file = names.length === 0 ? fileOf(saved) : hide(fileOf(saved), names)
  if (differs !== null) return { file, same: null, differs: null }
  const again = (await play(cutOf(savedIn(textOf(file))), code, host)).differs
  return { file, same: again === null, differs: again }
}
