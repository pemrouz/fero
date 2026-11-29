// Ways 2 and 3: data's lane alone, at P4's shape, on three stores.
//
// No judge, no addon, no decoder, no map of versions: only `lane(records)`,
// timed alone. The records are made before the window, as P4's decoder makes
// them: one object a record, the row key a new string each time (not the
// string the row table holds), half set field `n` to a number, half set a
// whole row of three fields, keys spread evenly, 256 records a batch.
//
// The stores:
//   adopted  data 4 as P4 ran it: $() adopts one object as the row table,
//            and writes to rows that exist never leave that form
//   map      data 4, promoted at the start: the key index is one Map
//            (key -> slot) beside an array of rows. data 5's version column
//            promotes a store in the same way (data-5 branch, keepVersions)
//   split    the same, with the key index in 64 small Maps chosen by the
//            key's hash (split-keys.patch, a prototype of V5-21 item 2)
//   data5    data 5 as it stands (the data-5 branch at 065c441): one Map,
//            and each record's version handed to the lane beside it, kept
//            in data's version column (P4 kept versions in a Map of its own)
//
//   node lane.mjs <store> rate  <rows> [run]   records a second, flat out
//   node lane.mjs <store> paced <rows> [run]   time per batch at 50,000 records a second
//   node lane.mjs <store> profile <rows>        flat out, the counted 10 s marked for a profiler (prof.mjs)
//
// DATA_DIR names data 4's checkout; SPLIT_DIR the copy with the patch;
// DATA5_DIR a checkout of the data-5 branch.
// P4_WARM, P4_COUNT and P4_SECONDS shorten the runs for a smoke test.

import { performance } from 'node:perf_hooks'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { dataDir } from '../p4/p4.mjs'
import { rate, paced, mem, round } from './measure.mjs'
import { profiled } from './prof.mjs'

const BATCH = 256
const [store, mode, rowsArg, runArg] = process.argv.slice(2)
const rows = Number(rowsArg)
if (!['adopted', 'map', 'split', 'data5'].includes(store) || !['rate', 'paced', 'profile'].includes(mode) || !(rows > 0)) {
  console.error('usage: node lane.mjs adopted|map|split|data5 rate|paced <rows> [run] | profile <rows>')
  process.exit(2)
}

const tLoad = performance.now()
const dir = store === 'split' ? process.env.SPLIT_DIR : store === 'data5' ? process.env.DATA5_DIR : dataDir()
if (!dir) throw new Error('p4-ways: SPLIT_DIR names the copy of data with split-keys.patch, DATA5_DIR a checkout of data 5')
const D = await import(pathToFileURL(join(dir, 'api', 'index.ts')).href)
let init = {}
for (let i = 0; i < rows; i++) init['u' + i] = { name: 'user', n: i, tags: ['a', 'b'] }
const src = D.$(init)
init = null
const node = src[D.node]
if (store !== 'adopted') node.promote()
if (store === 'data5') node.store.keepVersions() // made before the runs, not by the first batch
const form = node.store.obj !== null ? 'adopted object' : node.store.keySlot.constructor.name
const lane = D.lane(src, { origin: Symbol('p4-ways'), onReject: (r) => { throw r.error } })
const loadS = round((performance.now() - tLoad) / 1000, 2)

// The stand-in for P4's decoder: P4's writers' mix and generator.
let x = 0x9e3779b9
let c = 0
let recs = []
const vers = store === 'data5' ? new Float64Array(BATCH) : undefined
let v = 0
const work = {
  make() {
    recs = new Array(BATCH)
    for (let w = 0; w < BATCH; w++) {
      x ^= x << 13
      x ^= x >>> 17
      x ^= x << 5
      const k = 'u' + ((x >>> 0) % rows)
      recs[w] =
        (c & 1) === 0
          ? { type: 0, key: [k, 'n'], value: c & 0xfffff, at: undefined }
          : { type: 0, key: [k], value: { name: 'user', n: c & 0xfffff, tags: ['a', 'b'] }, at: undefined }
      c++
    }
  },
  run() {
    if (vers === undefined) lane(recs)
    else {
      for (let w = 0; w < BATCH; w++) vers[w] = ++v // stands for each record's place in the log
      lane(recs, vers)
    }
    return BATCH
  },
  after() {},
}

const head = { probe: 'p4-ways', way: 'lane', store, form, mode, rows, batch: BATCH, node: process.version, loadS, run: mode === 'profile' ? 0 : Number(runArg ?? 0) }
const r =
  mode === 'rate'
    ? await rate(work, BATCH, Number(process.env.P4_WARM ?? 2), Number(process.env.P4_COUNT ?? 10))
    : mode === 'paced'
      ? await paced(work, BATCH, Number(process.env.P4_SECONDS ?? 60))
      : await profiled(work, BATCH, Number(process.env.P4_WARM ?? 2), Number(process.env.P4_COUNT ?? 10))
console.log(JSON.stringify({ ...head, ...r, ...mem() }))
