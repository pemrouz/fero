// Ways to make a JavaScript row from a row's bytes (SHAPES 4, the tagged
// form), and the JSON form beside it, for probes/p4-perf/reads.
//
// The baseline makes a row with P4's lean decoder (codec.mjs `In.value`).
// This file adds:
//   Shaped     a decoder that knows the row's shape: object keys are kept
//              and given back when the same bytes come again, and each shape
//              of object seen gets a small function, made once, that checks
//              its keys' bytes and builds it in one go (way 4b). With
//              keepTexts, short text values are kept the same way (it pays
//              only when values repeat)
//   project    a decoder that makes only the named fields and skips the rest
//              (way 2)
//   lazyRow    a row whose fields are made from its bytes only when read:
//              the bytes are kept as a one-byte string, so the row owns them
//              and may outlive the commit (way 3); `lazyProxy` is the same
//              behind a Proxy, so Object.keys, spread and `in` see the fields
//   json       the JSON form: a row's bytes are its JSON text (way 4)
//
// Nothing here runs app code or a view. Each maker gives the row the
// baseline would give, field for field (the check compares them).

import { In } from './codec.mjs'

const UNSET = Symbol('unset')

// ── skipping a value (the projection and the lazy row need it) ─────────────

// The end of the value that starts at p, in u8. Tags as SHAPES 4.
export function skip(u, p) {
  const t = u[p++]
  switch (t) {
    case 5:
      while (u[p++] & 0x80);
      return p
    case 6:
      return p + 8
    case 7:
    case 10: {
      let n = 0
      let s = 0
      let b
      do {
        b = u[p++]
        n += (b & 0x7f) * 2 ** s
        s += 7
      } while (b & 0x80)
      return p + n
    }
    case 8:
    case 9: {
      let n = 0
      let s = 0
      let b
      do {
        b = u[p++]
        n += (b & 0x7f) * 2 ** s
        s += 7
      } while (b & 0x80)
      for (let i = 0; i < n; i++) {
        if (t === 8) {
          let k = 0
          let ks = 0
          do {
            b = u[p++]
            k += (b & 0x7f) * 2 ** ks
            ks += 7
          } while (b & 0x80)
          p += k
        }
        p = skip(u, p)
      }
      return p
    }
    default:
      return p // 1 to 4: the tag alone
  }
}

// ── way 4b: a decoder that knows the shape ─────────────────────────────────

// Short ASCII text, kept by a small hash of its bytes and given back when the
// same bytes come again; no other allocation on a miss.
function keep(d, table, n) {
  const u = d.u8
  const p = d.p
  if (n > 0 && n <= 12) {
    const h = (n * 31 + u[p] * 7 + u[p + n - 1] * 3 + u[p + (n >> 1)]) & 1023
    const s = table[h]
    if (s !== undefined && s.length === n) {
      let i = 0
      while (i < n && s.charCodeAt(i) === u[p + i]) i++
      if (i === n) {
        d.p = p + n
        return s
      }
    }
    const t = d.str(n)
    if (t.length === n) table[h] = t // ASCII: one byte a character
    return t
  }
  return d.str(n)
}

// One builder per shape of object (its keys, in order), made once. It checks
// each key's bytes against the shape's, in line, and at the first that
// differs gives up (MISS); the object is then read the plain way.
const MISS = Symbol('miss')
const KENC = new TextEncoder()
function builder(names) {
  let src = 'const u = d.u8\nlet p = d.p\n'
  for (let i = 0; i < names.length; i++) {
    const b = KENC.encode(names[i])
    if (b.length >= 0x80) return null
    const test = [`u[p] !== ${b.length}`, ...[...b].map((x, j) => `u[p + ${j + 1}] !== ${x}`)].join(' || ')
    src += `if (${test}) return MISS\nd.p = p + ${b.length + 1}\nconst v${i} = d.value()\np = d.p\n`
  }
  src += `return {${names.map((nm, i) => `${JSON.stringify(nm)}: v${i}`).join(', ')}}`
  return new Function('MISS', `return function build(d) {\n${src}\n}`)(MISS)
}

export class Shaped extends In {
  constructor(u8, opts = {}) {
    super(u8)
    this.keys = new Array(1024).fill(undefined)
    this.texts = new Array(1024).fill(undefined)
    this.keepTexts = opts.keepTexts === true
    this.byCount = new Array(17).fill(null) // up to two shapes for each count of fields
    this.made = 0 // builders made
  }

  key(n) {
    return keep(this, this.keys, n)
  }

  value() {
    const t = this.u8[this.p++]
    switch (t) {
      case 5: {
        const z = this.varint()
        return (z >>> 1) ^ -(z & 1)
      }
      case 7:
        return this.keepTexts ? keep(this, this.texts, this.varint()) : this.str(this.varint())
      case 8:
        return this.object()
      case 9: {
        const n = this.varint()
        const a = new Array(n)
        for (let i = 0; i < n; i++) a[i] = this.value()
        return a
      }
      case 6: {
        const v = this.dv.getFloat64(this.p, true)
        this.p += 8
        return v
      }
      case 1: return null
      case 2: return undefined
      case 3: return false
      case 4: return true
      case 10: {
        const n = this.varint()
        const b = this.u8.slice(this.p, this.p + n)
        this.p += n
        return b
      }
    }
    throw new Error(`p4-perf-reads: unknown value tag ${t}`)
  }

  object() {
    const n = this.varint()
    const at = this.p
    if (n <= 16) {
      const list = this.byCount[n]
      if (list !== null) {
        for (let j = 0; j < list.length; j++) {
          const o = list[j](this)
          if (o !== MISS) return o
          this.p = at
        }
      }
    }
    // The plain way, noting the keys so the next object of this shape is built in one go.
    const o = {}
    const names = n <= 16 ? new Array(n) : null
    for (let i = 0; i < n; i++) {
      const k = this.key(this.varint())
      if (names !== null) names[i] = k
      o[k] = this.value()
    }
    if (names !== null) {
      const list = this.byCount[n] ?? (this.byCount[n] = [])
      const b = list.length < 2 ? builder(names) : null
      if (b !== null) {
        list.push(b)
        this.made++
      }
    }
    return o
  }
}

// ── way 2: a projection ────────────────────────────────────────────────────

// A maker of rows that hold only the named fields of an object row; every
// other field is skipped over without being made. Each key's bytes are
// compared in line with the wanted names'. A row that is not an object is
// made whole. `d` is a decoder (In or Shaped) whose `p` is the start.
export function projector(fields) {
  const tests = fields.map((f, i) => {
    const b = KENC.encode(f)
    const t = [`k === ${b.length}`, ...[...b].map((x, j) => `u[q + ${j}] === ${x}`)].join(' && ')
    return `if (v${i} === U && ${t}) { d.p = q + ${b.length}; v${i} = d.value(); continue }`
  })
  const src = [
    'const u = d.u8',
    'if (u[d.p] !== 8) return d.value()',
    'd.p++',
    'const n = d.varint()',
    fields.map((_, i) => `let v${i} = U`).join('\n'),
    'for (let i = 0; i < n; i++) {',
    '  const k = d.varint()',
    '  const q = d.p',
    ...tests.map((t) => '  ' + t),
    '  d.p = skip(u, q + k)',
    '}',
    ...fields.map((_, i) => `if (v${i} === U) v${i} = undefined`),
    `return {${fields.map((f, i) => `${JSON.stringify(f)}: v${i}`).join(', ')}}`,
  ].join('\n')
  return new Function('skip', 'U', `return function project(d) {\n${src}\n}`)(skip, UNSET)
}

// ── way 3: a lazy row ──────────────────────────────────────────────────────

// Values read from a one-byte string that holds a value's bytes. Returns the
// value; `at.p` is moved past it.
const F64 = new Float64Array(1)
const F64B = new Uint8Array(F64.buffer)
function sVarint(s, at) {
  let p = at.p
  let b = s.charCodeAt(p++)
  if (b < 0x80) {
    at.p = p
    return b
  }
  let v = b & 0x7f
  let sh = 7
  for (;;) {
    b = s.charCodeAt(p++)
    v += (b & 0x7f) * 2 ** sh
    if (b < 0x80) break
    sh += 7
  }
  at.p = p
  return v
}
const HIGH = /[^\x00-\x7f]/
function sText(s, at, n) {
  const p = at.p
  at.p = p + n
  const t = s.slice(p, p + n)
  return HIGH.test(t) ? Buffer.from(t, 'latin1').toString('utf8') : t
}
function sValue(s, at) {
  const t = s.charCodeAt(at.p++)
  switch (t) {
    case 5: {
      const z = sVarint(s, at)
      return (z >>> 1) ^ -(z & 1)
    }
    case 7:
      return sText(s, at, sVarint(s, at))
    case 8: {
      const n = sVarint(s, at)
      const o = {}
      for (let i = 0; i < n; i++) {
        const k = sText(s, at, sVarint(s, at))
        o[k] = sValue(s, at)
      }
      return o
    }
    case 9: {
      const n = sVarint(s, at)
      const a = new Array(n)
      for (let i = 0; i < n; i++) a[i] = sValue(s, at)
      return a
    }
    case 6: {
      for (let i = 0; i < 8; i++) F64B[i] = s.charCodeAt(at.p + i)
      at.p += 8
      return F64[0]
    }
    case 1: return null
    case 2: return undefined
    case 3: return false
    case 4: return true
    case 10: {
      const n = sVarint(s, at)
      const b = Uint8Array.from(s.slice(at.p, at.p + n), (c) => c.charCodeAt(0))
      at.p += n
      return b
    }
  }
  throw new Error(`p4-perf-reads: unknown value tag ${t}`)
}
const AT = { p: 0 }
function fieldAt(s, p) {
  const t = s.charCodeAt(p)
  if (t === 5) {
    // An int: its zigzag varint, in line.
    let z = 0
    let sh = 0
    let b
    let q = p + 1
    do {
      b = s.charCodeAt(q++)
      z += (b & 0x7f) * 2 ** sh
      sh += 7
    } while (b & 0x80)
    return z % 2 === 0 ? z / 2 : -(z + 1) / 2
  }
  if (t === 7) {
    const n = s.charCodeAt(p + 1)
    if (n < 0x80) {
      const v = s.slice(p + 2, p + 2 + n)
      let i = 0
      while (i < n && v.charCodeAt(i) < 0x80) i++
      if (i === n) return v
    }
  }
  AT.p = p
  return sValue(s, AT)
}

// One class per shape of row: the bytes as a one-byte string, where each
// field's value starts, and each field once made. Getters on the class make a
// field on first read and keep it, so a field read twice is the same value.
function lazyClass(names) {
  const k = names.length
  let src = 'return class LazyRow {\n  constructor(s, o) {\n    this.$s = s\n'
  for (let i = 0; i < k; i++) src += `    this.$o${i} = o[${i}]\n    this.$v${i} = U\n`
  src += '  }\n'
  for (let i = 0; i < k; i++) {
    src += `  get ${JSON.stringify(names[i])}() {\n    let v = this.$v${i}\n    if (v === U) v = this.$v${i} = F(this.$s, this.$o${i})\n    return v\n  }\n`
  }
  src += `  toJSON() { return {${names.map((nm) => `${JSON.stringify(nm)}: this[${JSON.stringify(nm)}]`).join(', ')}} }\n}`
  const C = new Function('U', 'F', src)(UNSET, fieldAt)
  C.names = names
  return C
}

// A maker of lazy rows. `make(u8, p, n)`: the value of n bytes at p. A row
// that is not an object, or has more than 16 fields, is made whole.
export class Lazy {
  constructor(u8, proxy = false) {
    this.u8 = u8
    this.buf = Buffer.from(u8.buffer, u8.byteOffset, u8.byteLength)
    this.proxy = proxy
    this.classes = new Array(17).fill(null)
    this.offs = new Int32Array(16)
    this.names = new Array(16)
    this.whole = new In(u8)
    this.made = 0
  }

  make(p, n) {
    const u = this.u8
    const s = this.buf.latin1Slice(p, p + n)
    if (u[p] !== 8) {
      this.whole.p = p
      return this.whole.value()
    }
    // Walk the keys once: check the shape, note where each value starts.
    let q = p + 1
    let c = 0
    let sh = 0
    let b
    do {
      b = u[q++]
      c += (b & 0x7f) * 2 ** sh
      sh += 7
    } while (b & 0x80)
    if (c > 16) {
      this.whole.p = p
      return this.whole.value()
    }
    let C = this.classes[c]
    const offs = this.offs
    let same = C !== null
    for (let i = 0; i < c; i++) {
      const kl = u[q++] // keys under 128 bytes (else the plain way below)
      if (kl >= 0x80) {
        this.whole.p = p
        return this.whole.value()
      }
      if (same) {
        const want = C.names[i]
        if (want.length !== kl) same = false
        else for (let j = 0; j < kl; j++) if (want.charCodeAt(j) !== u[q + j]) { same = false; break }
      }
      if (!same) this.names[i] = this.buf.utf8Slice(q, q + kl)
      q += kl
      offs[i] = q - p
      q = skip(u, q)
    }
    if (!same) {
      const names = []
      for (let i = 0; i < c; i++) {
        if (C !== null && i < C.names.length && this.names[i] === undefined) names.push(C.names[i])
        else names.push(this.names[i])
      }
      C = this.classes[c] = lazyClass(names)
      this.made++
      for (let i = 0; i < c; i++) this.names[i] = undefined
    }
    const row = new C(s, offs)
    return this.proxy ? proxied(row, C.names) : row
  }
}

// The same row behind a Proxy: its own keys are the row's fields, so
// Object.keys, spread, `in` and JSON.stringify see a plain row.
function proxied(row, names) {
  return new Proxy(row, {
    get: (t, k) => (typeof k === 'string' && names.includes(k) ? t[k] : undefined),
    has: (t, k) => names.includes(k),
    ownKeys: () => names.slice(),
    getOwnPropertyDescriptor: (t, k) =>
      names.includes(k) ? { value: t[k], writable: false, enumerable: true, configurable: true } : undefined,
    set: () => false,
    deleteProperty: () => false,
  })
}

// ── way 4: JSON with a tagged escape ───────────────────────────────────────

// The JSON form of a value, as PA-1b drafts it: JSON text; a value JSON would
// change or drop (undefined, -0, NaN, Infinity, bytes) is written as a text
// that starts with U+0000 and a letter, and the record is flagged, so only a
// flagged record pays for a reviver. Returns [text, flagged].
export function toJson(v) {
  let flagged = false
  const text = JSON.stringify(v, function (k, x) {
    const raw = this[k]
    if (raw === undefined && k !== '') {
      flagged = true
      return '\u0000u'
    }
    if (typeof raw === 'number') {
      if (Object.is(raw, -0)) {
        flagged = true
        return '\u0000z'
      }
      if (!Number.isFinite(raw)) {
        flagged = true
        return `\u0000${raw !== raw ? 'n' : raw > 0 ? 'i' : 'j'}`
      }
    }
    if (raw instanceof Uint8Array) {
      flagged = true
      return `\u0000b${Buffer.from(raw).toString('base64')}`
    }
    if (typeof x === 'string' && x.charCodeAt(0) === 0) {
      flagged = true
      return `\u0000s${x}`
    }
    return x
  })
  return [text, flagged]
}

const ESC = { u: undefined, z: -0, n: NaN, i: Infinity, j: -Infinity }
function revive(k, x) {
  if (typeof x !== 'string' || x.charCodeAt(0) !== 0) return x
  const t = x[1]
  if (t === 's') return x.slice(2)
  if (t === 'b') return new Uint8Array(Buffer.from(x.slice(2), 'base64'))
  return ESC[t]
}

// A row from its JSON bytes: ASCII bytes are read as one-byte text (no UTF-8
// decode); a flagged row takes the reviver.
export function fromJson(buf, p, n, ascii, flagged) {
  const s = ascii ? buf.latin1Slice(p, p + n) : buf.utf8Slice(p, p + n)
  return flagged ? JSON.parse(s, revive) : JSON.parse(s)
}
