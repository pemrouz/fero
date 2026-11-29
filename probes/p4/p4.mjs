// Probe P4: judge, cross and fold on one thread.
//
// One process. JavaScript judges each write on the main thread by the
// `version` guard, against the row versions it holds. It hands the judged
// writes to a real addon written in Rust (probes/p4/src/lib.rs), which stands
// in for the kernel: it numbers them and echoes them back as committed, in
// batches of 256 records, into a buffer the caller owns. JavaScript decodes
// each batch with a lean decoder and folds it through data's hot lane.
//
//   node p4.mjs <addon.node> check <rows> [batches]   rows equal a plain model; ends `ok p4 check`
//   node p4.mjs <addon.node> rate  <rows> [run]       records a second, flat out: 2 s warm-up, 10 s counted
//   node p4.mjs <addon.node> paced <rows> [run]       main-thread time per batch at 50,000 writes a second, 60 s
//   node p4.mjs <addon.node> parts <rows>             where the time goes (not part of the reading)
//
// Each timed mode prints one JSON line. DATA_DIR names the data checkout
// (default: `data` next to this repo). P4_PLANT plants a known mistake for
// `check` (overlay, version, fold); the check must then fail. P4_WARM,
// P4_COUNT and P4_SECONDS shorten the timed modes for a smoke run; the
// reading uses the defaults. P4_RAW names a file for every batch's time.

import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { PerformanceObserver, performance, constants as perf } from 'node:perf_hooks'
import { writeFileSync } from 'node:fs'

const here = dirname(fileURLToPath(import.meta.url))
export const dataDir = () => process.env.DATA_DIR ?? join(here, '..', '..', '..', 'data')

export const BATCH = 256 // records in a committed batch (BUILD 3.3, P4)
export const SLOTS = 4096 // fixed hash buckets of partitions (SHAPES 2)
const SESSION_LO = 0x0b5e55ed // the leader's own stream: one session id for every local write
const SESSION_HI = 0x00000004

// ── bytes ─────────────────────────────────────────────────────────────────
// The probe's records follow spec/SHAPES.md: a value as section 4, a change
// as 5.1, a record in the log as 5.2, a batch as 5.3, an item coming up as
// 10.3. The decoder is lean: it makes one object per record and per value,
// reads each byte once, and makes no object for the fields it skips.

const ENC = new TextEncoder()

class Out {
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
function ascii(u, p, n) {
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

class In {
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

// A key's slot: FNV-1a over its characters, into 4,096 buckets. The probe's
// stand-in for the partition hash (SHAPES 2: a position never says its slot).
export function slotOf(s) {
  let h = 0x811c9dc5
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 0x01000193)
  }
  return (h >>> 0) & (SLOTS - 1)
}

// ── the leader's main thread ──────────────────────────────────────────────

export class Leader {
  // addon: the stand-in for the kernel. lane: data's hot lane over the rows.
  // versions: each row's committed version (data 4 has no version column, so
  // the probe holds one; it stands in for data-store.2's column).
  constructor(addon, lane, versions) {
    this.addon = addon
    this.lane = lane
    this.versions = versions
    this.overlay = new Map() // the log-end state: versions of rows judged but not yet folded
    this.slotSeq = new Uint32Array(SLOTS) // each slot's last sequence (epoch 0)
    this.streamNo = new Uint32Array(SLOTS) // the leader's write number in its stream to each slot
    this.callId = 0
    this.out = new Out(4 << 20) // the hand-in buffer
    this.takeBuf = new Uint8Array(4 << 20) // the buffer the caller owns, for take
    this.in = new In(this.takeBuf)
    this.recs = [] // one batch of lane records, reused
    this.ans = new Float64Array(4096) // per write of the last cycle: its version, or -1 if refused
    this.records = 0
    this.refused = 0
    this.batches = 0
    this.timed = false // parts mode: time the decode and the lane apart
    this.tDecode = 0
    this.tLane = 0
  }

  // Judges n writes: the `version` guard against the log-end state
  // (judged-writes.1). A write that passes takes its slot's next sequence as
  // its version (SHAPES 10.2: JavaScript stamps it) and goes into the hand-in
  // buffer as a record. Returns how many passed.
  judge(writes, n) {
    const out = this.out
    out.p = 0
    const ov = this.overlay
    const ver = this.versions
    const seqs = this.slotSeq
    const ans = this.ans
    let passed = 0
    for (let w = 0; w < n; w++) {
      const wr = writes[w]
      const key = wr.key
      let cur = ov.get(key)
      if (cur === undefined) cur = ver.get(key)
      if (cur !== wr.guard) {
        ans[w] = -1 // refused `conflict`, with the row's current version
        this.refused++
        continue
      }
      const slot = slotOf(key)
      const seq = ++seqs[slot]
      ov.set(key, seq)
      ans[w] = seq
      out.record(0, seq, ++this.callId, ++this.streamNo[slot], key, wr.field, wr.value)
      passed++
    }
    return passed
  }

  // Reads the items `take` filled, and folds each committed batch through
  // the lane. Each record's version is stored for its row. Returns records.
  fold(bytes) {
    const d = this.in
    const u = d.u8
    let total = 0
    d.p = 0
    while (d.p < bytes) {
      const end = d.p + 5 + d.u32(d.p + 1) // item: kind, length, body
      d.p += 5 + 18 // the item's group
      while (d.p < end) {
        const b = d.p // a batch, SHAPES 5.3
        const blen = d.u32(b)
        const count = d.u32(b + 55)
        d.p = b + 59
        const recs = this.recs
        for (let i = 0; i < count; i++) {
          const rlen = d.varint()
          const rend = d.p + rlen
          const kb = u[d.p++]
          const type = kb & 3
          if (kb & 0x80) while (u[d.p++] & 0x80);
          const seq = d.varint()
          d.p += 8 // session id
          d.varint() // call id
          d.varint() // write number
          if (kb & 0x40) {
            d.p += d.varint() // mark: reader
            d.p += 2 // source slot
            d.varint() // place
          }
          const nk = d.varint()
          const row = d.step()
          let key
          if (nk === 1) key = [row]
          else if (nk === 2) key = [row, d.step()]
          else {
            key = [row]
            for (let j = 1; j < nk; j++) key.push(d.step())
          }
          const at = kb & 0x20 ? d.step() : undefined
          const value = type === 2 ? undefined : d.value()
          recs[i] = { type, key, value, at }
          d.p = rend
          this.versions.set(row, seq)
        }
        recs.length = count
        if (this.timed) {
          const t = performance.now()
          this.lane(recs)
          this.tLane += performance.now() - t
        } else this.lane(recs)
        total += count
        this.batches++
        d.p = b + blen
      }
      d.p = end
    }
    return total
  }

  // One batch: judge, hand in, take, fold.
  cycle(writes, n) {
    const passed = this.judge(writes, n)
    if (passed > 0) {
      this.addon.handIn(this.out.u8, this.out.p, passed)
      const bytes = this.addon.take(this.takeBuf)
      this.records += this.fold(bytes)
    }
    this.overlay.clear()
    return passed
  }
}

// ── the writers ───────────────────────────────────────────────────────────
// A stand-in for the app: it makes writes on keys spread evenly (a uniform
// random row each time), half updates of one number field and half sets of a
// whole row, each with the version guard it last heard for that row. A
// second write to one row inside one batch carries a version that is no
// longer current, and is refused, as a real pipelined writer's would be.

export class Writers {
  constructor(rows, keys, seed = 0x9e3779b9) {
    this.rows = rows
    this.keys = keys
    this.ver = new Float64Array(rows) // the version each row's last answer named
    this.x = seed >>> 0 || 1
    this.c = 0
    this.stale = 0 // when set, one write in `stale` carries an older version (check mode)
    this.writes = []
    for (let i = 0; i < 1024; i++) this.writes.push({ i: 0, key: '', field: undefined, value: 0, guard: 0 })
  }

  make(n) {
    const ws = this.writes
    const keys = this.keys
    const ver = this.ver
    const rows = this.rows
    let x = this.x
    let c = this.c
    for (let w = 0; w < n; w++) {
      x ^= x << 13
      x ^= x >>> 17
      x ^= x << 5
      const i = (x >>> 0) % rows
      const wr = ws[w]
      wr.i = i
      wr.key = keys[i]
      wr.guard = ver[i]
      if ((c & 1) === 0) {
        wr.field = 'n'
        wr.value = c & 0xfffff
      } else {
        wr.field = undefined
        wr.value = { name: 'user', n: c & 0xfffff, tags: ['a', 'b'] }
      }
      if (this.stale !== 0 && c % this.stale === 0) wr.guard = ver[i] - 1
      c++
    }
    this.x = x
    this.c = c
  }

  // The answers: each passed write's version.
  answer(ans, n) {
    const ws = this.writes
    for (let w = 0; w < n; w++) {
      const v = ans[w]
      if (v >= 0) this.ver[ws[w].i] = v
    }
  }
}

// ── setup ─────────────────────────────────────────────────────────────────

export async function setup(addonPath, rows) {
  const addon = createRequire(import.meta.url)(addonPath)
  addon.reset()
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  const init = {}
  for (let i = 0; i < rows; i++) init[keys[i]] = { name: 'user', n: i, tags: ['a', 'b'] }
  const src = D.$(init)
  const lane = D.lane(src, { origin: Symbol('p4'), onReject: (r) => { throw r.error } })
  const versions = new Map()
  for (let i = 0; i < rows; i++) versions.set(keys[i], 0)
  const leader = new Leader(addon, lane, versions)
  const writers = new Writers(rows, keys)
  return { addon, D, src, keys, leader, writers }
}

// ── garbage collection pauses ─────────────────────────────────────────────

const GC_KIND = { [perf.NODE_PERFORMANCE_GC_MINOR]: 'minor', [perf.NODE_PERFORMANCE_GC_MAJOR]: 'major', [perf.NODE_PERFORMANCE_GC_INCREMENTAL]: 'incremental', [perf.NODE_PERFORMANCE_GC_WEAKCB]: 'weak' }

function watchGc() {
  const g = [] // start, duration, kind; in ms on performance.now()'s clock
  const take = (list) => {
    for (const e of list) g.push(e.startTime, e.duration, e.detail ? e.detail.kind : 0)
  }
  const obs = new PerformanceObserver((list) => take(list.getEntries()))
  obs.observe({ entryTypes: ['gc'] })
  return {
    g,
    async stop() {
      await new Promise((r) => setTimeout(r, 100))
      take(obs.takeRecords())
      obs.disconnect()
      return g
    },
  }
}

const tick = () => new Promise((r) => setImmediate(r))
const round = (x, d = 4) => +x.toFixed(d)
const mem = () => {
  const m = process.memoryUsage()
  return { heapMB: round(m.heapUsed / 1e6, 1), rssMB: round(m.rss / 1e6, 1) }
}
function pct(sorted, q) {
  return sorted[Math.min(sorted.length - 1, Math.floor(q * (sorted.length - 1)))]
}

// ── the measures ──────────────────────────────────────────────────────────

// Records a second, flat out: batch after batch, yielding to the event loop
// every 64 batches. 2 s warm-up, then 10 s counted.
async function rate(ctx, warmS = 2, countS = 10) {
  const { leader, writers } = ctx
  const run = async (ms) => {
    const t0 = performance.now()
    let t = t0
    while (t - t0 < ms) {
      for (let k = 0; k < 64; k++) {
        writers.make(BATCH)
        leader.cycle(writers.writes, BATCH)
        writers.answer(leader.ans, BATCH)
      }
      await tick()
      t = performance.now()
    }
    return t - t0
  }
  await run(warmS * 1000)
  const gc = watchGc()
  const r0 = leader.records
  const f0 = leader.refused
  const b0 = leader.batches
  const ms = await run(countS * 1000)
  const records = leader.records - r0
  const refused = leader.refused - f0
  const g = await gc.stop()
  let gcMs = 0
  let gcMax = 0
  for (let i = 0; i < g.length; i += 3) {
    gcMs += g[i + 1]
    gcMax = Math.max(gcMax, g[i + 1])
  }
  return {
    seconds: round(ms / 1000, 3),
    records,
    refused,
    batches: leader.batches - b0,
    recordsPerSecond: Math.round(records / (ms / 1000)),
    writesPerSecond: Math.round((records + refused) / (ms / 1000)),
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), maxMs: round(gcMax, 2) },
  }
}

// Main-thread time per batch, paced: a batch of 256 writes every
// 256 / 50,000 s = 5.12 ms, for 60 s. A batch's window covers its writes'
// judging, the two crossings and the fold; the writers make the writes
// before the window opens and hear the answers after it closes. Every batch
// of the 60 s counts.
async function paced(ctx, seconds = 60, wps = 50_000, rawFile = null) {
  const { leader, writers } = ctx
  const period = (BATCH / wps) * 1000
  const total = Math.round((seconds * 1000) / period)
  const s = new Float64Array(total)
  const e = new Float64Array(total)
  const gc = watchGc()
  const t0 = performance.now() + 20
  let k = 0
  await new Promise((resolve) => {
    const step = () => {
      let now = performance.now()
      while (k < total && t0 + k * period <= now) {
        writers.make(BATCH)
        const a = performance.now()
        leader.cycle(writers.writes, BATCH)
        const b = performance.now()
        s[k] = a
        e[k] = b
        k++
        writers.answer(leader.ans, BATCH)
        now = b
      }
      if (k >= total) return resolve()
      setTimeout(step, Math.max(0, Math.floor(t0 + k * period - performance.now())))
    }
    step()
  })
  const wall = e[total - 1] - t0
  const g = await gc.stop()

  const d = new Float64Array(total)
  for (let i = 0; i < total; i++) d[i] = e[i] - s[i]
  const sorted = Float64Array.from(d).sort()
  const p99 = pct(sorted, 0.99)

  // A histogram in buckets of 0.5 µs up to 10 ms, and every batch above it
  // as it is, so the three runs can be read as one.
  const hist = new Map()
  const over = []
  for (let i = 0; i < total; i++) {
    const bkt = Math.floor(d[i] * 2000)
    if (bkt < 20000) hist.set(bkt, (hist.get(bkt) ?? 0) + 1)
    else over.push(round(d[i], 4))
  }

  // Each pause goes to the batch whose window it starts in, or between batches.
  const inBatch = new Float64Array(total)
  const kinds = {}
  let inside = 0
  let between = 0
  let insideMax = 0
  let betweenMax = 0
  let insideMs = 0
  for (let j = 0; j < g.length; j += 3) {
    const at = g[j]
    const dur = g[j + 1]
    const kind = GC_KIND[g[j + 2]] ?? String(g[j + 2])
    let lo = 0
    let hi = total - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (s[mid] <= at) lo = mid
      else hi = mid - 1
    }
    const where = s[lo] <= at && at <= e[lo] ? 'inside' : 'between'
    kinds[kind] ??= { inside: 0, between: 0, maxMs: 0 }
    kinds[kind][where]++
    kinds[kind].maxMs = round(Math.max(kinds[kind].maxMs, dur), 3)
    if (where === 'inside') {
      inside++
      insideMs += dur
      insideMax = Math.max(insideMax, dur)
      inBatch[lo] += dur
    } else {
      between++
      betweenMax = Math.max(betweenMax, dur)
    }
  }
  let top = 0
  let topGc = 0
  const clean = []
  for (let i = 0; i < total; i++) {
    if (d[i] >= p99) {
      top++
      if (inBatch[i] > 0) topGc++
    }
    if (inBatch[i] === 0) clean.push(d[i])
  }
  clean.sort((x, y) => x - y)
  const late = Array.from(d.subarray(Math.round(2000 / period))).sort((x, y) => x - y)
  if (rawFile) writeFileSync(rawFile, JSON.stringify({ start: Array.from(s, (x) => round(x, 4)), ms: Array.from(d, (x) => round(x, 4)), gc: g }))

  return {
    seconds,
    target: wps,
    batches: total,
    records: leader.records,
    refused: leader.refused,
    writesPerSecond: Math.round((total * BATCH) / (wall / 1000)),
    ms: {
      p50: round(pct(sorted, 0.5)),
      p90: round(pct(sorted, 0.9)),
      p99: round(p99),
      p999: round(pct(sorted, 0.999)),
      max: round(sorted[total - 1]),
      mean: round(d.reduce((a, b) => a + b, 0) / total),
    },
    notInTheReading: {
      p99WithoutGcBatches: round(pct(clean, 0.99)),
      p99AfterFirst2s: round(pct(late, 0.99)),
    },
    gc: {
      pauses: g.length / 3,
      inside,
      between,
      insideMs: round(insideMs, 2),
      insideMaxMs: round(insideMax, 3),
      betweenMaxMs: round(betweenMax, 3),
      batchesAtOrOverP99: top,
      ofThemWithAPause: topGc,
      kinds,
    },
    hist: [...hist.entries()].sort((x, y) => x[0] - y[0]),
    over,
  }
}

// Where the time goes, per record: the writers, the judge, the two
// crossings, the decode and the lane, timed apart. Not part of the reading:
// the timers themselves add a little to each part.
async function parts(ctx, warmS = 2, countS = 5) {
  const { leader, writers, addon } = ctx
  const t = { writers: 0, judge: 0, handIn: 0, take: 0, decode: 0, lane: 0 }
  let n = 0
  let recs = 0
  const one = (timed) => {
    const t0 = performance.now()
    writers.make(BATCH)
    const t1 = performance.now()
    const passed = leader.judge(writers.writes, BATCH)
    const t2 = performance.now()
    addon.handIn(leader.out.u8, leader.out.p, passed)
    const t3 = performance.now()
    const bytes = addon.take(leader.takeBuf)
    const t4 = performance.now()
    leader.tLane = 0
    const r = leader.fold(bytes)
    const t5 = performance.now()
    leader.records += r
    leader.overlay.clear()
    writers.answer(leader.ans, BATCH)
    if (timed) {
      t.writers += t1 - t0
      t.judge += t2 - t1
      t.handIn += t3 - t2
      t.take += t4 - t3
      t.decode += t5 - t4 - leader.tLane
      t.lane += leader.tLane
      n++
      recs += r
    }
  }
  leader.timed = true
  const go = async (ms, timed) => {
    const t0 = performance.now()
    while (performance.now() - t0 < ms) {
      for (let k = 0; k < 64; k++) one(timed)
      await tick()
    }
  }
  await go(warmS * 1000, false)
  await go(countS * 1000, true)
  leader.timed = false
  const ns = {}
  for (const [k, v] of Object.entries(t)) ns[k] = round((v * 1e6) / recs, 1)
  ns.total = round(Object.values(ns).reduce((a, b) => a + b, 0), 1)
  return { batches: n, records: recs, nsPerRecord: ns, bytesPerRecord: round(leader.out.p / BATCH, 1) }
}

// ── the check ─────────────────────────────────────────────────────────────
// Runs batches through the whole path and compares the end state with a
// plain model fed the same writes one by one: every row, every version, and
// every count. One write in 50 carries a wrong version, so the guard must
// refuse it.

async function check(ctx, batches, plant) {
  const { leader, writers, keys, src, addon, D } = ctx
  if (plant === 'overlay') leader.overlay = { get() {}, set() {}, clear() {} }
  else if (plant === 'version') leader.versions.set = function () { return this }
  else if (plant === 'fold') {
    const lane = leader.lane
    leader.lane = (recs) => lane(recs.slice(0, -1))
  } else if (plant) throw new Error(`p4: no planted mistake named ${plant}`)
  writers.stale = 50
  const mRows = new Map()
  const mVer = new Map()
  for (let i = 0; i < keys.length; i++) {
    mRows.set(keys[i], { name: 'user', n: i, tags: ['a', 'b'] })
    mVer.set(keys[i], 0)
  }
  const mSeq = new Uint32Array(SLOTS)
  let mPassed = 0
  let mRefused = 0
  let stale = 0
  let bad = 0
  for (let b = 0; b < batches; b++) {
    writers.make(BATCH)
    for (let w = 0; w < BATCH; w++) {
      const wr = writers.writes[w]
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
    const before = leader.records
    const passed = leader.cycle(writers.writes, BATCH)
    if (leader.records - before !== passed) bad++
    writers.answer(leader.ans, BATCH)
  }
  const node = src[D.node]
  let rowsDiffer = 0
  let versionsDiffer = 0
  for (const k of keys) {
    if (JSON.stringify(node.get(k)) !== JSON.stringify(mRows.get(k))) rowsDiffer++
    if (leader.versions.get(k) !== mVer.get(k)) versionsDiffer++
  }
  const st = new Float64Array(8)
  addon.stats(st)
  const r = {
    rows: keys.length,
    batches,
    writes: batches * BATCH,
    passed: leader.records,
    refused: leader.refused,
    modelPassed: mPassed,
    modelRefused: mRefused,
    staleGuardsMade: stale,
    rowsDiffer,
    versionsDiffer,
    cyclesWithLostRecords: bad,
    addon: { recordsIn: st[0], batches: st[1], nextOffset: st[2], itemsTaken: st[3], bytesTaken: st[4], waiting: st[7] },
    foldedBatches: leader.batches,
  }
  r.ok =
    rowsDiffer === 0 &&
    versionsDiffer === 0 &&
    bad === 0 &&
    leader.records === mPassed &&
    leader.refused === mRefused &&
    st[0] === mPassed &&
    st[2] === mPassed &&
    st[7] === 0 &&
    st[1] === leader.batches &&
    mRefused >= stale &&
    stale > 0
  return r
}

// ── main ──────────────────────────────────────────────────────────────────

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [addonPath, mode, rowsArg, extra] = process.argv.slice(2)
  const rows = Number(rowsArg ?? 10_000)
  if (!addonPath || !['check', 'rate', 'paced', 'parts'].includes(mode) || !(rows > 0)) {
    console.error('usage: node p4.mjs <addon.node> check|rate|paced|parts <rows> [batches|run]')
    process.exit(2)
  }
  const tLoad = performance.now()
  const ctx = await setup(addonPath, rows)
  const loadS = round((performance.now() - tLoad) / 1000, 2)
  const head = { probe: 'p4', mode, rows, node: process.version, loadS }
  if (mode === 'check') {
    const plant = process.env.P4_PLANT || null
    const r = await check(ctx, Number(extra ?? 2000), plant)
    console.log(JSON.stringify({ ...head, plant, ...r }))
    if (!r.ok) {
      console.log(`FAILED p4 check at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4 check: ${rows} rows, ${r.writes} writes, ${r.passed} folded, ${r.refused} refused, rows and versions equal the model`)
  } else if (mode === 'rate') {
    const r = await rate(ctx, Number(process.env.P4_WARM ?? 2), Number(process.env.P4_COUNT ?? 10))
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else if (mode === 'paced') {
    const r = await paced(ctx, Number(process.env.P4_SECONDS ?? 60), 50_000, process.env.P4_RAW || null)
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else {
    const r = await parts(ctx)
    console.log(JSON.stringify({ ...head, ...r, ...mem() }))
  }
}
