// The four forms of SHAPES question 2 on the JavaScript side: the encoder a
// client or app code runs before a write crosses, the decoder a read runs,
// and the client's fold through data 5's lane. The Rust side is src/vals.rs.
//
//   K1  an object's keys in the bytes in the order JavaScript gives them
//   K2  sorted by their UTF-8 bytes, nested objects too
//   U1  a field set to `undefined` is kept (tag 2)
//   U2  dropped at encode; a field write of `undefined` is sent as a remove
//
// The forms timed are K1U1 (the draft), K2U1 and K1U2. The bits match
// src/vals.rs: 1 is K2, 2 is U2.

import { Out } from './codec.mjs'
import { Shaped } from './make.mjs'

export const FORMS = { K1U1: 0, K2U1: 1, K1U2: 2 }

// ── the encoders ───────────────────────────────────────────────────────────

// The stacked form's encoder (codec.mjs `Out.value`), with the object case
// moved into `obj`, which each form writes. Each process runs one form, so
// each `obj` is the only one its process calls.
class VOut extends Out {
  value(v) {
    const u = this.u8
    switch (typeof v) {
      case 'number':
        if ((v | 0) === v && !(v === 0 && 1 / v < 0)) {
          u[this.p++] = 5
          this.varint(((v << 1) ^ (v >> 31)) >>> 0)
        } else {
          u[this.p++] = 6
          this.dv.setFloat64(this.p, v, true)
          this.p += 8
        }
        return
      case 'string':
        u[this.p++] = 7
        this.text(v)
        return
      case 'boolean':
        u[this.p++] = v ? 4 : 3
        return
      case 'undefined':
        u[this.p++] = 2
        return
      case 'object':
        if (v === null) {
          u[this.p++] = 1
          return
        }
        if (Array.isArray(v)) {
          u[this.p++] = 9
          this.varint(v.length)
          for (let i = 0; i < v.length; i++) this.value(v[i])
          return
        }
        if (v instanceof Uint8Array) {
          u[this.p++] = 10
          this.varint(v.length)
          u.set(v, this.p)
          this.p += v.length
          return
        }
        this.obj(v)
        return
    }
    throw new Error(`p4-perf-values: a value of type ${typeof v} does not encode`)
  }
}

// Each form's object case: a small function made once for each list of keys
// met (as the decoder makes one for each shape it meets), that writes the
// keys' bytes and reads each field by its name. It is found by the identity
// of the list's strings: Object.keys gives the same strings for objects of
// one shape. Under K2 it writes the fields sorted; under U2 it leaves out a
// field that holds `undefined`, and writes the count after the fields. Short
// side runs found this faster than a loop over Object.keys in every form
// (README, "Faster forms found").
export class ShapedOut extends VOut {
  constructor(size, form, opts = {}) {
    super(size)
    this.sorted = form === 'K2U1'
    this.dropUndef = form === 'K1U2'
    this.flat = opts.flat === true // a planted mistake: under K2, nested objects are not sorted
    this.depth = 0
    this.byCount = [] // for each count of keys: [keys, writer], newest last
    this.made = 0
  }

  obj(v) {
    const ks = Object.keys(v)
    const n = ks.length
    const list = this.byCount[n] ?? (this.byCount[n] = [])
    let w = null
    for (let j = list.length - 1; j >= 0; j--) {
      const e = list[j][0]
      let i = 0
      while (i < n && e[i] === ks[i]) i++
      if (i === n) {
        w = list[j][1]
        break
      }
    }
    if (w === null) {
      w = writer(ks, this.sorted && !(this.flat && this.depth > 0), this.dropUndef, ++this.made)
      if (!(this.flat && this.depth > 0)) {
        if (list.length === 32) list.shift()
        list.push([ks, w])
      }
    }
    this.depth++
    w(this, v)
    this.depth--
  }
}

const TE = new TextEncoder()

// The writer for one list of keys. `tag` makes each one's source its own, so
// no two share what the engine learns about the objects they read.
function writer(keys, sorted, dropUndef, tag) {
  const names = keys.slice()
  if (sorted) {
    // By insertion, with `<`: for keys below U+D800 the order of their UTF-8 bytes.
    for (let i = 1; i < names.length; i++) {
      const k = names[i]
      let j = i - 1
      while (j >= 0 && names[j] > k) {
        names[j + 1] = names[j]
        j--
      }
      names[j + 1] = k
    }
  }
  const lines = [`// writer ${tag}`, 'const u = o.u8', 'u[o.p++] = 8']
  if (dropUndef || names.length >= 0x80) {
    if (names.length >= 0x80) throw new Error('p4-perf-values: the probe writes objects of fewer than 128 keys')
    lines.push('const at = o.p++', 'let c = 0')
  } else lines.push(`u[o.p++] = ${names.length}`)
  names.forEach((name, i) => {
    const b = TE.encode(name)
    const len = []
    for (let x = b.length; ; x >>>= 7) {
      if (x < 0x80) {
        len.push(x)
        break
      }
      len.push((x & 0x7f) | 0x80)
    }
    const bytes = [...len, ...b]
    const put = `{ const p = o.p\n${bytes.map((x, j) => `u[p + ${j}] = ${x}`).join('\n')}\no.p = p + ${bytes.length} }`
    if (dropUndef) lines.push(`const x${i} = v[${JSON.stringify(name)}]`, `if (x${i} !== undefined) {`, put, `o.value(x${i})`, 'c++', '}')
    else lines.push(put, `o.value(v[${JSON.stringify(name)}])`)
  })
  if (dropUndef) lines.push('u[at] = c')
  return new Function('o', 'v', lines.join('\n'))
}

export function encoder(form, size = 1 << 16, opts = {}) {
  if (!(form in FORMS)) throw new Error(`p4-perf-values: unknown form ${form}`)
  return new ShapedOut(size, form, opts)
}

// Encodes values one after another into one buffer: the bytes and where each starts.
export function encodeAll(form, values, opts) {
  const out = encoder(form, 1 << 16, opts)
  let cap = 1 << 20
  let bytes = new Uint8Array(cap)
  const offs = new Uint32Array(values.length + 1)
  let at = 0
  for (let i = 0; i < values.length; i++) {
    out.p = 0
    out.value(values[i])
    if (at + out.p > cap) {
      while (at + out.p > cap) cap *= 2
      const b = new Uint8Array(cap)
      b.set(bytes.subarray(0, at))
      bytes = b
    }
    bytes.set(out.u8.subarray(0, out.p), at)
    at += out.p
    offs[i + 1] = at
  }
  return { bytes: bytes.subarray(0, at), offs }
}

// ── the decoder ────────────────────────────────────────────────────────────

// The stacked form's shaped decoder, keeping up to 8 key orders for each
// count of fields. A server's read freezes what it makes; a client's does not.
export function decoder(bytes, freeze) {
  return new Shaped(bytes, { freeze, shapes: 8 })
}

// ── the client's fold through data 5's lane ───────────────────────────────

// Under K2 a client's row must keep its keys sorted, as the server's bytes
// do (spec/NOTES item 50). data 5's lane appends a new key, as JavaScript
// does. So a field write under K2 is made as a SortedRec: the lane reads a
// record's `key` first, when the record applies, and the getter then looks
// at the row as it is at that moment. When the field's key is new and would
// not sort last, the record becomes a write of its parent, rebuilt with the
// key in its sorted place. data 5's lane takes such getter-backed records by
// its own contract (seam/index.ts, "getter-backed lazy records").

const isIndex = (k) => {
  const c = k.charCodeAt(0)
  if (c < 48 || c > 57) return false
  return k === '0' || (c !== 48 && k.length <= 10 && /^[0-9]+$/.test(k) && +k < 4294967295)
}

// `obj` with `name` set to `val` in its sorted place. Keys that look like
// array indexes come first in any JavaScript object, so only the others are
// placed.
function withKey(obj, ks, name, val) {
  const o = {}
  let put = false
  for (let i = 0; i < ks.length; i++) {
    const k = ks[i]
    if (!put && k > name && !isIndex(k)) {
      o[name] = val
      put = true
    }
    o[k] = obj[k]
  }
  if (!put) o[name] = val
  return o
}

export class SortedRec {
  constructor(node, key, value) {
    this.type = 0
    this.node = node
    this.k = key
    this.v = value
    this.rv = value
  }

  get key() {
    const k = this.k
    let obj = this.node.get(k[0])
    if (obj === undefined || obj === null || typeof obj !== 'object') return k
    for (let i = 1; i < k.length; i++) {
      const name = k[i]
      if (Object.hasOwn(obj, name)) {
        if (i === k.length - 1) return k // the key is there: its place does not move
        obj = obj[name]
        // A parent that is not a plain object: data makes it a clean object,
        // with one key, and the key that held it keeps its place.
        if (obj === null || typeof obj !== 'object' || Array.isArray(obj)) return k
        continue
      }
      // The key is new here.
      if (this.v === undefined) return k // data writes nothing for it
      if (isIndex(name)) return k // JavaScript puts it in its place
      const ks = Object.keys(obj)
      let last = ks.length - 1
      if (last < 0 || isIndex(ks[last]) || ks[last] < name) return k // it sorts last
      let sub = this.v
      for (let j = k.length - 1; j > i; j--) sub = { [k[j]]: sub }
      this.rv = withKey(obj, ks, name, sub)
      return k.slice(0, i)
    }
    return k
  }

  get value() {
    return this.rv
  }
}

// A record for a field write, as the form's client makes it: K2 a SortedRec,
// the others a plain record.
export function fieldRec(form, node, key, value, plant) {
  if (form === 'K2U1' && plant !== 'k2append') return new SortedRec(node, key, value)
  return { type: 0, key, value }
}

// ── the row shapes and their key orders ────────────────────────────────────

// Each shape: its fields as source text (i is the row's number; n is i in a
// row as stored, and i + dn in a value made to differ, so only field n
// changes), and where its field writes go.
export const SHAPES = {
  R: { fields: { name: "'user'", n: 'n', tags: "['a', 'b']" }, set: ['n'], add: ['m'] },
  F: {
    fields: { id: "'u' + i", name: "'Ada Lovelace'", n: 'n', score: 'i + 0.5', active: 'true', city: "'Paris'" },
    set: ['n'],
    add: ['m'],
  },
  N: {
    fields: { name: "'user'", n: 'n', addr: { city: "'Paris'", zip: "'75001'" } },
    set: ['addr', 'zip'],
    add: ['addr', 'm'],
  },
  Fu: {
    fields: { id: "'u' + i", name: "'Ada Lovelace'", n: 'n', nick: 'undefined', active: 'true', city: "'Paris'" },
    undef: ['city'],
  },
  // Fu as written by an app that leaves the field out (P5's mixed rows).
  Fo: { fields: { id: "'u' + i", name: "'Ada Lovelace'", n: 'n', active: 'true', city: "'Paris'" } },
}

// Every order of a list, the list's own first, then by a fixed shuffle.
function permutations(keys, want) {
  const all = []
  const go = (pre, rest) => {
    if (rest.length === 0) return void all.push(pre)
    for (let i = 0; i < rest.length; i++) go([...pre, rest[i]], [...rest.slice(0, i), ...rest.slice(i + 1)])
  }
  go([], keys)
  let x = 0x2545f491
  for (let i = all.length - 1; i > 1; i--) {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    x >>>= 0
    const j = 1 + (x % i)
    ;[all[i], all[j]] = [all[j], all[i]]
  }
  return all.slice(0, want)
}

// The shape's key orders, at most 8: for N, each pairs an order of the top
// level with one of `addr`, so both change.
export function orders(shape) {
  const f = SHAPES[shape].fields
  const top = permutations(Object.keys(f), 8)
  const nested = Object.keys(f).find((k) => typeof f[k] === 'object')
  if (nested === undefined) return top.map((t) => ({ top: t }))
  const inner = permutations(Object.keys(f[nested]), 8)
  return Array.from({ length: Math.min(8, top.length * inner.length) }, (_, j) => ({
    top: top[j % top.length],
    inner: inner[(j + Math.floor(j / top.length)) % inner.length],
    nested,
  }))
}

// A function that makes the shape's row i by an object literal in one key
// order, with field n set to i + dn.
export function maker(shape, order, dn = 0) {
  const f = SHAPES[shape].fields
  const lit = (o, keys) => `{ ${keys.map((k) => `${k}: ${typeof o[k] === 'object' ? lit(o[k], order.inner) : o[k]}`).join(', ')} }`
  return new Function('i', `const n = i + ${dn}\nreturn ${lit(f, order.top)}`)
}

// Row i of k orders is written in order (i × 2654435761 mod 2^32) mod k.
export const orderOf = (i, k) => (Math.imul(i, 2654435761) >>> 0) % k

// The shape's rows 0 to n - 1, in k orders.
export function rows(shape, n, k, dn = 0) {
  const ms = orders(shape).slice(0, k).map((o) => maker(shape, o, dn))
  const out = new Array(n)
  for (let i = 0; i < n; i++) out[i] = ms[orderOf(i, ms.length)](i)
  return out
}

// The shape's rows numbered `idx`, each in its own order of k, as `rows` makes them.
export function rowsAt(shape, idx, k, dn = 0) {
  const ms = orders(shape).slice(0, k).map((o) => maker(shape, o, dn))
  return Array.from(idx, (i) => ms[orderOf(i, ms.length)](i))
}

// The shape's rows, every one in key order number `which`.
export function rowsIn(shape, n, which, dn = 0) {
  const m = maker(shape, orders(shape)[which], dn)
  const out = new Array(n)
  for (let i = 0; i < n; i++) out[i] = m(i)
  return out
}

export const keyOf = (i) => 'u' + i

// A path as vals.rs reads it: [count, len, bytes, len, bytes, ...].
export function pathBytes(names) {
  const b = [names.length]
  for (const n of names) {
    const e = new TextEncoder().encode(n)
    b.push(e.length, ...e)
  }
  return Uint8Array.from(b)
}
