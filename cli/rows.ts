// `fero get`, `set`, `remove` and `watch` (cli/DESIGN.md 2.5): a client of the run in this folder,
// or of the servers the config names.
import { connect } from '../client/src/live.ts'
import { type Opened, open } from '../client/src/index.ts'
import type { Commit } from '../client/src/fold.ts'
import type { CommandConfig } from '../server/config.ts'
import { type Ask, Asked, type Command, Failed, type Flag } from './ask.ts'
import { type RunState, resourcesOf, runs } from './door.ts'
import { change, json, note, rowsTable, say, shown } from './out.ts'
import { projectOf, settings } from './place.ts'

/** How long an open, a read or a write may take, in ms. */
const WAIT_MS = 5000
/** How long a run just started has to open its resources before a name it lacks is refused, in ms. */
const YOUNG_MS = 3000

export const AS: Flag = { value: '<name>', about: 'the run started with that --as' }

/** Which resource a word names, of which project, and the run that has it. */
export interface Target { readonly project: string, readonly resource: string, readonly run: RunState | null }

/**
 * The word's resource (1.1): one of this folder's run, else `project/resource`, split at the last
 * `/`. A run that has no such resource refuses it, since a client would wait for it for ever.
 */
export const find = async (word: string, c: CommandConfig, as: string | undefined): Promise<Target> => {
  const own = projectOf(c, as)
  const cut = word.lastIndexOf('/')
  const named = cut < 0 ? null : { project: word.slice(0, cut), resource: word.slice(cut + 1) }
  for (;;) {
    const all = await runs()
    const run = all.find((r) => r.project === own)
    if (own !== null && run !== undefined && resourcesOf(run).includes(word)) return { project: own, resource: word, run }
    const other = named === null ? undefined : all.find((r) => r.project === named.project)
    if (named !== null && other !== undefined && resourcesOf(other).includes(named.resource)) return { ...named, run: other }
    const at = other ?? run
    if (at === undefined) {
      if (named !== null) return { ...named, run: null }
      if (own === null) throw new Asked('there is no project here', `Go to a project's folder, or name it too, as in shop/${word}.`)
      return { project: own, resource: word, run: null }
    }
    if (Date.now() - at.since > YOUNG_MS) {
      const has = resourcesOf(at)
      throw new Asked(`${at.project} has no resource ${named !== null && at === other ? named.resource : word}`, has.length === 0 ? 'It has opened none yet.' : `It has ${has.join(', ')}.`)
    }
    await new Promise((resolve) => { setTimeout(resolve, 100) })
  }
}

/** `p`'s answer, or a throw once it has taken too long. */
const within = async <T>(p: Promise<T>, what: string, hint: string): Promise<T> => {
  let late: NodeJS.Timeout | undefined
  const over = new Promise<never>((_, reject) => {
    late = setTimeout(() => { reject(new Failed(`${what} took over ${WAIT_MS / 1000} s, and no server answered`, hint)) }, WAIT_MS)
  })
  try { return await Promise.race([p, over]) } finally { clearTimeout(late) }
}

/** Opens the resource a command names, gives it to `f`, and closes the link. */
const withOpen = async (ask: Ask, f: (o: Opened) => Promise<number>): Promise<number> => {
  const c = settings()
  const t = await find(ask.names[0] as string, c, ask.flags['as'])
  const link = await connect(t.project)
  try {
    const hosts = t.run === null ? c.hosts : t.run.servers.map((s) => s.address)
    const where = hosts !== undefined ? { hosts } : c.rendezvous === undefined ? {} : { rendezvous: c.rendezvous }
    return await f(await within(open(t.resource, where), `opening ${t.resource}`, t.run === null ? 'Start its servers with fero run.' : `See how they are with fero ls ${t.resource}.`))
  } finally {
    link.close()
  }
}

/** What a command asks of a lens: the whole resource's, or a row's. */
interface Lens {
  connect(fn: (value: Readonly<Record<string, unknown>>, c: Commit) => void): unknown
  get(): Promise<unknown>
}

/** A row's lens; undefined for the few names a lens never steps to (`lens.3`), read from the whole. */
const rowOf = (o: Opened, row: string): Lens | undefined => (o.data as Readonly<Record<string, Lens | undefined>>)[row]

/** Every row, read once. */
const allRows = (o: Opened): Promise<Readonly<Record<string, unknown>>> =>
  within(new Promise((resolve) => { (o.data as Lens).connect((rows) => { resolve(rows) }) }), `reading ${o.name}`, `See how its servers are with fero ls ${o.name}.`)

/** What to do about a write with no answer: it may have landed. */
const LOOK = 'It may have landed: read the row before you write it again.'

/** A word as a value (1.1): JSON, or text when it is not JSON. */
export const valueOf = (word: string): unknown => {
  try { return JSON.parse(word) } catch { return word }
}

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
      else for (const l of rowsTable(rows, process.stdout.columns)) say(l)
      return 0
    }
    let v = await (rowOf(o, row)?.get() ?? allRows(o).then((rows) => rows[row]))
    if (v === undefined) { note(`${o.name} has no row ${row}`); return 1 }
    for (const step of path) {
      v = typeof v === 'object' && v !== null && Object.hasOwn(v, step) ? (v as Record<string, unknown>)[step] : undefined
      if (v === undefined) { note(`${o.name} ${row} has no field ${path.join(' ')}`); return 1 }
    }
    say(ask.json ? json(v) : typeof v === 'string' ? v : shown(v))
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
  run: (ask) => withOpen(ask, async (o) => {
    const path = ask.names.slice(1, -1)
    const ack = await within(Promise.resolve(o.set(path, valueOf(ask.names.at(-1) as string))), 'the write', LOOK)
    say(ask.json ? json({ version: ack.version }) : `done  ${o.name} ${path.join(' ')}`)
    return 0
  }),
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
