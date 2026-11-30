// Probe P4-perf, values: the four forms of SHAPES question 2, checked and
// timed. The reading is in README.md, fixed before the run.
//
//   node --expose-gc values.mjs <addon> check [plant]
//   node --expose-gc values.mjs <addon> time <path> <form> <shape> <rows> <run>
//
// Paths: rust (P1 and P2, every shape of one comparison: K for R, F and N; U
// for Fu), p3, p4, p5, p6. Forms: K1U1 (the draft), K2U1, K1U2. Each time run
// prints one JSON line. DATA_DIR names a checkout of data 5.

import { createRequire } from 'node:module'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import { isDeepStrictEqual } from 'node:util'
import * as V from './forms.mjs'

const [addonPath, mode, ...rest] = process.argv.slice(2)
if (!addonPath || !mode) {
  console.error('usage: node values.mjs <addon> check [plant] | time <path> <form> <shape> <rows> <run>')
  process.exit(2)
}
const addon = createRequire(import.meta.url)(addonPath)
const GC = globalThis.gc ?? (() => {})
const r1 = (x) => +x.toFixed(1)
const data = () => import(pathToFileURL(join(process.env.DATA_DIR ?? '', 'api', 'index.ts')).href)

// A fixed random order of 0..n-1 (xorshift).
function shuffle(n, seed) {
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

// Values for ops in an order: op j gets values[order[j]].
function encodeFor(form, values, order) {
  const picked = new Array(order.length)
  for (let j = 0; j < order.length; j++) picked[j] = values[order[j]]
  return V.encodeAll(form, picked)
}

// ── P1 and P2: Rust ─────────────────────────────────────────────────────────

const OP = { whole: 1, set: 2, remove: 3, equals: 4, check: 5 }

function rust(form, shapes, n) {
  const bits = V.FORMS[form]
  const warm = 1
  const passes = n <= 10_000 ? 100 : 3
  const order = shuffle(n, 0x51ed)
  const spec = new Float64Array(5)
  const out = new Float64Array(5)
  const none = V.pathBytes([])
  const cases = {}
  const counts = {}
  const run = (name, op, enc, path, restore, want) => {
    spec.set([op, bits, warm, passes, restore ? 1 : 0])
    GC()
    addon.vrun(spec, enc.bytes, enc.offs, path, order, out)
    const [ns, ops, yes, no, refused] = out
    if (refused !== 0 || (want === 'yes' && yes !== ops) || (want === 'no' && no !== ops))
      throw new Error(`p4-perf-values: ${name} gave yes ${yes}, no ${no}, refused ${refused} of ${ops}`)
    cases[name] = r1(ns / ops)
    counts[name] = { ops, yes, no }
  }
  const ints = (base) => {
    const v = new Array(n)
    for (let i = 0; i < n; i++) v[i] = i + base
    return v
  }
  for (const shape of shapes) {
    const S = V.SHAPES[shape]
    for (const k of shape === 'Fu' ? [1] : [1, 4]) {
      const stored = V.encodeAll(form, V.rows(shape, n, k))
      addon.vload(stored.bytes, stored.offs)
      const whole = encodeFor(form, V.rows(shape, n, k, 1), order)
      run(`p1:${shape}:o${k}:whole`, OP.whole, whole, none, true, 'yes')
      run(`p1check:${shape}:o${k}`, OP.check, whole, none, false, 'yes')
      if (S.set) run(`p1:${shape}:o${k}:set`, OP.set, encodeFor(form, ints(7), order), V.pathBytes(S.set), true, 'yes')
      if (S.add) run(`p1:${shape}:o${k}:add`, OP.set, encodeFor(form, ints(3), order), V.pathBytes(S.add), true, 'yes')
      if (S.undef) {
        const p = V.pathBytes(S.undef)
        if (form === 'K1U2') run(`p1:${shape}:o${k}:undef`, OP.remove, encodeFor(form, new Array(n).fill(null), order), p, true, 'yes')
        else run(`p1:${shape}:o${k}:undef`, OP.set, encodeFor(form, new Array(n).fill(undefined), order), p, true, 'yes')
      }
    }
    // P2: the rows in their first key order, against values made four ways.
    const stored = V.encodeAll(form, V.rowsIn(shape, n, 0))
    addon.vload(stored.bytes, stored.offs)
    const guards = shape === 'Fu'
      ? [['eq-same', 0, 0, 'yes'], ['differ-same', 0, 1, 'no']]
      : [['eq-same', 0, 0, 'yes'], ['eq-other', 1, 0, 'yes'], ['differ-same', 0, 1, 'no'], ['differ-other', 1, 1, 'no']]
    for (const [name, which, dn, want] of guards) {
      run(`p2:${shape}:${name}`, OP.equals, encodeFor(form, V.rowsIn(shape, n, which, dn), order), none, false, want)
    }
  }
  return { cases, counts }
}

// ── P3: a server read, bytes to a frozen object ─────────────────────────────

function p3(form, shape, n) {
  const ks = shape === 'Fu' ? [1] : shape === 'R' ? [1, 2, 4, 6] : [1, 2, 4, 8]
  const order = shuffle(n, 0x3e3d)
  const warm = n <= 10_000 ? 2 : 1
  const passes = n <= 10_000 ? 100 : 3
  const cases = {}
  const bytes = {}
  const made = {}
  let sink = 0
  for (const k of ks) {
    const enc = V.encodeAll(form, V.rows(shape, n, k))
    const offs = enc.offs
    const d = V.decoder(enc.bytes, true)
    // Checked once: each row comes back as written, frozen.
    d.p = offs[1]
    const r = d.value()
    if (!Object.isFrozen(r) || r.n !== 1) throw new Error(`p4-perf-values: p3 read ${JSON.stringify(r)}`)
    let t = 0
    for (let pass = 0; pass < warm + passes; pass++) {
      GC()
      const t0 = performance.now()
      for (let j = 0; j < n; j++) {
        d.p = offs[order[j]]
        sink += d.value().n
      }
      if (pass >= warm) t += performance.now() - t0
    }
    cases[`p3:${shape}:o${k}`] = r1((t * 1e6) / (n * passes))
    bytes[`${shape}:o${k}`] = r1(enc.bytes.length / n)
    made[`${shape}:o${k}`] = d.made
  }
  return { cases, bytes, made, sink: sink % 7 }
}

// ── P4: a client's fold through data 5's lane ──────────────────────────────

let version = 1

async function p4(form, shape, n) {
  const D = await data()
  const S = V.SHAPES[shape]
  const B = 256
  const big = n > 10_000
  const per = big ? 1024 * B : Math.floor(n / B) * B
  const warm = 2
  const passes = big ? 3 : 10
  const cases = {}
  const counts = {}
  for (const k of shape === 'Fu' ? [1] : [1, 4]) {
    const enc = V.encodeAll(form, V.rows(shape, n, k))
    const cd = V.decoder(enc.bytes, false)
    const o = {}
    for (let i = 0; i < n; i++) {
      cd.p = enc.offs[i]
      o[V.keyOf(i)] = cd.value()
    }
    const h = D.$(o)
    const node = h[D.node]
    const lane = D.lane(h)
    const sel = shuffle(n, 0x4a11 + k).subarray(0, per)
    const keys = Array.from(sel, V.keyOf)
    const ops = S.undef ? ['whole', 'undef'] : ['whole', 'set', 'add']
    // One pass of records for `op`, built before it is timed.
    const build = (op, pass) => {
      const recs = new Array(per)
      if (op === 'whole') {
        const vals = V.encodeAll(form, V.rowsAt(shape, sel, k, 1 + pass))
        const d = V.decoder(vals.bytes, false)
        for (let j = 0; j < per; j++) {
          d.p = vals.offs[j]
          recs[j] = { type: 0, key: [keys[j]], value: d.value() }
        }
      } else if (op === 'set') {
        for (let j = 0; j < per; j++) recs[j] = V.fieldRec(form, node, [keys[j], ...S.set], sel[j] + 1000 + pass)
      } else if (op === 'add') {
        for (let j = 0; j < per; j++) recs[j] = V.fieldRec(form, node, [keys[j], ...S.add], pass)
      } else if (form === 'K1U2') {
        for (let j = 0; j < per; j++) recs[j] = { type: 2, key: [keys[j], ...S.undef] }
      } else {
        for (let j = 0; j < per; j++) recs[j] = V.fieldRec(form, node, [keys[j], ...S.undef], undefined)
      }
      const batches = []
      for (let b = 0; b < per; b += B) {
        const vers = new Float64Array(B)
        for (let j = 0; j < B; j++) vers[j] = version++
        batches.push([recs.slice(b, b + B), vers])
      }
      return batches
    }
    // What an `add` or `undef` pass changed is put back, untimed.
    const undo = (op) => {
      for (let b = 0; b < per; b += B) {
        const recs = []
        const vers = new Float64Array(Math.min(B, per - b))
        for (let j = b; j < b + vers.length; j++) {
          recs.push(op === 'add' ? { type: 2, key: [keys[j], ...S.add] } : { type: 0, key: [keys[j], ...S.undef], value: 'Paris' })
          vers[j - b] = version++
        }
        lane(recs, vers)
      }
    }
    for (const op of ops) {
      let t = 0
      let applied = 0
      for (let pass = 0; pass < warm + passes; pass++) {
        const batches = build(op, pass)
        GC()
        const t0 = performance.now()
        for (let b = 0; b < batches.length; b++) applied += lane(batches[b][0], batches[b][1]).applied
        const dt = performance.now() - t0
        if (pass >= warm) t += dt
        if (op === 'add' || op === 'undef') undo(op)
      }
      cases[`p4:${shape}:o${k}:${op}`] = r1((t * 1e6) / (per * passes))
      counts[`p4:${shape}:o${k}:${op}`] = { records: per * (warm + passes), applied }
    }
    // Checked once: a row read back has the form's key order.
    const row = node.get(keys[0])
    counts[`p4:${shape}:o${k}:keys`] = Object.keys(row).join(',')
  }
  return { cases, counts }
}

// ── P5: a view's function for each row ─────────────────────────────────────

let made = 0
// A function of its own for each case: the comment makes its source new, so
// it shares no feedback with another case's.
function fresh(kind) {
  const body = kind === 'filter'
    ? 'const f = (r) => r.n % 7 === 0\nlet c = 0\nfor (let i = 0; i < rows.length; i++) if (f(rows[i])) c++\nreturn c'
    : 'const g = (a, r) => a + r.n\nlet s = 0\nfor (let i = 0; i < rows.length; i++) s = g(s, rows[i])\nreturn s'
  return new Function('rows', `// case ${++made} ${process.hrtime.bigint()}\n${body}`)
}

function p5(form, shape, n) {
  const warm = 3
  const passes = n <= 10_000 ? 1000 : 20
  const cases = {}
  const shapes = {}
  const sets = shape === 'Fu' ? [['mix', null]] : [[1, 1], [4, 4], [8, 8]]
  for (const [name, k] of sets) {
    let values
    if (k === null) {
      const a = V.rows('Fu', n, 1)
      const b = V.rows('Fo', n, 1)
      values = a.map((r, i) => (i % 2 === 0 ? r : b[i]))
    } else values = V.rows(shape, n, k)
    const enc = V.encodeAll(form, values)
    for (const src of ['server', 'client']) {
      const d = V.decoder(enc.bytes, src === 'server')
      const rows = new Array(n)
      for (let i = 0; i < n; i++) {
        d.p = enc.offs[i]
        rows[i] = d.value()
      }
      shapes[`${shape}:o${name}:${src}`] = new Set(rows.map((r) => Object.keys(r).join(','))).size
      for (const kind of ['filter', 'sum']) {
        const f = fresh(kind)
        for (let i = 0; i < warm; i++) f(rows)
        const t0 = performance.now()
        for (let i = 0; i < passes; i++) f(rows)
        const t = performance.now() - t0
        cases[`p5:${shape}:o${name}:${kind}:${src}`] = +((t * 1e6) / (n * passes)).toFixed(2)
      }
    }
  }
  return { cases, shapes }
}

// ── P6: the encode of a write's value ──────────────────────────────────────

function p6(form, shape) {
  const warm = 20
  const passes = 100
  const cases = {}
  const bytes = {}
  for (const k of shape === 'Fu' ? [1] : [1, 4]) {
    const pool = V.rows(shape, 10_000, k)
    const out = V.encoder(form, 1 << 16)
    let total = 0
    for (let i = 0; i < warm; i++) {
      for (let j = 0; j < pool.length; j++) {
        out.p = 0
        out.value(pool[j])
      }
    }
    GC()
    const t0 = performance.now()
    for (let i = 0; i < passes; i++) {
      for (let j = 0; j < pool.length; j++) {
        out.p = 0
        out.value(pool[j])
        total += out.p
      }
    }
    const t = performance.now() - t0
    cases[`p6:${shape}:o${k}`] = r1((t * 1e6) / (pool.length * passes))
    bytes[`${shape}:o${k}`] = r1(total / (pool.length * passes))
  }
  return { cases, bytes }
}

// ── the checks ─────────────────────────────────────────────────────────────

// The same value, key order included, at every level.
function same(a, b) {
  if (Object.is(a, b)) return true
  if (a instanceof Uint8Array || b instanceof Uint8Array)
    return a instanceof Uint8Array && b instanceof Uint8Array && a.length === b.length && a.every((x, i) => x === b[i])
  if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object') return false
  if (Array.isArray(a) !== Array.isArray(b)) return false
  const ka = Object.keys(a)
  const kb = Object.keys(b)
  if (ka.length !== kb.length || ka.some((k, i) => k !== kb[i])) return false
  return ka.every((k) => same(a[k], b[k]))
}

// How the form gives a value back: K2 sorts keys, U2 drops fields that hold
// `undefined`.
function norm(v, form) {
  if (v === null || typeof v !== 'object' || v instanceof Uint8Array) return v
  if (Array.isArray(v)) return v.map((x) => norm(x, form))
  let ks = Object.keys(v)
  if (form === 'K2U1') ks = ks.slice().sort()
  const o = {}
  for (const k of ks) {
    if (form === 'K1U2' && v[k] === undefined) continue
    o[k] = norm(v[k], form)
  }
  return o
}

const KINDS = () => {
  let deep = 1
  for (let i = 0; i < 59; i++) deep = [deep]
  return [
    null, undefined, false, true, 0, 1, -1, 2 ** 31 - 1, -(2 ** 31), 2 ** 31, -(2 ** 31) - 1, -0, NaN, Infinity, -Infinity, 0.5, -1e300,
    '', 'a', 'x'.repeat(200), 'héllo wörld', '日本語', 'emoji 😀',
    {}, { a: 1 }, { b: 2, a: 1, c: { z: 1, y: [1, { q: 2, p: 1 }] } }, { 10: 'x', 2: 'y', b: 1, a: 2 }, { é: 1, e: 2, ü: 3 },
    { a: undefined, b: 1 }, { n: { m: undefined, k: 2 } },
    [], [1, [2, [3]]], [undefined, null, 1], [{ b: 1, a: 2 }],
    new Uint8Array([]), new Uint8Array([0, 1, 255]),
    { name: 'user', n: 5, tags: ['a', 'b'] }, deep,
  ]
}

// A seeded random source.
function rng(seed) {
  let x = seed >>> 0 || 1
  return (n) => {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    x >>>= 0
    return x % n
  }
}

const NAMES = ['a', 'b', 'c', 'n', 'm', 'z', 'name', 'tags', 'addr', '10', '2', '7', 'é', 'x1']
const SUB = ['x', 'y', 'm', 'zip', 'city']

function randValue(R, depth) {
  switch (R(depth < 2 ? 12 : 9)) {
    case 0: return R(100)
    case 1: return [2 ** 31 - 1, -(2 ** 31), 2 ** 31, -7, 300000][R(5)]
    case 2: return [0.5, -0, NaN, 1e21][R(4)]
    case 3: return ['', 'abc', 'Paris', 'ü'][R(4)]
    case 4: return R(2) === 0
    case 5: return null
    case 6: return undefined
    case 7: return new Uint8Array([R(256), R(256)])
    case 8: return 'u' + R(1000)
    case 9: return randObj(R, depth + 1)
    case 10: return Array.from({ length: R(3) }, () => randValue(R, depth + 1))
    default: return randObj(R, depth + 1)
  }
}

function randObj(R, depth) {
  const o = {}
  const n = R(6)
  for (let i = 0; i < n; i++) o[NAMES[R(NAMES.length)]] = randValue(R, depth)
  return o
}

// A copy of a value with every object's keys in another order.
function permute(v, R) {
  if (v === null || typeof v !== 'object' || v instanceof Uint8Array) return v
  if (Array.isArray(v)) return v.map((x) => permute(x, R))
  const ks = Object.keys(v)
  for (let i = ks.length - 1; i > 0; i--) {
    const j = R(i + 1)
    ;[ks[i], ks[j]] = [ks[j], ks[i]]
  }
  const o = {}
  for (const k of ks) o[k] = permute(v[k], R)
  return o
}

function roundTrip(form, plant) {
  const bits = V.FORMS[form]
  const enc = V.encoder(form, 1 << 16, plant === 'k2flat' ? { flat: true } : {})
  const bad = []
  for (const v of KINDS()) {
    enc.p = 0
    enc.value(v)
    const b = enc.u8.slice(0, enc.p)
    const legal = addon.vcheck(bits, b, b.length) === 1
    const back = V.decoder(b, false).value()
    if (!legal || !same(back, norm(v, form))) bad.push(`${String(v)} ${JSON.stringify(v)?.slice(0, 40)} (legal ${legal})`)
  }
  // Too deep is refused; each form refuses the other's bytes where they differ.
  let deep = 1
  for (let i = 0; i < 62; i++) deep = [deep]
  enc.p = 0
  enc.value(deep)
  if (addon.vcheck(bits, enc.u8, enc.p) !== 0) bad.push('nesting past 60 was not refused')
  const dup = Uint8Array.from([8, 2, 1, 97, 5, 2, 1, 97, 5, 4])
  if (addon.vcheck(bits, dup, dup.length) !== 0) bad.push('two equal keys were not refused')
  const ba = Uint8Array.from([8, 2, 1, 98, 5, 2, 1, 97, 5, 4]) // { b: 1, a: 2 }
  if (addon.vcheck(bits, ba, ba.length) !== (form === 'K2U1' ? 0 : 1)) bad.push('keys out of order: wrong answer')
  const und = Uint8Array.from([8, 1, 1, 97, 2]) // { a: undefined }
  if (addon.vcheck(bits, und, und.length) !== (form === 'K1U2' ? 0 : 1)) bad.push('a field of undefined: wrong answer')
  return bad
}

function equalsAgree(form) {
  const bits = V.FORMS[form]
  const R = rng(0xe0 + bits)
  const enc = V.encoder(form, 1 << 16)
  const bytes = (v) => {
    enc.p = 0
    enc.value(v)
    return enc.u8.slice(0, enc.p)
  }
  let n = 0
  let yes = 0
  const bad = []
  for (let i = 0; i < 4000; i++) {
    const a = randObj(R, 0)
    let b = permute(a, R)
    if (i % 2 === 1) {
      const ks = Object.keys(b)
      if (ks.length > 0 && R(3) > 0) b[ks[R(ks.length)]] = randValue(R, 1)
      else b[NAMES[R(NAMES.length)]] = R(5)
    }
    // Node's strict deep compare ignores key order and compares numbers as Object.is.
    const want = form === 'K1U2' ? isDeepStrictEqual(norm(a, form), norm(b, form)) : isDeepStrictEqual(a, b)
    const x = bytes(a)
    const y = bytes(b)
    const got = addon.veq(bits, x, x.length, y, y.length) === 1
    n++
    if (got) yes++
    if (got !== want) bad.push(`${JSON.stringify(a)} ${JSON.stringify(b)} got ${got}`)
  }
  return { n, yes, bad }
}

// NOTES 50: Rust's apply into bytes and the client's fold through the lane
// give the same row, key order included.
async function sameRow(form, plant, M = 300, rounds = 150, per = 32) {
  const D = await data()
  const bits = V.FORMS[form] | (plant === 'nolaw' ? 16 : 0)
  const R = rng(0x50 + V.FORMS[form])
  const enc = V.encoder(form, 1 << 16, plant === 'k2flat' ? { flat: true } : {})
  const bytes = (v) => {
    enc.p = 0
    enc.value(v)
    return enc.u8.slice(0, enc.p)
  }
  const back = (b) => V.decoder(b, false).value()
  // Rows small enough to leave room in their places (128 bytes) for writes.
  const small = () => {
    for (;;) {
      const v = randObj(R, 0)
      if (bytes(v).length <= 80) return v
    }
  }
  const init = V.encodeAll(form, Array.from({ length: M }, small), plant === 'k2flat' ? { flat: true } : {})
  addon.vload(init.bytes, init.offs)
  const o = {}
  for (let i = 0; i < M; i++) o[V.keyOf(i)] = back(init.bytes.slice(init.offs[i], init.offs[i + 1]))
  const h = D.$(o)
  const node = h[D.node]
  const lane = D.lane(h)
  const spec = new Float64Array(5)
  const out = new Float64Array(5)
  const one = new Uint32Array(1)
  const buf = new Uint8Array(256)
  const tally = { whole: 0, set: 0, add: 0, nested: 0, remove: 0, undef: 0, rustWrote: 0, rustNothing: 0, rebuilt: 0, tooBig: 0 }
  const bad = []
  // Applies one op in Rust. False when the row would outgrow its place: the
  // client then skips the op too. Any other refusal is a failure.
  const rust = (op, row, path, val) => {
    const vals = val ?? new Uint8Array(0)
    spec.set([op, bits, 0, 1, 0])
    one[0] = row
    addon.vrun(spec, vals, Uint32Array.from([0, vals.length]), V.pathBytes(path), one, out)
    if (out[4] !== 0) {
      if (val !== null && addon.vcheck(bits, vals, vals.length) !== 1) bad.push(`Rust refused op ${op} on row ${row} at ${path.join('.')}`)
      else tally.tooBig++
      return false
    }
    if (out[2] === 1) tally.rustWrote++
    else tally.rustNothing++
    return true
  }
  for (let round = 0; round < rounds; round++) {
    const recs = []
    const touched = new Set()
    for (let j = 0; j < per; j++) {
      const row = R(M)
      const key = V.keyOf(row)
      const cur = node.get(key)
      const fresh = !touched.has(row)
      touched.add(row)
      const pick = R(20)
      if (pick < 3) {
        const v = randObj(R, 0)
        const b = bytes(v)
        if (rust(OP.whole, row, [], b)) recs.push({ type: 0, key: [key], value: back(b) })
        tally.whole++
        continue
      }
      // A field write: to a key the row has, or a new one, at the top or
      // (on a row not yet touched in this batch, below a parent that is
      // absent, a plain object or a scalar) one level down.
      const ks = Object.keys(cur)
      let path
      if (pick < 9) path = [ks.length > 0 && R(2) === 0 ? ks[R(ks.length)] : NAMES[R(NAMES.length)]]
      else if (pick < 13 && fresh) {
        const top = NAMES[R(NAMES.length)]
        const p = cur[top]
        if (Array.isArray(p) || p instanceof Uint8Array) path = [top] // a write below these is the shape rule's (slice 4)
        else path = [top, SUB[R(SUB.length)]]
      } else if (pick < 16) {
        path = [ks.length > 0 ? ks[R(ks.length)] : 'a']
        const p = cur[path[0]]
        if (fresh && R(2) === 0 && p !== null && typeof p === 'object' && !Array.isArray(p) && !(p instanceof Uint8Array)) {
          const sub = Object.keys(p)
          path.push(sub.length > 0 ? sub[R(sub.length)] : 'x')
        }
        if (rust(OP.remove, row, path, null)) recs.push({ type: 2, key: [key, ...path] })
        tally.remove++
        continue
      } else path = [NAMES[R(NAMES.length)]]
      const v = pick >= 16 && pick < 18 ? undefined : randValue(R, path.length)
      if (v === undefined && form === 'K1U2') {
        if (rust(OP.remove, row, path, null)) recs.push({ type: 2, key: [key, ...path] })
        tally.undef++
        continue
      }
      const b = bytes(v)
      if (!rust(OP.set, row, path, b)) continue
      recs.push(V.fieldRec(form, node, [key, ...path], back(b), plant))
      if (v === undefined) tally.undef++
      else if (path.length > 1) tally.nested++
      else if (Object.hasOwn(cur, path[0])) tally.set++
      else tally.add++
    }
    const vers = new Float64Array(recs.length).map(() => version++)
    lane(recs, vers)
    for (const r of recs) if (r instanceof V.SortedRec && r.rv !== r.v) tally.rebuilt++
    for (let row = 0; row < M; row++) {
      const n = addon.vrow(row, buf)
      const server = back(buf.slice(0, n))
      const client = node.get(V.keyOf(row))
      if (!same(server, client)) {
        bad.push(`row ${row} after round ${round}: server ${JSON.stringify(Object.keys(server))} client ${JSON.stringify(Object.keys(client))}`)
        if (bad.length > 5) return { tally, bad }
      }
    }
  }
  return { tally, bad }
}

async function check(plant) {
  let failed = 0
  const say = (ok, what) => {
    if (!ok) failed++
    console.log(`${ok ? 'ok' : 'FAILED'} values check: ${what}`)
  }
  for (const form of Object.keys(V.FORMS)) {
    const rt = roundTrip(form, plant)
    say(rt.length === 0, `${form} round trip of every value kind${rt.length ? ': ' + rt.slice(0, 3).join('; ') : ''}`)
    const eq = equalsAgree(form)
    say(eq.bad.length === 0, `${form} Rust's equals agrees with a deep compare on ${eq.n} pairs (${eq.yes} equal)${eq.bad.length ? ': ' + eq.bad[0] : ''}`)
    const sr = await sameRow(form, plant)
    say(sr.bad.length === 0, `${form} the same row on server and client after ${JSON.stringify(sr.tally)}${sr.bad.length ? ': ' + sr.bad.slice(0, 2).join('; ') : ''}`)
  }
  if (failed > 0) process.exit(1)
}

// ── the command line ───────────────────────────────────────────────────────

if (mode === 'check') await check(rest[0])
else if (mode === 'time') {
  const [path, form, shape, rowsArg, runArg] = rest
  const n = Number(rowsArg)
  if (!(form in V.FORMS)) throw new Error(`p4-perf-values: unknown form ${form}`)
  const t0 = performance.now()
  let res
  if (path === 'rust') res = rust(form, shape === 'U' ? ['Fu'] : ['R', 'F', 'N'], n)
  else if (path === 'p3') res = p3(form, shape, n)
  else if (path === 'p4') res = await p4(form, shape, n)
  else if (path === 'p5') res = p5(form, shape, n)
  else if (path === 'p6') res = p6(form, shape)
  else throw new Error(`p4-perf-values: unknown path ${path}`)
  console.log(JSON.stringify({ probe: 'p4-perf-values', path, form, shape, rows: n, run: Number(runArg ?? 1), s: r1((performance.now() - t0) / 1000), ...res }))
} else {
  console.error(`p4-perf-values: unknown mode ${mode}`)
  process.exit(2)
}
