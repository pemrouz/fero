// The open on Node (server/DESIGN.md 2.10): `fero(name, opts)`. A server marker opens the
// resource as a server, on this process's main thread; anything else is the client's open
// (`open.1`). A browser loads the client's open alone.
//
// In order: under a world, a name the world does not bind is refused `unbound` before any line
// call or frame (`world.1`); the config; the role; the keys this process already runs with; a
// server's options, checked against the founding; the process's server, started when none runs
// (shared.ts); call 8, whose options are `{ rows: false }` for a stream, else the empty object;
// and the open resolves once kind 10 names its number, when the groups are held and applied
// (`open.2`). The handle is `{ name, data, cluster, set, remove, close }`: `set` and `remove` are the
// client's array forms (API 3.4), each a write through the life's client on the line (main.ts),
// on a holder of the handle's own made at its first write. `data` (2.8) is the
// resource's rows as `data` reads them, one backed source a name in a life, shared by its
// handles. close() answers the handle's writes in flight `closed` and ends the handle; the
// last closes the resource (`open.6`), its source disposed first, and the last of a process's
// server ends the server before it resolves.
//
// `methods` (2.9; handler/methods.ts): the resource's table, given once a life: a later open of the name
// that gives `methods` too is refused `config`, and one that gives none joins the first. So is
// `check` (check.ts), the function each write to the resource passes.
//
// `rows` (spec/SURFACE.md 5.18): `false` makes a stream, a resource that keeps no rows, and
// takes no `methods`; `true` is as if left out; anything else is `config`. A later open of the
// name in this life with another `rows`, after a close too, is `config`, naming both. A
// stream's handle throws `no-rows` on `data` (`stream-rows.2`).
//
// This is one of the four places that ask whether a world is on (the server page's wall 4): by
// `binds`, the binding check, and by `worldOn`, since a world's runner has made the server, and
// there the config is the call alone, so a seed never reads the machine's variables or files. An
// app's own test world has no runner (spec/WORLD.md): the open starts its server and its client as
// it does live, on what the world gives (`stageNow`), whatever the process's keys in the call say.
import { rule } from '../client/src/rule.ts'
import { binds, worldOn } from '../client/src/world.ts'
import { type OpenConfig, PIN_HINT, PROCESS_KEYS, openConfig, outside, unlike } from './config.ts'
import { FeroError, refused, removed } from '../client/src/error.ts'
import { type Cluster } from '../client/src/cluster.ts'
import { type Client } from '../client/src/client.ts'
import { drop as dropAs, dropOf } from '../client/src/drop.ts'
import { type Opened, open as openClient, theClient } from '../client/src/index.ts'
import type { OpenOptions } from '../client/src/types.ts'
import type { Holder } from '../client/src/opens.ts'
import { SERVER_KEYS, badName, serverKey } from '../client/src/opening.ts'
import { liveClient } from '../client/src/live.ts'
import { pathOf } from '../client/src/key.ts'
import { isPlainObject } from '../client/src/lens.ts'
import { type Rows, isRows, sayRows } from '../client/src/shape.ts'
import { sameBytes } from '../client/src/codec/num.ts'
import { type Ack, type Handle } from '../client/src/handle.ts'
import { type Asks, type Founding, type Held, type Main, currentMain, openingOf } from './main.ts'
import { checkOf } from './check.ts'
import { methodsOf } from './handler/methods.ts'
import { clientFor, runsNow, sayRuns, stageNow, startServer, startsNow } from './shared.ts'
import { settingsNow } from './shell.ts'
import { clusterOf } from './cluster.ts'
import type { Data } from './backing.ts'
import type { ServerClusterValue } from './types.ts'

/** The keys a server's open takes: the resource's, and what the process's server starts with. */
const TAKEN = ['server', 'listen', 'copies', 'standbys', 'methods', 'check', 'rows', ...PROCESS_KEYS]

/** A server's handle. */
export interface ServerOpened {
  readonly name: string
  /** The resource's rows, as `data` reads them: read-only, keyed by text. */
  readonly data: Data
  /** The servers, and this process's own writes (cluster.ts). */
  readonly cluster: Cluster<ServerClusterValue>
  /** The array form of a write: `f.set([k, 'stock'], 4)`, an own ask. */
  set(path: readonly unknown[], value: unknown, opts?: unknown): Handle<Ack>
  /** The array form of a remove: `f.remove([k])`, an own ask. */
  remove(path: readonly unknown[], opts?: unknown): Handle<Ack>
  /** Ends this handle, its writes in flight answered `closed`. Gives true the first time, once what its process shared has ended if it was the last. */
  close(): Promise<boolean>
}

/** Whether the options make the open a server's (`open.1`). */
const isServer = (o: Readonly<Record<string, unknown>>): boolean =>
  o['server'] === true || (o['server'] !== false && serverKey(o) !== undefined)

/**
 * A server's options, checked: the voters it asks for, or a FeroError `config` (pick 22). A
 * live shell's founding holds its hosts, each a voter; a world's holds none; null is a server
 * of its folder's own, which is one.
 */
const votersOf = (name: string, o: Readonly<Record<string, unknown>>, founding: Founding | null): number | FeroError => {
  const voters = founding?.voters ?? 1
  const live = founding === null || founding.hosts !== undefined
  const founded = `each group has ${live ? 'each host' : 'each of its world\'s servers'} as a voter, and a standby is not built yet`
  if (o['server'] !== undefined && o['server'] !== true) return refused('config', name, { detail: 'server that is not true', hint: 'Give server: true to serve, or open as a client.' })
  const k = outside(o, TAKEN)
  if (k !== undefined) return refused('config', name, { detail: `the option ${k}`, hint: SERVER_KEYS.includes(k) ? `Leave ${k} out: it is not built yet.` : `Leave ${k} out: a server's open takes ${TAKEN.join(', ')}.` })
  if (o['listen'] !== undefined && typeof o['listen'] !== 'boolean') return refused('config', name, { detail: 'listen that is not true or false' })
  if (!isRows(o['rows'])) return refused('config', name, { detail: "rows that is not true, false or 'grouped'" })
  if (o['rows'] === false && o['methods'] !== undefined) return refused('config', name, { detail: 'methods with rows: false' })
  const copies = o['copies']
  // A group has three copies at most, and a computer with none can not read or write yet (spec/DISK.md 2.13).
  if (live && voters > 3) return refused('config', name, { detail: `${voters} hosts`, hint: 'Give 1 or 3, each a computer of its own: one past the three copies could not read or write the rows yet.' })
  if (copies !== undefined && copies !== 1 && copies !== 3) return refused('config', name, { detail: `copies ${String(copies)}`, hint: 'Give copies as 1 or 3.' })
  if (o['standbys'] !== undefined && o['standbys'] !== 0) return refused('config', name, { detail: `standbys ${String(o['standbys'])}`, hint: `Leave standbys out: ${founded}.` })
  // listen: false is a solo node with no socket, the only voter of its groups (`open.8`).
  // Off, it asks for three.
  const solo = o['listen'] === false ? rule('open.8', () => 1, 3) : null
  if (solo !== null && copies !== undefined && copies !== solo) return refused('config', name, { detail: `copies ${String(copies)} with listen: false`, hint: 'Leave copies out: listen: false is one voter.' })
  const asked = solo ?? (copies as number | undefined) ?? voters
  // The one server of an app's test world stands for every copy a resource asks for.
  if (asked !== voters && stageNow() === null) {
    const key = solo !== null ? 'listen' : 'copies'
    const has = live ? `this cluster has ${voters} host${voters === 1 ? '' : 's'}` : `this world has ${voters}`
    return refused('config', name, { detail: `${key} asks for ${asked} voter${asked === 1 ? '' : 's'}, and ${has}`, hint: founding === null || founding.voters === 1 ? 'Leave copies out: one computer keeps one copy, which all its servers share.' : `Open it as ${live ? 'its hosts found it' : 'the world is founded'}: ${founded}.` })
  }
  return asked
}

/** Opens `name`: as a server with a server marker, else as a client (`open.1`). */
export const fero = (name: string, opts?: Readonly<Record<string, unknown>>): Promise<ServerOpened | Opened> => {
  if (opts !== undefined && (opts === null || typeof opts !== 'object' || Array.isArray(opts))) {
    return Promise.reject(refused('config', String(name), { detail: 'options that are not an object' }))
  }
  // In an app's test world, a server's open binds its name.
  const stage = stageNow()
  if (stage !== null && isServer(opts ?? {})) stage.names.add(name)
  // Under a world, a name it does not bind never makes a call or a frame (`world.1`).
  // Off, every name goes on, as live.
  if (typeof name === 'string' && !rule('world.1', () => binds(name), true)) {
    return Promise.reject(refused('unbound', name, { detail: 'a name this world does not bind', hint: 'Open its server in this world first.' }))
  }
  const call = opts ?? {}
  const again = (): Promise<ServerOpened | Opened> => fero(name, opts)
  const first = stage?.first(name, call, isServer(call), again) ?? null
  if (first !== null) return first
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
    const key = rule('config-cascade.2', () => serverKey(call), undefined)
    if (key !== undefined) return Promise.reject(refused('config', String(name), { detail: `${key} in the call makes a server, while server false from ${c.from} keeps it a client`, hint: PIN_HINT }))
  }
  // A server that is starting settles what this process runs with, for either role. One that
  // did not start leaves this open to its own settings.
  const under = startsNow()
  if (under !== null) return under.then(again, again)
  // Off, every open is a client's, whatever its options say.
  return rule('open.1', () => isServer(o), false) ? serve(name, o, c) : openHere(name, o, c)
}

/** What a key of the process's in the call may not be, unlike what this process runs with (`config-cascade.3`); null for none. */
const clash = (name: string, c: OpenConfig, keys: readonly string[], more: Readonly<Record<string, unknown>> = {}): FeroError | null => {
  // A world's server was made by its runner.
  if (worldOn()) return null
  const given = c.given(keys)
  return given instanceof FeroError ? given : unlike({ ...given, ...more }, runsNow(), String(name))
}

/** What a client's call in this process gives `of` with its keys, the process's own taken out and its servers' places from every layer; and the client it runs on. */
const asClient = <T>(name: string, o: Readonly<Record<string, unknown>>, c: OpenConfig, of: (rest: Readonly<Record<string, unknown>>, client: () => Client) => Promise<T>): Promise<T> => {
  const stage = stageNow()
  const seeds = stage === null ? c.seeds(settingsNow()?.rendezvous) : { hosts: stage.settings.hosts }
  if (seeds instanceof FeroError) return Promise.reject(seeds)
  const other = clash(name, c, ['project', 'memory'])
  if (other !== null) return Promise.reject(other)
  // The project and the memory are the process's. Hosts from another layer win, and the call's rendezvous is
  // passed over then (SURFACE 5.7). A client beside a server looks where that server is found.
  const { project: _, memory: _most, ...rest } = o
  const asks = seeds === undefined ? rest : { ...rest, hosts: undefined, rendezvous: undefined, ...seeds }
  const done = of(asks, () => clientFor(c))
  if (asks['hosts'] === undefined && !worldOn()) sayRuns(done)
  return done
}

/** A client's open, on this process's client (client/src/index.ts). */
const openHere = (name: string, o: Readonly<Record<string, unknown>>, c: OpenConfig): Promise<Opened> => asClient(name, o, c, (rest, client) => {
  // The reading keys of another layer take the place of the call's (spec/READS.md pick 15).
  const keys = c.keys()
  if (keys instanceof FeroError) return Promise.reject(keys)
  return openClient(name, { ...rest, ...keys } as OpenOptions, worldOn() && stageNow() === null ? theClient() : client)
})

/**
 * `fero.drop(name)` on Node (spec/DROP.md 3): this process's own server removes the table, where it
 * runs one and the call names no other's `hosts`; else a server that has it open does, asked as a
 * client asks.
 */
export const drop = async (name: string, opts: unknown = {}): Promise<void> => {
  // A server that is starting is this process's own once it has.
  const under = startsNow()
  if (under !== null) {
    await under.catch(() => {})
    return drop(name, opts)
  }
  const call: Readonly<Record<string, unknown>> = isPlainObject(opts) ? opts : {}
  const { project: _, ...rest } = call
  const asks = dropOf(name, isPlainObject(opts) ? rest : opts)
  if (asks instanceof FeroError) throw asks
  const c = openConfig(name, call, worldOn())
  if (c instanceof FeroError) throw c
  const m = currentMain()
  if (m === null || asks.hosts.length + asks.rendezvous.length > 0) return asClient(name, call, c, (at, client) => dropAs(name, at, client))
  const other = clash(name, c, ['project'])
  if (other !== null) throw other
  return m.drop(name, asks.timeout)
}

/** A server's open, on this process's main thread, started when there is none. */
const serve = (name: string, o: Readonly<Record<string, unknown>>, c: OpenConfig): Promise<ServerOpened> => {
  const listen = o['listen'] === undefined ? {} : { listen: o['listen'] }
  const other = clash(name, c, PROCESS_KEYS, listen)
  if (other !== null) return Promise.reject(other)
  const bad = badName(name)
  if (bad !== null) return Promise.reject(bad)
  const m = currentMain()
  if (m !== null) return openOn(m, name, o)
  const stage = stageNow()
  if (worldOn() && stage === null) return Promise.reject(new Error('fero: no server\'s main thread runs in this process'))
  const s = stage?.settings ?? c.settings(liveClient()?.project)
  if (s instanceof FeroError) return Promise.reject(s)
  if (o['listen'] === false && stage === null) return Promise.reject(refused('config', name, { detail: 'listen: false, which only a test world has yet', hint: 'Leave listen out: a live server always has its socket.' }))
  // Checked before the start, so that a refused open starts nothing.
  const asks = optionsOf(name, o, 'home' in s ? null : { voters: s.hosts.length, hosts: s.hosts })
  if (asks instanceof FeroError) return Promise.reject(asks)
  let started: Main | Promise<Main>
  try { started = startServer(s, name) } catch (e) { return Promise.reject(e) }
  return started instanceof Promise ? started.then((x) => openOn(x, name, o)) : openOn(started, name, o)
}

/** What a server's open asks for, checked; or a FeroError `config`. `founding` is null for a server of its folder's own, one voter. */
const optionsOf = (name: string, o: Readonly<Record<string, unknown>>, founding: Founding | null): Asks | FeroError => {
  const voters = votersOf(name, o, founding)
  if (voters instanceof FeroError) return voters
  const methods = methodsOf(name, o['methods'])
  if (methods instanceof FeroError) return methods
  const check = checkOf(name, o['check'])
  return check instanceof FeroError ? check : { rows: (o['rows'] ?? true) as Rows, methods, check }
}

/** Opens `name` on the main thread `m`. */
const openOn = (m: Main, name: string, o: Readonly<Record<string, unknown>>): Promise<ServerOpened> => {
  // One that this process is removing is opened once it has gone: it is a new table then.
  const going = m.dropping(name)
  if (going !== null) {
    const then = (): Promise<ServerOpened> => fero(name, o) as Promise<ServerOpened>
    return going.then(then, then)
  }
  m.reacts()
  const broken = m.broken(name)
  if (broken !== null) return Promise.reject(broken)
  const asks = optionsOf(name, o, m.founding)
  if (asks instanceof FeroError) return Promise.reject(asks)
  const { methods, check, rows } = asks
  const options = openingOf(asks)
  const first = m.first(name)
  if (first !== undefined && first.rows !== rows) {
    return Promise.reject(refused('config', name, { detail: `${sayRows(rows)}, where its first open in this life gave ${sayRows(first.rows)}` }))
  }
  // Node refuses plain writes, and holds them for a check, by what the first open gave it (METHODS pick 15).
  if (first !== undefined && (m.isOpen(name) ? methods !== null || check !== null : !sameBytes(options, first.options))) {
    return Promise.reject(refused('config', name, { detail: 'methods or a check other than its first open in this life gave', hint: 'Give a resource its methods and its check at its first open, neither at one beside it, and the same ones to open it again after its close.' }))
  }
  let opened: Promise<void>
  try {
    opened = m.open(name, asks)
  } catch (e) {
    // A fault of the line's. A server this open alone started has nothing to run for.
    void m.rest()
    throw e
  }
  // Held from here: another handle's `close()` before this open resolves is not the last.
  const held = m.hold(name)
  // Off, the open resolves at call 8, before its groups are held and applied.
  const ready = rule('open.2', () => opened, Promise.resolve())
  return ready.then(() => handleOf(m, held))
}

/** The hint of a stream's `data`. */
const NO_DATA = 'Publish with set(): a stream keeps no rows to read. A client reads its records with changes().'

/** Each server handle this process gave out, and whether it is still live: for `derive()`, which takes only those. */
const handles = new WeakMap<object, { readonly name: string, readonly main: Main, live: () => boolean }>()

/** The name of a server handle this process gave out on main thread `m` and has not closed, else null. */
export const serverName = (h: unknown, m: Main): string | null => {
  if (h === null || typeof h !== 'object') return null
  const x = handles.get(h)
  return x !== undefined && x.main === m && x.live() ? x.name : null
}

/** A server's handle on main thread `m` of the resource its open holds. */
const handleOf = (m: Main, held: Held): ServerOpened => {
  const { name } = held
  let gone = false
  /** Whether it, its table or its server has ended. */
  const dead = (): boolean => gone || held.dropped || m.ended
  /** The handle's holder in the life's client, made at its first write. */
  let holder: Holder | null = null
  /** Its `cluster`, made at its first read. */
  let cluster: Cluster<ServerClusterValue> | null = null
  /** What the handle answers once it is dead. */
  const over = (what: string): FeroError => held.dropped && !gone ? removed(name) : refused('closed', name, { detail: `${what} on a ${gone ? 'closed handle' : 'handle of a stopped server'}` })
  const issue = (steps: readonly unknown[] | FeroError, type: 'update' | 'remove', value: unknown, opts: unknown): Handle<Ack> | Error => {
    if (steps instanceof FeroError) return steps
    if (dead()) return over('a write')
    const c = m.client()
    if (c === null) return new Error('fero: this server life has no client for its own writes: its shell gave none')
    // The line client routes every address to the line: the seed names no server.
    holder ??= c.hold(m.onLine(c, name))
    return c.write(holder, steps, type, value, opts) as Handle<Ack> | FeroError
  }
  const write = (path: unknown, verb: 'set' | 'remove', value: unknown, opts: unknown): Handle<Ack> => {
    const steps = pathOf(name, path)
    return m.unread.given(issue(steps, verb === 'set' ? 'update' : 'remove', value, opts), name, verb, steps instanceof FeroError ? [] : steps)
  }
  const h: ServerOpened = {
    name,
    get data(): Data {
      if (dead()) throw over('data')
      // A stream keeps no rows to read (`stream-rows.2`). Off, its `data` is made as any
      // resource's, and reads none.
      if (rule('stream-rows.2', () => m.first(name)?.rows === false, false)) throw refused('no-rows', name, { detail: 'data on a resource opened with rows: false', hint: NO_DATA })
      return m.data(name)
    },
    get cluster() { return cluster ??= clusterOf(m, { name, closed: dead, listening: () => {}, print: m.print }) },
    set: (path, value, opts) => write(path, 'set', value, opts),
    remove: (path, opts) => write(path, 'remove', undefined, opts),
    close: (): Promise<boolean> => {
      if (gone) return Promise.resolve(false)
      gone = true
      const last = m.release(held)
      const c = m.client()
      // Off, the writes in flight are left waiting and the resource stays open.
      const end = rule('open.6', () => {
        if (holder !== null && c !== null) c.answerClosed(holder, last)
        return last ? m.close(name) : null
      }, null)
      if (holder !== null && c !== null) c.release(holder, last)
      return end === null ? Promise.resolve(true) : end.then(() => true)
    },
  }
  handles.set(h, { name, main: m, live: () => !gone && !held.dropped })
  return h
}
