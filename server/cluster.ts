// What an app sees of a resource's servers through a server's own handle: `f.cluster`
// (spec/CLUSTER.md pick 9). Each read of its value is a read of this server's own health, so it is
// never older than the read; a listener's is looked at once a second, since health tells nobody
// when it changes. Its `writes` are those of the life's client, as a client's handle shows them.
import { type Beats, Cluster, type Seen, looks } from '../client/src/cluster.ts'
import { hexOf } from '../client/src/codec/num.ts'
import { Guard } from '../client/src/memory.ts'
import { later } from '../client/src/world.ts'
import { type Main } from './main.ts'
import { halfNow } from './shared.ts'
import { heldOf, settingsNow } from './shell.ts'
import type { HealthRow } from '../client/src/types.ts'
import type { ServerClusterValue } from './types.ts'

/** Each read is a look of its own. */
class Looks implements Beats {
  #looked = 0

  get beats(): number { return ++this.#looked }

  listen(fn: () => void): () => void { return looks(later, fn) }
}

/**
 * What each server's process says of its memory (spec/MEMORY.md): as its value is read. Its rows
 * are in the row store, which a whole read shares, so there is none to end.
 */
const guards = new WeakMap<Main, Guard>()
const healthOf = (m: Main, memory: number | null): HealthRow[] => {
  // An app's test world has none: what its process uses is no seed's.
  const { room } = halfNow()
  if (room === undefined) return []
  let g = guards.get(m)
  if (g === undefined) guards.set(m, g = new Guard(room, memory, { after: () => () => {}, spare: () => 0, changed: () => {}, less: 'Keep fewer rows or fewer resources here' }))
  g.look()
  return g.health()
}

/** What this server knows of `name`'s servers now. */
const made = (m: Main, name: string): ServerClusterValue => {
  const s = settingsNow(), id = m.idOf(name)
  if (s === null || id === undefined) throw new Error(`fero: no server of ${name} runs`)
  const me = s.hosts[s.me] as string
  const { groups, beside } = heldOf(id)
  return {
    id: hexOf(id),
    me: { id: me, role: 'server' },
    // The servers of one folder are one of `hosts`; by address, so each of them shows one order.
    members: s.hosts.flatMap((h) => (h === me ? [me, ...beside].sort() : [h])),
    groups: Object.fromEntries(groups.map((g) => [g.group, { leader: g.role === 'leads' ? me : g.holder ?? s.hosts[g.leader - 1] ?? null, lag: g.commit - g.applied }])),
    health: healthOf(m, s.memory ?? null),
  }
}

/** The `cluster` of a handle of `seen` on main thread `m`. */
export const clusterOf = (m: Main, seen: Seen): Cluster<ServerClusterValue> => {
  const c = m.client()
  if (c === null) throw new Error('fero: this server life has no client for its own writes: its shell gave none')
  return new Cluster(seen, new Looks(), () => made(m, seen.name), c.writes(seen))
}
