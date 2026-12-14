// `derive()` on a server's main thread (server/derive/DESIGN.md 2.1; R4a's picks in its 6.4):
// the public form (API 3.11), over R3's loop, its seams found on this process's main thread.
//
//   derive(source, target, fn, opts?)   a Runner { lag, stop() }; a FeroError thrown for bad
//                                       arguments (bad-arg) or no main thread or own-ask client
//                                       (config)
//
// The source and the target are server handles this process opened (`fero(name, { server:
// true })`). `#groups` is opened as a system resource, as `#sessions` is until the server's S5b,
// and listened to while the deriver runs, so each apply there wakes the main thread (pick 5).
import { type Main, currentMain } from '../main.ts'
import { type ServerOpened } from '../open.ts'
import { GROUPS } from '../../client/src/write.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { type Entry, type Runner, options, start } from './derive.ts'
import { localOf } from './local.ts'

/** How many groups split each resource's slots: Node opens every resource as two in slice 1a (the server page 2.4). */
export const RESOURCE_GROUPS = 2

/** How many derivers run on each main thread: `#groups` is listened to while any does. */
const listening = new WeakMap<Main, number>()

/** A server handle's name, or null for anything that is not one. */
const nameOf = (h: unknown): string | null => {
  if (h === null || typeof h !== 'object') return null
  const x = h as Partial<ServerOpened>
  return typeof x.name === 'string' && typeof x.set === 'function' && typeof x.remove === 'function' && typeof x.destroy === 'function' ? x.name : null
}

/** Runs `fn` once for each record of `source`, writing `target` through marked writes (API 3.11). */
export const derive = (source: unknown, target: unknown, fn: unknown, opts?: unknown): Runner => {
  const into = nameOf(target)
  if (into === null) throw refused('bad-arg', '(derive)', { detail: 'a target that is not a server handle', hint: 'Give derive() two handles from fero(name, { server: true }).' })
  const picked = options(source, { name: into }, fn, opts)
  if (picked instanceof FeroError) throw picked
  const from = nameOf(source)
  if (from === null) throw refused('bad-arg', into, { detail: 'a source that is not a server handle', hint: 'Give derive() two handles from fero(name, { server: true }).' })
  const m = currentMain()
  if (m === null) throw refused('config', into, { detail: 'no server\'s main thread runs in this process' })
  const id = m.idOf(from)
  if (id === undefined) throw refused('bad-arg', from, { detail: 'a source that is not open in this life' })
  if (m.number(into) === undefined) throw refused('bad-arg', into, { detail: 'a target that is not open in this life' })
  const c = m.client()
  if (c === null) throw refused('config', into, { detail: 'this server life has no client for its own writes: its shell gave none' })
  m.system(GROUPS)
  // Listening while any deriver of this life runs (pick 5).
  const running = (listening.get(m) ?? 0) + 1
  listening.set(m, running)
  if (running === 1) m.listen(GROUPS, true)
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
  const untick = m.ticker((now) => { run.tick(now) })
  void run.done.then(() => {
    untick()
    const left = (listening.get(m) ?? 1) - 1
    listening.set(m, left)
    if (left === 0 && m.number(GROUPS) !== undefined) m.listen(GROUPS, false)
  })
  return run
}
