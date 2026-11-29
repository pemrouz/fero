// Probe P4-perf, the main thread: where the time of telling `data` goes.
//
//   node tellparts.mjs <addon> [rows] [batches]
//
// Runs the kernel's steps inline (form B, 256 writes a step) and keeps each
// step's notices, as a take gives them. Then it walks the kept notices with
// a ladder of loops, each doing one thing more than the last, and prints the
// microseconds a batch of each. The last full rung is the baseline's own
// tell() (with no listener, as in the readings). The step between two rungs
// is the cost of what the later one adds. The notices are walked hot, one
// pass after another, so these numbers are lower than a paced window's,
// which starts cold; they show the shares, not the window.

import { createRequire } from 'node:module'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import { dataDir } from '../../p4/p4.mjs'
import { In } from './codec.mjs'
import { install } from './backing.mjs'

const [addonPath, rowsArg, batchesArg] = process.argv.slice(2)
const rows = Number(rowsArg ?? 1_000_000)
const nbat = Number(batchesArg ?? 2000)
const addon = createRequire(import.meta.url)(addonPath)
const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)

// The notices of `nbat` steps, full (the baseline's) or lean.
function capture(lean) {
  addon.setup(rows, 1, 0, 0, lean ? 4 : 0)
  const buf = new Uint8Array(8 << 20)
  const ids = new Uint32Array(16)
  const cb = new Uint8Array(1 << 16)
  const res = new Float64Array(9)
  const out = []
  for (let k = 0; k < nbat; k++) {
    addon.step(256)
    addon.take(buf, ids, cb, res, 1)
    out.push(buf.slice(0, res[0]))
  }
  return out
}

const full = capture(false)
const lean = capture(true)
const { node, store } = install(D, addon, { cache: false })
const OPS = ['update', 'add', 'remove']

// Each batch is copied into one buffer first, as the take copies the notices
// into the buffer JavaScript owns; the first rung is that copy alone.
const one = new Uint8Array(8 << 20)
const d = new In(one)
const u = one

// Skips a text: its length, then its bytes. (Not `d.p += d.varint()`: the
// left side is read before varint() moves it.)
function skip() {
  const n = d.varint()
  d.p += n
}

// Each rung walks every notice of one batch of n bytes.
const rungs = {
  'the copy in alone'() {
    return 0
  },
  'walk: flags, key length, version, skip the bytes'(n) {
    let c = 0
    d.p = 0
    while (d.p < n) {
      const fl = u[d.p++]
      skip()
      d.varint()
      if (fl & 8) continue
      if (fl & 4) skip()
      if ((fl & 3) !== 2) skip()
      c++
    }
    return c
  },
  '+ the key as a string'(n) {
    let c = 0
    d.p = 0
    while (d.p < n) {
      const fl = u[d.p++]
      const key = d.str(d.varint())
      d.varint()
      if (fl & 8) continue
      if (fl & 4) skip()
      if ((fl & 3) !== 2) skip()
      c += key.length
    }
    return c
  },
  '+ a change record each'(n, acc) {
    let k = 0
    d.p = 0
    while (d.p < n) {
      const fl = u[d.p++]
      const key = d.str(d.varint())
      d.varint()
      if (fl & 8) continue
      let pa = -1
      if (fl & 4) {
        pa = d.p
        skip()
      }
      let ra = -1
      if ((fl & 3) !== 2) {
        ra = d.p
        skip()
      }
      acc[k++] = { op: OPS[fl & 3], key, path: acc, s: store, g: 0, ra, pa, po: null, r: null, p: null }
    }
    return k
  },
  "+ into a Map by key (data's pending)"(n, acc) {
    const m = new Map()
    d.p = 0
    while (d.p < n) {
      const fl = u[d.p++]
      const key = d.str(d.varint())
      d.varint()
      if (fl & 8) continue
      let pa = -1
      if (fl & 4) {
        pa = d.p
        skip()
      }
      let ra = -1
      if ((fl & 3) !== 2) {
        ra = d.p
        skip()
      }
      const prior = m.get(key)
      m.set(key, { op: OPS[fl & 3], key, path: acc, s: store, g: 0, ra, pa, po: prior ?? null, r: null, p: null })
    }
    return m.size
  },
  "the baseline's tell(): + one data commit"(n) {
    return store.tell(node, one, n, null)
  },
}

const leanRungs = {
  'lean notices: the copy in alone'() {
    return 0
  },
  'lean notices, walk: flags, key length, version'(n) {
    let c = 0
    d.p = 0
    while (d.p < n) {
      d.p++
      skip()
      d.varint()
      c++
    }
    return c
  },
  'lean notices, tellLean() with nothing listening'(n) {
    return store.tellLean(node, one, n, 256, null)
  },
}

function time(name, fn, bufs) {
  const acc = new Array(512)
  let sink = 0
  const run = () => {
    for (const b of bufs) {
      one.set(b, 0)
      sink += fn(b.length, acc)
    }
  }
  // Two passes to warm up, then five timed.
  run()
  run()
  const t0 = performance.now()
  const passes = 5
  for (let pass = 0; pass < passes; pass++) run()
  const us = ((performance.now() - t0) * 1000) / (passes * bufs.length)
  return { name, usPerBatch: +us.toFixed(2), sink }
}

const out = []
for (const [name, fn] of Object.entries(rungs)) out.push(time(name, fn, full))
for (const [name, fn] of Object.entries(leanRungs)) out.push(time(name, fn, lean))
const bytes = (bs) => Math.round(bs.reduce((a, b) => a + b.length, 0) / bs.length)
console.log(JSON.stringify({ probe: 'p4-perf-main', mode: 'tellparts', rows, batches: nbat, node: process.version, bytesPerBatch: { full: bytes(full), lean: bytes(lean) }, rungs: out.map(({ name, usPerBatch }) => ({ name, usPerBatch })) }))
