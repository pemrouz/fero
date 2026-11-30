// Probe P4-perf, the stacked form: what a first read of a row by key costs,
// read as probes/p4-perf/reads read it, against the baseline and against
// data 4's own object rows.
//
//   node reads.mjs <addon> <rows> <form> [run]
//
// Forms:
//   obj        data 4's own source of object rows, keyed by text
//   base       the baseline: P4-rust-judge's addon and backing (one crossing,
//              the whole row made by P4's lean decoder)
//   best       the stacked form's store (the slot store, huge pages) and
//              backing: one crossing, the whole row made by the shaped decoder
//   best-slot  the same, read by a reader that holds the row's slot (a view
//              or a change record, with data keyed by slot number): Rust
//              skips its index
//   memo       (probes/p4-perf/memo) the stacked form with the memo of rows
//              handed out, held strongly (backing.mjs `memo`)
//   memow      the same, the rows held by WeakRef
//
// A read goes through data's own `get`, in a random order: a first read of
// each row, then a read again in another order. At 10,000 rows every row 20
// times over, the memo emptied of its rows before each pass (its index of
// keys stays, as when a row changes); at 1,000,000 rows 200,000
// rows, one pass, after 20,000 others to warm the code (as P4-bytes read
// it). In every form the harness holds each row of a pass until the pass's
// read again ends (the memo's copy adds this, so a weak memo's rows are still
// there). Also a key that is not there: the crossing and Rust's lookup alone.
// After the timed passes, untimed: how many reads again give the object the
// first read gave, and, with --expose-gc, the heap a row in the memo costs
// and a key in its index (the rows let go of, full collections, the memo
// emptied of its rows, collections, then of its keys, collections). Prints one JSON line. DATA_DIR names the data checkout.

import { createRequire } from 'node:module'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import { dataDir } from '../../p4/p4.mjs'
import { install as installBest } from './backing.mjs'
import { install as installBase } from '../../p4-rust-judge/backing.mjs'

const round = (x, d = 1) => +x.toFixed(d)
const row0 = (n) => ({ name: 'user', n, tags: ['a', 'b'] })
// The stacked form's store (src/engine.rs): the slot store, huge pages,
// hashing first, and the rest of O_STACK, which reads do not touch.
const O_STACK = 4 | 8 | 16 | 32 | 128 | 256 | 1024
const O_LEAN = 2048

// A fixed random order (xorshift), so every form reads rows in the same order.
function order(n, seed) {
  const a = new Uint32Array(n)
  for (let i = 0; i < n; i++) a[i] = i
  let x = seed >>> 0 || 1
  for (let i = n - 1; i > 0; i--) {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    x >>>= 0
    const j = x % (i + 1)
    const t = a[i]
    a[i] = a[j]
    a[j] = t
  }
  return a
}

async function setupRead(addonPath, rows, form) {
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  if (form === 'obj') {
    const o = {}
    for (let i = 0; i < rows; i++) o[keys[i]] = row0(i)
    const node = D.$(o)[D.node]
    return { keys, bytes: false, get: (k) => node.get(k) }
  }
  const addon = createRequire(import.meta.url)(addonPath)
  if (form === 'base') {
    addon.setup(rows, 1, 0, 0)
    const { node } = installBase(D, addon, { cache: false })
    return { keys, bytes: true, get: (k) => node.get(k) }
  }
  if (typeof addon.dump !== 'function') throw new Error('p4-perf-best: best forms need this folder\'s addon')
  addon.setup(rows, 1, 0, 0, O_STACK | O_LEAN)
  const { node } = form === 'memo' || form === 'memow' ? { node: null } : installBest(D, addon, form === 'best-slot' ? { ids: true } : {})
  if (form === 'best-slot') {
    const ids = new Array(rows)
    for (let i = 0; i < rows; i++) ids[i] = i
    return { keys: ids, bytes: true, get: (k) => node.get(k), missKeys: keys }
  }
  if (form === 'memo' || form === 'memow') {
    const m = installBest(D, addon, { memo: form === 'memo' ? 'strong' : 'weak' })
    return { keys, bytes: true, get: (k) => m.node.get(k), store: m.store }
  }
  if (form !== 'best') throw new Error(`p4-perf-best: unknown read form ${form}`)
  return { keys, bytes: true, get: (k) => node.get(k) }
}

async function readBench(addonPath, rows, form, run) {
  const ctx = await setupRead(addonPath, rows, form)
  const { keys, get } = ctx
  const n = rows <= 10_000 ? rows : 200_000
  const passes = rows <= 10_000 ? 20 : 1
  // Check: each row as data's own would give it.
  for (let i = 0; i < Math.min(rows, 1000); i++) {
    const r = get(keys[i])
    if (r === undefined || r.n !== i || r.name !== 'user' || r.tags[1] !== 'b') throw new Error(`p4-perf-best: ${form} read row ${i} as ${JSON.stringify(r)}`)
  }
  if (ctx.store) ctx.store.memoClear(true)
  const o1 = order(rows, 0x1234 + run)
  const sel = o1.subarray(0, n)
  const o2 = Uint32Array.from(order(n, 0x4321 + run), (j) => sel[j])
  let sink = 0
  if (rows > 10_000) for (let j = rows - 20_000; j < rows; j++) sink += get(keys[o1[j]]).n
  else for (let j = 0; j < n; j++) sink += get(keys[sel[j]]).n + get(keys[o2[j]]).n
  let first = 0
  let again = 0
  const store = ctx.store ?? null
  let held = new Array(n).fill(null)
  for (let p = 0; p < passes; p++) {
    if (store !== null && rows <= 10_000) store.memoClear()
    const t0 = performance.now()
    for (let j = 0; j < n; j++) {
      const r = get(keys[sel[j]])
      held[j] = r
      sink += r.n
    }
    const t1 = performance.now()
    for (let j = 0; j < n; j++) sink += get(keys[o2[j]]).n
    const t2 = performance.now()
    first += t1 - t0
    again += t2 - t1
  }
  // Untimed: the reads again that give the object the first read gave.
  let same = 0
  for (let j = 0; j < n; j++) if (get(keys[sel[j]]) === held[j]) same++
  const res = { probe: 'p4-perf-memo', mode: 'read', rows, form, run, reads: n * passes, nsARead: { first: round((first * 1e6) / (n * passes)), again: round((again * 1e6) / (n * passes)) }, sameObject: same, of: n }
  if (ctx.bytes && form !== 'best-slot') {
    const miss = new Array(1000)
    for (let j = 0; j < 1000; j++) miss[j] = 'x' + j
    const t = performance.now()
    for (let j = 0; j < 100_000; j++) if (get(miss[j % 1000]) === undefined) sink++
    res.nsARead.missing = round(((performance.now() - t) * 1e6) / 100_000)
  }
  // Untimed, with --expose-gc: the heap a row in the memo costs. The rows
  // are let go of, so a weak memo keeps only its entries.
  held = null
  if (store !== null && typeof globalThis.gc === 'function') {
    const heap = () => {
      globalThis.gc()
      globalThis.gc()
      return process.memoryUsage().heapUsed
    }
    const inMemo = store.memoSize()
    const keysIn = store.mk.size
    const h1 = heap()
    store.memoClear()
    const h2 = heap()
    store.memoClear(true)
    const h3 = heap()
    res.memo = { rows: inMemo, keys: keysIn, kept: store.kept, bytesARow: round((h1 - h2) / Math.max(1, inMemo)), bytesAKey: round((h2 - h3) / Math.max(1, keysIn)) }
  }
  res.sink = sink % 7
  return res
}

const [addonPath, rowsArg, form, runArg] = process.argv.slice(2)
if (!addonPath || !rowsArg || !form) {
  console.error('usage: node reads.mjs <addon> <rows> obj|base|best|best-slot|memo|memow [run]')
  process.exit(2)
}
console.log(JSON.stringify(await readBench(addonPath, Number(rowsArg), form, Number(runArg ?? 1))))
