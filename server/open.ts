// The open on Node (server/DESIGN.md 2.10): `fero(name, opts)`. A server marker opens the
// resource as a server, on this process's main thread; anything else is the client's open
// (`open.1`). A browser loads the client's open alone.
//
// In order: under a world, a name the world does not bind is refused `unbound` before any line
// call or frame (`world.1`); the role; a server's options, checked against the founding the
// shell gave (a live shell's founding holds its hosts, spec/SHELL.md 2.8); call 8, whose
// options are `{ rows: false }` for a stream, else the empty object; and the open resolves once
// kind 10 names its number, when the groups are held and applied (`open.2`). The handle is `{ name, set, remove, destroy
// }`: `set` and `remove` are the client's array forms (API 3.4), each a write through the
// life's client on the line (main.ts), on a holder of the handle's own made at its first
// write. The handle has `data` too (2.8): the resource's rows as `data` reads them, one backed
// source a name in a life, shared by its handles. destroy() answers the handle's writes in
// flight `destroyed` and ends the handle; the last closes the resource (`open.6`), its source
// disposed first.
//
// `methods` (2.9): an object whose own values are functions, each the handler of the method
// its key names, anything else refused `config`. A resource's table is given once a life: a
// later open of the name that gives `methods` too is refused `config`, and one that gives none
// joins the first.
//
// `rows` (spec/SURFACE.md 5.18): `false` makes a stream, a resource that keeps no rows, and
// takes no `methods`; `true` is as if left out; anything else is `config`. A later open of the
// name in this life with another `rows`, after a close too, is `config`, naming both. A
// stream's handle throws `no-rows` on `data` (`stream-rows.2`).
//
// This is one of the three places that ask whether a world is on (the server page's wall 4),
// by `binds`, the binding check, which only it and world.ts name. A server's open no longer
// asks more: outside a world it needs a running main thread, as under one. It also asks
// `worldOn` for the config reader (config.ts; spec/SURFACE.md 5.7): outside a world an open's
// `server`, and a client's `hosts`, may come from a flag, a variable or a `fero.opt.ts` file
// too, each refused `config` in a wrong layer or with a bad value; a `server: false` from any
// of them keeps the resource a client, a server's key in the call beside it refused `config`
// (V4-10's pin); and a process key in the call unlike one this process runs with is refused
// `config` (`config-cascade.3`); under a world the call is read alone, so a seed never reads
// the machine's variables or files.
import { rule } from '../client/src/rule.ts'
import { binds, worldOn } from '../client/src/world.ts'
import { PIN_HINT, openConfig, unlike } from './config.ts'
import { FeroError, refused } from '../client/src/error.ts'
import type { Opened, OpenOptions } from '../client/src/index.ts'
import type { Holder } from '../client/src/opens.ts'
import { SERVER_KEYS, badName } from '../client/src/opening.ts'
import { pathOf } from '../client/src/key.ts'
import { type Ack, type Handle, asHandle, ended } from '../client/src/handle.ts'
import { type Founding, type Main, currentMain } from './main.ts'
import type { Handler } from './run.ts'
import type { Data } from './backing.ts'

/** The keys a server's open takes. */
const TAKEN = new Set(['server', 'listen', 'dir', 'copies', 'standbys', 'methods', 'rows'])

/** A server's handle. */
export interface ServerOpened {
  readonly name: string
  /** The resource's rows, as `data` reads them: read-only, keyed by text. */
  readonly data: Data
  /** The array form of a write: `f.set([k, 'stock'], 4)`, an own ask. */
  set(path: readonly unknown[], value: unknown, opts?: unknown): Handle<Ack>
  /** The array form of a remove: `f.remove([k])`, an own ask. */
  remove(path: readonly unknown[], opts?: unknown): Handle<Ack>
  /** Ends this handle, its writes in flight answered `destroyed`. Gives true the first time. */
  destroy(): Promise<boolean>
}

/** Whether the options make the open a server's (`open.1`). */
const isServer = (o: Readonly<Record<string, unknown>>): boolean =>
  o['server'] === true || (o['server'] !== false && SERVER_KEYS.some((k) => Object.hasOwn(o, k)))

/**
 * A server's options, checked: the voters it asks for, or a FeroError `config` (pick 22). A
 * live shell's founding holds its hosts, each a voter; a world's holds none.
 */
const votersOf = (name: string, o: Readonly<Record<string, unknown>>, founding: Founding): number | FeroError => {
  const voters = founding.voters
  const live = founding.hosts !== undefined
  const founded = `each group has ${live ? 'each host' : 'each of its world\'s servers'} as a voter, and a standby is not built yet`
  if (o['server'] !== undefined && o['server'] !== true) return refused('config', name, { detail: 'server that is not true', hint: 'Give server: true to serve, or open as a client.' })
  for (const k of Object.keys(o)) {
    if (k === 'data') return refused('config', name, { detail: 'a data seed', hint: 'Leave data out: a data seed is not built yet.' })
    if (!TAKEN.has(k)) return refused('config', name, { detail: `the option ${k}`, hint: SERVER_KEYS.includes(k) ? `Leave ${k} out: it is not built yet.` : `Leave ${k} out: a server's open takes ${[...TAKEN].join(', ')}.` })
  }
  if (o['listen'] !== undefined && typeof o['listen'] !== 'boolean') return refused('config', name, { detail: 'listen that is not true or false' })
  if (o['rows'] !== undefined && typeof o['rows'] !== 'boolean') return refused('config', name, { detail: 'rows that is not true or false' })
  if (o['rows'] === false && o['methods'] !== undefined) return refused('config', name, { detail: 'methods with rows: false' })
  const copies = o['copies']
  if (copies !== undefined && copies !== 1 && copies !== 3 && copies !== 5) return refused('config', name, { detail: `copies ${String(copies)}`, hint: 'Give copies as 1, 3 or 5.' })
  if (o['standbys'] !== undefined && o['standbys'] !== 0) return refused('config', name, { detail: `standbys ${String(o['standbys'])}`, hint: `Leave standbys out: ${founded}.` })
  // listen: false is a solo node with no socket, the only voter of its groups (`open.8`).
  // Off, it asks for three.
  const solo = o['listen'] === false ? rule('open.8', () => 1, 3) : null
  if (solo !== null && copies !== undefined && copies !== solo) return refused('config', name, { detail: `copies ${String(copies)} with listen: false`, hint: 'Leave copies out: listen: false is one voter.' })
  const asked = solo ?? (copies as number | undefined) ?? voters
  if (asked !== voters) {
    const key = solo !== null ? 'listen' : 'copies'
    const has = live ? `this cluster has ${voters} host${voters === 1 ? '' : 's'}` : `this world has ${voters}`
    return refused('config', name, { detail: `${key} asks for ${asked} voter${asked === 1 ? '' : 's'}, and ${has}`, hint: `Open it as ${live ? 'its hosts found it' : 'the world is founded'}: ${founded}.` })
  }
  return asked
}

/** A server's method table, checked: a copy of its handlers, none when not given, or a FeroError `config`. */
const methodsOf = (name: string, o: Readonly<Record<string, unknown>>): Readonly<Record<string, Handler>> | null | FeroError => {
  const given = o['methods']
  if (given === undefined) return null
  if (given === null || typeof given !== 'object' || Array.isArray(given)) {
    return refused('config', name, { detail: 'methods that is not an object', hint: 'Give methods as an object of functions: { name(arg, ctx) { ... } }.' })
  }
  const table: Record<string, Handler> = Object.create(null)
  for (const k of Object.keys(given)) {
    const f = (given as Record<string, unknown>)[k]
    if (typeof f !== 'function') return refused('config', name, { detail: `the method ${k}, which is not a function`, hint: 'Give each method as a function.' })
    table[k] = f as Handler
  }
  return Object.freeze(table)
}

/** Opens `name`: as a server with a server marker, else as a client (`open.1`). */
export const fero = (name: string, opts?: Readonly<Record<string, unknown>>): Promise<ServerOpened | Opened> => {
  if (opts !== undefined && (opts === null || typeof opts !== 'object' || Array.isArray(opts))) {
    return Promise.reject(refused('config', String(name), { detail: 'options that are not an object' }))
  }
  // Under a world, a name it does not bind never makes a call or a frame (`world.1`).
  // Off, every name goes on, as live.
  if (typeof name === 'string' && !rule('world.1', () => binds(name), true)) {
    return Promise.reject(refused('unbound', name, { detail: 'a name this world does not bind', hint: 'Open a name the world binds.' }))
  }
  const call = opts ?? {}
  // The cascade's `server`, and below a client's `hosts` (config.ts). Whatever the reader
  // throws, the open rejects with it: it never throws.
  let c: ReturnType<typeof openConfig>
  try {
    c = openConfig(name, call, worldOn())
  } catch (e) {
    return Promise.reject(e)
  }
  if (c instanceof FeroError) return Promise.reject(c)
  const o = c.server === undefined ? call : { ...call, server: c.server }
  // The client pin (V4-10): `server: false` from a flag, a variable or a file, and a server's
  // key in the call, is refused naming both. Off, the open goes on as a client's, as `open.1` reads it.
  if (c.server === false && c.from !== undefined) {
    const key = rule('config-cascade.2', () => SERVER_KEYS.find((k) => Object.hasOwn(call, k)), undefined)
    if (key !== undefined) return Promise.reject(refused('config', String(name), { detail: `${key} in the call makes a server, while server false from ${c.from} keeps it a client`, hint: PIN_HINT }))
  }
  // Off, every open is a client's, whatever its options say.
  if (!rule('open.1', () => isServer(o), false)) {
    const seeds = c.seeds()
    if (seeds instanceof FeroError) return Promise.reject(seeds)
    const other = unlike({ project: c.project, me: o['me'], dir: o['dir'] }, String(name))
    if (other !== null) return Promise.reject(other)
    // Hosts from another layer win, and the call's rendezvous is passed over (SURFACE 5.7).
    const given = seeds === undefined ? o : { ...o, hosts: undefined, rendezvous: undefined, ...seeds }
    return import('../client/src/index.ts').then((client) => client.open(name, given as OpenOptions))
  }
  const other = unlike({ project: c.project, hosts: o['hosts'], me: o['me'], dir: o['dir'], listen: o['listen'] }, String(name))
  if (other !== null) return Promise.reject(other)
  return serve(name, o)
}

/** A server's open, on this process's main thread. */
const serve = (name: string, o: Readonly<Record<string, unknown>>): Promise<ServerOpened> => {
  const bad = badName(name)
  if (bad !== null) return Promise.reject(bad)
  const m = currentMain()
  if (m === null) return Promise.reject(new Error('fero: no server\'s main thread runs in this process'))
  m.reacts()
  const voters = votersOf(name, o, m.founding)
  if (voters instanceof FeroError) return Promise.reject(voters)
  const table = methodsOf(name, o)
  if (table instanceof FeroError) return Promise.reject(table)
  if (table !== null && m.holdsMethods(name)) {
    return Promise.reject(refused('config', name, { detail: 'methods given twice in one life', hint: 'Give a resource its methods at its first open; open it again with none.' }))
  }
  const rows = o['rows'] !== false
  const first = m.keepsRows(name)
  if (first !== undefined && first !== rows) {
    return Promise.reject(refused('config', name, { detail: `rows: ${String(rows)}, where its first open in this life gave rows: ${String(first)}` }))
  }
  const opened = m.open(name, rows)
  // Held from here: another handle's `destroy()` before this open resolves is not the last.
  m.hold(name)
  if (table !== null) m.giveMethods(name, table)
  // Off, the open resolves at call 8, before its groups are held and applied.
  const ready = rule('open.2', () => opened, Promise.resolve())
  return ready.then(() => handleOf(m, name))
}

/** The hint of a stream's `data`. */
const NO_DATA = 'Publish with set(): a stream keeps no rows to read, and its log readers are not built yet.'

/** Each server handle this process gave out, and whether it is still live: for `derive()`, which takes only those. */
const handles = new WeakMap<object, { readonly name: string, readonly main: Main, live: () => boolean }>()

/** The name of a server handle this process gave out on main thread `m` and has not destroyed, else null. */
export const serverName = (h: unknown, m: Main): string | null => {
  if (h === null || typeof h !== 'object') return null
  const x = handles.get(h)
  return x !== undefined && x.main === m && x.live() ? x.name : null
}

/** A server's handle of `name` on main thread `m`, which its open holds. */
const handleOf = (m: Main, name: string): ServerOpened => {
  let gone = false
  /** The handle's holder in the life's client, made at its first write. */
  let holder: Holder | null = null
  const write = (path: unknown, type: 'update' | 'remove', value: unknown, opts: unknown): Handle<Ack> => {
    const steps = pathOf(name, path)
    if (steps instanceof FeroError) return ended(name, false, steps)
    if (gone || m.ended) return ended(name, false, refused('destroyed', name, { detail: gone ? 'a write on a destroyed handle' : 'a write after stop()' }))
    const c = m.client()
    if (c === null) return ended(name, false, new Error('fero: this server life has no client for its own writes: its shell gave none'))
    // The line client routes every address to the line: the seed names no server.
    holder ??= c.hold(c.resource(name, ['line']))
    return asHandle(name, c.write(holder, steps, type, value, opts) as Handle<Ack> | FeroError)
  }
  const h: ServerOpened = {
    name,
    get data(): Data {
      if (gone || m.ended) throw refused('destroyed', name, { detail: gone ? 'data on a destroyed handle' : 'data on a handle of a stopped server' })
      // A stream keeps no rows to read (`stream-rows.2`). Off, its `data` is made as any
      // resource's, and reads none.
      if (rule('stream-rows.2', () => m.keepsRows(name) === false, false)) throw refused('no-rows', name, { detail: 'data on a resource opened with rows: false', hint: NO_DATA })
      return m.data(name)
    },
    set: (path, value, opts) => write(path, 'update', value, opts),
    remove: (path, opts) => write(path, 'remove', undefined, opts),
    destroy: (): Promise<boolean> => {
      if (gone) return Promise.resolve(false)
      gone = true
      const last = m.release(name)
      const c = m.client()
      // Off, the writes in flight are left waiting and the resource stays open.
      rule('open.6', () => {
        if (holder !== null && c !== null) c.answerDestroyed(holder, last)
        if (last) m.close(name)
      })
      if (holder !== null && c !== null) c.release(holder, last)
      return Promise.resolve(true)
    },
  }
  handles.set(h, { name, main: m, live: () => !gone })
  return h
}
