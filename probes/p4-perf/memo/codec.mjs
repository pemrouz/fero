// The bytes, as probe P4 writes and reads them: copied unchanged from
// probes/p4/p4.mjs (its Out, ascii and In), which does not export them. A
// value is SHAPES section 4, a record 5.2. Only this header, the two session
// constants (from the same file) and the exports are new.

const SESSION_LO = 0x0b5e55ed // the leader's own stream: one session id for every local write
const SESSION_HI = 0x00000004

const ENC = new TextEncoder()

export class Out {
  constructor(size) {
    this.u8 = new Uint8Array(size)
    this.dv = new DataView(this.u8.buffer)
    this.p = 0
  }

  varint(v) {
    const u = this.u8
    let p = this.p
    if (v < 0x80) u[p++] = v
    else if (v < 0x100000000) {
      let x = v >>> 0
      while (x >= 0x80) {
        u[p++] = (x & 0x7f) | 0x80
        x >>>= 7
      }
      u[p++] = x
    } else {
      while (v >= 0x80) {
        u[p++] = (v % 128) | 0x80
        v = Math.floor(v / 128)
      }
      u[p++] = v
    }
    this.p = p
  }

  text(s) {
    const n = s.length
    const u = this.u8
    if (n < 0x80) {
      const start = this.p + 1
      let i = 0
      for (; i < n; i++) {
        const c = s.charCodeAt(i)
        if (c >= 0x80) break
        u[start + i] = c
      }
      if (i === n) {
        u[this.p] = n
        this.p = start + n
        return
      }
    }
    const b = ENC.encode(s)
    this.varint(b.length)
    u.set(b, this.p)
    this.p += b.length
  }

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
        {
          const ks = Object.keys(v)
          u[this.p++] = 8
          this.varint(ks.length)
          for (let i = 0; i < ks.length; i++) {
            this.text(ks[i])
            this.value(v[ks[i]])
          }
        }
        return
    }
    throw new Error(`p4: a value of type ${typeof v} does not encode`)
  }

  // One record as SHAPES 5.2: length, kind, slot sequence, session id, call
  // id, write number, then the change as 5.1 (key path, value). No `at`, no
  // mark, no more flags: a plain update of a row or of one field.
  record(type, seq, callId, writeNo, key, field, value) {
    const u = this.u8
    const at = this.p
    this.p = at + 1
    u[this.p++] = type // bits 0-1: the change's type; record kind 0, a data change
    this.varint(seq)
    this.dv.setUint32(this.p, SESSION_LO, true)
    this.dv.setUint32(this.p + 4, SESSION_HI, true)
    this.p += 8
    this.varint(callId)
    this.varint(writeNo)
    if (field === undefined) {
      u[this.p++] = 1
      u[this.p++] = 1
      this.text(key)
    } else {
      u[this.p++] = 2
      u[this.p++] = 1
      this.text(key)
      u[this.p++] = 1
      this.text(field)
    }
    if (type !== 2) this.value(value)
    const len = this.p - at - 1
    if (len < 0x80) u[at] = len
    else {
      let s = 1
      for (let x = len; x >= 0x80; x = Math.floor(x / 128)) s++
      u.copyWithin(at + s, at + 1, this.p)
      const end = this.p + s - 1
      this.p = at
      this.varint(len)
      this.p = end
    }
    if (this.p > this.u8.length - 65536) throw new Error('p4: the hand-in buffer is full')
  }
}

// Short ASCII text as a string, without a decoder object.
export function ascii(u, p, n) {
  switch (n) {
    case 0: return ''
    case 1: return String.fromCharCode(u[p])
    case 2: return String.fromCharCode(u[p], u[p + 1])
    case 3: return String.fromCharCode(u[p], u[p + 1], u[p + 2])
    case 4: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3])
    case 5: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4])
    case 6: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4], u[p + 5])
    case 7: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4], u[p + 5], u[p + 6])
    case 8: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4], u[p + 5], u[p + 6], u[p + 7])
    case 9: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4], u[p + 5], u[p + 6], u[p + 7], u[p + 8])
    case 10: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4], u[p + 5], u[p + 6], u[p + 7], u[p + 8], u[p + 9])
    case 11: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4], u[p + 5], u[p + 6], u[p + 7], u[p + 8], u[p + 9], u[p + 10])
    default: return String.fromCharCode(u[p], u[p + 1], u[p + 2], u[p + 3], u[p + 4], u[p + 5], u[p + 6], u[p + 7], u[p + 8], u[p + 9], u[p + 10], u[p + 11])
  }
}

export class In {
  constructor(u8) {
    this.u8 = u8
    this.dv = new DataView(u8.buffer, u8.byteOffset, u8.byteLength)
    this.buf = Buffer.from(u8.buffer, u8.byteOffset, u8.byteLength)
    this.p = 0
    this.names = new Array(1024).fill(null) // object keys seen before, by a small hash of their bytes
  }

  varint() {
    const u = this.u8
    let p = this.p
    let b = u[p++]
    if (b < 0x80) {
      this.p = p
      return b
    }
    let v = b & 0x7f
    let shift = 7
    for (;;) {
      b = u[p++]
      if (shift < 28) v |= (b & 0x7f) << shift
      else v += (b & 0x7f) * 2 ** shift
      if (b < 0x80) break
      shift += 7
    }
    this.p = p
    return v
  }

  u32(p) {
    const u = this.u8
    return (u[p] | (u[p + 1] << 8) | (u[p + 2] << 16)) + u[p + 3] * 0x1000000
  }

  str(n) {
    const u = this.u8
    const p = this.p
    this.p = p + n
    if (n <= 12) {
      let or = 0
      for (let i = 0; i < n; i++) or |= u[p + i]
      if (or < 0x80) return ascii(u, p, n)
    }
    return this.buf.utf8Slice(p, p + n)
  }

  // An object key: the same few keys come again and again, so the string
  // made the first time is kept and given back.
  name(n) {
    const u = this.u8
    const p = this.p
    if (n === 0 || n > 24) return this.str(n)
    const h = (n * 31 + u[p] * 7 + u[p + n - 1] * 3) & 1023
    const e = this.names[h]
    if (e !== null && e.n === n) {
      const b = e.b
      let i = 0
      while (i < n && b[i] === u[p + i]) i++
      if (i === n) {
        this.p = p + n
        return e.s
      }
    }
    const s = this.str(n)
    this.names[h] = { n, b: u.slice(p, p + n), s }
    return s
  }

  step() {
    return this.u8[this.p++] === 1 ? this.str(this.varint()) : this.varint()
  }

  value() {
    const t = this.u8[this.p++]
    switch (t) {
      case 5: {
        const z = this.varint()
        return (z >>> 1) ^ -(z & 1)
      }
      case 7:
        return this.str(this.varint())
      case 8: {
        const n = this.varint()
        const o = {}
        for (let i = 0; i < n; i++) {
          const k = this.name(this.varint())
          o[k] = this.value()
        }
        return o
      }
      case 9: {
        const n = this.varint()
        const a = []
        for (let i = 0; i < n; i++) a.push(this.value())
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
    throw new Error(`p4: unknown value tag ${t}`)
  }
}
