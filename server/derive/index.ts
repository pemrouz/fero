// `derive()` on a server's main thread (server/derive/DESIGN.md 2.1; R4a's picks in its 6.4):
// the public form (API 3.11), over R3's loop, its seams found on this process's main thread.
//
//   derive(source, target, fn, opts?)   a Runner { lag, stop() }; a FeroError thrown for bad
//                                       arguments (bad-arg) or no main thread or own-ask client
//                                       (config)
//
// The source and the target are server handles this process opened (`fero(name, { server:
// true })`). `#groups` is opened as a system resource, as `#sessions` is until the server's S5b.
// Each apply there makes a notice, which wakes the main thread whether or not something listens,
// so the deriver does not listen (pick 5, amended before R4b).
import { currentMain } from '../main.ts'
import { serverName } from '../open.ts'
import { GROUPS } from '../../client/src/write.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { type Entry, type Runner, options, start } from './derive.ts'
import { localOf } from './local.ts'
import { type Main } from '../main.ts'

/** The names deriving on each main thread now. */
const live = new WeakMap<Main, Set<string>>()

/** How many groups split each resource's slots: Node opens every resource as two in slice 1a (the server page 2.4). */
export const RESOURCE_GROUPS = 2

const notHandle = (what: string, name: string): FeroError =>
  refused('bad-arg', name, { detail: `a ${what} that is not a live server handle of this process`, hint: 'Give derive() two handles from fero(name, { server: true }), not destroyed.' })

/**
 * Runs `fn` once for each record of `source`, writing `target` through marked writes (API 3.11).
 * Pick 18's check first, then the handles, then the main thread and its client; nothing is
 * opened or sent before the last check passes.
 */
export const derive = (source: unknown, target: unknown, fn: unknown, opts?: unknown): Runner => {
  const m = currentMain()
  const into = m === null ? null : serverName(target, m)
  const picked = options(source, { name: into ?? (typeof (target as { name?: unknown } | null)?.name === 'string' ? (target as { name: string }).name : '(derive)') }, fn, opts)
  if (picked instanceof FeroError) throw picked
  if (m === null) throw refused('config', '(derive)', { detail: 'no server\'s main thread runs in this process' })
  if (into === null) throw notHandle('target', '(derive)')
  const from = serverName(source, m)
  if (from === null) throw notHandle('source', into)
  const id = m.idOf(from)
  if (id === undefined) throw refused('bad-arg', from, { detail: 'a source that is not open in this life' })
  if (m.number(into) === undefined) throw refused('bad-arg', into, { detail: 'a target that is not open in this life' })
  const c = m.client()
  if (c === null) throw refused('config', into, { detail: 'this server life has no client for its own writes: its shell gave none' })
  // A name's streams are kept per client (6.1 pick 4, amended at R4c), so one runner of a name at
  // a time on a main thread (R4c's review, point 3).
  let names = live.get(m)
  if (names === undefined) live.set(m, names = new Set())
  if (names.has(picked.name)) throw refused('bad-arg', into, { detail: `the deriver ${picked.name} already runs on this main thread`, hint: 'stop() the runner derive() gave first, and wait for it.' })
  names.add(picked.name)
  const mine = names
  m.system(GROUPS)
  // The deriver holds both resources while it runs, as a handle does (pick 2).
  m.hold(from)
  m.hold(into)
  const run = start({
    client: c,
    target: c.resource(into, ['line']),
    groups: c.resource(GROUPS, ['line']),
    local: localOf(m, into, GROUPS),
    source: { name: from, id, groups: RESOURCE_GROUPS },
    feed: { fresh: () => m.fresh(), sub: (message, fed) => { m.sub(message, fed) }, close: (sub) => { m.unsub(sub) } },
    fn: fn as (e: Entry) => unknown,
    name: picked.name,
    print: m.print,
    say: m.say,
  })
  const untick = m.ticker({ tick: (now) => run.tick(now), due: () => run.due })
  const ended = (): void => {
    mine.delete(picked.name)
    untick()
    for (const name of [from, into]) if (m.release(name)) m.close(name)
  }
  run.done.then(ended, (e: unknown) => {
    ended()
    m.print('deriver', e)
  })
  return run
}
