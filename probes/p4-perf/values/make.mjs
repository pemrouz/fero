// Ways to make a JavaScript row from a row's bytes (SHAPES 4, the tagged
// form). Copied from probes/p4-perf/reads/make.mjs, cut to the two ways the
// stacked form keeps (the lazy row and the JSON form are left out: they did
// not help there).
//
// probes/p4-perf/values changed two things, both options whose defaults are
// the stacked form's: `freeze` (every object and array made is frozen, as a
// server's read gives it) and `shapes` (how many key orders of one count of
// fields get a built function: the stacked form kept 2; the values probe
// keeps 8, in every form).
//
// The baseline makes a row with P4's lean decoder (codec.mjs `In.value`).
// This file adds:
//   Shaped     a decoder that knows the row's shape: object keys are kept
//              and given back when the same bytes come again, and each shape
//              of object seen gets a small function, made once, that checks
//              its keys' bytes and builds it in one go (way 4b)
//   projector  a decoder that makes only the named fields and skips the rest
//              (way 2)
//
// Nothing here runs app code or a view. Each maker gives the row the
// baseline would give, field for field (the check compares them).

import { In } from './codec.mjs'

const UNSET = Symbol('unset')

// ── skipping a value (the projection needs it) ─────────────────────────────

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
function builder(names, freeze) {
  let src = 'const u = d.u8\nlet p = d.p\n'
  for (let i = 0; i < names.length; i++) {
    const b = KENC.encode(names[i])
    if (b.length >= 0x80) return null
    const test = [`u[p] !== ${b.length}`, ...[...b].map((x, j) => `u[p + ${j + 1}] !== ${x}`)].join(' || ')
    src += `if (${test}) return MISS\nd.p = p + ${b.length + 1}\nconst v${i} = d.value()\np = d.p\n`
  }
  const lit = `{${names.map((nm, i) => `${JSON.stringify(nm)}: v${i}`).join(', ')}}`
  src += freeze ? `return Object.freeze(${lit})` : `return ${lit}`
  return new Function('MISS', `return function build(d) {\n${src}\n}`)(MISS)
}

export class Shaped extends In {
  constructor(u8, opts = {}) {
    super(u8)
    this.keys = new Array(1024).fill(undefined)
    this.texts = new Array(1024).fill(undefined)
    this.keepTexts = opts.keepTexts === true
    this.freeze = opts.freeze === true
    this.shapes = opts.shapes ?? 2 // key orders with a built function, for each count of fields
    this.byCount = new Array(17).fill(null)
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
        return this.freeze ? Object.freeze(a) : a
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
        const b = this.u8.slice(this.p, this.p + n) // bytes cannot be frozen
        this.p += n
        return b
      }
    }
    throw new Error(`p4-perf-best: unknown value tag ${t}`)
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
      const b = list.length < this.shapes ? builder(names, this.freeze) : null
      if (b !== null) {
        list.push(b)
        this.made++
      }
    }
    return this.freeze ? Object.freeze(o) : o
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
