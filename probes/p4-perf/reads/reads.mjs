// Probe P4-perf, reads: what a read of a row costs on a server whose rows are
// held as bytes in Rust (V5-42), each way, against data 4 on object rows.
//
//   node reads.mjs make  <addon> <shape> <rows> <maker> [run]
//       Making rows from bytes already in JavaScript (no crossing), in a
//       random order: ns a row. Shapes: row (the probe's row), strings (ten
//       short text fields, no two rows alike), big (a row of about 2 KB).
//       Makers: full (P4's lean decoder: the baseline), shape (way 4b),
//       keeptext (way 4b keeping short text values too), proj (way 2: one
//       field), lazy and proxy (way 3), json (way 4: JSON.parse).
//       Each is timed four ways: the rows kept (as a cache keeps them); the
//       rows dropped; dropped after reading one field; dropped after reading
//       every field.
//   node reads.mjs read  <addon> <rows> <form> [run]
//       A read by key through data's own `get`, in a random order: a first
//       read of each row, then a read again in another order. At 10,000 rows
//       every row 20 times over (each pass reads each row once first and
//       then again); at 1,000,000 rows 200,000 rows, one pass, as P4-bytes
//       read it. Forms: obj (data 4's own object rows, keyed by text), objid
//       (data 4's array store by number id, form A-R's), and the byte store
//       with each way (see FORMS).
//   node --expose-gc reads.mjs mem <addon> <rows> <form>
//       The heap a kept row costs: the heap after full collections, with
//       200,000 rows read (all rows at 10,000), less the heap before.
//
// Each prints one JSON line. DATA_DIR names the data checkout.

import { createRequire } from 'node:module'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import { dataDir } from '../../p4/p4.mjs'
import { In, Out } from './codec.mjs'
import { Lazy, Shaped, fromJson, projector, toJson } from './make.mjs'
import { install } from './backing.mjs'

const round = (x, d = 1) => +x.toFixed(d)
const row0 = (n) => ({ name: 'user', n, tags: ['a', 'b'] })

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

// ── shapes ────────────────────────────────────────────────────────────────

function word(i, k) {
  // Short text, no two rows alike: 4 to 7 characters.
  return ((i * 2654435761 + k * 40503) >>> 0).toString(36).slice(0, 4 + ((i + k) % 4))
}
const LOREM = 'the quick brown fox jumps over the lazy dog and keeps running across the field '
const SHAPES = {
  row: { make: (i) => row0((i * 2654435761) & 0xfffff), names: ['name', 'n', 'tags'], one: 'n' },
  strings: {
    make: (i) => ({
      id: 'r' + i, first: word(i, 1), last: word(i, 2), city: word(i, 3), country: word(i, 4), team: word(i, 5),
      role: word(i, 6), plan: word(i, 7), color: word(i, 8), code: word(i, 9), n: i & 0xfffff, score: (i % 1000) / 8,
    }),
    names: ['id', 'first', 'last', 'city', 'country', 'team', 'role', 'plan', 'color', 'code', 'n', 'score'],
    one: 'n',
  },
  big: {
    make: (i) => ({
      id: 'r' + i, title: LOREM.slice(0, 40) + i, body: (LOREM.repeat(24) + i).slice(i % 7), n: i & 0xfffff,
      score: (i % 1000) / 8, tags: ['alpha', 'beta', 'gamma', word(i, 1), word(i, 2)],
    }),
    names: ['id', 'title', 'body', 'n', 'score', 'tags'],
    one: 'n',
  },
}

function touchAll(row, names) {
  let acc = 0
  for (let i = 0; i < names.length; i++) {
    const v = row[names[i]]
    acc += typeof v === 'string' ? v.length : typeof v === 'number' ? 1 : Array.isArray(v) ? v.length : 0
  }
  return acc
}

// ── make: rows from bytes already in JavaScript ───────────────────────────

function arena(shape, rows) {
  const S = SHAPES[shape]
  const o = new Out(64 << 20)
  let tagged = new Uint8Array(rows * 48)
  let tp = 0
  const toff = new Int32Array(rows + 1)
  const parts = []
  let jlen = 0
  const joff = new Int32Array(rows + 1)
  const flagged = new Uint8Array(rows)
  for (let i = 0; i < rows; i++) {
    const v = S.make(i)
    o.p = 0
    o.value(v)
    if (tp + o.p > tagged.length) {
      const t2 = new Uint8Array(Math.max(tagged.length * 2, tp + o.p))
      t2.set(tagged.subarray(0, tp))
      tagged = t2
    }
    tagged.set(o.u8.subarray(0, o.p), tp)
    toff[i] = tp
    tp += o.p
    const [text, fl] = toJson(v)
    flagged[i] = fl ? 1 : 0
    parts.push(text)
    joff[i] = jlen
    jlen += Buffer.byteLength(text)
  }
  toff[rows] = tp
  joff[rows] = jlen
  const json = Buffer.from(parts.join(''), 'utf8')
  let ascii = true
  for (let i = 0; i < json.length; i++) if (json[i] >= 0x80) { ascii = false; break }
  return { tagged: tagged.subarray(0, tp), toff, json, joff, flagged, ascii, bytesTagged: tp, bytesJson: jlen }
}

function maker(kind, A, S) {
  const t = A.tagged
  const off = A.toff
  switch (kind) {
    case 'full': {
      const d = new In(t)
      return (i) => {
        d.p = off[i]
        return d.value()
      }
    }
    case 'shape':
    case 'keeptext': {
      const d = new Shaped(t, { keepTexts: kind === 'keeptext' })
      return (i) => {
        d.p = off[i]
        return d.value()
      }
    }
    case 'proj': {
      const d = new Shaped(t)
      const pr = projector([S.one])
      return (i) => {
        d.p = off[i]
        return pr(d)
      }
    }
    case 'lazy':
    case 'proxy': {
      const lz = new Lazy(t, kind === 'proxy')
      return (i) => lz.make(off[i], off[i + 1] - off[i])
    }
    case 'json': {
      const j = A.json
      const jo = A.joff
      const fl = A.flagged
      const ascii = A.ascii
      return (i) => fromJson(j, jo[i], jo[i + 1] - jo[i], ascii, fl[i] === 1)
    }
  }
  throw new Error(`p4-perf-reads: unknown maker ${kind}`)
}

function makeBench(shape, rows, kind, run) {
  const S = SHAPES[shape]
  const A = arena(shape, rows)
  const mk = maker(kind, A, S)
  // Check against the baseline decoder: every field equal.
  const base = maker('full', A, S)
  for (let i = 0; i < Math.min(rows, 2000); i++) {
    const a = JSON.stringify(S.names.map((k) => base(i)[k]))
    const b = JSON.stringify(S.names.map((k) => mk(i)[k]))
    if (kind !== 'proj' && a !== b) throw new Error(`p4-perf-reads: ${kind} made row ${i} differently: ${b} against ${a}`)
    if (kind === 'proj' && JSON.stringify(mk(i)[S.one]) !== JSON.stringify(base(i)[S.one])) throw new Error(`p4-perf-reads: proj row ${i}`)
  }
  // 1,000,000 rows made a timing: at 10,000 rows 100 passes, else one. Each
  // timing runs twice and the second is kept, so the code is warm.
  const passes = Math.max(1, Math.round(1_000_000 / rows))
  const ord = order(rows, 0x5eed + run)
  const names = S.names
  const one = S.one
  let sink = 0
  const out = {}
  for (const op of ['kept', 'dropped', 'one', 'all']) {
    for (let twice = 0; twice < 2; twice++) {
      let kept = op === 'kept' ? new Array(rows) : null
      const t0 = performance.now()
      for (let p = 0; p < passes; p++) for (let j = 0; j < rows; j++) {
        const i = ord[j]
        const r = mk(i)
        if (op === 'kept') kept[i] = r
        else if (op === 'one') sink += r[one] | 0
        else if (op === 'all') sink += touchAll(r, names)
        else sink += r === undefined ? 1 : 0
      }
      out[op] = round(((performance.now() - t0) * 1e6) / (rows * passes))
      if (kept !== null) sink += kept.length
      kept = null
      if (globalThis.gc) globalThis.gc()
    }
  }
  return {
    probe: 'p4-perf-reads', mode: 'make', shape, rows, maker: kind, run,
    bytesARow: { tagged: round(A.bytesTagged / rows), json: round(A.bytesJson / rows) },
    nsARow: out, sink: sink % 7,
  }
}

// ── read: by key, through data's get ──────────────────────────────────────

// The byte store's forms: [cache, make, more opts].
const FORMS = {
  none: { cache: 'none', make: 'full' }, // the baseline as P4-rust-judge read it
  key: { cache: 'key', make: 'full' }, // P4-bytes's cache by key
  id: { cache: 'id', make: 'full' }, // way 1
  shape: { cache: 'none', make: 'shape' }, // way 4b
  proj: { cache: 'none', make: 'proj' }, // way 2, made in JavaScript
  rustproj: { cache: 'none', make: 'proj', rustProj: true }, // way 2, cut in Rust
  lazy: { cache: 'none', make: 'lazy' }, // way 3
  proxy: { cache: 'none', make: 'proxy' }, // way 3 behind a Proxy
  bound: { cache: 'none', make: 'full', bound: true }, // the crossing with its buffers bound once
  'key+bound': { cache: 'key', make: 'full', bound: true },
  'id+shape': { cache: 'id', make: 'shape' },
  'id+proj': { cache: 'id', make: 'proj' },
  'id+lazy': { cache: 'id', make: 'lazy' },
  'key+shape': { cache: 'key', make: 'shape' },
  // The reader holds the row's slot (data keyed by slot number, +ids in rd.mjs).
  slot: { cache: 'none', make: 'full', ids: true, bySlot: true },
  'slot+id': { cache: 'id', make: 'full', ids: true, bySlot: true },
  'slot+id+proj': { cache: 'id', make: 'proj', ids: true, bySlot: true },
}

async function setupRead(addonPath, rows, form) {
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  if (form === 'obj') {
    // data 4's own source of object rows, keyed by text (adopted object).
    const o = {}
    for (let i = 0; i < rows; i++) o[keys[i]] = row0(i)
    const h = D.$(o)
    const node = h[D.node]
    return { node, keys, get: (k) => node.get(k) }
  }
  if (form === 'objid') {
    // data 4's array store, found by number id (form A-R's, p4-ids form b).
    const { Store } = await import(pathToFileURL(join(dataDir(), 'kernel', 'store.ts')).href)
    const arr = new Array(rows)
    for (let i = 0; i < rows; i++) arr[i] = row0(i)
    const h = D.$({})
    h[D.node].store = Store.adoptArray(arr)
    const node = h[D.node]
    const ids = new Array(rows)
    for (let i = 0; i < rows; i++) ids[i] = i
    return { node, keys: ids, get: (k) => node.get(k) }
  }
  const f = FORMS[form]
  if (f === undefined) throw new Error(`p4-perf-reads: unknown read form ${form}`)
  const addon = createRequire(import.meta.url)(addonPath)
  addon.setup(rows, 1, 0, 0, 16)
  const { node, store } = install(D, addon, { ...f, rows })
  if (f.bySlot) {
    const ids = new Array(rows)
    for (let i = 0; i < rows; i++) ids[i] = i
    return { node, keys: ids, store, get: (k) => node.get(k) }
  }
  return { node, keys, store, get: (k) => node.get(k) }
}

async function readBench(addonPath, rows, form, run) {
  const ctx = await setupRead(addonPath, rows, form)
  const { keys, get } = ctx
  const n = rows <= 10_000 ? rows : 200_000
  const passes = rows <= 10_000 ? 20 : 1
  const clear = () => ctx.store?.clearCaches()
  // Check: each row as data's own would give it.
  for (let i = 0; i < Math.min(rows, 1000); i++) {
    const r = get(keys[i])
    if (r === undefined || r.n !== i) throw new Error(`p4-perf-reads: ${form} read row ${i} as ${JSON.stringify(r)}`)
    if (!form.includes('proj') && (r.name !== 'user' || r.tags[1] !== 'b')) throw new Error(`p4-perf-reads: ${form} read row ${i} wrong`)
  }
  // The rows read: at 10,000 all; at a million the first 200,000 of a random
  // order, read first in that order, then again in another order of them.
  const o1 = order(rows, 0x1234 + run)
  const sel = o1.subarray(0, n)
  const o2 = Uint32Array.from(order(n, 0x4321 + run), (j) => sel[j])
  let sink = 0
  // Warm-up: at a million rows on 20,000 rows not read later; at 10,000 one
  // whole pass. Then every cache is emptied, so first reads stay first.
  if (rows > 10_000) for (let j = rows - 20_000; j < rows; j++) sink += get(keys[o1[j]]).n
  else for (let j = 0; j < n; j++) sink += get(keys[sel[j]]).n + get(keys[o2[j]]).n
  clear()
  let first = 0
  let again = 0
  for (let p = 0; p < passes; p++) {
    const t0 = performance.now()
    for (let j = 0; j < n; j++) sink += get(keys[sel[j]]).n
    const t1 = performance.now()
    for (let j = 0; j < n; j++) sink += get(keys[o2[j]]).n
    const t2 = performance.now()
    first += t1 - t0
    again += t2 - t1
    if (p + 1 < passes) clear()
  }
  const res = {
    probe: 'p4-perf-reads', mode: 'read', rows, form, run, reads: n * passes,
    nsARead: { first: round((first * 1e6) / (n * passes)), again: round((again * 1e6) / (n * passes)) },
  }
  // A key that is not there: the crossing and the lookup alone.
  if (ctx.store && typeof keys[0] === 'string') {
    const miss = new Array(1000)
    for (let j = 0; j < 1000; j++) miss[j] = 'x' + j
    const t = performance.now()
    for (let j = 0; j < 100_000; j++) if (get(miss[j % 1000]) === undefined) sink++
    res.nsARead.missing = round(((performance.now() - t) * 1e6) / 100_000)
  }
  // Way 1: a read by slot, when the reader holds the slot (no crossing) and
  // the row is kept.
  if (ctx.store?.byId) {
    const s = ctx.store
    res.hits = s.hits
    for (let j = 0; j < n; j++) sink += s.getSlot(o2[j]).n // warm the code
    const t = performance.now()
    for (let p = 0; p < passes; p++) for (let j = 0; j < n; j++) sink += s.getSlot(o2[j]).n
    res.nsARead.bySlotKept = round(((performance.now() - t) * 1e6) / (n * passes))
  }
  res.sink = sink % 7
  return res
}

// ── mem: the heap a kept row costs ────────────────────────────────────────

async function memBench(addonPath, rows, form) {
  const gc = globalThis.gc
  if (!gc) throw new Error('p4-perf-reads: mem needs --expose-gc')
  const n = rows <= 10_000 ? rows : 200_000
  const heap = () => {
    for (let i = 0; i < 4; i++) gc()
    return process.memoryUsage().heapUsed
  }
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  void D
  const h0 = heap()
  const ctx = await setupRead(addonPath, rows, form)
  const h1 = heap()
  const o = order(rows, 0xabc)
  let sink = 0
  for (let j = 0; j < n; j++) sink += ctx.get(ctx.keys[o[j]]).n
  const h2 = heap()
  const keep = [ctx]
  const r = {
    probe: 'p4-perf-reads', mode: 'mem', rows, form, read: n,
    heapSetupMB: round((h1 - h0) / 1e6, 1),
    heapPerReadRow: round((h2 - h1) / n, 1),
    heapPerRowAll: round((h2 - h0) / rows, 1),
    columnsMB: ctx.store ? round(ctx.store.columnBytes() / 1e6, 1) : 0,
    rssMB: round(process.memoryUsage().rss / 1e6, 1),
    sink: sink % 7 + keep.length,
  }
  return r
}

// ── main ──────────────────────────────────────────────────────────────────

const [mode, addonPath, ...rest] = process.argv.slice(2)
let out
if (mode === 'make') out = makeBench(rest[0], Number(rest[1]), rest[2], Number(rest[3] ?? 1))
else if (mode === 'read') out = await readBench(addonPath, Number(rest[0]), rest[1], Number(rest[2] ?? 1))
else if (mode === 'mem') out = await memBench(addonPath, Number(rest[0]), rest[1])
else {
  console.error('usage: node reads.mjs make|read|mem <addon> ...')
  process.exit(2)
}
console.log(JSON.stringify(out))
