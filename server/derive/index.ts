// `derive()` on a server's main thread (server/derive/DESIGN.md 2.1): the public form (API 3.11),
// over the loop (`derive.ts`), its seams found on this process's main thread.
//
//   derive(source, target, fn, opts?)   a Runner { lag, stop() }; a FeroError thrown for bad
//                                       arguments (bad-arg) or no main thread or own-ask client
//                                       (config)
//
// The source and the target are server handles this process opened (`fero(name, { server:
// true })`).
import { CLIENT_ROOT, clean, placeOf } from '../../client/src/fault.ts'
import { developing } from '../config.ts'
import { SERVER_ROOT, currentMain } from '../main.ts'
import { serverName } from '../open.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { type Given, options, start } from './derive.ts'
import { type Around } from './rows.ts'
import type { Runner } from '../types.ts'
import { localOf } from './local.ts'
import { type Main } from '../main.ts'

/** The names deriving on each main thread now. */
const live = new WeakMap<Main, Set<string>>()

/** How many groups split each resource's slots: Node opens every resource as two (the server page 2.4). */
const RESOURCE_GROUPS = 2

const notHandle = (what: string, name: string): FeroError =>
  refused('bad-arg', name, { detail: `a ${what} that is not a live server handle of this process`, hint: 'Give derive() two handles from fero(name, { server: true }), not closed.' })

/**
 * What a read of `e.value` does on a record that wrote a part of a row, in development: a first one
 * prints a line with its place in the app's code.
 */
const partLine = (name: string, source: string, say: (line: string) => void): (() => void) | undefined => {
  if (!developing()) return undefined
  let said = false
  return () => {
    if (said) return
    said = true
    say(`fero: the deriver ${clean(name)} read e.value of a write to a part of a row of ${clean(source)}, where it is undefined${placeOf(new Error(), [CLIENT_ROOT, SERVER_ROOT])}. Give derive() { rows: true } and read row: fn is given (e, { row, prev }).`)
  }
}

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
  const shape = m.first(from)?.rows
  if (picked.rows && shape === false) throw refused('no-rows', from, { detail: 'derive() with rows: true from a resource opened with rows: false', hint: 'Leave rows out: each record of a stream is a row whole, in e.value.' })
  const id = m.idOf(from)
  if (id === undefined) throw refused('bad-arg', from, { detail: 'a source that is not open in this life' })
  if (m.number(into) === undefined) throw refused('bad-arg', into, { detail: 'a target that is not open in this life' })
  const c = m.client()
  if (c === null) throw refused('config', into, { detail: 'this server life has no client for its own writes: its shell gave none' })
  // A name's streams are kept per client, so one runner of a name at a time on a main thread.
  let names = live.get(m)
  if (names === undefined) live.set(m, names = new Set())
  if (names.has(picked.name)) throw refused('bad-arg', into, { detail: `the deriver ${picked.name} already runs on this main thread`, hint: 'stop() the runner derive() gave first, and wait for it.' })
  names.add(picked.name)
  const mine = names
  // The deriver holds both resources while it runs, as a handle does.
  const held = [from, into].map((name) => {
    const removed = (): void => { run.removed(name) }
    return { of: m.hold(name, removed), removed }
  })
  const run = start({
    client: c,
    target: m.onLine(c, into),
    local: localOf(m, into),
    source: { name: from, id, groups: RESOURCE_GROUPS },
    feed: { nextSub: () => m.nextSub(), sub: (message, fed) => { m.sub(message, fed) }, close: (sub) => { m.unsub(sub) } },
    fn: fn as (e: Given, rows?: Around) => unknown,
    grouped: picked.rows ? shape === 'grouped' : null,
    partRead: partLine(picked.name, from, m.say),
    name: picked.name,
    print: m.print,
    say: m.say,
  })
  const untick = m.ticker({ tick: (now) => run.tick(now), due: () => run.due })
  const ended = (): void => {
    mine.delete(picked.name)
    untick()
    for (const h of held) if (m.release(h.of, h.removed)) void m.close(h.of.name)
  }
  run.done.then(ended, (e: unknown) => {
    ended()
    m.print('deriver', e)
  })
  return run
}
