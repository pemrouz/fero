// `fero get`, `set`, `remove`, `call` and `watch` (cli/DESIGN.md 2.5): a client of the run in this folder,
// or of the servers the config names.
import { liveClient, startClient, stopClient } from '../client/src/live.ts'
import { half } from '../client/src/node.ts'
import { type Opened, open } from '../client/src/index.ts'
import { FeroError } from '../client/src/error.ts'
import type { Client } from '../client/src/client.ts'
import { readVersionText } from '../client/src/codec/version.ts'
import { store } from '../client/src/data.ts'
import { type Commit, type Entry, type Folder, fold, foldIn, ownTally, pictureWrite, runWrite } from '../client/src/fold.ts'
import type { Ack } from '../client/src/handle.ts'
import type { Changes, Past, Version } from '../client/src/types.ts'
import { type Ask, Asked, type Command, Failed } from './ask.ts'
import { AS, find } from './find.ts'
import { type Row, change, isObject, json, note, rowsTable, say, sayAll, shown } from './out.ts'
import { settings } from './place.ts'
import { clockOf, momentOf } from './time.ts'

/** How long an open, a read or a write waits while nothing comes, in ms. */
const WAIT_MS = 5000
/**
 * `p`'s answer, or a throw once nothing has come for `ms`. `came` counts what has come of a long
 * answer so far: while it grows, the wait goes on.
 */
export const within = async <T>(p: Promise<T>, what: string, hint: string, came = (): number => 0, ms = WAIT_MS): Promise<T> => {
  const none = came()
  let had = none
  let late: NodeJS.Timeout | undefined
  const over = new Promise<never>((_, reject) => {
    const look = (): void => {
      const now = came()
      if (now !== had) { had = now; late = setTimeout(look, ms); return }
      reject(new Failed(`${what}: ${had === none ? 'no server answered in' : 'a part of it came, then nothing for'} ${ms / 1000} s`, hint))
    }
    late = setTimeout(look, ms)
  })
  try { return await Promise.race([p, over]) } finally { clearTimeout(late) }
}

/** What to do when a resource's servers do not answer. */
const seeHow = (resource: string): string => `See how its servers are with fero ls ${resource}.`

/** Opens the resource a command names, gives `f` it and how many words name a row of it, and ends the client. */
const withOpen = async (ask: Ask, f: (o: Opened, depth: number, client: Client) => Promise<number>): Promise<number> => {
  const c = settings()
  const t = await find(ask.names[0] as string, c, ask.flags['as'])
  const client = startClient(half, t.project)
  try {
    const hosts = t.run === null ? c.hosts : t.run.servers.map((s) => s.address)
    const where = hosts !== undefined ? { hosts } : c.rendezvous === undefined ? {} : { rendezvous: c.rendezvous }
    const o = await within(open(t.resource, where, client), `opening ${t.resource}`, t.run === null ? 'Start its server first.' : seeHow(t.resource))
    return await f(o, client.resource(t.resource, []).depth, client)
  } finally {
    stopClient()
  }
}

/** As `withOpen`, with the moment `--<flag>` names, read before a server is asked; null with no such flag. */
const withMoment = (ask: Ask, flag: string, f: (o: Opened, depth: number, then: Date | null, client: Client) => Promise<number>): Promise<number> => {
  const word = ask.flags[flag], then = word === undefined ? null : momentOf(flag, word)
  return withOpen(ask, (o, depth, client) => f(o, depth, then, client))
}

/** What a command asks of a lens: the whole resource's, a room's, a row's or a field's. */
interface Lens {
  connect(fn: (value: unknown, c: Commit) => void): unknown
  get(): Promise<unknown>
  past(pos: Date | Version): Promise<Past<unknown>>
  changes(opts: { from: Date }): Changes
  set(value: unknown): Promise<Ack>
  remove(): Promise<Ack>
  call(name: string, arg: unknown): Promise<unknown>
}
const at = (o: Opened, path: readonly string[]): Lens => (path.length === 0 ? o.data : o.at(...path)) as Lens

/** The words that name a changed row: in groups its room's, and its own. */
const keysOf = (e: Entry, depth: number): string[] => (depth === 1 ? [e.key] : [e.partition, e.key])

/** Every row, read once, for as long as they keep coming: the first commit's, since the live view looks up each. */
const allRows = (o: Opened, depth: number): Promise<Row[]> =>
  within(new Promise((resolve) => { at(o, []).connect((_, c) => { resolve(c.diff.map((e) => [keysOf(e, depth), e.row])) }) }), `reading ${o.name}`, seeHow(o.name), () => liveClient()?.folds.parts ?? 0)

/** Rows as one object; in groups, of rooms. */
const nested = (rows: readonly Row[], depth: number): unknown => {
  if (depth === 1) return Object.fromEntries(rows.map(([[key], v]) => [key, v]))
  const rooms = new Map<string, Row[]>()
  for (const [[room = '', ...key], v] of rows) rooms.get(room)?.push([key, v]) ?? rooms.set(room, [[key, v]])
  return Object.fromEntries([...rooms].map(([room, its]) => [room, nested(its, 1)]))
}

const tell = (name: string, rows: readonly Row[], head: readonly string[]): void => {
  if (rows.length === 0) note(`${name} has no rows`)
  else sayAll(rowsTable(rows, head, process.stdout.columns))
}

/** What to do about a write with no answer. */
const LOOK = 'It may have happened or not: read the row before you try again.'

/** A reviver that is also given each value's text, which the library's types do not have yet. */
type Reviver = (key: string, value: unknown, at?: { source?: string }) => unknown

/**
 * A word as a value (1.1): JSON, or text when it is not JSON. A typo in JSON and a number that
 * would change are refused, since either would write something else than what was typed.
 */
export const valueOf = (word: string): unknown => {
  const exact: Reviver = (_, v, at) => {
    const text = at?.source ?? ''
    if (typeof v === 'number' && (!Number.isFinite(v) || (/^-?\d+$/.test(text) && !Number.isSafeInteger(v)))) throw new Asked(`${text} is too large a number to keep as it is`, `Write it as text, as in '"${text}"'.`)
    return v
  }
  try {
    return JSON.parse(word, exact)
  } catch (e) {
    if (e instanceof Asked) throw e
    if (/^\s*[{["]/.test(word)) throw new Asked(`${word} is no JSON: ${e instanceof Error ? e.message : String(e)}`, `Mend it. To write it as text, give it as '${JSON.stringify(word)}'.`)
    return word
  }
}

/** A value as a result: text as it is, anything else as JSON. */
const valueIn = (v: unknown, asJson: boolean): string => (asJson ? json(v) : typeof v === 'string' ? v : shown(v))

export const get: Command = {
  name: 'get',
  words: '<resource> [row] [field...]',
  about: 'read all rows, one row or one field',
  flags: { as: AS, at: { value: '<time>', about: 'as it was then' } },
  more: ['fero get orders', 'fero get orders o-1', 'fero get orders o-1 address city', 'fero get orders o-1 --at 14:05   as it was then; 1h is an hour ago', 'fero get chat general m1   the row m1 of the room general, where rows are in groups'],
  run: (ask) => withMoment(ask, 'at', async (o, depth, then) => {
    const keys = ask.names.slice(1, 1 + depth), path = ask.names.slice(1 + depth), row = keys.join(' ')
    if (keys.length === 0) {
      if (then !== null) throw new Asked('fero get --at reads one row', `Name it, or see every change since then: fero watch ${o.name} --since ${JSON.stringify(ask.flags['at'])}`)
      const rows = await allRows(o, depth)
      if (ask.json) say(json(nested(rows, depth)))
      else tell(o.name, rows, depth === 1 ? ['row'] : ['room', 'row'])
      return 0
    }
    const lens = at(o, keys), [has, when] = then === null ? ['has', ''] : ['had', ` at ${clockOf(then.getTime())}`]
    let v = await within(then === null ? lens.get() : lens.past(then).then((p) => p.value), `reading ${o.name} ${row}`, seeHow(o.name))
    if (v === undefined) { note(`${o.name} ${has} no ${keys.length < depth ? 'room' : 'row'} ${row}${when}`); return 1 }
    if (keys.length < depth && !ask.json) { tell(o.name, Object.entries(v as object).map(([key, its]) => [[key], its]), ['row']); return 0 }
    for (const step of path) {
      v = typeof v === 'object' && v !== null && Object.hasOwn(v, step) ? (v as Record<string, unknown>)[step] : undefined
      if (v === undefined) { note(`${o.name} ${row} ${has} no field ${path.join(' ')}${when}`); return 1 }
    }
    say(valueIn(v, ask.json))
    return 0
  }),
}

export const set: Command = {
  name: 'set',
  words: '<resource> <row> [field...] <value>',
  about: 'write a row or a field',
  flags: { as: AS },
  more: [
    'fero set orders o-1 \'{"item":"tea","qty":2}\'   the whole row',
    'fero set orders o-1 qty 3                      one field',
    'fero set orders o-1 code \'"007"\'               text that looks like a number',
    'fero set chat general m1 text hi               in the room general, where rows are in groups',
  ],
  run: (ask) => {
    const value = valueOf(ask.names.at(-1) as string)
    return withOpen(ask, async (o, depth) => {
      const path = ask.names.slice(1, -1), room = path.length < depth
      if (room && !isObject(value)) throw new Asked(`${path[0]} is a room of ${o.name}, and holds rows`, `Type fero set ${o.name} ${path[0]} <row> [field...] <value>`)
      const ack = await within(at(o, path).set(value), 'the write', LOOK)
      // Said for a row written with its room left out: the row's name was taken for a room's.
      const rows = room ? Object.keys(value as object).length : 0
      say(ask.json ? json({ version: ack.version }) : `done  ${o.name} ${path.join(' ')}${room ? `, a room of ${rows} ${rows === 1 ? 'row' : 'rows'} now` : ''}`)
      return 0
    })
  },
}

export const remove: Command = {
  name: 'remove',
  words: '<resource> <row> [field...]',
  about: 'remove a row or a field',
  flags: { as: AS },
  more: ['fero remove orders o-1', 'fero remove orders o-1 note', 'fero remove chat general   every row of the room general, where rows are in groups'],
  run: (ask) => withOpen(ask, async (o) => {
    const path = ask.names.slice(1)
    const ack = await within(at(o, path).remove(), 'the remove', LOOK)
    say(ask.json ? json({ version: ack.version }) : `done  ${o.name} ${path.join(' ')} removed`)
    return 0
  }),
}

/**
 * Whether a call of `method` ended before anything ran, the resource having no such method but one
 * named `other`: the server's answer names those there are (spec/METHODS.md pick 14).
 */
const hasOnly = (e: unknown, method: string, other: string): boolean => {
  const names = e instanceof FeroError && e.code === 'no-such-method' ? e.reason?.split(', ') ?? [] : []
  return names.includes(other) && !names.includes(method)
}

/** A method called where it is not declared, as `e` says, told in the command's own words; nothing of it ran. */
const placed = (e: unknown, resource: string, method: string, depth: number): unknown => {
  const at = e instanceof FeroError && e.code === 'bad-path' ? e.reason : undefined
  if (at === 'root') return new Asked(`${method} is called on the whole of ${resource}`, `Type fero call ${resource} ${method} [value]`)
  if (at === 'partition' && depth === 2) return new Asked(`${method} is called on a room`, `Type fero call ${resource} <room> ${method} [value]`)
  return at === 'row' || at === 'partition' ? new Asked(`${method} is called on a row`, `Type fero call ${resource} ${depth === 2 ? '<room> ' : ''}<row> ${method} [value]`) : e
}

export const call: Command = {
  name: 'call',
  words: '<resource> [row...] <method> [value]',
  about: 'run one of a resource\'s methods, and print its answer',
  flags: { as: AS },
  more: [
    'fero call shop tea sell 2       sell(2) on the row tea',
    'fero call shop count            count() on the whole resource',
    'fero call chat general say hi   say(\'hi\') on the room general, where rows are in groups',
  ],
  run: (ask) => withOpen(ask, async (o, depth) => {
    const words = ask.names.slice(1), last = words.length - 1
    if (last > depth + 1) throw new Asked(`fero call ${o.name} takes no ${JSON.stringify(words[depth + 2])}`, `Type fero call ${o.name} ${depth === 2 ? '[room] ' : ''}[row] <method> [value]`)
    // Its own deadline ends it (spec/METHODS.md pick 4): a method may take longer than a write.
    const on = (path: number, ...arg: unknown[]): Promise<unknown> => at(o, words.slice(0, path)).call(words[path] as string, arg[0]).catch((e: unknown) => { throw placed(e, o.name, words[path] as string, depth) })
    const value = valueOf(words[last] as string)
    // A word that is JSON is a value, and no method's name.
    const v = last > depth || last > 0 && value !== words[last] ? await on(last - 1, value) : await on(last).catch((e: unknown) => {
      // The last word is no method and the one before it is: the last is its value.
      if (last === 0 || !hasOnly(e, words[last] as string, words[last - 1] as string)) throw e
      return on(last - 1, value)
    })
    say(v === undefined && !ask.json ? `done  ${ask.names.join(' ')}` : valueIn(v, ask.json))
    return 0
  }),
}

/** How many records are read ahead of the row that is asked for. */
const AHEAD = 64

/**
 * Tells what each commit from `from` on did to its rows, for as long as they come. At the first record of
 * a row it is asked for as it was right before, and it is kept from there. Asked for by that record's
 * version and not by `from`: a place found by its time costs a read of the log around it each time.
 */
const since = async (o: Opened, client: Client, keys: readonly string[], depth: number, from: Date, tell: (e: Entry, time: number) => void, failed: (e: unknown) => void): Promise<void> => {
  const fault = (e: unknown): never => { throw e }
  const f: Folder = { store: store(client.rt, depth === 2, fault), tally: ownTally(), fault }
  const known = new Set<string>()
  let told: Promise<void> = Promise.resolve(), read = 0
  for await (const { rec, version, time } of at(o, keys).changes({ from })) {
    const key = rec.key.map(String), rows = key.slice(0, depth), name = json(rows)
    const at1st = known.has(name) ? null : at(o, rows).past(version)
    known.add(name)
    told = Promise.all([at1st, told]).then(([there]) => {
      const was = there?.step(-1)?.value
      if (was !== undefined) foldIn(f, pictureWrite([], [{ key: rows as [string, string?], version: 0, value: was }]))
      const change = { type: rec.type, rows, path: key.slice(depth), at: rec.at ?? null, value: rec.value }
      for (const e of fold(f, runWrite(f.store, [{ change, version: readVersionText(version) }]))) tell(e, time)
    })
    told.catch(failed)
    if (++read % AHEAD === 0) await told
  }
}

export const watch: Command = {
  name: 'watch',
  words: '<resource> [row...]',
  about: 'print each change as it happens, until Ctrl-C',
  flags: { as: AS, since: { value: '<time>', about: 'first each change from then on, with its time' } },
  more: ['fero watch orders', 'fero watch orders o-1', 'fero watch orders --since 1h   the last hour, then as they come; 14:05 is a time', 'fero watch chat general   the room general, where rows are in groups'],
  run: (ask) => withMoment(ask, 'since', (o, depth, from, client) => new Promise((resolve, reject) => {
    const keys = ask.names.slice(1)
    if (keys.length > depth) throw new Asked(`fero watch ${o.name} takes no ${JSON.stringify(keys[depth])}`, 'Watch the row: it prints each field that changes.')
    const tellOf = (e: Entry, time: number | undefined): void => {
      const line = ask.json ? json({ type: e.type, ...(depth === 2 ? { room: e.partition } : {}), row: e.key, value: e.type === 'remove' ? undefined : e.row, version: e.version, time })
        : change(keysOf(e, depth).join(' '), e)
      if (line !== null) say(from === null || ask.json ? line : `${clockOf(time as number)}  ${line}`)
    }
    const watching = `watching ${ask.names.join(' ')}`
    if (from === null) {
      at(o, keys).connect((_, c) => {
        if (c.first) { note(`${watching}; Ctrl-C stops it`); return }
        for (const e of c.diff) tellOf(e, c.time)
      })
    } else {
      note(`${watching} since ${clockOf(from.getTime())}; Ctrl-C stops it`)
      since(o, client, keys, depth, from, tellOf, reject).catch(reject)
    }
    process.once('SIGINT', () => { resolve(0) })
    process.once('SIGTERM', () => { resolve(0) })
  })),
}
