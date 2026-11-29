// Probe P4-perf, reads and served views: P4-rust-judge's form B-R (rows held
// as bytes in Rust; Rust judges the built-in check and applies), with a view
// served on the main thread, each way of making rows from bytes, against
// data 4 on object rows (form A-R: Rust judges; the main thread folds the
// committed records into data's objects through its lane).
//
// A form is a base and switches, joined by '+':
//   B          the baseline: P4-rust-judge's form B (no view: nothing reads a
//              row, so none is made)
//   A          data 4 on object rows, found by number id (P4-rust-judge's A)
//   the view (none, or one of):
//     sum      data's sum('n'): a running sum of a field over every row
//     top      data's za('n', 10): the ten rows with the largest n
//     topi     a top 10 kept by a sink of its own (an incremental top-k that
//              rescans only when its reserve of 40 runs out), so data 4's
//              ordered view is not the only top 10 measured
//     filter   data's filter(r => r.n % 8 === 0), which keeps its rows
//     sumd     a running sum kept by a sink from each change's row and prev,
//              keeping nothing per row
//     filterk  the same filter kept by a sink that keeps keys, not rows
//   the ways (B only; see backing.mjs):
//     key      P4-bytes's cache of made rows by key
//     id       way 1: made rows kept by slot, kept right by version
//     keys     way 1 for keys: each row's key string made once, kept by slot
//     ids      data keys rows by slot number, as form A keys them by id
//     proj     way 2: rows hold only field n (only for views that read n
//              alone and keep no rows: all but filter)
//     lazy     way 3: rows made a field at a time, owning their bytes
//     shape    way 4b: the decoder that knows the row's shape
//     bound    reads cross with one number
//
// Every form sets the written numbers to a hash of the write's count (not
// the count), so a top 10 by n is not simply the newest writes.
//
//   node rd.mjs <addon> <form> check <rows> [steps]   lockstep: rows, views, change records and kept rows equal fresh reads
//   node rd.mjs <addon> <form> rate  <rows> [run]     P4's rate line: flat out, 2 s warm-up, 10 s counted
//   node rd.mjs <addon> <form> paced <rows> [run]     P4's batch line: 50,000 writes a second, 60 s
//   node --expose-gc rd.mjs <addon> <form> memory <rows>
//
// Each prints one JSON line. DATA_DIR names the data checkout. RJ_PLANT
// plants a known mistake for check (stale, nodrop, skip); the check must then
// fail. RJ_CAP bounds the rows cache 'id' keeps (default: all). RJ_WARM,
// RJ_COUNT and RJ_SECONDS shorten the timed modes for a smoke run.
//
// The paced runs read each batch two ways (as probes/p4-perf/main). The
// window: from the wake's first line of JavaScript to its last. The wake
// counted: the main thread's busy time from the end of one window to the end
// of the next, read from the event loop's own idle time (taken in Rust with
// each take; it moves only while the loop waits), less the garbage
// collection pauses that fell between windows.

import { createRequire } from 'node:module'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { PerformanceObserver, performance, constants as perf } from 'node:perf_hooks'
import { BATCH, dataDir } from '../../p4/p4.mjs'
import { In, Out } from './codec.mjs'
import { install } from './backing.mjs'

const row0 = (n) => ({ name: 'user', n, tags: ['a', 'b'] })

// The addon's counters (src/lib.rs, C_*), then its extra values.
const C = ['steps', 'busyNs', 'jsJudgeNs', 'makeNs', 'judgeNs', 'commitNs', 'outNs', 'answerNs', 'records', 'netOk', 'netNo', 'jsOk', 'jsNo', 'jsRefused', 'callsUp', 'lateMaxNs', 'waitNs', 'batches', 'takes', 'handIns', 'gets', 'wallNs', 'apply2Ns', 'wakes', 'held', 'heldWait', 'heldMax', 'callNo', 'holdTimeouts', 'callsIn', 'committed', 'taken', 'storeApplied', 'pendingCalls', 'rustBytes']
function stats(addon) {
  const s = new Float64Array(40)
  addon.stats(s)
  const o = {}
  C.forEach((k, i) => (o[k] = s[i]))
  return o
}


// ── the form ──────────────────────────────────────────────────────────────

const VIEWS = ['sum', 'sumd', 'top', 'topi', 'filter', 'filterk']
const WAYS = ['key', 'id', 'keys', 'ids', 'proj', 'lazy', 'shape', 'bound']

function parseForm(form) {
  const [base, ...rest] = form.split('+')
  if (base !== 'B' && base !== 'A') return null
  const o = { base, A: base === 'A', mix: false, view: null, wake: { kind: 0, every: 1, armed: 0 } }
  for (const t of rest) {
    if (VIEWS.includes(t)) {
      if (o.view !== null) return null
      o.view = t
    } else if (WAYS.includes(t) && !o.A) o[t] = true
    else return null
  }
  if ((o.key && o.id) || (o.ids && (o.keys || o.key))) return null
  if (o.proj && (o.lazy || o.view === 'filter')) return null
  return o
}

// ── the leader's main thread ──────────────────────────────────────────────

class Leader {
  constructor(addon, opt, node, store) {
    this.a = addon
    this.mix = opt.mix
    this.node = node
    this.store = store
    this.onVersion = null
    this.buf = new Uint8Array(8 << 20) // the buffer the caller owns, for take
    this.ids = new Uint32Array(opt.A ? 1 << 18 : 16)
    this.cb = new Uint8Array(1 << 20) // the calls
    this.res = new Float64Array(9)
    this.cin = new In(this.cb)
    this.out = new Out(1 << 20) // the hand-in buffer: the writes the calls make
    this.deferred = [] // calls that wait for the fold to reach what was committed when they came
    this.records = 0 // records told
    this.batches = 0 // batches told
    this.calls = 0
    this.deferredN = 0
    this.jsRefused = 0
    this.handed = 0
    this.lastBatches = 0
    this.lastSteps = 0
    this.plant = null
    this.send = (u8, n) => this.a.handIn(u8, n)
    this.snap = !!opt.rows // the calls bring their row up
    this.t = null // parts: ms per part
  }

  fold(n) {
    return this.store.tell(this.node, this.buf, n, this.onVersion)
  }

  // The main thread's work for one wake: take what committed (and the
  // calls), tell data, run the calls, hand their writes in.
  cycle(what = 3) {
    const r = this.res
    this.a.take(this.buf, this.ids, this.cb, r, what)
    let recs = 0
    if (r[0] > 0) recs = this.fold(r[0])
    this.records += recs
    this.batches += r[4]
    this.lastBatches = r[4]
    this.lastSteps = r[6]
    if (this.mix && (r[3] > 0 || this.deferred.length > 0)) this.runCalls(r[2], r[3], r[5])
    return recs
  }

  // The same, each part timed.
  timedCycle(what = 3) {
    const t = this.t
    const r = this.res
    const a = performance.now()
    this.a.take(this.buf, this.ids, this.cb, r, what)
    const b = performance.now()
    let recs = 0
    if (r[0] > 0) recs = this.fold(r[0])
    const c = performance.now()
    this.records += recs
    this.batches += r[4]
    this.lastBatches = r[4]
    this.lastSteps = r[6]
    this.tRead = 0
    this.tHand = 0
    if (this.mix && (r[3] > 0 || this.deferred.length > 0)) this.runCalls(r[2], r[3], r[5])
    const d = performance.now()
    if (r[4] > 0 || r[3] > 0) {
      t.windows++
      t.take += b - a
      t.fold += c - b
      t.calls += d - c - this.tRead - this.tHand
      t.read += this.tRead
      t.handIn += this.tHand
      t.records += recs
      t.callsRun += r[3]
    }
    return recs
  }

  // The calls: each has a tag, a call id, the row's key, its slot, the
  // version the caller last saw, and an argument (with +rows, then the row's
  // bytes and version as applied at the end of its step).
  runCalls(bytes, n, committed) {
    const out = this.out
    out.p = 0
    let made = 0
    if (this.deferred.length > 0) {
      const d = this.deferred
      this.deferred = []
      for (let j = 0; j < d.length; j++) made += this.call(d[j])
    }
    const ci = this.cin
    ci.p = 0
    while (ci.p < bytes) {
      const tag = ci.varint()
      const callId = ci.varint()
      const key = ci.str(ci.varint())
      const id = ci.varint()
      const guard = ci.varint()
      const arg = ci.varint()
      this.calls++
      if (this.snap) {
        const len = ci.varint()
        const end = ci.p + len
        const row = len > 0 ? ci.value() : undefined
        ci.p = end
        const ver = ci.varint()
        made += this.call({ tag, callId, key, id, guard, arg, need: 0, row, ver })
        continue
      }
      made += this.call({ tag, callId, key, id, guard, arg, need: committed })
    }
    if (made > 0) {
      const t = this.t !== null ? performance.now() : 0
      this.send(out.u8, out.p)
      if (this.t !== null) this.tHand += performance.now() - t
      this.handed += made
    }
  }

  // One method call, judged here, as P4-rust-judge's: it waits until the
  // fold has reached what was committed when it came (not with +rows); the
  // app's function reads the row; the guard is tested against the version
  // read; the write goes down guarded by that version, so Rust tests it
  // again at the log end.
  call(c) {
    const o = this.out
    if (this.plant !== 'stale-app' && !this.snap) {
      if (this.batches < c.need) {
        this.deferred.push(c)
        this.deferredN++
        return 0
      }
    }
    const t = this.t !== null ? performance.now() : 0
    const row = this.snap ? c.row : this.node.get(c.key)
    const ver = this.snap ? c.ver : this.store.verOf(c.key)
    if (this.t !== null) this.tRead += performance.now() - t
    if (this.plant !== 'stale-app' && ver !== c.guard) {
      o.u8[o.p++] = 3 // refused `conflict`: only the answer goes down
      o.varint(c.tag)
      this.jsRefused++
      return 1
    }
    const n = (row.n + c.arg) & 0xfffff // the app's function: it reads the row
    o.u8[o.p++] = 1
    o.varint(c.tag)
    o.varint(c.callId)
    o.u8[o.p++] = 0 // an update of one field
    o.u8[o.p++] = 2
    o.u8[o.p++] = 1
    o.text(c.key)
    o.u8[o.p++] = 1
    o.text('n')
    o.value(n)
    o.u8[o.p++] = 1 // guard: version
    o.varint(this.plant === 'stale-app' ? c.guard : ver)
    return 1
  }
}


// A-R: rows as data's objects, by id (P4-rust-judge's LeaderA, its fold).
class LeaderA extends Leader {
  constructor(addon, opt, node, lane, rows) {
    super(addon, opt, node, null)
    this.lane = lane
    this.vers = new Uint32Array(rows) // each row's version as data holds it
    this.in = new In(this.buf)
    this.recs = []
  }

  fold(bytes) {
    const d = this.in
    const u = d.u8
    const ids = this.ids
    const vers = this.vers
    let total = 0
    let k = 0
    d.p = 0
    while (d.p < bytes) {
      const end = d.p + 5 + d.u32(d.p + 1)
      d.p += 5 + 18
      while (d.p < end) {
        const b = d.p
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
            const ml = d.varint()
            d.p += ml + 2
            d.varint()
          }
          const nk = d.varint()
          d.p++ // the row's step: text
          const kl = d.varint()
          d.p += kl
          const id = ids[k++]
          let key
          if (nk === 1) key = [id]
          else if (nk === 2) key = [id, d.step()]
          else {
            key = [id]
            for (let j = 1; j < nk; j++) key.push(d.step())
          }
          const at = kb & 0x20 ? d.step() : undefined
          const value = type === 2 ? undefined : d.value()
          recs[i] = { type, key, value, at }
          d.p = rend
          vers[id] = seq
        }
        recs.length = count
        this.lane(recs)
        total += count
        d.p = b + blen
      }
      d.p = end
    }
    return total
  }
}

// ── the views ─────────────────────────────────────────────────────────────

// An incremental top k by n, kept by a sink: the k + 3k largest (n, key) in
// order, of which the first k are the view. A row that leaves the reserve
// shrinks it; when fewer than k are left, one pass over every row's n refills
// it. Each row's n is kept in a Map, as data's sum keeps its projections.
class TopK {
  constructor(k) {
    this.k = k
    this.r = 4 * k
    this.val = new Map()
    this.top = [] // [n, key] pairs, largest first
    this.keys = new Set() // the keys in the reserve
    this.rebuilds = 0
  }

  init(snap) {
    for (const [key, row] of snap) this.val.set(key, row.n)
    this.rebuild()
  }

  rebuild() {
    this.rebuilds++
    const t = []
    const r = this.r
    let min = -Infinity
    for (const [key, n] of this.val) {
      if (t.length === r && n <= min) continue
      let i = t.length
      while (i > 0 && t[i - 1][0] < n) i--
      t.splice(i, 0, [n, key])
      if (t.length > r) t.pop()
      if (t.length === r) min = t[r - 1][0]
    }
    this.top = t
    this.keys = new Set(t.map((x) => x[1]))
  }

  at(key) {
    if (!this.keys.has(key)) return -1
    const t = this.top
    for (let i = 0; i < t.length; i++) if (t[i][1] === key) return i
    return -1
  }

  apply(b) {
    const rs = b.rows
    const t = this.top
    for (let j = 0; j < rs.length; j++) {
      const d = rs[j]
      const key = d.key
      const i = this.at(key)
      if (i >= 0) {
        t.splice(i, 1)
        this.keys.delete(key)
      }
      if (d.op === 'remove') {
        this.val.delete(key)
        continue
      }
      const n = d.row.n
      this.val.set(key, n)
      // The reserve holds the largest rows; every row outside it is at most
      // its last. A row comes in only when that stays true.
      const last = t.length > 0 ? t[t.length - 1][0] : Infinity
      if (i >= 0 ? n >= last : n > last) {
        let p = t.length
        while (p > 0 && t[p - 1][0] < n) p--
        t.splice(p, 0, [n, key])
        this.keys.add(key)
        if (t.length > this.r) this.keys.delete(t.pop()[1])
      }
    }
    if (t.length < this.k) this.rebuild()
  }

  values() {
    return this.top.slice(0, this.k).map((x) => x[0])
  }
}

// A running sum kept by a sink from each change's row and prev: nothing is
// kept per row (data 4's sum keeps every row's projection in a Map).
class SumD {
  constructor() {
    this.total = 0
  }

  init(snap) {
    for (const row of snap.values()) this.total += row.n
  }

  apply(b) {
    const rs = b.rows
    for (let j = 0; j < rs.length; j++) {
      const d = rs[j]
      if (d.op !== 'add') this.total -= d.prev.n
      if (d.op !== 'remove') this.total += d.row.n
    }
  }
}

// A filter kept by a sink that keeps the keys that pass, not the rows (as
// V5-21 item 5 asks of data 5's operators); a reader of the view reads the
// rows from the source.
class FilterK {
  constructor(pred) {
    this.pred = pred
    this.keys = new Set()
  }

  init(snap) {
    for (const [k, row] of snap) if (this.pred(row)) this.keys.add(k)
  }

  apply(b) {
    const rs = b.rows
    for (let j = 0; j < rs.length; j++) {
      const d = rs[j]
      if (d.op !== 'remove' && this.pred(d.row)) this.keys.add(d.key)
      else this.keys.delete(d.key)
    }
  }
}

const PRED = (r) => r.n % 8 === 0

function attachView(D, h, kind) {
  if (kind === null) return null
  const v = { kind, node: null, top: null }
  if (kind === 'sum') v.node = h.sum('n')[D.node]
  else if (kind === 'top') v.node = h.za('n', 10)[D.node]
  else if (kind === 'filter') v.node = h.filter(PRED)[D.node]
  else if (kind === 'sumd' || kind === 'filterk') {
    const t = kind === 'sumd' ? new SumD() : new FilterK(PRED)
    v.sink = t
    h.sink({ init: (snap) => t.init(snap), apply: (b) => t.apply(b) })
  }
  else if (kind === 'topi') {
    const t = new TopK(10)
    v.top = t
    h.sink({ init: (snap) => t.init(snap), apply: (b) => t.apply(b) })
  }
  return v
}

// A view's answer, for the check: [the sum], the top 10's n (largest
// first), or the filter's rows by key.
function viewAnswer(v) {
  if (v.kind === 'sum') return v.node.value()
  if (v.kind === 'sumd') return v.sink.total
  if (v.kind === 'filterk') return v.sink.keys
  if (v.kind === 'topi') return v.top.values()
  if (v.kind === 'top') return v.node.currentOrder().map((k) => v.node.rowAt(k).n)
  const m = new Map()
  for (const [k, row] of v.node.view) m.set(k, JSON.stringify(row))
  return m
}

function viewStats(ctx) {
  const { view, leader } = ctx
  if (view === null) return null
  const s = leader.store
  const o = { kind: view.kind }
  if (view.top) o.rebuilds = view.top.rebuilds
  if (view.kind === 'filter') o.rows = view.node.view.size
  if (view.kind === 'filterk') o.rows = view.sink.keys.size
  if (s !== null) {
    o.made = s.made_
    o.hits = s.hits
    o.prevKept = s.prevKept
    if (s.byId) o.kept = s.count
    if (s.caching) o.keptByKey = s.cache.size
  }
  return o
}

// ── setup ─────────────────────────────────────────────────────────────────

async function setup(addonPath, form, rows) {
  const opt = parseForm(form)
  const addon = createRequire(import.meta.url)(addonPath)
  addon.setup(rows, opt.A ? 0 : 1, 0, 0, 32 | (opt.id || opt.keys || opt.ids ? 16 : 0), 64)
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  let h
  let leader
  if (opt.A) {
    // As P4-rust-judge's form A-R: a keyed source given data 4's array store
    // (key i is slot i); the lane and its write path are data 4's.
    const { Store } = await import(pathToFileURL(join(dataDir(), 'kernel', 'store.ts')).href)
    const arr = new Array(rows)
    for (let i = 0; i < rows; i++) arr[i] = row0(i)
    h = D.$({})
    h[D.node].store = Store.adoptArray(arr)
    const lane = D.lane(h, { origin: Symbol('p4-perf-reads'), onReject: (r) => { throw r.error } })
    leader = new LeaderA(addon, opt, h[D.node], lane, rows)
  } else {
    const cap = Number(process.env.RJ_CAP ?? rows)
    const got = install(D, addon, {
      cache: opt.key ? 'key' : opt.id ? 'id' : 'none',
      make: opt.proj ? 'proj' : opt.lazy ? 'lazy' : opt.shape ? 'shape' : 'full',
      fields: ['n'],
      rows,
      cap,
      bound: !!opt.bound,
      keys: !!opt.keys,
      ids: !!opt.ids,
    })
    h = got.h
    leader = new Leader(addon, opt, got.node, got.store)
  }
  const t0 = performance.now()
  const view = attachView(D, h, opt.view)
  const viewSetupS = round((performance.now() - t0) / 1000, 2)
  return { addon, D, h, keys, leader, opt, permille: 0, form, rows, view, viewSetupS }
}
// ── garbage collection, threads and helpers ───────────────────────────────

const GC_KIND = { [perf.NODE_PERFORMANCE_GC_MINOR]: 'minor', [perf.NODE_PERFORMANCE_GC_MAJOR]: 'major', [perf.NODE_PERFORMANCE_GC_INCREMENTAL]: 'incremental', [perf.NODE_PERFORMANCE_GC_WEAKCB]: 'weak' }

function watchGc() {
  const g = []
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

// CPU time of the main thread and of the whole process, in seconds, from
// the system's count of each thread's ticks.
function cpuNow() {
  const hz = 100
  let main = 0
  let all = 0
  try {
    for (const tid of readdirSync('/proc/self/task')) {
      const f = readFileSync(`/proc/self/task/${tid}/stat`, 'utf8')
      const parts = f.slice(f.lastIndexOf(')') + 2).split(' ')
      const t = (Number(parts[11]) + Number(parts[12])) / hz
      all += t
      if (Number(tid) === process.pid) main = t
    }
  } catch {
    return null
  }
  return { main, all }
}

const tick = () => new Promise((r) => setImmediate(r))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const round = (x, d = 4) => +x.toFixed(d)
const mem = () => {
  const m = process.memoryUsage()
  return { heapMB: round(m.heapUsed / 1e6, 1), rssMB: round(m.rss / 1e6, 1), externalMB: round(m.external / 1e6, 1) }
}
function pct(sorted, q) {
  return sorted[Math.min(sorted.length - 1, Math.floor(q * (sorted.length - 1)))]
}
function hist(d, n) {
  const h = new Map()
  const over = []
  for (let i = 0; i < n; i++) {
    const bkt = Math.floor(d[i] * 2000)
    if (bkt < 20000) h.set(bkt, (h.get(bkt) ?? 0) + 1)
    else over.push(round(d[i], 4))
  }
  return { hist: [...h.entries()].sort((x, y) => x[0] - y[0]), over }
}
function summary(d, n) {
  const sorted = Float64Array.from(d.subarray(0, n)).sort()
  let sum = 0
  for (let i = 0; i < n; i++) sum += d[i]
  return { p50: round(pct(sorted, 0.5)), p90: round(pct(sorted, 0.9)), p99: round(pct(sorted, 0.99)), p999: round(pct(sorted, 0.999)), max: round(sorted[n - 1]), mean: round(sum / n) }
}

// The Rust side over a window: ns a record of each part, and how busy its
// one thread was.
function rustOver(s0, s1, wallMs) {
  const d = (k) => s1[k] - s0[k]
  const recs = Math.max(1, d('records'))
  return {
    steps: d('steps'),
    records: d('records'),
    netWrites: d('netOk') + d('netNo'),
    refusedNet: d('netNo'),
    callsIn: d('callsIn'),
    callsUp: d('callsUp'),
    callsRefusedInRust: d('callNo'),
    jsOk: d('jsOk'),
    jsNo: d('jsNo'),
    jsRefusedInJs: d('jsRefused'),
    held: d('held'),
    heldMeanSteps: d('held') > 0 ? round(d('heldWait') / d('held'), 2) : 0,
    heldMaxSteps: s1.heldMax,
    holdTimeouts: d('holdTimeouts'),
    wakes: d('wakes'),
    nsPerRecord: {
      jsJudge: round(d('jsJudgeNs') / recs, 1),
      make: round(d('makeNs') / recs, 1),
      judge: round(d('judgeNs') / recs, 1),
      commit: round(d('commitNs') / recs, 1),
      out: round(d('outNs') / recs, 1),
      answer: round(d('answerNs') / recs, 1),
      busy: round(d('busyNs') / recs, 1),
    },
    busyShare: round(d('busyNs') / 1e6 / wallMs, 4),
    waitShare: round(d('waitNs') / 1e6 / wallMs, 4),
    lateMaxMs: round(s1.lateMaxNs / 1e6, 3),
  }
}

// ── P4's two lines ────────────────────────────────────────────────────────

// Records a second, flat out, as P4's rate(): the kernel thread makes and
// judges writes as fast as it can (it waits only when JavaScript is 16
// batches behind); 2 s warm-up, 10 s counted. The baseline's main thread
// polls without rest, yielding to the event loop every 64 polls, as P4's
// loop does. With +wait it waits for the kernel's wake (one when it has
// taken since the last), then takes until nothing is left.
async function rate(ctx, warmS = 2, countS = 10) {
  const { addon, leader, opt } = ctx
  let busy = 0
  let polls = 0
  let wakes = 0
  let ms
  let r0, s0, c0, cpu0, elu0
  const gc = { g: null, w: null }
  const begin = () => {
    gc.w = watchGc()
    r0 = leader.records
    c0 = leader.calls
    s0 = stats(addon)
    cpu0 = cpuNow()
    elu0 = performance.eventLoopUtilization()
  }
  if (!opt.wait) {
    addon.start(0, BATCH, 50_000, 0)
    const run = async (len) => {
      const t0 = performance.now()
      let t = t0
      while (t - t0 < len) {
        for (let k = 0; k < 64; k++) {
          const a = performance.now()
          leader.cycle(3)
          if (leader.lastBatches > 0) busy += performance.now() - a
          else polls++
        }
        await tick()
        t = performance.now()
      }
      return t - t0
    }
    await run(warmS * 1000)
    begin()
    busy = 0
    polls = 0
    ms = await run(countS * 1000)
  } else {
    const wake = () => {
      wakes++
      for (let g = 0; g < 64; g++) {
        leader.cycle(3)
        if (leader.lastBatches === 0 && leader.res[3] === 0 && leader.deferred.length === 0) break
      }
    }
    addon.start(0, BATCH, 50_000, 0, wake, opt.wake.kind, 1, 1)
    await sleep(warmS * 1000)
    begin()
    wakes = 0
    const t0 = performance.now()
    await sleep(countS * 1000)
    ms = performance.now() - t0
  }
  const s1 = stats(addon)
  const cpu1 = cpuNow()
  const elu = performance.eventLoopUtilization(elu0)
  const records = leader.records - r0
  addon.stop()
  const g = await gc.w.stop()
  let gcMs = 0
  let gcMax = 0
  for (let i = 0; i < g.length; i += 3) {
    gcMs += g[i + 1]
    gcMax = Math.max(gcMax, g[i + 1])
  }
  return {
    seconds: round(ms / 1000, 3),
    records,
    recordsPerSecond: Math.round(records / (ms / 1000)),
    calls: leader.calls - c0,
    main: opt.wait
      ? { eventLoopBusy: round(elu.utilization, 4), wakes, nsPerRecord: round((elu.active * 1e6) / Math.max(1, records), 1) }
      : { busyShare: round(busy / ms, 4), emptyPolls: polls, nsPerRecord: round((busy * 1e6) / Math.max(1, records), 1) },
    cores: cpu0 && cpu1 ? { main: round((cpu1.main - cpu0.main) / (ms / 1000), 2), process: round((cpu1.all - cpu0.all) / (ms / 1000), 2) } : null,
    rust: rustOver(s0, s1, ms),
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), maxMs: round(gcMax, 2) },
    view: viewStats(ctx),
  }
}

// Main-thread time per batch, paced: the kernel thread makes 256 writes
// every 5.12 ms for 60 s, judges, commits and applies them, and wakes the
// main thread (by the form's rule). Read two ways (see the head of this
// file): the window, as P4-rust-judge read it, and with the wake counted.
async function paced(ctx, seconds = 60, wps = 50_000, timed = false) {
  const { addon, leader, opt } = ctx
  const period = (BATCH / wps) * 1000
  const total = Math.round((seconds * 1000) / period)
  const cap = total + 64
  const s = new Float64Array(cap)
  const e = new Float64Array(cap)
  const idle = new Float64Array(cap)
  const nb = new Uint8Array(cap)
  let k = 0
  let empty = 0
  let seen = 0
  let done
  const finished = new Promise((r) => (done = r))
  if (timed) leader.t = { windows: 0, take: 0, fold: 0, calls: 0, read: 0, handIn: 0, records: 0, callsRun: 0 }
  const gc = watchGc()
  const s0 = stats(addon)
  const cpu0 = cpuNow()
  const elu0 = performance.eventLoopUtilization()
  const t0 = performance.now()
  const wake = () => {
    const a = performance.now()
    if (timed) leader.timedCycle(7)
    else leader.cycle(7) // bit 2: with the event loop's idle time
    const b = performance.now()
    seen += leader.lastSteps
    if (leader.lastBatches === 0 && leader.res[3] === 0) empty++
    else if (k < cap) {
      s[k] = a
      e[k] = b
      idle[k] = leader.res[8]
      nb[k] = leader.lastSteps
      k++
    }
    if (seen >= total) done()
  }
  addon.start(1, BATCH, wps, total, wake, opt.wake.kind, opt.wake.every, opt.wake.armed)
  const guard = setTimeout(done, seconds * 1000 + 30_000)
  await finished
  clearTimeout(guard)
  const wall = performance.now() - t0
  const elu = performance.eventLoopUtilization(elu0)
  const cpu1 = cpuNow()
  while (addon.running()) await sleep(5)
  const s1 = stats(addon)
  addon.stop()
  const g = await gc.stop()
  const n = k
  // The window, as P4-rust-judge read it.
  const d = new Float64Array(n)
  let multi = 0
  for (let i = 0; i < n; i++) {
    d[i] = e[i] - s[i]
    if (nb[i] > 1) multi++
  }
  // With the wake counted: busy time from the end of the last window to the
  // end of this one; the first window has no last and is left out.
  const w = new Float64Array(n)
  for (let i = 1; i < n; i++) w[i] = e[i] - e[i - 1] - (idle[i] - idle[i - 1]) / 1e6
  // Garbage collection: inside a window it counts (in both readings);
  // between windows it is taken out of the wake-counted reading.
  const inBatch = new Float64Array(n)
  const kinds = {}
  let inside = 0
  let between = 0
  let insideMax = 0
  let betweenMax = 0
  let insideMs = 0
  let gcMs = 0
  for (let j = 0; j < g.length; j += 3) {
    const at = g[j]
    const dur = g[j + 1]
    gcMs += dur
    const kind = GC_KIND[g[j + 2]] ?? String(g[j + 2])
    let lo = 0
    let hi = n - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (s[mid] <= at) lo = mid
      else hi = mid - 1
    }
    const where = n > 0 && s[lo] <= at && at <= e[lo] ? 'inside' : 'between'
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
      const next = n > 0 && s[lo] > at ? lo : lo + 1
      if (next < n && next > 0) w[next] -= dur
    }
  }
  const ws = w.subarray(1, n)
  // Per batch: a window that held several steps, divided by them (the
  // forms that wake once per 2 or 4 steps).
  const wb = new Float64Array(Math.max(0, n - 1))
  for (let i = 1; i < n; i++) wb[i - 1] = w[i] / Math.max(1, nb[i])
  const p99 = pct(Float64Array.from(d).sort(), 0.99)
  let top = 0
  let topGc = 0
  for (let i = 0; i < n; i++) {
    if (d[i] >= p99) {
      top++
      if (inBatch[i] > 0) topGc++
    }
  }
  let parts = null
  if (timed) {
    const t = leader.t
    parts = { windows: t.windows, msPerBatch: {} }
    for (const key of ['take', 'fold', 'calls', 'read', 'handIn']) parts.msPerBatch[key] = round(t[key] / t.windows, 5)
    parts.callsPerBatch = round(t.callsRun / t.windows, 2)
    parts.recordsPerBatch = round(t.records / t.windows, 2)
    leader.t = null
  }
  const hd = hist(d, n)
  const hw = hist(ws, ws.length)
  const hb = hist(wb, wb.length)
  return {
    seconds,
    target: wps,
    batches: n,
    steps: s1.steps - s0.steps,
    emptyWakes: empty,
    windowsWithMoreThanOneStep: multi,
    records: leader.records,
    calls: leader.calls,
    writesPerSecond: Math.round(((s1.netOk + s1.netNo + s1.callsIn - s0.netOk - s0.netNo - s0.callsIn) * 1e9) / (s1.wallNs - s0.wallNs)),
    ms: summary(d, n),
    msWithWake: summary(ws, ws.length),
    msWithWakePerBatch: summary(wb, wb.length),
    eventLoop: { busy: round(elu.utilization, 4), busyMsPerStep: round(elu.active / Math.max(1, s1.steps - s0.steps), 4) },
    cores: cpu0 && cpu1 ? { main: round((cpu1.main - cpu0.main) / (wall / 1000), 3), process: round((cpu1.all - cpu0.all) / (wall / 1000), 3) } : null,
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), inside, between, insideMs: round(insideMs, 2), insideMaxMs: round(insideMax, 3), betweenMaxMs: round(betweenMax, 3), batchesAtOrOverP99: top, ofThemWithAPause: topGc, kinds },
    rust: rustOver(s0, s1, wall),
    view: viewStats(ctx),
    parts,
    hist: hd.hist,
    over: hd.over,
    histWake: hw.hist,
    overWake: hw.over,
    histWakePerBatch: hb.hist,
    overWakePerBatch: hb.over,
  }
}

// The process's memory with the rows held and the view built, after full
// collections: before, then after 3 s flat out (every row changed about
// three times at a million rows, a hundred times at ten thousand).
async function memory(ctx) {
  const { addon, leader } = ctx
  const gc = globalThis.gc
  if (typeof gc !== 'function') throw new Error('p4-perf-reads: memory needs node --expose-gc')
  const full = () => {
    for (let i = 0; i < 4; i++) gc()
    return mem()
  }
  const before = full()
  addon.start(0, BATCH, 50_000, 0)
  const t0 = performance.now()
  while (performance.now() - t0 < 3000) {
    for (let k = 0; k < 64; k++) leader.cycle(3)
    await tick()
  }
  addon.stop()
  while (leader.cycle(3) > 0);
  const after = full()
  const st = stats(addon)
  return { before, after, records: leader.records, rustMB: round(st.rustBytes / 1e6, 1), columnsMB: leader.store ? round(leader.store.columnBytes() / 1e6, 1) : 0, view: viewStats(ctx) }
}

// ── the check ─────────────────────────────────────────────────────────────

// Lockstep: each kernel step runs inline, and the fold runs every fourth
// step (so reads between see the rows as data was last told, and a commit
// holds four steps, some rows changed more than once). A mirror sink keeps
// every row as data was told it, and checks each change's prev is the row it
// holds. At the end, against fresh reads of every row (the bytes
// read again, no cache, no way): every read through data; the mirror; the
// view; and, with a cache, every row it keeps.
async function check(ctx, steps, plant) {
  const { addon, leader, keys, opt, rows, view, h } = ctx
  const s = leader.store
  if (plant === 'stale') s.plantStale = true
  else if (plant === 'nodrop') s.plantNoDrop = true
  else if (plant === 'skip') s.plantSkip = 37
  const proj = opt.proj
  const show = (r) => (r === undefined ? 'undefined' : JSON.stringify(proj ? { n: r.n } : r))
  const raw = (i) => (opt.A ? leader.node.get(i) : s.read(keys[i]))
  const key = (i) => (opt.A || opt.ids ? i : keys[i])
  const mirror = new Map()
  for (let i = 0; i < rows; i++) mirror.set(key(i), show(raw(i)))
  let prevBad = 0
  let changes = 0
  // The sink reads every change's prev, and its row for every other change
  // (the rest it reads afresh), so with no view some changed rows are never
  // made, and a kept row can go stale.
  const rowOf = (k) => (opt.A ? leader.node.get(k) : s.read(opt.ids ? keys[k] : k))
  h.sink({
    apply(b) {
      for (const d of b.rows) {
        changes++
        if (d.op !== 'add' && show(d.prev) !== mirror.get(d.key)) prevBad++
        if (d.op === 'remove') mirror.delete(d.key)
        else mirror.set(d.key, show(changes % 2 === 0 ? d.row : rowOf(d.key)))
      }
    },
  })
  // Reads between folds, of rows the steps change, through the way.
  let early = 0
  for (let k = 0; k < steps; k++) {
    addon.step(BATCH)
    leader.cycle(k % 4 === 3 ? 3 : 2)
    if (k % 3 === 1) for (let j = 0; j < 64; j++) {
      const i = (k * 7919 + j * 104729) % rows
      const a = leader.node.get(key(i))
      if (show(a) !== mirror.get(key(i))) early++
    }
  }
  for (let g = 0; g < 8; g++) leader.cycle(3)
  let rowsDiffer = 0
  let mirrorDiffer = 0
  let sum = 0
  const fil = new Map()
  const ns = []
  for (let i = 0; i < rows; i++) {
    const r = raw(i)
    sum += r.n
    ns.push(r.n)
    if (r.n % 8 === 0) fil.set(key(i), JSON.stringify(r))
    if (show(leader.node.get(key(i))) !== show(r)) rowsDiffer++
    if (mirror.get(key(i)) !== show(r)) mirrorDiffer++
  }
  ns.sort((a, b) => b - a)
  let viewOk = true
  let got = null
  if (view !== null) {
    got = viewAnswer(view)
    if (view.kind === 'sum' || view.kind === 'sumd') viewOk = got === sum
    else if (view.kind === 'filterk') {
      viewOk = got.size === fil.size
      for (const k of fil.keys()) if (!got.has(k)) viewOk = false
    } else if (view.kind === 'filter') {
      viewOk = got.size === fil.size
      for (const [k, v] of fil) if (got.get(k) !== v) viewOk = false
    } else viewOk = JSON.stringify(got) === JSON.stringify(ns.slice(0, 10))
  }
  let keptBad = 0
  let kept = 0
  if (s !== null && s.byId) {
    for (let i = 0; i < rows; i++) {
      if (s.held[i] >= 0 && s.held[i] === s.ver[i]) {
        kept++
        if (show(s.rows[i]) !== show(raw(i))) keptBad++
      }
    }
  }
  const st = stats(addon)
  const r = {
    rows, steps, records: leader.records, changes, early, rowsDiffer, mirrorDiffer, prevBad, kept, keptBad,
    view: view === null ? null : { kind: view.kind, ok: viewOk, ...(view.kind.startsWith('filter') ? { rows: got.size } : view.kind.startsWith('sum') ? { sum: got } : { top: got }) },
    made: s ? s.made_ : null, prevKept: s ? s.prevKept : null,
    rust: { records: st.records, committed: st.committed, taken: st.taken },
  }
  r.ok = early === 0 && rowsDiffer === 0 && mirrorDiffer === 0 && prevBad === 0 && keptBad === 0 && viewOk && leader.records === st.records && st.records === steps * BATCH - st.netNo
  return r
}

// ── main ──────────────────────────────────────────────────────────────────

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [addonPath, form, mode, rowsArg, extra] = process.argv.slice(2)
  const rows = Number(rowsArg ?? 10_000)
  const MODES = ['check', 'rate', 'paced', 'memory']
  if (!addonPath || !parseForm(form ?? '') || !MODES.includes(mode) || !(rows > 0)) {
    console.error(`usage: node rd.mjs <addon> A|B[+${[...VIEWS, ...WAYS].join('|+')}] ${MODES.join('|')} <rows> [steps|run]`)
    process.exit(2)
  }
  const tLoad = performance.now()
  const ctx = await setup(addonPath, form, rows)
  const head = { probe: 'p4-perf-reads', form, mode, rows, node: process.version, loadS: round((performance.now() - tLoad) / 1000, 2), viewSetupS: ctx.viewSetupS }
  const plant = process.env.RJ_PLANT || null
  let r
  if (mode === 'check') {
    r = await check(ctx, Number(extra ?? 2000), plant)
    console.log(JSON.stringify({ ...head, plant, ...r }))
    if (!r.ok) {
      console.log(`FAILED p4-perf-reads check: ${form} at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4-perf-reads check: ${form} at ${rows} rows, ${r.records} records; rows, change records, the view${r.kept ? ` and ${r.kept} kept rows` : ''} equal fresh reads`)
  } else if (mode === 'rate') {
    r = await rate(ctx, Number(process.env.RJ_WARM ?? 2), Number(process.env.RJ_COUNT ?? 10))
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else if (mode === 'paced') {
    r = await paced(ctx, Number(process.env.RJ_SECONDS ?? 60))
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else {
    r = await memory(ctx)
    console.log(JSON.stringify({ ...head, ...r }))
  }
  process.exit(0)
}
