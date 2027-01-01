// What `fero debug` prints of the debugger's answers (cli/DESIGN.md 2.7; debug/words.ts): the text
// alone. An entry is called `#3`, as the session has numbered it.
import type { Step } from '../client/src/codec/change.ts'
import type { Kept, Ran } from '../debug/calls.ts'
import type { Change, Did, End, Made, Op } from '../debug/tries.ts'
import type { Entry, Happened, List, Row, Story } from '../debug/words.ts'
import { clockOf } from './time.ts'
import { cut, isObject, lengthOf, shown, table } from './out.ts'

/** An entry's number, as it is typed. */
export type Number = (at: string) => string

const isIn = (row: readonly Step[], under: readonly Step[]): boolean => under.every((s, i) => row[i] === s)

/** An op, as an app gives it: `incr(-5, { "min": 0 })`, `push("a", "b")`, `now()`. */
const opText = ({ name, value, min, max }: Op): string => {
  const given = name === 'push' ? value as readonly unknown[] : value === undefined || (name === 'now' && value === 0) ? [] : [value]
  const bounds = { ...(min === null ? {} : { min }), ...(max === null ? {} : { max }) }
  return `${name}(${[...given, ...(min === null && max === null ? [] : [bounds])].map(shown).join(', ')})`
}

/** A change, as `fero set` and `remove` are typed, with what its row has beyond `under`: `set qty 3`, `remove m1 note`. `op` is what a write asked for, where the log has what came of it. */
const did = (c: Change, under: readonly Step[], op = c.op): string => {
  const at = [...c.row.slice(isIn(c.row, under) ? under.length : 0), ...c.path].map((s) => `${s} `).join('')
  if (c.type === 'remove') return `remove ${at}`.trimEnd()
  if (op !== null) return `set ${at}${opText(op)}${c.version === null ? '' : `, now ${shown(c.value)}`}`
  return `${c.type === 'insert' ? 'add to' : 'set'} ${at}${shown(c.value)}`
}

/** Ops the log has as a change for each part: what they came to is those. */
const PARTS: readonly (string | undefined)[] = ['merge', 'push']

const calling = ({ method, arg }: NonNullable<Entry['call']>): string => (method === null ? 'a call' : `${method}(${arg === undefined ? '' : shown(arg)})`)

/** How many changes of one entry its line names. */
const FEW = 3

/** What an entry asked for: `sell(5)`, `set qty 3`, `remove`; of many changes those of the row `under` first. */
const asked = (e: Entry, under = e.row): string => {
  if (e.call !== null) return calling(e.call)
  const mine = e.changes.filter((c) => isIn(c.row, under)), all = [...mine, ...e.changes.filter((c) => !mine.includes(c))]
  const op = PARTS.includes(e.op?.name) ? null : e.op
  const few = all.slice(0, FEW).map((c) => did(c, e.row.length > under.length ? e.row : under, c.op ?? op))
  return [...few, ...(all.length > FEW ? [`${all.length - FEW} more`] : [])].join(', ') || 'a write'
}

/** Refusals in the app's own words: what a method threw, and what its check said. */
const APPS = ['threw', 'rule']
const refused = ({ code, reason }: Pick<End, 'code' | 'reason'>, whole: boolean): string =>
  `refused: ${reason === null ? code : APPS.includes(code ?? '') ? reason : `${code}${whole ? ` (${reason})` : ''}`}`
const ending = (d: End): string =>
  d.code !== null ? refused(d, true) : d.returned === undefined || d.returned === null ? 'done' : `done, returned ${shown(d.returned)}`

/** How it ended, in a word or two: `done`, `refused: only 1 left`, and `whole`, with fero's own reason. */
const ended = (e: Entry, whole = false): string => {
  if (e.end === 'refused') return refused(e, whole)
  if (e.end === 'gone') return e.call !== null ? 'how it ended is not known' : `not kept${e.if === null ? '' : ` (if ${shown(e.if)})`}`
  return e.end ?? 'under way'
}

/** Why fero itself removed a row, by the log's word for it. */
const WHY: Readonly<Record<string, string>> = { ttl: 'its ttl ran out', session: 'its session ended' }

/** Who made it, where that is not simply a client or a server's own code. */
const maker = (e: Entry, n: Number): string => {
  switch (e.by) {
    case 'method': return `by ${e.within === null ? 'a method' : n(e.within)}`
    case 'deriver': return 'by a deriver'
    case 'fero': return `by fero${e.reason === null ? '' : `: ${WHY[e.reason] ?? e.reason}`}`
    default: return ''
  }
}

const nameOf = (e: Pick<Entry, 'table' | 'row'>): string => [e.table, ...e.row].join(' ')

/** What the recordings can not say of the entries before them. */
const since = (recorded: number | null, first: Entry): string[] =>
  recorded === null ? ['There is no recording here: who asked is not known, and what was refused is not listed.']
    : recorded <= first.time ? [] : [`The recording goes back to ${clockOf(recorded)}. Before it, who asked is not known, and what was refused is not listed.`]

/** How wide the list is where no one says, and how much of it how an entry ended may take from what it was. */
const WIDE = 120, ENDED = 40

/**
 * Entries, one a line; each with what its row has beyond `under`, if any has more or `room` is kept
 * for it, in characters. What one asked is cut before how it ended.
 */
export const entries = ({ entries: some, recorded }: List, n: Number, under: readonly Step[], width = 0, room = 0): string[] => {
  const [first] = some
  if (first === undefined) return []
  // The lines are numbered in their order; then what they name that is not among them.
  for (const e of some) n(e.at)
  const more = room > 0 || some.some((e) => e.row.length > under.length)
  const begin = table(['', '', ...(more ? [''] : [])], some.map((e) => [n(e.at).padStart(3), clockOf(e.time), ...(more ? [e.row.slice(under.length).join(' ').padEnd(room)] : [])])).slice(1)
  const ends = some.map((e) => ended(e)), widest = (all: readonly string[]): number => all.reduce((w, l) => Math.max(w, lengthOf(l)), 0)
  const most = Math.max(ENDED / 2, (width || WIDE) - widest(begin) - Math.min(ENDED, widest(ends)) - 4)
  const lines = some.map((e, i) => [begin[i], cut([asked(e, under), maker(e, n)].filter((w) => w !== '').join(', '), most), ends[i]])
  return [...since(recorded, first), ...table(['', '', ''], lines, width).slice(1)]
}

/** What a method on the whole table asked: a line, and one for each change of a batch. */
const making = (m: Made): readonly [string, ...string[]] => {
  const how = m.end === null ? 'no answer came' : ending(m)
  if (m.call !== null) return [`asks ${[...m.row, calling(m.call)].join(' ')}: ${how}`]
  const [first = 'a write', ...more] = m.changes.map((c) => did(c, []))
  return more.length === 0 ? [`asks ${first}: ${how}`] : [`asks ${m.changes.length} changes: ${how}`, first, ...more]
}

/** What happened at a step, and what hangs below it. */
const happened = (s: Happened, e: Entry, n: Number, server: (address: string | null) => string): readonly [string, ...string[]] => {
  switch (s.what) {
    case 'asked': return [`${s.from === 'client' ? 'a client asks' : 'the server\'s own code asks'}${s.copy === 0 ? '' : ', again'}`]
    case 'passed on': return [`passed on by ${server(s.from)}${s.copy === 0 ? '' : ', again'}`]
    case 'try': return [
      `try ${s.n}${s.end === null ? '' : s.end === 'stands' ? ' stands' : s.end === 'clash' ? ' is run again' : ` is ${refused(s, true)}`}`,
      ...s.reads.map((r) => `read ${[...r.row, ...r.path].join(' ')}  ${r.value === undefined ? 'nothing there' : shown(r.value)}`),
      ...s.changes.map((c) => did(c, e.row)),
      ...(s.moved.length === 0 ? [] : [`${s.moved.map(n).join(' and ')} changed what it had read`]),
    ]
    case 'made': return making(s)
    case 'ended': return [s.code === null ? `it ends: ${ending(s)}` : `it is ${ending(s)}`]
    case 'logged': return [e.changes.length > 0 ? 'in the log: it stands' : 'in the log: that it was called']
    case 'copied': return ['on its disk too']
    case 'told': return [s.code === null ? 'told it is done' : `told it is ${refused(s, true)}`]
  }
}

/** Why a call's tries are not among its steps. */
const LACKS = {
  start: 'What it read and wrote on the way is not shown: the recording from when it began has gone.',
  room: 'What it read and wrote on the way is not shown: the recording had no room for all of it.',
}

/**
 * One entry, step by step, by cause. A time is since the first step that has one, and stands only
 * beside steps of that one's server, as no two clocks are the same, and never goes back.
 */
export const story = ({ entry, steps, lacks }: Story, n: Number, server: (address: string | null) => string): string[] => {
  const first = steps.find((s) => s.time !== null), many = new Set(steps.map((s) => s.server)).size > 1
  let last = 0
  const timed = (s: Happened): string => {
    const ms = s.time === null || s.server !== first?.server ? -1 : s.time - (first.time ?? 0)
    if (ms < last) return ''
    last = ms
    return `  ${ms} ms`
  }
  const lines = steps.flatMap((s) => {
    const [what, ...below] = happened(s, entry, n, server)
    return [[timed(s), ...(many ? [server(s.server)] : []), what], ...below.map((b) => ['', ...(many ? [''] : []), `  ${b}`])]
  })
  const by = maker(entry, n)
  return [
    `${n(entry.at)}  ${asked(entry)} on ${nameOf(entry)} at ${clockOf(entry.time)}${by === '' ? '' : `, ${by}`}, ${ended(entry, true)}`,
    ...(entry.call === null && entry.changes.length > FEW ? entry.changes.map((c) => `  ${did(c, entry.row)}`) : []),
    ...table(['', ...(many ? [''] : []), ''], lines).slice(1), ...(lacks === null ? [] : [LACKS[lacks]]),
  ]
}

/** A row right after an entry, which entry gave each field its value, and what was there before. */
export const rowText = (r: Row, n: Number): string[] => {
  const by = new Map<string, string[]>()
  for (const field of isObject(r.value) ? Object.keys(r.value) : []) {
    const at = r.fields[field]
    if (at !== undefined) by.set(n(at), [...(by.get(n(at)) ?? []), field])
  }
  const is = (v: unknown): string => (v === undefined ? 'no row' : shown(v))
  return [
    `${nameOf(r)} right after ${n(r.at)}`, is(r.value),
    ...(by.size === 0 ? [] : [[...by].map(([at, fields]) => `${fields.join(' and ')} by ${at}`).join(', ')]),
    `before it: ${is(r.before)}`,
  ]
}

/** What a call came to: what it asked and changed, then `end`. */
const cameTo = (d: Did, under: readonly Step[], end: string | null): string[] =>
  [...d.made.flatMap((m) => { const [first, ...more] = making(m); return [first, ...more.map((l) => `  ${l}`)] }), ...d.changes.map((c) => did(c, under)), ...(end === null ? [] : [end])]

/** An entry's call run again with the code in `file`. */
export const ranText = (e: Entry, r: Ran, file: string, n: Number): string[] => {
  const over = r.then.end !== null, now = r.now ?? r.then
  const was = over ? ending(r.then) : e.end === 'gone' ? 'its server ended first' : e.end === null ? 'it has not ended yet' : ended(e, true)
  const both = [['then', cameTo(r.then, e.row, was)], ['now', cameTo(now, e.row, now.end !== null ? ending(now) : r.threw === null ? 'it does not end' : null)]] as const
  // One that had not ended did all it did then, and is run on.
  const on = r.same && !over && r.now !== null && r.threw === null
  const how = !r.same ? 'not the same' : over ? 'the same' : on && now.end !== null ? 'it comes to its end' : 'the same as far as it came'
  return [
    `${n(e.at)}  ${asked(e)} on ${nameOf(e)}, again with ${file}: ${how}`,
    ...(r.same && !on ? [] : table(['', ''], both.flatMap(([when, all]) => all.map((l, i) => [i === 0 ? `  ${when}` : '', l]))).slice(1)),
    ...(!r.same && both[0][1].join() === both[1][1].join() ? [`The two read the same here. What differs first is ${r.differs}.`] : []),
    ...(r.threw === null ? [] : ['It threw where nothing caught it, which ends its server:', ...r.threw.split('\n').map((l) => `  ${l}`)]),
    ...(r.printed === '' ? [] : ['It printed:', ...r.printed.trimEnd().split('\n').map((l) => `  ${l}`)]),
    ...r.lacks.map((k) => `It now reads ${k.join(' ')}, which it did not then. What was there is not known here, so it was told there is nothing.`),
    ...(r.repeats ? [] : ['Two runs of it differ: it goes by something of its own, such as the clock, a random number or a count, and not by what ctx gives.']),
    ...(r.reached.length === 0 ? ['No row was changed, and nothing outside was reached.'] : ['No row was changed. It was stopped where it', ...r.reached.map((x) => `  ${x}`)]),
  ]
}

/** A call kept in the file `name`, run with the code in `file`. */
export const keptText = (name: string, k: Kept, file: string, hidden: readonly string[]): string[] => {
  const size = Buffer.byteLength(k.text), hides = hidden.join(' and ')
  return [
    `${name}, ${size < 1000 ? `${size} bytes` : `${Math.round(size / 100) / 10} KB`}: this one call, with these values in it:`,
    ...table(['', ''], Object.entries(k.values).map(([field, all]) => [`  ${field}`, all.map(shown).join(', ')])).slice(1),
    ...(k.same === null ? [`${file} is not the code it ran with: the file keeps what it did then.`]
      : hidden.length > 0 ? [k.same ? `With ${hides} hidden it still does the same.` : `With ${hides} hidden it does something else, so the value matters to what it did.`]
        : k.same ? [] : [`Run from the file it does something else, and first differs in ${k.differs}.`]),
    `Run it anywhere: fero debug ${name} --with ${file}`,
  ]
}
