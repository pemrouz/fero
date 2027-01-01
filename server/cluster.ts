// What an app sees of a resource's servers through a server's own handle: `f.cluster`
// (spec/CLUSTER.md pick 9). Each read of its value is a read of this server's own health, so it is
// never older than the read; a listener's is looked at once a second, since health tells nobody
// when it changes. Its `writes` are those of the life's client, as a client's handle shows them.
import { type Beats, Cluster, type Seen } from '../client/src/cluster.ts'
import { hexOf } from '../client/src/codec/num.ts'
import { later } from '../client/src/world.ts'
import { type Main } from './main.ts'
import { groupsOf, settingsNow } from './shell.ts'
import type { ServerClusterValue } from './types.ts'

/** How often a listener's value is looked at, in ms: often enough for a person who watches. */
const LOOK_MS = 1_000

/** Each read is a look of its own. */
class Looks implements Beats {
  #looked = 0

  get beats(): number { return ++this.#looked }

  listen(fn: () => void): () => void {
    let stop = (): void => {}
    const wait = (): void => { stop = later(LOOK_MS, () => { wait(); fn() }) }
    wait()
    return () => { stop() }
  }
}

/** What this server knows of `name`'s servers now. */
const made = (m: Main, name: string): ServerClusterValue => {
  const s = settingsNow(), id = m.idOf(name)
  if (s === null || id === undefined) throw new Error(`fero: no server of ${name} runs`)
  const me = s.hosts[s.me] as string
  return {
    id: hexOf(id),
    me: { id: me, role: 'server' },
    members: [...s.hosts],
    groups: Object.fromEntries(groupsOf(id).map((g) => [g.group, { leader: g.role === 'leads' ? me : s.hosts[g.leader - 1] ?? null, lag: g.commit - g.applied }])),
  }
}

/** The `cluster` of a handle of `seen` on main thread `m`. */
export const clusterOf = (m: Main, seen: Seen): Cluster<ServerClusterValue> => {
  const c = m.client()
  if (c === null) throw new Error('fero: this server life has no client for its own writes: its shell gave none')
  return new Cluster(seen, new Looks(), () => made(m, seen.name), c.writes(seen))
}
