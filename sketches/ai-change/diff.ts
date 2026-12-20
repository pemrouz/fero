// A SKETCH, throwaway (README.md beside it): change a method's code, replay the recorded calls
// against the old code and the new, and show which answers differ.
//
//   node sketches/ai-change/diff.ts [--seeds 1..10] [--json <file>] <change.ts>...
//
// 1. Record: run the test world's `methods` configuration for the seeds, each server's tapes kept
//    in memory. That is "last week's calls": every call a client or another call made.
// 2. Old code: replay every call with the world's own handlers. Each must be the same, byte for
//    byte, or the replay itself is not sound and nothing after it means anything.
// 3. New code: for each change, replay every call with the changed handlers, and list what moved:
//    the answer the caller got, the writes the call made, the calls it made.
//
// A change file exports `change: Change`. It stands for what an agent (or a person) would write:
// a new handler for one or more methods, in the world's handler form.
import path from 'node:path'
import fs from 'node:fs'
import { pathToFileURL } from 'node:url'
import { Runner, readArgs } from '../../world/run.ts'
import { loadModule, modulePath } from '../../world/wasm.ts'
import type { SeedTrace } from '../../world/tape.ts'
import type { Handler } from '../../server/run.ts'
import type { Ack, Handle } from '../../client/src/write.ts'
import { OWN, methodTable, type At } from '../../world/server-app.ts'
import { type CallDiff, type Moved, type Tables, replayCalls } from './compare.ts'
import { type Read, newEndOf, readCall, show } from './words.ts'

/** How a write is made in the world's handlers: the life watches each one (one `then`). */
export type Write = (at: At, v: number) => Handle<Ack>

/** One change to the app's methods. */
export interface Change {
  /** A short name, and one line on what it means to do. */
  readonly name: string
  readonly intent: string
  /** The new handlers, by method name; the others stay the old ones. */
  readonly methods: (write: Write) => Readonly<Record<string, Handler>>
}

const watched: Write = (at, v) => {
  const h = at.set(v)
  h.then(() => {}, () => {})
  return h
}

/** The tables of the old code with `change` over them, made anew for each call, as the world's are. */
const tablesOf = (change: Change | null): Tables => (name) => {
  if (name !== OWN) return null
  const old = methodTable(watched) as unknown as Record<string, Handler>
  return change === null ? old : { ...old, ...change.methods(watched) }
}

// ---------------------------------------------------------------------------------------------

const argv = process.argv.slice(2)
let seeds: number[] = Array.from({ length: 10 }, (_, k) => k + 1)
let json: string | null = null
const files: string[] = []
for (let k = 0; k < argv.length; k++) {
  const a = argv[k] as string
  if (a === '--seeds') {
    const [lo, hi] = (argv[++k] as string).split('..').map(Number) as [number, number]
    seeds = Array.from({ length: (hi ?? lo) - lo + 1 }, (_, j) => lo + j)
  } else if (a === '--json') json = argv[++k] as string
  else files.push(a)
}

const changes: Change[] = []
for (const f of files) changes.push((await import(pathToFileURL(path.resolve(f)).href) as { change: Change }).change)

const module = loadModule(modulePath())
const r = new Runner(module, readArgs([], {}))
const t0 = performance.now()
const traces: { seed: number, trace: SeedTrace }[] = []
try {
  await r.load()
  // 1. Record.
  for (const s of seeds) {
    const line = await r.seed('methods', s)
    traces.push({ seed: s, trace: r.tapes.trace as SeedTrace })
    if (!line.startsWith('methods')) throw new Error(`seed ${s} is red: ${line}`)
  }
  const tRec = performance.now()
  // 2. Old code: every call the same.
  let calls = 0, olds = 0
  const methods = new Map<string, number>()
  for (const { trace } of traces) {
    const old = await replayCalls(r.callFeed(tablesOf(null)), trace)
    calls += old.calls
    for (const d of old.diffs) methods.set(d.method, (methods.get(d.method) ?? 0) + 1)
    olds += old.diffs.filter((d) => d.differs === null).length
    if (old.red !== null) console.log(`the replay is not sound: the old code differs: ${old.red}`)
  }
  const tOld = performance.now()
  console.log(`recorded: methods seeds ${seeds[0]}..${seeds.at(-1)}, ${calls} calls (${[...methods].map(([m, n]) => `${m} ${n}`).join(', ')}) in ${((tRec - t0) / 1000).toFixed(1)} s`)
  console.log(`old code: ${olds} of ${calls} calls the same, byte for byte (${((tOld - tRec) / 1000).toFixed(1)} s)`)
  const out: unknown[] = []
  // 3. New code: once on the record alone, then with the stand-ins until the callees' ends settle.
  const replayAll = async (c: Change, ends: ReadonlyMap<string, Moved> | undefined, assume: boolean): Promise<{ seed: number, d: CallDiff }[]> => {
    const all: { seed: number, d: CallDiff }[] = []
    for (const { seed, trace } of traces) {
      const res = await replayCalls({ ...r.callFeed(tablesOf(c)), ends, assume }, trace)
      for (const d of res.diffs) all.push({ seed, d })
    }
    return all
  }
  const moved = (all: readonly { seed: number, d: CallDiff }[]): Read[] => all.filter((x) => x.d.differs !== null || x.d.unfed.length > 0 || x.d.madeUp.length > 0).map((x) => readCall(`seed ${x.seed} `, x.d)).filter((x) => x.moved !== '')
  const print = (reads: readonly Read[], n: number, label: string): void => {
    console.log(`  ${label}: ${n - reads.length} of ${n} calls the same; ${reads.length} differ`)
    const groups = new Map<string, Read[]>()
    for (const x of reads) {
      const key = `${x.d.method}: ${x.moved}`
      groups.set(key, [...(groups.get(key) ?? []), x])
    }
    for (const [key, xs] of [...groups].sort((a, b) => b[1].length - a[1].length)) {
      console.log(`    ${xs.length} x ${key}`)
      for (const x of xs.slice(0, 1)) {
        console.log(`        ${x.d.method}(${show(x.d.arg)}) on ${[x.d.resource, ...x.d.path].join('.')}  [${x.where}]`)
        console.log(`          was: ${x.was.end}; writes [${x.was.writes.join(', ')}]${x.was.asks.length > 0 ? `; own asks [${x.was.asks.join(', ')}]` : ''}`)
        console.log(`          now: ${x.now.end}; writes [${x.now.writes.join(', ')}]${x.now.asks.length > 0 ? `; own asks [${x.now.asks.join(', ')}]` : ''}`)
        for (const u of x.madeUp.slice(0, 2)) console.log(`          stand-in: ${u}`)
        if (x.madeUp.length === 0) for (const u of x.d.unfed.slice(0, 1)) console.log(`          unfed: ${u}`)
      }
    }
  }
  for (const c of changes) {
    console.log('')
    console.log(`change ${c.name}: ${c.intent}`)
    const t1 = performance.now()
    const plain = await replayAll(c, undefined, false)
    const plainReads = moved(plain)
    print(plainReads, plain.length, `on the record alone (${((performance.now() - t1) / 1000).toFixed(1)} s)`)
    // The stand-ins: each callee's new end where it moved, again until no end moves.
    const t2 = performance.now()
    let ends = new Map<string, Moved>()
    let last = plain, passes = 0
    for (;;) {
      last = await replayAll(c, ends, true)
      passes++
      const next = new Map<string, Moved>()
      for (const { d } of last) {
        const was = newEndOf(d.was), now = newEndOf(d.now)
        if (was !== null && now !== null && JSON.stringify(was) !== JSON.stringify(now)) next.set(d.key, { was, now })
      }
      const same = next.size === ends.size && [...next].every(([k, v]) => JSON.stringify(ends.get(k)) === JSON.stringify(v))
      ends = next
      if (same || passes >= 6) break
    }
    const standReads = moved(last)
    print(standReads, last.length, `with the stand-ins, ${passes} passes (${((performance.now() - t2) / 1000).toFixed(1)} s)`)
    const rows = (reads: readonly Read[]): unknown => reads.map((x) => ({ where: x.where, method: x.d.method, path: x.d.path, arg: x.d.arg, moved: x.moved, first: x.d.differs, was: x.was, now: x.now, unfed: x.d.unfed, madeUp: x.madeUp }))
    out.push({ change: c.name, intent: c.intent, calls: plain.length, plain: rows(plainReads), standIns: rows(standReads), passes })
  }
  if (json !== null) {
    fs.mkdirSync(path.dirname(json), { recursive: true })
    fs.writeFileSync(json, JSON.stringify(out, null, 1))
  }
} finally {
  r.close()
}
