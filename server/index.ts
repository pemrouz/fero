// The package's entry on Node (spec/SHELL.md 2.12; 2.13): what the first example imports, and
// so what `tools/pack.mjs`'s `"."` gives on Node. `fero` is the open (open.ts): it starts what
// the process shares, and the last close ends it (shared.ts), so an app names neither. On it sit
// `fero.spawn` (`spawn.1`), `fero.derive`, `fero.world` for an app's own tests (test-world/), and `fero.now` and `fero.id`, the clock and a new id for
// code outside a handler: a test world's under one (`world.2`).
import { drop, fero as open } from './open.ts'
import { spawn } from './spawn.ts'
import type { Fero } from './types.ts'
import { derive } from './derive/index.ts'
import { type WorldOpts, world } from './test-world/world.ts'
import { now } from '../client/src/world.ts'
import { idBytes, idText } from '../client/src/id.ts'

const openIt = (name: string, opts?: Readonly<Record<string, unknown>>): Promise<unknown> => open(name, opts)

/** `fero(name, opts)`, the open, with `of`, `drop`, `spawn`, `derive`, `now`, `id` and `world` on it. */
export const fero = Object.assign(openIt, { of: () => openIt, drop, spawn, derive, now, id: () => idText(idBytes()), world: (opts?: WorldOpts) => world(opts) }) as unknown as Fero
export { FeroError } from '../client/src/error.ts'
export { op, type Op } from '../client/src/op.ts'
export type { Fero, Served, ServedStream, ServerClusterValue } from './types.ts'
export type * from '../client/src/types.ts'
export type { Spawned, SpawnOpts } from './spawn.ts'
export type { World, WorldOpts } from './test-world/world.ts'
