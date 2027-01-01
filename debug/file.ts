// The file of a saved call (debug/DESIGN.md 2.5): JSON that reads as a test does. It says what the
// call was given, then step by step what its handler did, each act beside what it was told of it.
// Its words are an app's, `read`, `set`, `returned`, and none is of how a server asks its kernel: so
// a later fero, which may ask in another way, still reads it.
import { isDeepStrictEqual } from 'node:util'
import { type Answer, hasCurrent, hasHome, hasRetry, hasWhere } from '../client/src/codec/answer.ts'
import type { AskItem, AskWrite, Guard, Op } from '../client/src/codec/ask.ts'
import type { ChangeType, Step } from '../client/src/codec/change.ts'
import { THREW, codeName, codeNumber } from '../client/src/codec/code.ts'
import { Writer } from '../client/src/codec/num.ts'
import { type Parts, putPosition, readVersionText } from '../client/src/codec/version.ts'
import { idText } from '../client/src/id.ts'
import type { Look } from '../server/handler/ask.ts'
import { type Did, SOMEWHERE, SOME_ID, SOME_STREAM, type Told, type Turn, plainAsk, someCheck } from './cut.ts'
import type { Given } from './entries.ts'
import type { Ending, Question, RowRead, Said } from './questions.ts'
import type { Looked, Saved } from './saved.ts'
import { perWrite, textOf as versionOf } from './tries.ts'

/** The file's first word, and its form. A later fero reads each one before its own. */
const SAYS = 'a saved call', FORM = 1

/** One act of the handler, and what it was told of it; or a word on what came of its step. */
export type Act = Readonly<Record<string, unknown>>
/** What the file holds. Each step is what was done in one go: one act, or a list. */
export type File = Act & { readonly steps: readonly (Act | readonly Act[])[] }

/** `x` without its fields that are not there. */
const less = (x: Act): Act => Object.fromEntries(Object.entries(x).filter(([, v]) => v !== undefined))
const some = (path: readonly Step[]): readonly Step[] | undefined => (path.length > 0 ? path : undefined)
const versionIn = (x: unknown): Parts | null => (x === undefined ? null : { ...readVersionText(x as string) })
const list = <T>(x: T | readonly T[]): readonly T[] => (Array.isArray(x) ? x as readonly T[] : [x as T])

// ---- What an act is, out and in ----

/** How it ended, or was answered: `returned`, or `done` where nothing was; what it `threw`; or `refused`, and why. */
const noOut = (code: number, reason: unknown): Act => (code === THREW && typeof reason === 'string' ? { threw: reason } : less({ refused: codeName(code), reason: reason === '' ? undefined : reason }))
const noIn = (a: Act): { code: number, reason: unknown } | null =>
  a['threw'] !== undefined ? { code: THREW, reason: a['threw'] } : a['refused'] !== undefined ? { code: codeNumber(a['refused'] as string), reason: a['reason'] } : null
const endOut = ({ code, value }: Ending): Act => (code !== 0 ? noOut(code, value) : value === undefined ? { done: true } : { returned: value })
const endIn = (a: Act): Ending => {
  const no = noIn(a)
  return no === null ? { code: 0, value: a['returned'] } : { code: no.code, value: no.reason ?? '' }
}

const guardOut = (g: Guard): unknown => {
  switch (g.kind) {
    case 'none': return undefined
    case 'version': return { version: versionOf(g.version) }
    case 'equals': return { equals: g.value }
    case 'lock': return { lock: g.name, token: versionOf(g.token) }
    default: return g.kind
  }
}
const guardIn = (x: unknown): Guard => {
  if (x === undefined) return { kind: 'none' }
  if (typeof x === 'string') return { kind: x as 'absent' }
  const g = x as Act
  return 'version' in g ? { kind: 'version', version: versionIn(g['version']) as Parts }
    : 'lock' in g ? { kind: 'lock', name: g['lock'] as string, token: versionIn(g['token']) as Parts } : { kind: 'equals', value: g['equals'] }
}

const opOut = (op: Op | undefined): Act => (op === undefined ? {} : op.kind === 'bounded' ? less({ op: 'incr', min: op.min?.value, max: op.max?.value }) : { op: op.kind === 'add' ? 'incr' : op.kind })
const opIn = ({ op, min, max }: Act): { op?: Op } => {
  if (op === undefined) return {}
  const bound = (value: unknown): { value: unknown } | null => (value === undefined ? null : { value })
  return { op: op !== 'incr' ? { kind: op as 'max' } : min === undefined && max === undefined ? { kind: 'add' } : { kind: 'bounded', min: bound(min), max: bound(max) } }
}

/** A change by its verb. */
const VERBS: readonly (readonly [string, ChangeType])[] = [['set', 'update'], ['insert', 'insert'], ['remove', 'remove']]
const writeOut = ({ change: c, guard, op, room, ttl, tie }: AskWrite): Act => less({
  [VERBS.find(([, type]) => type === c.type)?.[0] as string]: c.rows, room, path: some(c.path), at: c.at ?? undefined, value: c.value, ...opOut(op), if: guardOut(guard), ttl, tie,
})
/** The write an act is; null for another. */
const writeIn = (a: Act): AskWrite | null => {
  const verb = VERBS.find(([v]) => v in a)
  if (verb === undefined) return null
  const { room, ttl, tie } = a as { room?: boolean, ttl?: number, tie?: boolean }
  return {
    change: { type: verb[1], rows: [...a[verb[0]] as Step[]], path: [...a['path'] as Step[] ?? []], at: a['at'] as Step ?? null, value: a['value'] }, guard: guardIn(a['if']), marked: false, ...opIn(a),
    ...(room === undefined ? {} : { room }), ...(ttl === undefined ? {} : { ttl }), ...(tie === undefined ? {} : { tie }),
  }
}

type Rows = RowRead | readonly (readonly [readonly Step[], RowRead])[]
/** What was found there: its value, or `none`; and the row's version, or `own` where the call wrote it. Of a path that goes past what is there, what it `reaches`, with `left` steps to go. */
const rowOut = (r: RowRead): Act => {
  if (r === null) return { none: true }
  const is = r.left > 0 ? { reaches: r.value, left: r.left } : r.value === undefined ? { none: true } : { value: r.value }
  return { ...is, ...(r.at === null ? { own: true } : { version: versionOf(r.at) }) }
}
const rowIn = (a: Act): RowRead =>
  (a['version'] === undefined && a['own'] !== true ? null : { at: versionIn(a['version']), left: a['left'] as number ?? 0, value: a['left'] === undefined ? a['value'] : a['reaches'] })
/** What a look found, a room's rows one by one. */
const foundOut = (room: boolean, got: Rows): Act => (room ? { rows: (got as readonly (readonly [readonly Step[], RowRead])[]).map(([row, r]) => ({ row, ...rowOut(r) })) } : rowOut(got as RowRead))
const foundIn = (a: Act): Rows => (a['rows'] === undefined ? rowIn(a) : (a['rows'] as readonly Act[]).map((r) => [r['row'] as Step[], rowIn(r)] as const))
const lookIn = (verb: string) => (a: Act): Look => ({ room: a['rows'] !== undefined || a['room'] === true, key: a[verb] as Step[], path: a['path'] as Step[] ?? [] })

// ---- A method on a row: each step is a question ----

/** Without the writes that left the try with the refused one, the `at`th: a batch's go together, and only the next question, of `next`, shows which. */
const dropped = (had: readonly AskWrite[], at: number, next: readonly AskWrite[] | null): readonly [from: number, past: number] => {
  for (let many = 1; next !== null && many <= had.length; many++) for (let from = Math.max(0, at - many + 1); from <= at && from + many <= had.length; from++) {
    const left = [...had.slice(0, from), ...had.slice(from + many)]
    if (left.length <= next.length && left.every((w, i) => isDeepStrictEqual(w, next[i]))) return [from, from + many]
  }
  return [at, at + 1]
}

const questionsIn = (t: Turn | undefined): Question[] => (t?.did ?? []).flatMap((d) => (d.kind === 'question' ? [d.question] : []))
const saidIn = (t: Turn | undefined): Said[] => (t?.told ?? []).flatMap((x) => (x.kind === 'said' ? [x.said] : []))
/** The writes a question had, beside an end that kept none of them null. */
const writesOf = (q: Question | undefined): readonly AskWrite[] | null => (q === undefined || (q.end?.code ?? 0) !== 0 ? null : q.writes)

const rowSteps = ({ turns }: Saved): Act[][] => {
  const steps: Act[][] = []
  /** The try's writes that stand, each with its act. */
  let had: { readonly write: AskWrite, readonly act: Record<string, unknown> }[] = []
  for (const [i, t] of turns.entries()) {
    const asked = questionsIn(t), [first] = asked, q = asked.at(-1), said = saidIn(turns[i + 1]), what = said.at(asked.length - 1)
    if (first === undefined || q === undefined) continue
    if (first.first) had = []
    const fresh = (writesOf(q) ?? []).slice(had.length).map((write) => ({ write, act: { ...writeOut(write) } as Record<string, unknown> }))
    had.push(...fresh)
    const [was] = said, found = (s: Said | undefined, room: boolean, k: number): Act | undefined => (s?.said === 'stands' ? foundOut(room, s.rows[k] as Rows) : undefined)
    const looks = asked.length === 1 ? q.reads.map(({ room, key, path }, k) => ({ read: key, path: some(path), ...found(what, room, k) ?? (room ? { rows: [] } : {}) }))
      : q.reads.map(({ room, key }, k) => ({ check: key, room: room || undefined, found: found(was, room, k), leaves: found(what, room, k) }))
    const step = [...fresh.map((w) => w.act), ...looks.map(less), ...(q.end === null ? [] : [endOut(q.end)])]
    if (what?.said === 'stands') for (const [k, w] of had.entries()) if (what.results[k] !== undefined) w.act['result'] = what.results[k]
    if (what?.said === 'refused') {
      const [from, past] = dropped(had.map((w) => w.write), what.write, writesOf(questionsIn(turns[i + 1])[0]))
      for (const [k, { act }] of had.entries()) if (k >= from && k < past) Object.assign(act, k === what.write ? less({ refused: codeName(what.code), current: versionOf(what.current) ?? undefined }) : { dropped: true })
      had.splice(from, past - from)
    }
    if (said.some((s) => s.said === 'clash')) step.push({ clash: true })
    if (said.length === 0) step.push({ unanswered: true })
    steps.push(step)
  }
  return steps
}

const turnOf = (time: number, told: Told[], did: Did[], from = 0, takes = 0): Turn => ({ time, told, did, from, takes, input: 0, event: 0 })

const rowTurns = (steps: readonly (readonly Act[])[], time: number): Turn[] => {
  const turns: Turn[] = [], saying = (...said: Said[]): Told[] => said.map((said) => ({ kind: 'said', said }))
  let told: Told[] | null = [], first = true, had: { readonly write: AskWrite, readonly act: Act }[] = []
  for (const step of steps) {
    if (told === null) throw new Error('not a saved call: a step after one that was not answered')
    if (first) had = []
    const fresh = step.flatMap((act) => { const write = writeIn(act); return write === null ? [] : [{ write, act }] })
    had.push(...fresh)
    const marks = Object.assign({}, ...step.filter((a) => 'clash' in a || 'unanswered' in a)) as Act
    const ends = step.find((a) => !fresh.some((w) => w.act === a) && ['returned', 'done', 'threw', 'refused'].some((k) => k in a))
    const end = ends === undefined ? null : endIn(ends), kept = end !== null && end.code !== 0 ? [] : had
    const of = { link: 1, ask: 1, behind: false, writes: kept.map((w) => w.write) }, checks = step.filter((a) => 'check' in a), reads = step.filter((a) => 'read' in a)
    const at = kept.findIndex((w) => w.act['refused'] !== undefined), results = kept.map((w) => w.act['result'])
    const no = at < 0 ? null : { said: 'refused', write: at, code: codeNumber(kept[at]?.act['refused'] as string), current: versionIn(kept[at]?.act['current']) } as const
    const clash = marks['clash'] === true
    if (checks.length === 0) {
      turns.push(turnOf(time, told, [{ kind: 'question', question: { ...of, first, end, reads: reads.map(lookIn('read')) } }]))
      told = saying(clash ? { said: 'clash' } : no ?? { said: 'stands', results, rows: reads.map(foundIn) })
    } else {
      // The rows as its try found them, and as it would leave them, for the table's check.
      const looks = checks.map(lookIn('check')), rows = (k: string): Rows[] => checks.map((a) => foundIn(a[k] as Act)), was = checks.every((a) => a['found'] !== undefined)
      turns.push(turnOf(time, told, [{ kind: 'question', question: { ...of, first, writes: [], end, reads: looks } }, { kind: 'question', question: { ...of, first: false, behind: true, end, reads: looks } }]))
      told = was ? saying({ said: 'stands', results: [], rows: rows('found') }, clash ? { said: 'clash' } : no ?? { said: 'stands', results, rows: rows('leaves') }) : saying({ said: 'clash' }, { said: 'skipped' })
    }
    if (marks['unanswered'] === true) told = null
    had = had.filter((w) => w.act['refused'] === undefined && w.act['dropped'] !== true)
    first = clash
  }
  return told === null ? turns : [...turns, turnOf(time, told, [])]
}

// ---- A method on the whole table: each step is what it did once it was told something ----

/** What an ask is told, beside it. Each write of a batch has its own version, and what its op came to. */
const answerOut = (a: Answer, ask: Act): Act => {
  const batch = ask['batch'] as readonly Act[] | undefined, skipped = a.skipped || undefined, version = versionOf(a.version) ?? undefined
  if (a.code !== 0) return less({ ...noOut(a.code, a.reason ?? undefined), current: versionOf(a.current) ?? undefined, retryAfter: a.retryAfter ?? undefined, item: a.item })
  if (batch === undefined) return less({ version, skipped, ['call' in ask ? 'returned' : 'result']: a.result?.value })
  const each = perWrite(a), last = each.at(-1)?.version ?? null
  return less({
    batch: batch.map((w, i) => less({ ...w, version: versionOf(each[i]?.version ?? null) ?? undefined, result: each[i]?.result?.value })),
    version: version === versionOf(last) ? undefined : version, skipped,
  })
}
/** What the ask `ask` was told, as `a`, its own act or the answer that came later, has it. */
const answerIn = (a: Act, ask: Act): Answer => {
  const no = noIn(a), code = no?.code ?? 0, item = a['item'] as number | undefined, batch = (a['batch'] ?? ask['batch']) as readonly Act[] | undefined, told = batch?.map(toldIn)
  const value = (k: string): { value: unknown } | null => (k in a ? { value: a[k] } : null)
  return {
    ask: 0, stage: 0, code, version: versionIn(a['version'] ?? batch?.at(-1)?.['version']), skipped: a['skipped'] === true, reason: (no?.reason ?? null) as string | null, check: null,
    retryAfter: hasRetry(code) ? a['retryAfter'] as number ?? 0 : null, where: hasWhere(code) ? SOMEWHERE : null, home: hasHome(code) ? 0 : null,
    current: hasCurrent(code) ? versionIn(a['current']) ?? { epoch: 0, seq: 0 } : null,
    result: code !== 0 ? null : told !== undefined ? { value: told } : 'call' in ask ? { value: a['returned'] } : value('result'), ...(item === undefined ? {} : { item }),
  }
}
/** A write of a batch, as its answer's list has it. */
const toldIn = (w: Act): unknown[] => {
  const at = versionIn(w['version']), bytes = new Writer(16)
  if (at !== null) putPosition(bytes, at.epoch, at.seq)
  return [bytes.copy(), ...('result' in w ? [w['result']] : [])]
}

type Asked = Extract<Did, { kind: 'ask' }>['ask']
const askOut = ({ call, rows, path, item, more }: Asked): Act => {
  if (call !== null) return less({ call: rows, path: some(path), method: call.method, arg: call.arg })
  const writes = [item, ...more ?? []].map((i) => writeOut((i as Extract<AskItem, { kind: 'write' }>).write))
  return writes.length === 1 ? writes[0] as Act : { batch: writes }
}
/** The ask an act is, its number `n`; null for another. */
const askIn = (a: Act, n: number): Asked | null => {
  const of = plainAsk({ ask: 0, kind: 'write', resource: SOME_ID, check: null, numbers: { stream: SOME_STREAM, number: 0, floor: 0, before: 0 }, copy: 0, callId: n, timeLeft: 0, stage: 0, rows: [], path: [], item: null, call: null })
  if ('call' in a) return { ...of, kind: 'call', rows: [...a['call'] as Step[]], path: [...a['path'] as Step[] ?? []], call: { method: a['method'] as string, arg: a['arg'] } }
  const [item, ...more] = ('batch' in a ? a['batch'] as readonly Act[] : [a]).flatMap((x): AskItem[] => { const write = writeIn(x); return write === null ? [] : [{ kind: 'write', write }] })
  return item === undefined ? null : { ...of, item, ...(more.length === 0 ? {} : { more }) }
}

const lookedOut = ({ one, of, found }: Looked): Act => {
  const rows = found.map(({ key, at, value }) => [key, { at, left: 0, value }] as const)
  return less({ read: of, ...foundOut(!one, one ? rows[0]?.[1] ?? null : rows) })
}
const lookedIn = (a: Act, takes: number): Looked => {
  const one = a['rows'] === undefined, of = a['read'] as Step[], got = one ? [[of, rowIn(a)] as const] : foundIn(a) as readonly (readonly [readonly Step[], RowRead])[]
  return { takes, one, of, found: got.flatMap(([key, r]) => (r === null ? [] : [{ key, at: r.at as Parts, value: r.value }])) }
}

const rootSteps = ({ turns, looked }: Saved): Act[][] => {
  const steps: Act[][] = [], asks = new Map<number, Record<string, unknown>>(), open = new Set<number>(), start = turns[0]?.time ?? 0
  let n = 0, last: number[] = [], now = start
  for (const [i, t] of turns.entries()) {
    const step: Act[] = []
    /** Adds an act, a step's first with its time where that has moved. */
    const put = (act: Act): Record<string, unknown> => {
      const a = step.length > 0 || t.time === now ? { ...act } : { ms: t.time - start, ...act }
      now = t.time
      step.push(a)
      return a
    }
    const after = turns[i + 1], mine = looked.filter((x) => x.takes <= (after?.from ?? Infinity) && (i === 0 || x.takes > t.from))
    // One that did nothing once it was told had a read that waits, and the step that ends the wait says so; else it is a step all the same.
    const none = t.did.length === 0 && mine.length === 0, [then] = none ? after?.told ?? [] : [], waits = then?.kind === 'ended' && then.code === 0
    let next = 0
    for (const x of t.told) {
      if (x.kind === 'ended') put(x.code === 0 ? { waited: x.read } : { waited: x.read, ...noOut(x.code, undefined) })
      if (x.kind !== 'answer') continue
      const ask = asks.get(x.to), said = answerOut(x.answer, ask ?? {}), at = last.indexOf(x.to, next)
      open.delete(x.to)
      // An answer is beside its ask where it came next, in the asks' order, and the handler went on by it; else where it came.
      if (ask !== undefined && at >= 0 && step.length === 0 && (!none || waits)) {
        Object.assign(ask, said)
        next = at + 1
        continue
      }
      if (ask !== undefined) ask['ask'] = x.to
      put({ answer: x.to, ...said })
    }
    for (const x of mine) if (x.takes <= t.takes) put(lookedOut(x))
    last = []
    for (const d of t.did) {
      if (d.kind === 'end') put(endOut(d.end))
      if (d.kind !== 'ask') continue
      const { callId } = d.ask
      asks.set(callId, put(callId === ++n ? askOut(d.ask) : { ...askOut(d.ask), ask: callId }))
      open.add(callId)
      last.push(callId)
    }
    if (step.length > 0) steps.push(step)
    // What it read later, by a clock of its own, is a step each time.
    for (const at of new Set(mine.filter((x) => x.takes > t.takes).map((x) => x.takes))) {
      steps.push(mine.filter((x) => x.takes === at).map(lookedOut))
      last = []
    }
  }
  for (const callId of open) (asks.get(callId) as Record<string, unknown>)['unanswered'] = true
  return steps
}

const rootTurns = (steps: readonly (readonly Act[])[], start: number): { turns: Turn[], looked: Looked[] } => {
  const turns: Turn[] = [], looked: Looked[] = [], asks = new Map<number, Act>()
  const later = new Set(steps.flatMap((s) => s.flatMap((a) => ('answer' in a ? [a['answer'] as number] : []))))
  let n = 0, beside: Told[] = [], time = start
  for (const [at, step] of steps.entries()) {
    const told = beside, did: Did[] = []
    beside = []
    for (const a of step) {
      if (typeof a['ms'] === 'number') time = start + a['ms']
      if ('waited' in a) told.push({ kind: 'ended', read: a['waited'] as number, code: noIn(a)?.code ?? 0 })
      else if ('answer' in a) told.push({ kind: 'answer', to: a['answer'] as number, copy: 0, answer: answerIn(a, asks.get(a['answer'] as number) ?? {}) })
      else if ('read' in a) looked.push(lookedIn(a, at))
      else {
        const ask = askIn(a, a['ask'] as number ?? n + 1)
        if (ask === null) did.push({ kind: 'end', end: { link: 1, ask: 1, ...endIn(a), places: null } })
        else {
          n++
          asks.set(ask.callId, a)
          did.push({ kind: 'ask', ask })
          if (a['unanswered'] !== true && !later.has(ask.callId)) beside.push({ kind: 'answer', to: ask.callId, copy: 0, answer: answerIn(a, a) })
        }
      }
    }
    if (at === 0 || told.length + did.length > 0) turns.push(turnOf(time, told, did, Math.max(0, at - 1), at))
  }
  return { turns: turns.length > 0 ? turns : [turnOf(start, [], [])], looked }
}

// ---- The whole ----

const ROOT: readonly Step[] = []
/** The bytes an id's text is of: its letters are in order, so each is where the ones before it end. */
const idOf = (text: string): Uint8Array => {
  let n = 0n
  for (const c of text) n = n << 5n | BigInt('0123456789ABCDEFGHJKMNPQRSTVWXYZ'.indexOf(c))
  return new Uint8Array(Buffer.from(n.toString(16).padStart(32, '0'), 'hex'))
}
/** Its times and ids; and each read whose wait no step ends. */
const givenOut = (given: readonly Given[]): Act[] => given.flatMap((g): Act[] =>
  (g.kind === 'time' ? [{ time: new Date(g.ms).toISOString() }] : g.kind === 'id' ? [{ id: idText(g.id) }]
    : g.kind === 'waits' && !given.some((x) => x.kind === 'ended' && x.read === g.read) ? [{ waits: g.read }] : []))
const givenIn = (x: readonly Act[]): Given[] => x.map((g): Given =>
  ('time' in g ? { kind: 'time', ms: Date.parse(g['time'] as string) } : 'id' in g ? { kind: 'id', id: idOf(g['id'] as string) } : { kind: 'waits', read: g['waits'] as number }))

/** A plain call as its file has it. */
export const fileOf = (call: Saved): File => {
  // One that did nothing until its server's client knew the table began there.
  const [first, next] = call.turns, idle = next !== undefined && next.told.length === 0 && first?.did.length === 0 && !call.looked.some((x) => x.takes <= next.from)
  const s = idle ? { ...call, turns: call.turns.slice(1) } : call, time = s.turns[0]?.time ?? 0, given = givenOut(s.given)
  return {
    ...less({
      table: s.table, rows: s.rows === true ? undefined : s.rows, row: some(s.on), path: some(s.path), method: s.method, arg: s.arg,
      time: time === 0 ? undefined : new Date(time).toISOString(), given: given.length === 0 ? undefined : given,
    }),
    steps: (s.on.length > 0 ? rowSteps(s) : rootSteps(s)).map((acts) => (acts.length === 1 ? acts[0] as Act : acts)),
  }
}

/** The call a file has. */
export const callOf = (f: File): Saved => {
  const { table, rows = true, row: on = ROOT, path = ROOT, method, arg, time, given = [] } = f as unknown as Partial<File> & { table: string, rows?: Saved['rows'], row?: readonly Step[], path?: readonly Step[], method: string, arg: unknown, time?: string, given?: Act[] }
  const start = time === undefined ? 0 : Date.parse(time), steps = f.steps.map(list)
  const { turns, looked } = on.length > 0 ? { turns: rowTurns(steps, start), looked: [] } : rootTurns(steps, start)
  return {
    link: 1, ask: 1, table, rows, method, arg, on, path, turns, looked, plain: true, span: null, learned: on.length > 0 ? null : someCheck(rows),
    given: [...givenIn(given), ...turns.flatMap((t) => t.told.flatMap((x): Given[] => (x.kind === 'ended' ? [{ kind: 'waits', read: x.read }, { kind: 'ended', read: x.read, trips: 0, code: x.code }] : [])))],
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

/** What fits on one line of the file is not spread over many, but for the file itself and its steps. */
const WIDE = 120
const lay = (x: unknown, pad = '', open = 2): string => {
  if (x === null || typeof x !== 'object') return JSON.stringify(x)
  const many = Array.isArray(x), all = many ? x.map((v) => ['', v] as const) : Object.entries(x).map(([k, v]) => [`${JSON.stringify(k)}: `, v] as const)
  if (all.length === 0) return many ? '[]' : '{}'
  const line = open > 0 ? null : many ? `[${all.map(([, v]) => lay(v, '', 0)).join(', ')}]` : `{ ${all.map(([k, v]) => k + lay(v, '', 0)).join(', ')} }`
  if (line !== null && pad.length + line.length <= WIDE) return line
  const in_ = `${pad}  `
  return `${many ? '[' : '{'}\n${all.map(([k, v]) => in_ + k + lay(v, in_, open === 2 && k === '"steps": ' ? 1 : 0)).join(',\n')}\n${pad}${many ? ']' : '}'}`
}

/** The file's text. */
export const textOf = (f: File): string => `${lay({ fero: SAYS, form: FORM, ...toJson(f) as object })}\n`

/** What a file's text holds, or an Error that says why there is none. */
export const fileIn = (text: string): File => {
  let x: Record<string, unknown>
  try { x = JSON.parse(text) as Record<string, unknown> } catch (e) { throw new Error(`not a saved call: ${(e as Error).message}`) }
  const { fero, form, ...rest } = x ?? {}
  if (fero !== SAYS) throw new Error('not a saved call: it does not say it is one')
  if (form !== FORM) throw new Error(`a saved call of form ${String(form)}, and this fero reads form ${FORM}`)
  const f = fromJson(rest) as File
  if (!Array.isArray(f.steps)) throw new Error('not a saved call: it has no steps')
  return f
}
