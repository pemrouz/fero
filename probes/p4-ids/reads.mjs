// What a read by a row's key costs, when rows are named by id.
//
// In form a, data's rows stay keyed by their strings, so a read by key is
// data 4's read as it is. In form b, data's rows are keyed by the id, so a
// read by the user's key first finds the id in the id table, then the row by
// index. This times data's own read of a row (`get` on the source), random
// rows, at 10,000 and 1,000,000 rows, five ways:
//   key       store a: the key held, the same string object the row was written with
//   key-new   store a: the key a new string each read, as one that came in a message
//   id-key    store b: the key held, then the id table, then the row by index
//   id-new    store b: the key a new string, then the id table, then the row by index
//   id        store b: the id held, as a handle that kept it would; the row by index
//
//   node reads.mjs <way> <rows> [run]    1 s warm-up, then 3 s counted; prints one JSON line
//
// The keys and ids to read are made before each timed block of 4,096 reads,
// outside the window, so each new string is new to the read that uses it.
// Not part of P4's reading: a part of what form b would change, on its own.

import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import { dataDir } from '../p4/p4.mjs'

const WAYS = ['key', 'key-new', 'id-key', 'id-new', 'id']
const [way, rowsArg, runArg] = process.argv.slice(2)
const rows = Number(rowsArg)
if (!WAYS.includes(way) || !(rows > 0)) {
  console.error('usage: node reads.mjs key|key-new|id-key|id-new|id <rows> [run]')
  process.exit(2)
}
const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
const { Store } = await import(pathToFileURL(join(dataDir(), 'kernel', 'store.ts')).href)
const row0 = (i) => ({ name: 'user', n: i, tags: ['a', 'b'] })
const keys = new Array(rows)
for (let i = 0; i < rows; i++) keys[i] = 'u' + i
let src
let ids = null
if (way === 'key' || way === 'key-new') {
  const init = {}
  for (let i = 0; i < rows; i++) init[keys[i]] = row0(i)
  src = D.$(init)
} else {
  const arr = new Array(rows)
  for (let i = 0; i < rows; i++) arr[i] = row0(i)
  src = D.$({})
  src[D.node].store = Store.adoptArray(arr)
  ids = new Map()
  for (let i = 0; i < rows; i++) ids.set(keys[i], i)
}
const node = src[D.node]

// A new string with the key's characters, made as P4's decoder makes one.
const fresh = (s) => (s.length === 7 ? String.fromCharCode(s.charCodeAt(0), s.charCodeAt(1), s.charCodeAt(2), s.charCodeAt(3), s.charCodeAt(4), s.charCodeAt(5), s.charCodeAt(6)) : String.fromCharCode(...Array.from(s, (c) => c.charCodeAt(0))))

const N = 4096
const ks = new Array(N)
const is = new Int32Array(N)
let x = 0x9e3779b9
const make = () => {
  for (let j = 0; j < N; j++) {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    const i = (x >>> 0) % rows
    is[j] = i
    ks[j] = way === 'key-new' || way === 'id-new' ? fresh(keys[i]) : keys[i]
  }
}
let sink = 0
const block = () => {
  let s = 0
  if (way === 'key' || way === 'key-new') for (let j = 0; j < N; j++) s += node.get(ks[j]).n
  else if (way === 'id') for (let j = 0; j < N; j++) s += node.get(is[j]).n
  else for (let j = 0; j < N; j++) s += node.get(ids.get(ks[j])).n
  sink += s
}
const go = async (ms) => {
  let t = 0
  let n = 0
  const t0 = performance.now()
  while (performance.now() - t0 < ms) {
    for (let k = 0; k < 16; k++) {
      make()
      const a = performance.now()
      block()
      t += performance.now() - a
      n += N
    }
    await new Promise((r) => setImmediate(r))
  }
  return { t, n }
}
await go(1000)
const { t, n } = await go(3000)
console.log(JSON.stringify({ probe: 'p4-ids', mode: 'reads', way, rows, run: Number(runArg ?? 0), node: process.version, reads: n, nsPerRead: +((t * 1e6) / n).toFixed(1), sink: sink % 1000 }))
