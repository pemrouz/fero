// The package's entry on Node (spec/SHELL.md 2.12, "As built at H9", pick 2; 2.13): what the
// first example imports, and so what `tools/pack.mjs`'s `"."` gives on Node. `fero` is the open
// (open.ts: a server marker opens on this process's server, anything else is the client's open)
// with `fero.spawn` on it (`spawn.1`). The names a live process starts by (`startShell`,
// `startClient`) and `health` are the test package's for now, kept out of every promise: the
// names a user meets are the owner's (SHELL 7.3 item 18).
import { fero as open } from './open.ts'
import { spawn } from './spawn.ts'

/** `fero(name, opts)`, the open, with `fero.spawn` on it. */
export const fero = Object.assign((name: string, opts?: Readonly<Record<string, unknown>>) => open(name, opts), { spawn })
export { derive } from './derive/index.ts'
export { startShell, stopShell, health, type Health, type GroupHealth } from './shell.ts'
export { startClient, stopClient } from '../client/src/live.ts'
export { FeroError } from '../client/src/error.ts'
export type { ServerOpened } from './open.ts'
export type { Opened } from '../client/src/index.ts'
export type { Spawned, SpawnOpts } from './spawn.ts'
