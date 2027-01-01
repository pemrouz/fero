// What a saved call does with changed code, to its end (debug/DESIGN.md 2.4). The app's methods and
// check serve the table in a test world (spec/WORLD.md), which begins with the rows the call read
// and at the time it began, and the call is made there again. So what it now writes is judged by the kernel
// itself, and what it would now do comes out as a call of the same form.
import type { AskWrite } from '../client/src/codec/ask.ts'
import type { Step } from '../client/src/codec/change.ts'
import { ABSENT_PATH, ABSENT_ROW, DONE } from '../client/src/codec/code.ts'
import type { Look } from '../server/handler/ask.ts'
import type { Opened } from '../client/src/index.ts'
import { fero } from '../server/open.ts'
import type { Addon } from '../server/line.ts'
import { world } from '../server/test-world/world.ts'
import type { App } from './app.ts'
import { type LineCall, cut } from './cut.ts'
import { alone } from './host.ts'
import { silently } from './prints.ts'
import type { RowRead } from './questions.ts'
import { type Saved, plain, runs } from './saved.ts'

/** How long the world's time goes on for the call to end, and by how much at once, in ms. */
const LONG = 60_000, STEP = 50

/** One thing a call read: a row, or a place in it, or a room and every row in it. */
type Read = Pick<Look, 'room' | 'key' | 'path'>

const begins = (a: readonly Step[], by: readonly Step[]): boolean => by.every((x, i) => a[i] === x)

/** One thing a call did by a row, or a place in it: a read, a write, with the code it was answered, null for none, or a call of another method. */
interface Deed extends Read { readonly does: 'reads' | 'writes' | 'calls', readonly write: AskWrite | null, readonly code: number | null }
const reading = (read: Read): Deed => ({ ...read, does: 'reads', write: null, code: null })
const writing = (writes: readonly AskWrite[], code: (n: number) => number | null): Deed[] =>
  writes.map((write, n) => ({ does: 'writes', room: false, key: write.change.rows, path: write.change.path, write, code: code(n) }))

/** What `s` did by rows, in order: on a row, by each of its questions, which has all its try's writes so far; on the root, all in one. */
const deedsOf = (s: Saved): Deed[][] => {
  if (s.on.length > 0) return s.turns.flatMap((t, i) => t.did.flatMap((d, at) => {
    const x = s.turns[i + 1]?.told[at], said = x?.kind === 'said' ? x.said : null
    return d.kind !== 'question' ? [] : [[...writing(d.question.writes, (n) => (said?.said === 'stands' ? DONE : said?.said === 'refused' && said.write === n ? said.code : null)), ...d.question.reads.map(reading)]]
  }))
  const answers = new Map(s.turns.flatMap((t) => t.told.flatMap((x) => (x.kind === 'answer' ? [[x.to, x.answer] as const] : []))))
  const asks = s.turns.flatMap((t) => t.did.flatMap((d) => {
    if (d.kind !== 'ask') return []
    const { call, rows, path, item, more = [], callId } = d.ask, a = answers.get(callId)
    const deeds: Deed[] = call !== null ? [{ does: 'calls', room: false, key: rows, path, write: null, code: null }]
      : writing([item, ...more].flatMap((i) => (i?.kind === 'write' ? [i.write] : [])), (n) => (a === undefined || a.code !== DONE && n !== (a.item ?? 0) ? null : a.code))
    return deeds.map((deed) => ({ takes: t.takes, deed }))
  }))
  // What it read in the same go as it asked, it read before.
  return [[...s.looked.map(({ takes, one, of }) => ({ takes, deed: reading({ room: !one, key: of, path: [] }) })), ...asks].sort((a, b) => a.takes - b.takes).map((x) => x.deed)]
}

/** Whether an earlier deed of the call says what is at a later one's place. */
const made = ({ does, key, path }: Deed, by: Deed): boolean =>
  by.does === 'calls' ? begins(key, by.key) || begins(by.key, key) : by.does === 'writes' && does !== 'calls' && key.length === by.key.length && begins(key, by.key) && begins(path, by.path)

/** What a call went by and did not make itself. `bare` is only that there is something at the place, to write in; `on`, where a write was one within a row, is where there was, by its `code`. */
interface Need extends Read { readonly bare: boolean, readonly on: readonly Step[] | null, readonly code: number | null }
const needsOf = (s: Saved): Need[] => deedsOf(s).flatMap((all) => all.flatMap((d, i): Need[] => {
  const { room, key, path, write, code } = d
  if (d.does === 'calls' || !room && all.slice(0, i).some((by) => made(d, by))) return []
  if (write === null) return [{ room, key, path, bare: false, on: null, code }]
  const on = path.length === 0 || write.change.type === 'remove' ? null : path.slice(0, -1)
  if (write.op !== undefined || write.guard.kind !== 'none' || write.change.type === 'insert') return [{ room, key, path, bare: false, on, code }]
  return on === null ? [] : [{ room, key, path: on, bare: true, on, code }]
}))

/** What a call read, and each row that was there. */
interface Found { readonly read: Read, readonly found: readonly (readonly [readonly Step[], unknown])[] }

/** What `s` read, and found there without it; of two that read one row the later is the one that counts: of a method that acts alone its last try, of one on the root its first read. */
const readsOf = (s: Saved): Found[] => {
  const all: Found[] = []
  // A row that it had asked to write, or to call a method on, says nothing of what was there.
  const asked = s.turns.flatMap((t) => t.did.flatMap((d) => (d.kind !== 'ask' ? []
    : (d.ask.call !== null ? [d.ask.rows] : [d.ask.item, ...d.ask.more ?? []].flatMap((i) => (i?.kind === 'write' ? [i.write.change.rows] : []))).map((rows) => ({ rows, takes: t.takes })))))
  for (const { takes, one, of, found } of s.looked.toReversed()) {
    const own = (key: readonly Step[]): boolean => asked.some((a) => a.takes < takes && (begins(key, a.rows) || begins(a.rows, key)))
    if (!one || !own(of)) all.push({ read: { room: !one, key: of, path: [] }, found: found.flatMap(({ key, value }) => (own(key) ? [] : [[key, value] as const])) })
  }
  for (const [i, t] of s.turns.entries()) for (const [at, x] of t.told.entries()) {
    const q = s.turns[i - 1]?.did[at]
    if (x.kind === 'said' && x.said.said === 'stands' && q?.kind === 'question') for (const [k, read] of q.question.reads.entries()) {
      const got = x.said.rows[k] as RowRead | readonly (readonly [readonly Step[], RowRead])[]
      if (!read.room && (got as RowRead)?.at === null) continue
      const rows = read.room ? got as readonly (readonly [readonly Step[], RowRead])[] : [[read.key, got as RowRead]] as const
      all.push({ read, found: rows.flatMap(([key, r]) => (r === null || r.at === null || r.left > 0 ? [] : [[key, r.value] as const])) })
    }
  }
  return all
}

/** Whether `by` is a read of the row, or of the room, that `of` is of. */
const isOf = (of: Read, by: Read): boolean => (by.room || by.key.length === of.key.length && !of.room) && begins(of.key, by.key)
const knows = (reads: readonly Found[], of: Need): boolean => reads.some(({ read }) => isOf(of, read) && (begins(of.path, read.path) || of.bare && of.path.length === 0))

/** The rows that a call wrote by what was in them, and did not read: each has more in it than the call says. */
const unreadOf = (s: Saved): (readonly Step[])[] => {
  const reads = readsOf(s)
  return needsOf(s).filter((n) => !knows(reads, n)).map((n) => n.key)
}

/** A row that was there as the call began, by its key. */
export type RowWas = readonly [key: readonly Step[], value: unknown]

/** The rows the call read, and `more` that it did not, by key, and by room where its table's are in groups. */
const rowsOf = (s: Saved, more: readonly RowWas[]): Record<string, unknown> => {
  const all: Record<string, unknown> = {}
  const put = (at: readonly Step[], value: unknown): void => {
    let on = all
    for (const step of at.slice(0, -1)) {
      const next = Object.hasOwn(on, step) ? on[step] : undefined
      on = on[String(step)] = (next !== null && typeof next === 'object' ? { ...next } : {}) as Record<string, unknown>
    }
    on[String(at.at(-1))] = value
  }
  // Where a write within a row stood there was something to write in.
  for (const { key, on } of needsOf(s).filter((n) => n.on !== null && n.code === DONE).sort((a, b) => a.path.length - b.path.length)) put([...key, ...on ?? []], {})
  for (const [key, value] of more) put(key, value)
  for (const { read, found } of readsOf(s)) for (const [key, value] of found) put([...key, ...read.path], value)
  return all
}

/** What `now` and the calls it made went by that `then` does not tell, so that it was not there to be given: each row or place once. */
const lacking = (then: Saved, now: readonly Saved[]): (readonly Step[])[] => {
  const had = readsOf(then), went = needsOf(then)
  const told = (n: Need): boolean => went.some(({ key, on, code }) => on !== null && n.bare && key.length === n.key.length && begins(key, n.key)
    && (code === DONE ? begins(on, n.path) : (code === ABSENT_ROW || code === ABSENT_PATH) && begins(n.path, on)))
  const lacks = now.flatMap(needsOf).filter((n) => !knows(had, n) && !told(n)).map(({ key, path }) => [...key, ...path])
  return lacks.filter((x, i) => !lacks.some((y, j) => begins(x, y) && (y.length < x.length || j < i)))
}

/** What the call came to. */
export interface Forked {
  /** The call as the changed code runs it, plain. */
  readonly now: Saved
  /** The rows, or places in them, that it goes by and the saved call never did: it was told that they are not there, which may not be so. */
  readonly lacks: readonly (readonly Step[])[]
  /** The rows that the saved call wrote in and never read: each was there, and what else was in it is not known. */
  readonly unread: readonly (readonly Step[])[]
}

/** What is put between a world's server and its kernel to have each call of the line, in `line`. */
export const heard = (line: LineCall[], now: () => number) => (addon: Addon): Addon => ({
  ...addon,
  step: (kind, input, buf) => {
    const body = input.slice(), gave = addon.step(kind, input, buf)
    line.push({ kind, body, gave, bytes: buf === null || gave <= 0 ? null : buf.slice(0, gave), time: now(), input: 0, event: 0 })
    return gave
  },
})

/** Runs `call` with the `app`'s code in a world of the rows it read and `more`, to its end, or to where its code throws what nothing catches, which `threw` is given. */
export const fork = async (call: Saved, app: App, threw: (e: unknown) => void, more: readonly RowWas[] = []): Promise<Forked> => {
  const { table, rows, on, path, method, arg, turns } = call, line: LineCall[] = []
  const w = world({ start: turns[0]?.time || 1, shuffle: false, rows: { [table]: rowsOf(call, more) } }, heard(line, () => w.now()))
  try {
    await fero(table, { ...app.open, server: true, rows })
    const h = await fero(table, rows === 'grouped' ? { rows } : {}) as Opened
    let at = h.data as unknown as Record<string, unknown>
    for (const step of [...on, ...path]) at = at[String(step)] as Record<string, unknown>
    let over = false
    ;(at[method] as (arg: unknown) => Promise<unknown>)(arg).then(() => { over = true }, () => { over = true })
    for (let ms = 0; !over && ms < LONG; ms += STEP) await w.advance(ms === 0 ? 0 : STEP).catch((e: unknown) => { threw(e); over = true })
    if (!over) throw new Error(`the call did not end in ${LONG / 1000} s of its world's time`)
  } finally {
    await w.close()
  }
  // What a call on the root read is known once it is run over what it was given; and a call that it made of another reads as well.
  const all: Saved[] = []
  for (const c of cut(line)) all.push((await silently(() => alone((client) => runs(plain(c), app, { client, patience: STEP })))).saved)
  const now = all[0]
  if (now === undefined) throw new Error('the call reached no server of its world')
  return { now, lacks: lacking(call, all), unread: unreadOf(call) }
}
