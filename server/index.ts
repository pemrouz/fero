// The package's entry on Node (spec/SHELL.md 2.12, "As built at H9", pick 2; 2.13): what the
// first example imports, and so what `tools/pack.mjs`'s `"."` gives on Node. `fero` is the open
// (open.ts: a server marker opens on this process's server, anything else is the client's open)
// with `fero.spawn` on it (`spawn.1`). The names a live process starts by (`startShell`,
// `startClient`) and `health` are inside now: a user starts a process by `fero.server(settings)`,
// `fero.connect(project)` and `fero.derive(...)`, each a property of `fero`, the first two
// resolving to a handle (V5-60; spec/SHELL.md 2.12, "As built at N1").
//
// Since slice 4's A1 (spec/SURFACE.md 5.7), `fero.server` and `fero.connect` read their keys
// through the config reader (config.ts): a flag, the call, a variable, the project's
// `fero.opt.ts`, the home folder's, refused `config` when a key is in a wrong layer, bad,
// missing, or unlike one this process already runs with (`config-cascade.3`). The keys a
// server or client starts with are kept there from before its start, put back as they were
// if the start rejects, and dropped when its handle stops or closes it.
import { fero as open } from './open.ts'
import { spawn } from './spawn.ts'
import { derive } from './derive/index.ts'
import { server as start, type ServerHandle } from './shell.ts'
import { connect as link, type LinkHandle } from '../client/src/live.ts'
import { type ServerOpts, connectProject, serverSettings, keepClient, keepServer, unlike } from './config.ts'
import { FeroError } from '../client/src/error.ts'

/**
 * `fero.server(opts)`: starts this process's server with `project`, `hosts`, `me` and `dir`,
 * each from the call or another layer, and resolves to its handle.
 */
const server = async (opts?: ServerOpts): Promise<ServerHandle> => {
  const s = serverSettings(opts)
  if (s instanceof FeroError) throw s
  const other = unlike({ project: s.project, hosts: s.hosts, me: s.me, dir: s.dir }, '')
  if (other !== null) throw other
  // Kept before the start, so an entry or an open in this same tick meets them; a start that
  // rejects puts back what was kept before (config-cascade.3).
  const kept = keepServer(s)
  let h: ServerHandle
  try {
    h = await start(s)
  } catch (e) {
    kept.drop()
    throw e
  }
  return {
    stop: () => { h.stop(); kept.drop() },
    health: () => h.health(),
  }
}

/** `fero.connect(project)`: links this process's client to `project`, from the call or another layer. */
const connect = async (project?: string): Promise<LinkHandle> => {
  const p = connectProject(project)
  if (p instanceof FeroError) throw p
  const other = unlike({ project: p }, '')
  if (other !== null) throw other
  const kept = keepClient(p)
  let h: LinkHandle
  try {
    h = await link(p)
  } catch (e) {
    kept.drop()
    throw e
  }
  return { close: () => { h.close(); kept.drop() } }
}

/** `fero(name, opts)`, the open, with `fero.spawn`, `fero.server`, `fero.connect` and `fero.derive` on it. */
export const fero = Object.assign((name: string, opts?: Readonly<Record<string, unknown>>) => open(name, opts), { spawn, server, connect, derive })
export type { Health, GroupHealth } from './shell.ts'
export { FeroError } from '../client/src/error.ts'
export { op, type Op } from '../client/src/op.ts'
export type { ServerOpened } from './open.ts'
export type { Opened } from '../client/src/index.ts'
export type { Spawned, SpawnOpts } from './spawn.ts'
