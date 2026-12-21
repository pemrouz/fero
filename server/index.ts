// The package's entry on Node (spec/SHELL.md 2.12, "As built at H9", pick 2; 2.13): what the
// first example imports, and so what `tools/pack.mjs`'s `"."` gives on Node. `fero` is the open
// (open.ts: a server marker opens on this process's server, anything else is the client's open)
// with `fero.spawn` on it (`spawn.1`). The names a live process starts by (`startShell`,
// `startClient`) and `health` are inside now: a user starts a process by `fero.server(settings)`,
// `fero.connect(project)` and `fero.derive(...)`, each a property of `fero`, the first two
// resolving to a handle (V5-60; spec/SHELL.md 2.12, "As built at N1").
import { fero as open } from './open.ts'
import { spawn } from './spawn.ts'
import { derive } from './derive/index.ts'
import { server } from './shell.ts'
import { connect } from '../client/src/live.ts'

/** `fero(name, opts)`, the open, with `fero.spawn`, `fero.server`, `fero.connect` and `fero.derive` on it. */
export const fero = Object.assign((name: string, opts?: Readonly<Record<string, unknown>>) => open(name, opts), { spawn, server, connect, derive })
export type { Health, GroupHealth } from './shell.ts'
export { FeroError } from '../client/src/error.ts'
export type { ServerOpened } from './open.ts'
export type { Opened } from '../client/src/index.ts'
export type { Spawned, SpawnOpts } from './spawn.ts'
export { op, methodsRun, deep, tally } from './sketch.ts'
