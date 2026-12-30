// The package's entry on Node (spec/SHELL.md 2.12; 2.13): what the first example imports, and
// so what `tools/pack.mjs`'s `"."` gives on Node. `fero` is the open (open.ts): it starts what
// the process shares, and the last close ends it (shared.ts), so an app names neither. On it sit
// `fero.spawn` (`spawn.1`), `fero.derive`, and `fero.now` and `fero.id`, the clock and a new id for
// code outside a handler: a test world's under one (`world.2`).
import { fero as open } from './open.ts'
import { spawn } from './spawn.ts'
import { derive } from './derive/index.ts'
import { now } from '../client/src/world.ts'
import { idBytes, idText } from '../client/src/id.ts'

/** `fero(name, opts)`, the open, with `spawn`, `derive`, `now` and `id` on it. */
export const fero = Object.assign((name: string, opts?: Readonly<Record<string, unknown>>) => open(name, opts), { spawn, derive, now, id: () => idText(idBytes()) })
export { FeroError } from '../client/src/error.ts'
export { op, type Op } from '../client/src/op.ts'
export type { ServerOpened } from './open.ts'
export type { Opened } from '../client/src/index.ts'
export type { Spawned, SpawnOpts } from './spawn.ts'
