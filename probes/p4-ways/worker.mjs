// Way 4: the fold on a worker thread; the main thread judges and hands off.
//
// V5-20 item 14 keeps judging and the fold on the main thread, beside data's
// rows. This measures the other shape, without designing it: a worker thread
// holds its own data store and folds every committed batch; the main thread
// only judges, crosses into the addon, and hands the committed bytes off.
//
// The main thread runs P4's own judge (probes/p4/p4.mjs, Leader.judge,
// unchanged). Since the fold no longer runs there, the main thread keeps
// each row's version itself: after each hand-in it writes the batch's
// versions from the judge's map of the batch into its map of all rows (P4's
// fold made the same writes). The worker runs P4's own decoder and fold
// (Leader.fold, unchanged) on its own store.
//
// The hand-off, two ways (P4_HAND):
//   ring  (default) the main thread's `take` fills a slot of a ring of 64
//         slots in shared memory, then it bumps the head and wakes the worker
//         (Atomics.notify). The worker folds the slot and bumps the tail.
//   post  the main thread's `take` fills its own buffer; it copies the bytes
//         out and posts them to the worker (postMessage, the copy transferred).
// A third way costs the main thread nothing: the kernel's own threads hand
// committed bytes to the worker. The stand-in addon keeps its state per
// thread, so that way is not built; the window up to the hand-off (the
// split) is its main-thread time.
//
//   node worker.mjs <addon.node> check <rows> [batches]   the worker's rows equal a plain model
//   node worker.mjs <addon.node> rate  <rows> [run]       records a second the worker folds, flat out (ring)
//   node worker.mjs <addon.node> paced <rows> [run]       main-thread time per batch at 50,000 writes a second
//
// DATA_DIR names data's checkout. P4_PLANT plants a mistake for `check`:
// drop (the worker's fold drops one record a batch) or version (the main
// thread does not keep the versions). P4_WARM, P4_COUNT and P4_SECONDS
// shorten the runs for a smoke test.

import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads'
import { createRequire } from 'node:module'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import { Leader, Writers, dataDir, slotOf, SLOTS as PARTS } from '../p4/p4.mjs'
import { rate, paced, mem, round, watchGc, pct } from './measure.mjs'

const BATCH = 256
const RING = 64 // slots
const SLOT = 64 << 10 // bytes a slot: a batch of 256 records is about 12 kB
// The control words, Int32 in shared memory.
const HEAD = 0 // batches handed off
const TAIL = 1 // batches folded
const STOP = 2
const FOLDED = 3 // records folded
const CTL = 8

// ── the worker: its own store, P4's decoder and fold ────────────────────────

async function workerMain() {
  const { rows, hand, ctlSab, ringSab, lensSab, plant } = workerData
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  const init = {}
  for (let i = 0; i < rows; i++) init[keys[i]] = { name: 'user', n: i, tags: ['a', 'b'] }
  const src = D.$(init)
  let lane = D.lane(src, { origin: Symbol('p4-ways'), onReject: (r) => { throw r.error } })
  if (plant === 'drop') {
    const full = lane
    lane = (recs) => full(recs.slice(0, -1))
  }
  const versions = new Map()
  for (let i = 0; i < rows; i++) versions.set(keys[i], 0)
  const leader = new Leader(null, lane, versions) // only its fold runs here
  const In = leader.in.constructor
  const ctl = new Int32Array(ctlSab)
  const lens = new Int32Array(lensSab)
  const ins = []
  for (let i = 0; i < RING; i++) ins.push(new In(new Uint8Array(ringSab, i * SLOT, SLOT)))
  const foldMs = [] // the worker's own time per batch, not part of the reading
  const fold = (inp, n) => {
    leader.in = inp
    const t = performance.now()
    const r = leader.fold(n)
    foldMs.push(performance.now() - t)
    leader.records += r
    Atomics.add(ctl, FOLDED, r)
  }
  const own = leader.in
  const done = () => {
    const s = Float64Array.from(foldMs).sort()
    parentPort.postMessage({ stopped: true, batches: leader.batches, records: leader.records, foldP50: round(pct(s, 0.5)), foldP99: round(pct(s, 0.99)), ...mem() })
  }
  parentPort.on('message', (m) => {
    if (m.bytes) {
      // post: copy into the worker's own buffer, then fold
      own.u8.set(m.bytes)
      fold(own, m.bytes.length)
      Atomics.add(ctl, TAIL, 1)
    } else if (m.stop) done()
    else if (m.dump) {
      const out = new Array(rows)
      const ver = new Float64Array(rows)
      const nd = src[D.node]
      for (let i = 0; i < rows; i++) {
        out[i] = JSON.stringify(nd.get(keys[i]))
        ver[i] = versions.get(keys[i])
      }
      parentPort.postMessage({ dump: out, ver })
    }
  })
  parentPort.postMessage({ ready: true })
  if (hand !== 'ring') return
  // ring: fold each slot as it is handed off; sleep when there is none
  for (;;) {
    const tail = Atomics.load(ctl, TAIL)
    const head = Atomics.load(ctl, HEAD)
    if (tail === head) {
      if (Atomics.load(ctl, STOP) === 1) break
      Atomics.wait(ctl, HEAD, head, 50)
      continue
    }
    const i = tail % RING
    fold(ins[i], lens[i])
    Atomics.store(ctl, TAIL, tail + 1)
    Atomics.notify(ctl, TAIL)
  }
  done()
}

// ── the main thread: P4's judge, the crossing, the hand-off ─────────────────

async function main() {
  const [addonPath, mode, rowsArg, extra] = process.argv.slice(2)
  const rows = Number(rowsArg)
  const hand = process.env.P4_HAND ?? 'ring'
  if (!addonPath || !['check', 'rate', 'paced'].includes(mode) || !(rows > 0) || !['ring', 'post'].includes(hand)) {
    console.error('usage: node worker.mjs <addon.node> check|rate|paced <rows> [batches|run]')
    process.exit(2)
  }
  const plant = process.env.P4_PLANT || null
  if (plant && !['drop', 'version'].includes(plant)) throw new Error(`p4-ways: no planted mistake named ${plant}`)
  const tLoad = performance.now()
  const addon = createRequire(import.meta.url)(addonPath)
  addon.reset()
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  const versions = new Map() // each row's version at the log's end, kept by the main thread
  for (let i = 0; i < rows; i++) versions.set(keys[i], 0)
  const leader = new Leader(addon, null, versions) // only its judge runs here
  const writers = new Writers(rows, keys)
  const ctlSab = new SharedArrayBuffer(CTL * 4)
  const ringSab = new SharedArrayBuffer(RING * SLOT)
  const lensSab = new SharedArrayBuffer(RING * 4)
  const ctl = new Int32Array(ctlSab)
  const lens = new Int32Array(lensSab)
  const slots = []
  for (let i = 0; i < RING; i++) slots.push(new Uint8Array(ringSab, i * SLOT, SLOT))
  const w = new Worker(fileURLToPath(import.meta.url), { workerData: { rows, hand, ctlSab, ringSab, lensSab, plant } })
  const inbox = []
  let wake = null
  w.on('message', (m) => {
    inbox.push(m)
    if (wake) wake()
  })
  w.on('error', (e) => {
    console.error(e)
    process.exit(1)
  })
  const next = async () => {
    while (inbox.length === 0) await new Promise((r) => (wake = r))
    wake = null
    return inbox.shift()
  }
  await next() // ready
  const loadS = round((performance.now() - tLoad) / 1000, 2)

  let head = 0
  let foldedSeen = 0
  const ov = leader.overlay
  const work = {
    split: 0,
    batch: BATCH,
    make() {
      // rate: wait for a free slot before the window opens, so the window
      // holds only the main thread's own work
      while (head - Atomics.load(ctl, TAIL) >= RING) Atomics.wait(ctl, TAIL, Atomics.load(ctl, TAIL), 50)
      writers.make(this.batch)
    },
    run() {
      const passed = leader.judge(writers.writes, this.batch)
      if (passed > 0) {
        addon.handIn(leader.out.u8, leader.out.p, passed)
        leader.records += passed
        if (plant !== 'version') for (const [k, v] of ov) versions.set(k, v)
        this.split = performance.now()
        if (hand === 'ring') {
          const i = head % RING
          lens[i] = addon.take(slots[i])
          head++
          Atomics.store(ctl, HEAD, head)
          Atomics.notify(ctl, HEAD)
        } else {
          const n = addon.take(leader.takeBuf)
          const bytes = leader.takeBuf.slice(0, n)
          w.postMessage({ bytes }, [bytes.buffer])
          head++
        }
      }
      ov.clear()
      if (mode !== 'rate') return passed
      // rate: count the records the worker has folded since the last batch
      const f = Atomics.load(ctl, FOLDED)
      const r = f - foldedSeen
      foldedSeen = f
      return r
    },
    after() {
      writers.answer(leader.ans, this.batch)
    },
  }
  const stop = async () => {
    while (Atomics.load(ctl, TAIL) < head) await new Promise((r) => setTimeout(r, 5))
    Atomics.store(ctl, STOP, 1)
    Atomics.notify(ctl, HEAD)
    if (hand === 'post') w.postMessage({ stop: true })
    return next()
  }

  const head0 = { probe: 'p4-ways', way: 'worker', hand, mode, rows, batch: BATCH, node: process.version, loadS }
  if (mode === 'check') {
    const r = await check({ rows, keys, leader, writers, work, versions, addon, stop, next, w, batches: Number(extra ?? 2000) })
    console.log(JSON.stringify({ ...head0, plant, ...r }))
    await w.terminate()
    if (!r.ok) {
      console.log(`FAILED p4-ways worker check at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4-ways worker check: ${rows} rows, ${r.writes} writes, ${r.passed} folded on the worker, ${r.refused} refused; rows and versions equal the model`)
    return
  }
  const r =
    mode === 'rate'
      ? await rate(work, BATCH, Number(process.env.P4_WARM ?? 2), Number(process.env.P4_COUNT ?? 10))
      : await paced(work, BATCH, Number(process.env.P4_SECONDS ?? 60))
  const ws = await stop()
  await w.terminate()
  console.log(JSON.stringify({ ...head0, run: Number(extra ?? 0), ...r, refused: leader.refused, worker: ws, ...mem() }))
}

// The check: the same writes through a plain model, one at a time, as P4's
// check does; the worker's rows and versions must equal the model's, and the
// main thread's versions too. One write in 50 carries a wrong version.
async function check({ rows, keys, leader, writers, work, versions, addon, stop, next, w, batches }) {
  writers.stale = 50
  const mRows = new Map()
  const mVer = new Map()
  for (let i = 0; i < rows; i++) {
    mRows.set(keys[i], { name: 'user', n: i, tags: ['a', 'b'] })
    mVer.set(keys[i], 0)
  }
  const mSeq = new Uint32Array(PARTS)
  let mPassed = 0
  let mRefused = 0
  let stale = 0
  for (let b = 0; b < batches; b++) {
    work.make()
    for (let k = 0; k < BATCH; k++) {
      const wr = writers.writes[k]
      if (wr.guard !== writers.ver[wr.i]) stale++
      if (mVer.get(wr.key) !== wr.guard) {
        mRefused++
        continue
      }
      const seq = ++mSeq[slotOf(wr.key)]
      mVer.set(wr.key, seq)
      mPassed++
      const row = mRows.get(wr.key)
      mRows.set(wr.key, wr.field === undefined ? structuredClone(wr.value) : { ...row, [wr.field]: wr.value })
    }
    work.run()
    work.after()
    if (b % 64 === 63) await new Promise((r) => setImmediate(r)) // let posted bytes go
  }
  const ws = await stop()
  w.postMessage({ dump: true })
  const { dump, ver } = await next()
  let rowsDiffer = 0
  let versionsDiffer = 0
  let mainVersionsDiffer = 0
  for (let i = 0; i < rows; i++) {
    if (dump[i] !== JSON.stringify(mRows.get(keys[i]))) rowsDiffer++
    if (ver[i] !== mVer.get(keys[i])) versionsDiffer++
    if (versions.get(keys[i]) !== mVer.get(keys[i])) mainVersionsDiffer++
  }
  const st = new Float64Array(8)
  addon.stats(st)
  const r = {
    rows,
    batches,
    writes: batches * BATCH,
    passed: leader.records,
    refused: leader.refused,
    modelPassed: mPassed,
    modelRefused: mRefused,
    staleGuardsMade: stale,
    rowsDiffer,
    versionsDiffer,
    mainVersionsDiffer,
    workerRecords: ws.records,
    addon: { recordsIn: st[0], batches: st[1], waiting: st[7] },
  }
  r.ok =
    rowsDiffer === 0 &&
    versionsDiffer === 0 &&
    mainVersionsDiffer === 0 &&
    leader.records === mPassed &&
    leader.refused === mRefused &&
    ws.records === mPassed &&
    st[0] === mPassed &&
    st[7] === 0 &&
    mRefused >= stale &&
    stale > 0
  return r
}

if (isMainThread) await main()
else await workerMain()
