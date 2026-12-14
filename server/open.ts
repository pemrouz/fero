// The open on Node (server/DESIGN.md 2.10, as built at S5): `fero(name, opts)`. A server
// marker opens the resource as a server, on this process's main thread; anything else is the
// client's open (`open.1`). A browser loads the client's open alone.
//
// In order: under a world, a name the world does not bind is refused `unbound` before any line
// call or frame (`world.1`); the role; a server's options, checked against the founding the
// shell gave (the server page's pick 22); call 8; and the open resolves once kind 10 names its
// number, when the groups are held and applied (`open.2`). The handle is `{ name, destroy }`
// in S5: `data` comes at S6 and writes at S5a. destroy() ends one handle; the last closes the
// resource (`open.6`).
//
// This is one of the three places that ask whether a world is on (the server page's wall 4),
// and one of the two that name `binds`, the binding check.
import { rule } from '../client/src/rule.ts'
import { binds, worldOn } from '../client/src/world.ts'
import { FeroError, refused } from '../client/src/error.ts'
import type { Opened, OpenOptions } from '../client/src/index.ts'
import { currentMain } from './main.ts'

/** The keys that make an open a server's: the client's open counts these as a server's too. */
const SERVER_KEYS = ['listen', 'dir', 'data', 'copies', 'standbys', 'methods', 'validation', 'schema', 'rules', 'load', 'rows', 'shape']

/** The keys a server's open takes in slice 1a. */
const TAKEN = new Set(['server', 'listen', 'dir', 'copies', 'standbys', 'methods'])

/** A server's handle, in S5. */
export interface ServerOpened {
  readonly name: string
  /** Ends this handle. Gives true the first time. */
  destroy(): Promise<boolean>
}

/** Whether the options make the open a server's (`open.1`). */
const isServer = (o: Readonly<Record<string, unknown>>): boolean =>
  o['server'] === true || (o['server'] !== false && SERVER_KEYS.some((k) => Object.hasOwn(o, k)))

/** A server's options, checked: the voters it asks for, or a FeroError `config` (pick 22). */
const votersOf = (name: string, o: Readonly<Record<string, unknown>>, voters: number): number | FeroError => {
  const slice = 'slice 1a founds each group with its world\'s voters and no standby'
  if (o['server'] !== undefined && o['server'] !== true) return refused('config', name, { detail: 'server that is not true', hint: 'Give server: true to serve, or open as a client.' })
  for (const k of Object.keys(o)) {
    if (k === 'data') return refused('config', name, { detail: 'a data seed', hint: 'Leave data out: slice 1a takes no data seed.' })
    if (!TAKEN.has(k)) return refused('config', name, { detail: `the option ${k}`, hint: `Leave ${k} out: a server's open in slice 1a takes server, listen, dir, copies, standbys and methods.` })
  }
  if (o['listen'] !== undefined && typeof o['listen'] !== 'boolean') return refused('config', name, { detail: 'listen that is not true or false' })
  const copies = o['copies']
  if (copies !== undefined && copies !== 1 && copies !== 3 && copies !== 5) return refused('config', name, { detail: `copies ${String(copies)}`, hint: 'Give copies as 1, 3 or 5.' })
  if (o['standbys'] !== undefined && o['standbys'] !== 0) return refused('config', name, { detail: `standbys ${String(o['standbys'])}`, hint: `Leave standbys out: ${slice}.` })
  // listen: false is a solo node with no socket, the only voter of its groups (`open.8`).
  // Off, it asks for three.
  const solo = o['listen'] === false ? rule('open.8', () => 1, 3) : null
  if (solo !== null && copies !== undefined && copies !== solo) return refused('config', name, { detail: `copies ${String(copies)} with listen: false`, hint: 'Leave copies out: listen: false is one voter.' })
  const asked = solo ?? (copies as number | undefined) ?? voters
  if (asked !== voters) {
    const key = solo !== null ? 'listen' : 'copies'
    return refused('config', name, { detail: `${key} asks for ${asked} voter${asked === 1 ? '' : 's'}, and this world has ${voters}`, hint: `Open it as the world is founded: ${slice}.` })
  }
  return asked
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
  const o = opts ?? {}
  // Off, every open is a client's, whatever its options say.
  if (!rule('open.1', () => isServer(o), false)) {
    return import('../client/src/index.ts').then((client) => client.open(name, o as OpenOptions))
  }
  return serve(name, o)
}

/** A server's open, on this process's main thread. */
const serve = (name: string, o: Readonly<Record<string, unknown>>): Promise<ServerOpened> => {
  if (typeof name !== 'string' || name === '' || name.startsWith('#')) {
    return Promise.reject(refused('bad-name', String(name), { detail: 'a name that is empty or starts with #', hint: 'Name the resource: a name that starts with # is fero\'s own.' }))
  }
  if (!worldOn()) return Promise.reject(new Error('fero: a server\'s open needs the line, which a test world gives in slice 1a; outside one it comes in slice 1b'))
  const m = currentMain()
  if (m === null) return Promise.reject(new Error('fero: no server\'s main thread runs in this process'))
  m.reacts()
  const voters = votersOf(name, o, m.founding.voters)
  if (voters instanceof FeroError) return Promise.reject(voters)
  const opened = m.open(name)
  // Off, the open resolves at call 8, before its groups are held and applied.
  const ready = rule('open.2', () => opened, Promise.resolve())
  return ready.then(() => {
    m.hold(name)
    let ended = false
    return {
      name,
      destroy: (): Promise<boolean> => {
        if (ended) return Promise.resolve(false)
        ended = true
        const last = m.release(name)
        // Off, the writes in flight are left waiting and the resource stays open.
        rule('open.6', () => {
          // The writes in flight answer `destroyed`: a server's own asks, from S5a.
          if (last) m.close(name)
        })
        return Promise.resolve(true)
      },
    }
  })
}
