// `fero.drop(name)` (spec/DROP.md 3): a whole table removed, its rows, its history and its name. A
// server that has it open does it (client.ts, opens.ts); here are the call's options, as a page
// (web.ts) and Node (server/drop.ts) give them.
import { type Client } from './client.ts'
import { CALL_MS } from './call.ts'
import { timeoutOf } from './duration.ts'
import { FeroError, refused } from './error.ts'
import { hostsOf } from './index.ts'
import { isPlainObject, optionsOf } from './lens.ts'
import { badName } from './opening.ts'
import type { DropOptions } from './types.ts'

/** A drop's options, checked. */
export interface DropAsks { readonly hosts: string[], readonly rendezvous: string[], readonly timeout: number }

/** What `drop(name, opts)` asks; or why it can't be asked. */
export const dropOf = (name: unknown, opts: unknown): DropAsks | FeroError => {
  const bad = badName(name)
  if (bad !== null) return bad
  const resource = name as string
  const o = opts === undefined ? {} : isPlainObject(opts) ? optionsOf(opts, ['hosts', 'rendezvous', 'timeout']) : null
  if (o === null) return refused('config', resource, { detail: 'options of fero.drop() that are not an object' })
  if (typeof o === 'string') return refused('config', resource, { detail: `the option ${o}`, hint: `Leave ${o} out: fero.drop() takes project, hosts, rendezvous and timeout.` })
  const at = hostsOf(resource, o)
  if (at instanceof FeroError) return at
  const timeout = timeoutOf(resource, o['timeout'])
  return timeout instanceof FeroError ? timeout : { ...at, timeout: timeout ?? CALL_MS }
}

/** Removes the table `name`, on the client `client` gives once the call's words are checked. */
export const drop = (name: string, opts: DropOptions | undefined, client: () => Client): Promise<void> => {
  const asks = dropOf(name, opts)
  if (asks instanceof FeroError) return Promise.reject(asks)
  return new Promise((ok) => { ok(client().drop(name, asks.hosts, asks.rendezvous, asks.timeout)) })
}
