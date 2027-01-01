// `fero get`, `set`, `remove`, `call` and `watch` (cli/DESIGN.md 2.5): a client of the run in this folder,
// or of the servers the config names.
import { liveClient, startClient, stopClient } from '../client/src/live.ts'
import { half } from '../client/src/node.ts'
import { type Opened, open } from '../client/src/index.ts'
import { FeroError } from '../client/src/error.ts'
import type { Commit } from '../client/src/fold.ts'
import { type Ask, Asked, type Command, Failed } from './ask.ts'
import { AS, find } from './find.ts'
import { change, json, note, rowsTable, say, sayAll, shown } from './out.ts'
import { settings } from './place.ts'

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

/** Opens the resource a command names, gives it to `f`, and ends the client. */
const withOpen = async (ask: Ask, f: (o: Opened) => Promise<number>): Promise<number> => {
  const c = settings()
  const t = await find(ask.names[0] as string, c, ask.flags['as'])
  const client = startClient(half, t.project)
  try {
    const hosts = t.run === null ? c.hosts : t.run.servers.map((s) => s.address)
    const where = hosts !== undefined ? { hosts } : c.rendezvous === undefined ? {} : { rendezvous: c.rendezvous }
    return await f(await within(open(t.resource, where, client), `opening ${t.resource}`, t.run === null ? 'Start its server first.' : seeHow(t.resource)))
  } finally {
    stopClient()
  }
}

/** What a command asks of a lens: the whole resource's, or a row's. */
interface Lens {
  connect(fn: (value: Readonly<Record<string, unknown>>, c: Commit) => void): unknown
  get(): Promise<unknown>
}

/** A row's lens; undefined for the few names a lens never steps to (`lens.3`), read from the whole. */
const rowOf = (o: Opened, row: string): Lens | undefined => (o.data as Readonly<Record<string, Lens | undefined>>)[row]

/** Every row, read once, for as long as they keep coming: the first commit's, since the live view looks up each. */
const allRows = (o: Opened): Promise<Readonly<Record<string, unknown>>> =>
  within(new Promise((resolve) => { (o.data as Lens).connect((_, c) => { resolve(Object.fromEntries(c.diff.map((e) => [e.key, e.row]))) }) }), `reading ${o.name}`, seeHow(o.name), () => liveClient()?.folds.parts ?? 0)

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
  flags: { as: AS },
  more: ['fero get orders', 'fero get orders o-1', 'fero get orders o-1 address city'],
  run: (ask) => withOpen(ask, async (o) => {
    const [row, ...path] = ask.names.slice(1)
    if (row === undefined) {
      const rows = await allRows(o)
      if (ask.json) say(json(rows))
      else if (Object.keys(rows).length === 0) note(`${o.name} has no rows`)
      else sayAll(rowsTable(rows, process.stdout.columns))
      return 0
    }
    const lens = rowOf(o, row)
    let v = lens === undefined ? (await allRows(o))[row] : await within(lens.get(), `reading ${o.name} ${row}`, seeHow(o.name))
    if (v === undefined) { note(`${o.name} has no row ${row}`); return 1 }
    for (const step of path) {
      v = typeof v === 'object' && v !== null && Object.hasOwn(v, step) ? (v as Record<string, unknown>)[step] : undefined
      if (v === undefined) { note(`${o.name} ${row} has no field ${path.join(' ')}`); return 1 }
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
  ],
  run: (ask) => {
    const value = valueOf(ask.names.at(-1) as string)
    return withOpen(ask, async (o) => {
      const path = ask.names.slice(1, -1)
      const ack = await within(Promise.resolve(o.set(path, value)), 'the write', LOOK)
      say(ask.json ? json({ version: ack.version }) : `done  ${o.name} ${path.join(' ')}`)
      return 0
    })
  },
}

export const remove: Command = {
  name: 'remove',
  words: '<resource> <row> [field...]',
  about: 'remove a row or a field',
  flags: { as: AS },
  more: ['fero remove orders o-1', 'fero remove orders o-1 note'],
  run: (ask) => withOpen(ask, async (o) => {
    const path = ask.names.slice(1)
    const ack = await within(Promise.resolve(o.remove(path)), 'the remove', LOOK)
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
const placed = (e: unknown, resource: string, method: string): unknown => {
  const at = e instanceof FeroError && e.code === 'bad-path' ? e.reason : undefined
  if (at === 'root') return new Asked(`${method} is called on the whole of ${resource}`, `Type fero call ${resource} ${method} [value]`)
  return at === 'row' || at === 'partition' ? new Asked(`${method} is called on a row`, `Type fero call ${resource} <row> ${method} [value]`) : e
}

export const call: Command = {
  name: 'call',
  words: '<resource> [row] <method> [value]',
  about: 'run one of a resource\'s methods, and print its answer',
  flags: { as: AS },
  more: [
    'fero call shop tea sell 2   sell(2) on the row tea',
    'fero call shop count        count() on the whole resource',
  ],
  run: (ask) => {
    const [, first = '', second, word] = ask.names
    const value = word === undefined ? undefined : valueOf(word)
    return withOpen(ask, async (o) => {
      // Its own deadline ends it (spec/METHODS.md pick 4): a method may take longer than a write.
      const on = async (path: string[], method: string, arg?: unknown): Promise<unknown> =>
        (o.at(...path) as { call(name: string, arg: unknown): Promise<unknown> }).call(method, arg).catch((e: unknown) => { throw placed(e, o.name, method) })
      const v = second === undefined ? await on([], first) : await on([first], second, value).catch((e: unknown) => {
        // Two words that are no row and its method: a method of the whole resource, and its value.
        if (word !== undefined || !hasOnly(e, second, first)) throw e
        return on([], first, valueOf(second))
      })
      say(v === undefined && !ask.json ? `done  ${ask.names.join(' ')}` : valueIn(v, ask.json))
      return 0
    })
  },
}

export const watch: Command = {
  name: 'watch',
  words: '<resource> [row]',
  about: 'print each change as it happens, until Ctrl-C',
  flags: { as: AS },
  more: ['fero watch orders', 'fero watch orders o-1'],
  run: (ask) => withOpen(ask, (o) => new Promise((resolve) => {
    const row = ask.names[1]
    const lens = (row === undefined ? undefined : rowOf(o, row)) ?? o.data as Lens
    lens.connect((_, c) => {
      if (c.first) { note(`watching ${o.name}${row === undefined ? '' : ` ${row}`}; Ctrl-C stops it`); return }
      for (const e of c.diff) {
        if (row !== undefined && e.key !== row) continue
        const line = ask.json ? json({ type: e.type, row: e.key, value: e.type === 'remove' ? undefined : e.row, version: e.version }) : change(e)
        if (line !== null) say(line)
      }
    })
    process.once('SIGINT', () => { resolve(0) })
    process.once('SIGTERM', () => { resolve(0) })
  })),
}
