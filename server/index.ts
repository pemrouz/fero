// The package's entry on Node (spec/SHELL.md 2.12; 2.13): what the first example imports, and
// so what `tools/pack.mjs`'s `"."` gives on Node. `fero` is the open (open.ts): it starts what
// the process shares, and the last close ends it (shared.ts), so an app names neither. On it sit
// `fero.spawn` (`spawn.1`) and `fero.derive`.
import { fero as open } from './open.ts'
import { spawn } from './spawn.ts'
import { derive } from './derive/index.ts'

/** `fero(name, opts)`, the open, with `fero.spawn` and `fero.derive` on it. */
export const fero = Object.assign((name: string, opts?: Readonly<Record<string, unknown>>) => open(name, opts), { spawn, derive })
export { FeroError } from '../client/src/error.ts'
export { op, type Op } from '../client/src/op.ts'
export type { ServerOpened } from './open.ts'
export type { Opened } from '../client/src/index.ts'
export type { Spawned, SpawnOpts } from './spawn.ts'
