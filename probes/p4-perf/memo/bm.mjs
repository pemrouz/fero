// Probe P4-perf, the stacked form: P4-rust-judge's form B-R (rows held as
// bytes in Rust; Rust judges the built-in check and applies), with the ways
// that helped on the Rust side, on the main thread and for served views, all
// at once, read the way P4 was read, against the baseline run in turn.
//
// Copied from probes/p4-perf/best for the memo of rows handed out
// (probes/p4-perf/memo). Added: the forms +memo and +memo0, the mode
// mcheck, the memo's counts in the results, and a check of the memo's rows
// at the end of every check. Nothing else changed.
//
// A form is `<addon>:<base>[+<view>]`:
//   base:...   the baseline: P4-rust-judge's own addon, unchanged, and its
//              own backing (probes/p4-rust-judge/backing.mjs). In a rate run
//              its main thread polls, as P4's loop does.
//   best:...   this folder's addon with the stacked ways (src/engine.rs,
//              O_STACK and the bits below) and this folder's backing. Its
//              main thread waits for the kernel's wake, in every mode.
//   B          plain writes
//   B-mix      as B, with 100 in 1,000 writes a method call that JavaScript
//              judges; Rust tests its write again (best: each call brings
//              its row up, and holds its row's place in line)
//   +sumd      a served view: a running sum kept by a sink from each change's
//              row and prev (probes/p4-perf/reads)
//   +filterk   a served view: a filter kept by a sink that keeps keys
//   +topi      a served view: a top 10 kept by a sink with a reserve of 40
//   +sum       data 4's own sum('n'), unchanged
//   +cw        best only, a dial: while the kernel is busy (flat out), it
//              wakes the main thread at most once in 200 us; idle (paced,
//              between steps) it wakes it at once, as without the dial
//   +memo      best only (probes/p4-perf/memo): the memo of rows handed out
//              (backing.mjs `memo`, strong), with 100,000 rows (or every row,
//              if fewer) read by key through data's get at setup, every
//              7,919th row; the harness keeps none of them. Without a view,
//              its lean notices carry the slot (O_SLOTNOTE)
//   +memo0     as +memo, with no row read at setup: nothing handed out
//   With a view, the best form tells data with full notices that carry the
//   slot, keys rows by slot number and makes only field n; without one, its
//   notices are lean and nothing is told per row.
//
//   node bm.mjs <addon> <form> check  <rows> [steps]   lockstep: rows, versions and counts equal a plain model (no view)
//   node bm.mjs <addon> <form> vcheck <rows> [steps]   lockstep: a view, its change records and reads equal fresh reads
//   node bm.mjs <addon> <form> audit  <rows> [steps]   the kernel on its own thread: the order holds
//   node bm.mjs <addon> <form> mcheck <rows> [steps]   lockstep, a memo form: reads by key equal the rows data was
//                                                      last told, and give the same object until the row changes
//   node bm.mjs <addon> <form> rate   <rows> [run]     P4's rate line: flat out, 2 s warm-up, 10 s counted
//   node bm.mjs <addon> <form> paced  <rows> [run]     P4's batch line: 50,000 writes a second, 60 s
//   node --expose-gc bm.mjs <addon> <form> memory <rows>
//
// Each prints one JSON line. DATA_DIR names the data checkout. RJ_PLANT
// plants a known mistake for the checks; the check must then fail. In the
// memo's forms, every check also compares each row the memo holds at the end
// with a fresh read.
// RJ_HOLD_STEPS sets the steps after which a hold ends (64). RJ_WARM,
// RJ_COUNT and RJ_SECONDS shorten the timed modes for a smoke run.
//
// The paced runs read each batch two ways (as probes/p4-perf/rust and main):
// the window, from the wake's first line of JavaScript to its last, as
// P4-rust-judge read it; and with the wake counted, the window plus the event
// loop's busy time since the window before it, read from the loop's own idle
// time, less the garbage collection pauses that fell between windows.

import { createRequire } from 'node:module'
import { readdirSync, readFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { PerformanceObserver, performance, constants as perf } from 'node:perf_hooks'
import { BATCH, SLOTS, dataDir, slotOf } from '../../p4/p4.mjs'
import { In, Out } from './codec.mjs'
import { Shaped } from './make.mjs'
import { install as installBest } from './backing.mjs'
import { install as installBase } from '../../p4-rust-judge/backing.mjs'

const row0 = (n) => ({ name: 'user', n, tags: ['a', 'b'] })
const REFUSED_AT = 1e19 // an audit's version at or over this is 2^64 - 1: refused

// The stacked form's option bits (src/engine.rs, O_*).
const O_ROWS = 2
const O_STACK = 4 | 8 | 16 | 32 | 128 | 256 | 1024
const O_LEAN = 2048
const O_SLOTNOTE = 4096
const O_HOLD = 8192
const O_HASHED = 16384

// The addon's counters, then its extra values. The baseline's addon has the
// first list (23); this folder's the second (33, src/engine.rs C_*).
const C_BASE = ['steps', 'busyNs', 'jsJudgeNs', 'makeNs', 'judgeNs', 'commitNs', 'outNs', 'answerNs', 'records', 'netOk', 'netNo', 'jsOk', 'jsNo', 'jsRefused', 'callsUp', 'lateMaxNs', 'waitNs', 'batches', 'takes', 'handIns', 'gets', 'wallNs', 'apply2Ns']
const C_BEST = ['steps', 'busyNs', 'jsJudgeNs', 'makeNs', 'judgeNs', 'commitNs', 'outNs', 'answerNs', 'records', 'netOk', 'netNo', 'jsOk', 'jsNo', 'jsRefused', 'callsUp', 'lateMaxNs', 'waitNs', 'batches', 'takes', 'handIns', 'gets', 'wallNs', 'linkWaitNs', 'linkMakeNs', 'parseNs', 'lookupNs', 'wakes', 'held', 'heldWait', 'heldMax', 'callNo', 'holdTimeouts', 'callsIn']
const TAIL = ['committed', 'taken', 'storeApplied', 'pendingCalls', 'rustBytes']
const ALL = new Set([...C_BASE, ...C_BEST])
function stats(addon) {
  const s = new Float64Array(48)
  const n = addon.stats(s)
  const names = [...(n > C_BASE.length + TAIL.length ? C_BEST : C_BASE), ...TAIL]
  const o = {}
  names.forEach((k, i) => (o[k] = s[i]))
  for (const k of ALL) o[k] ??= 0
  // The baseline has no count of calls in: every call goes up.
  if (n <= C_BASE.length + TAIL.length) o.callsIn = o.callsUp
  return o
}

// ── the form ──────────────────────────────────────────────────────────────

const VIEWS = ['sumd', 'filterk', 'topi', 'sum']
const COALESCE_US = 200
const HANDED = 100_000 // rows read by key at setup in the +memo forms

function parseForm(form) {
  const m = /^(base|best):(B|B-mix)((?:\+[a-z0-9]+)*)$/.exec(form)
  if (m === null) return null
  const o = { kind: m[1], best: m[1] === 'best', base: m[2], mix: m[2] === 'B-mix', view: null, coalesce: 0, memo: false, handed: 0 }
  for (const t of m[3].split('+').slice(1)) {
    if (t === 'cw' && o.best && o.coalesce === 0) o.coalesce = COALESCE_US
    else if ((t === 'memo' || t === 'memo0') && o.best && !o.memo) {
      o.memo = true
      o.handed = t === 'memo' ? HANDED : 0
    } else if (!VIEWS.includes(t) || o.view !== null) return null
    else o.view = t
  }
  if (o.view !== null && o.mix) return null // the views run with plain writes, as probes/p4-perf/reads
  if (o.memo && o.mix) return null // the memo is read with plain writes
  o.lean = o.best && o.view === null
  o.rows = o.best && o.mix
  o.hold = o.best && o.mix
  o.wait = o.best
  o.opts = o.best ? O_STACK | (o.mix ? O_ROWS | O_HOLD : 0) | (o.view === null ? O_LEAN : O_SLOTNOTE | O_HASHED) : 0
  if (o.memo && o.view === null) o.opts |= O_SLOTNOTE // the memo drops rows by the slot a notice carries
  return o
}

// ── the leader's main thread ──────────────────────────────────────────────

class Leader {
  constructor(addon, opt, node, store) {
    this.a = addon
    this.mix = opt.mix
    this.lean = opt.lean
    this.best = opt.best
    this.node = node
    this.store = store
    this.buf = new Uint8Array(8 << 20) // the buffer the caller owns, for take
    this.ids = new Uint32Array(16)
    this.cb = new Uint8Array(1 << 20) // the calls
    this.res = new Float64Array(8)
    // The calls' rows, when they bring them, are made by the shaped decoder.
    this.cin = opt.rows ? new Shaped(this.cb) : new In(this.cb)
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
  }

  fold(n) {
    if (this.lean) return this.store.tellLean(this.node, this.buf, n, this.res[7])
    if (this.best) return this.store.tell(this.node, this.buf, n)
    return this.store.tell(this.node, this.buf, n, null)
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

  // The calls: each has a tag, a call id, the row's key, its slot, the
  // version the caller last saw, and an argument (when the calls bring their
  // row, then the row's bytes and version as applied at the end of its step).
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
      this.send(out.u8, out.p)
      this.handed += made
    }
  }

  // One method call, judged here, as P4-rust-judge's: it waits until the
  // fold has reached what was committed when it came (not when it brings
  // its row); the app's function reads the row; the guard is tested against
  // the version read; the write goes down guarded by that version, so Rust
  // tests it again at the log end.
  call(c) {
    const o = this.out
    if (this.plant !== 'stale-app' && !this.snap) {
      if (this.batches < c.need) {
        this.deferred.push(c)
        this.deferredN++
        return 0
      }
    }
    const row = this.snap ? c.row : this.node.get(c.key)
    const ver = this.snap ? c.ver : this.store.verOf(c.key)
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

// ── the served views (probes/p4-perf/reads) ───────────────────────────────

// A top 10 kept by a sink: each row's n in a Map and the 40 largest in
// order; one pass over the Map refills the 40 when fewer than 10 are left.
class TopK {
  constructor(k, reserve = 4 * k) {
    this.k = k
    this.r = reserve
    this.val = new Map() // key -> n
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
// kept per row.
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

// A filter kept by a sink that keeps the keys that pass, not the rows.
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
  const v = { kind, node: null, sink: null }
  if (kind === 'sum') v.node = h.sum('n')[D.node]
  else {
    const t = kind === 'sumd' ? new SumD() : kind === 'filterk' ? new FilterK(PRED) : new TopK(10)
    v.sink = t
    h.sink({ init: (snap) => t.init(snap), apply: (b) => t.apply(b) })
  }
  return v
}

function viewAnswer(v) {
  if (v.kind === 'sum') return v.node.value()
  if (v.kind === 'sumd') return v.sink.total
  if (v.kind === 'filterk') return v.sink.keys
  return v.sink.values()
}

// ── setup ─────────────────────────────────────────────────────────────────

async function setup(addonPath, form, rows, stale = 0) {
  const opt = parseForm(form)
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  // Threads before the addon is loaded: any made after are Rust's (or
  // Node's, made lazily; those are named and counted apart).
  const before = new Set(threadTimes().keys())
  const addon = createRequire(import.meta.url)(addonPath)
  const permille = opt.mix ? Number(process.env.RJ_CALLS ?? 100) : 0
  if (opt.best) {
    if (typeof addon.dump !== 'function') throw new Error('p4-perf-best: best:... needs this folder\'s addon')
    addon.setup(rows, 1, permille, stale, opt.opts, Number(process.env.RJ_HOLD_STEPS ?? 64))
  } else addon.setup(rows, 1, permille, stale)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  let got
  const memo = opt.memo ? 'strong' : null
  if (opt.best) got = installBest(D, addon, opt.view === null ? { memo } : { ids: true, fields: ['n'], memo })
  else {
    // No cache of made rows (as P4-rust-judge's runs). The baseline's addon
    // has no full pass, so a view's first pass reads each row by key.
    got = installBase(D, addon, { cache: false })
    const s = got.store
    s.each = (fn) => {
      for (let i = 0; i < rows; i++) {
        const r = s.get(keys[i])
        if (r !== undefined) fn(keys[i], r)
      }
    }
  }
  const leader = new Leader(addon, opt, got.node, got.store)
  const t0 = performance.now()
  const view = attachView(D, got.h, opt.view)
  const viewSetupS = round((performance.now() - t0) / 1000, 2)
  // The memo's forms: rows handed out to app code, read by key through
  // data's get; the harness keeps none of them, the memo keeps each until
  // its row changes.
  const handed = Math.min(opt.handed, rows)
  for (let j = 0; j < handed; j++) got.node.get(keys[(j * 7919) % rows])
  return { addon, D, h: got.h, keys, leader, opt, permille, form, rows, view, viewSetupS, before, handed }
}

// The memo at the end of a check: every row it holds must equal a fresh read
// (P4's decoder, no way) and carry the version data holds.
function memoDiffers(ctx) {
  const s = ctx.leader.store
  if (!ctx.opt.memo) return 0
  let bad = 0
  for (const [k, r, v] of [...s.memoRows()]) {
    const fresh = s.read(k)
    if (r !== undefined && JSON.stringify(r) !== JSON.stringify(fresh)) bad++
    if (v !== s.verOf()) bad++
  }
  return bad
}

// The memo's counts, for the results.
function memoCounts(ctx) {
  const s = ctx.leader.store
  if (!ctx.opt.memo) return null
  return { handed: ctx.handed, held: s.memoSize(), kept: s.kept, drops: s.drops }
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

// Each thread's CPU time, from the system's own count (ns).
function threadTimes() {
  const out = new Map()
  for (const t of readdirSync('/proc/self/task')) {
    try {
      const comm = readFileSync(`/proc/self/task/${t}/comm`, 'utf8').trim()
      const ns = Number(readFileSync(`/proc/self/task/${t}/schedstat`, 'utf8').split(' ')[0])
      out.set(t, { comm, ns })
    } catch {}
  }
  return out
}

// The cores each kind of thread used between two readings: the main thread;
// this folder's named threads (fero-kernel, fero-link); the baseline's
// threads, which have no names, as rust (made after the addon was loaded);
// V8's helpers (garbage collection, compiling); Node's others.
function coresOver(a, b, wallMs, before) {
  const cat = {}
  for (const [tid, x] of b) {
    const y = a.get(tid)
    const d = x.ns - (y ? y.ns : 0)
    let k
    if (Number(tid) === process.pid) k = 'main'
    else if (x.comm.startsWith('fero-')) k = x.comm
    else if (before !== null && !before.has(tid)) k = 'rust'
    else if (x.comm.startsWith('V8')) k = 'v8'
    else k = 'nodeOther'
    cat[k] = (cat[k] ?? 0) + d
  }
  const o = {}
  let all = 0
  for (const [k, d] of Object.entries(cat)) {
    o[k] = round(d / 1e6 / wallMs, 3)
    all += d
  }
  o.threads = round(all / 1e6 / wallMs, 3)
  return o
}

// The whole process's CPU time (s), threads that ended included, and the
// main thread's, from the system's own counts.
function procCpu() {
  try {
    const f = readFileSync('/proc/self/stat', 'utf8')
    const parts = f.slice(f.lastIndexOf(')') + 2).split(' ')
    const all = (Number(parts[11]) + Number(parts[12])) / 100
    const main = Number(readFileSync(`/proc/self/task/${process.pid}/schedstat`, 'utf8').split(' ')[0]) / 1e9
    return { all, main }
  } catch {
    return null
  }
}

// The whole box's busy time (ns), from the system's own count: to see what
// else ran beside a timed run (the box is shared).
function boxBusy() {
  try {
    const f = readFileSync('/proc/stat', 'utf8').split('\n')[0].trim().split(/\s+/).slice(1).map(Number)
    return ((f[0] + f[1] + f[2] + f[5] + f[6] + f[7]) * 1e9) / 100
  } catch {
    return 0
  }
}

// Huge pages the process holds, from the system's own count (MB).
function hugeMB() {
  try {
    const m = /AnonHugePages:\s+(\d+)/.exec(readFileSync('/proc/self/smaps_rollup', 'utf8'))
    return m ? round(Number(m[1]) / 1024, 1) : 0
  } catch {
    return -1
  }
}

const tick = () => new Promise((r) => setImmediate(r))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const round = (x, d = 4) => +x.toFixed(d)
const mem = () => {
  const m = process.memoryUsage()
  return { heapMB: round(m.heapUsed / 1e6, 1), rssMB: round(m.rss / 1e6, 1), externalMB: round(m.external / 1e6, 1), hugeMB: hugeMB() }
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
// kernel thread was.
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
      linkWait: round(d('linkWaitNs') / recs, 1),
      parse: round(d('parseNs') / recs, 1),
      lookup: round(d('lookupNs') / recs, 1),
      judge: round(d('judgeNs') / recs, 1),
      commit: round(d('commitNs') / recs, 1),
      out: round(d('outNs') / recs, 1),
      answer: round(d('answerNs') / recs, 1),
      busy: round(d('busyNs') / recs, 1),
      linkMake: round(d('linkMakeNs') / recs, 1),
    },
    busyShare: round(d('busyNs') / 1e6 / wallMs, 4),
    waitShare: round(d('waitNs') / 1e6 / wallMs, 4),
    lateMaxMs: round(s1.lateMaxNs / 1e6, 3),
  }
}

// The wake callback's work: take until nothing is left (a waiting main
// thread is woken only when it has taken since the last wake, so it must
// take what came meanwhile).
function drainAll(leader) {
  for (let g = 0; g < 64; g++) {
    leader.cycle(3)
    if (leader.lastBatches === 0 && leader.res[3] === 0 && leader.deferred.length === 0) break
  }
}

function start(ctx, mode, max, wake) {
  const { addon, opt } = ctx
  if (opt.best) {
    if (wake === undefined) addon.start(mode, BATCH, 50_000, max)
    else addon.start(mode, BATCH, 50_000, max, wake, 0, 1, opt.coalesce)
  } else if (wake === undefined) addon.start(mode, BATCH, 50_000, max)
  else addon.start(mode, BATCH, 50_000, max, wake)
}

// ── P4's two lines ────────────────────────────────────────────────────────

// Records a second, flat out, as P4's rate(): the kernel thread makes and
// judges writes as fast as it can (it waits only when JavaScript is 16
// batches behind); 2 s warm-up, 10 s counted. The baseline's main thread
// polls without rest, yielding to the event loop every 64 polls, as P4's
// loop does. The stacked form's waits for the kernel's wake (one when it
// has taken since the last), then takes until nothing is left.
async function rate(ctx, warmS = 2, countS = 10) {
  const { addon, leader, opt } = ctx
  let busy = 0
  let polls = 0
  let wakes = 0
  let ms
  let r0, s0, c0, th0, bx0, elu0, gcw
  const begin = () => {
    gcw = watchGc()
    r0 = leader.records
    c0 = leader.calls
    s0 = stats(addon)
    th0 = threadTimes()
    bx0 = boxBusy()
    elu0 = performance.eventLoopUtilization()
  }
  if (!opt.wait) {
    start(ctx, 0, 0)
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
    start(ctx, 0, 0, () => {
      wakes++
      drainAll(leader)
    })
    await sleep(warmS * 1000)
    begin()
    wakes = 0
    const t0 = performance.now()
    await sleep(countS * 1000)
    ms = performance.now() - t0
  }
  const bx1 = boxBusy()
  const th1 = threadTimes()
  const s1 = stats(addon)
  const elu = performance.eventLoopUtilization(elu0)
  const records = leader.records - r0
  addon.stop()
  const g = await gcw.stop()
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
    rust: rustOver(s0, s1, ms),
    cores: coresOver(th0, th1, ms, ctx.before),
    boxCores: round((bx1 - bx0) / 1e6 / ms, 3),
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), maxMs: round(gcMax, 2) },
  }
}

// Main-thread time per batch, paced: the kernel thread makes 256 writes
// every 5.12 ms for 60 s, judges, commits and applies them, and wakes the
// main thread. A batch's window is the wake's work: the take crossing,
// telling data, and with calls, running them and the hand-in crossing.
// Garbage collection pauses inside a window count in it. A wake that finds
// nothing is not a window, and a window that held two steps counts once.
// No timer runs during the run: the wakes say when the last step was taken.
async function paced(ctx, seconds = 60, wps = 50_000) {
  const { addon, leader, opt } = ctx
  const period = (BATCH / wps) * 1000
  const total = Math.round((seconds * 1000) / period)
  const cap = total + 64
  const s = new Float64Array(cap)
  const e = new Float64Array(cap)
  const wk = new Float64Array(cap) // the loop's busy time since the window before: the wake
  const pe = new Float64Array(cap) // where that window ended
  const nb = new Uint8Array(cap)
  let k = 0
  let empty = 0
  let seen = 0
  let done
  const finished = new Promise((r) => (done = r))
  const elu = performance.eventLoopUtilization
  const memoAtStart = leader.store.memoSize ? leader.store.memoSize() : 0
  const gc = watchGc()
  const s0 = stats(addon)
  const cpu0 = procCpu()
  const bx0 = boxBusy()
  const elu0 = elu()
  let lastEnd = performance.now()
  let lastIdle = elu0.idle
  const t0 = performance.now()
  const wake = () => {
    // The loop's idle time does not move inside a callback, so this reading
    // is also the one at its end.
    const idle = elu().idle
    const a = performance.now()
    leader.cycle(3)
    const b = performance.now()
    const busyBefore = a - lastEnd - (idle - lastIdle)
    const before = lastEnd
    lastEnd = b
    lastIdle = idle
    seen += leader.lastSteps
    if (leader.lastBatches === 0 && leader.res[3] === 0) empty++
    else if (k < cap) {
      s[k] = a
      e[k] = b
      wk[k] = busyBefore
      pe[k] = before
      nb[k] = leader.lastSteps
      k++
    }
    if (seen >= total) done()
  }
  if (opt.best) addon.start(1, BATCH, wps, total, wake, 0, 1, opt.coalesce)
  else addon.start(1, BATCH, wps, total, wake)
  const guard = setTimeout(done, seconds * 1000 + 30_000)
  await finished
  clearTimeout(guard)
  const complete = seen >= total
  const wall = performance.now() - t0
  const cpu1 = procCpu()
  const bx1 = boxBusy()
  const eluAll = elu(elu0)
  while (addon.running()) await sleep(5)
  const s1 = stats(addon)
  addon.stop()
  const g = await gc.stop()
  const n = k
  const d = new Float64Array(n)
  let multi = 0
  for (let i = 0; i < n; i++) {
    d[i] = e[i] - s[i]
    if (nb[i] > 1) multi++
  }
  // Garbage collection: inside a window it counts (in both readings);
  // between windows it is taken out of the wake.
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
      // The window after the pause: its wake is where the pause fell.
      const next = n > 0 && s[lo] > at ? lo : lo + 1
      if (next < n && pe[next] <= at) wk[next] -= dur
    }
  }
  for (let i = 0; i < n; i++) if (wk[i] < 0) wk[i] = 0
  const both = new Float64Array(n)
  for (let i = 0; i < n; i++) both[i] = d[i] + wk[i]
  const p99 = pct(Float64Array.from(d).sort(), 0.99)
  let top = 0
  let topGc = 0
  let over = 0
  let overBoth = 0
  for (let i = 0; i < n; i++) {
    if (d[i] > 0.3) over++
    if (both[i] > 0.3) overBoth++
    if (d[i] >= p99) {
      top++
      if (inBatch[i] > 0) topGc++
    }
  }
  const hd = hist(d, n)
  const hb = hist(both, n)
  return {
    seconds,
    complete,
    target: wps,
    batches: n,
    steps: s1.steps - s0.steps,
    emptyWakes: empty,
    windowsWithMoreThanOneStep: multi,
    records: leader.records,
    calls: leader.calls,
    writesPerSecond: Math.round(((s1.netOk + s1.netNo + s1.callsIn - s0.netOk - s0.netNo - s0.callsIn) * 1e9) / (s1.wallNs - s0.wallNs)),
    ms: summary(d, n),
    wake: summary(wk, n),
    msWithWake: summary(both, n),
    windowsOver: { window: over, withWake: overBoth },
    eventLoop: { busy: round(eluAll.utilization, 4), busyMsPerStep: round(eluAll.active / Math.max(1, s1.steps - s0.steps), 4) },
    cores: cpu0 && cpu1 ? { main: round((cpu1.main - cpu0.main) / (wall / 1000), 3), process: round((cpu1.all - cpu0.all) / (wall / 1000), 3) } : null,
    boxCores: round((bx1 - bx0) / 1e6 / wall, 3),
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), inside, between, insideMs: round(insideMs, 2), insideMaxMs: round(insideMax, 3), betweenMaxMs: round(betweenMax, 3), batchesAtOrOverP99: top, ofThemWithAPause: topGc, kinds },
    rust: rustOver(s0, s1, wall),
    memo: opt.memo ? { atStart: memoAtStart, ...memoCounts(ctx) } : null,
    hist: hd.hist,
    over: hd.over,
    histWake: hb.hist,
    overWake: hb.over,
  }
}

// The process's memory with the rows held, after setup and 3 s flat out,
// then full collections.
async function memory(ctx) {
  const { addon, leader, opt } = ctx
  const gc = globalThis.gc
  if (typeof gc !== 'function') throw new Error('p4-perf-best: memory needs node --expose-gc')
  gc()
  gc()
  const before = mem()
  if (opt.wait) {
    start(ctx, 0, 0, () => drainAll(leader))
    await sleep(3000)
  } else {
    start(ctx, 0, 0)
    const t0 = performance.now()
    while (performance.now() - t0 < 3000) {
      for (let k = 0; k < 64; k++) leader.cycle(3)
      await tick()
    }
  }
  addon.stop()
  for (let g = 0; g < 1000 && leader.cycle(3) > 0; g++);
  gc()
  gc()
  await sleep(100)
  gc()
  const st = stats(addon)
  return { beforeRun: before, afterRun: mem(), rustBytes: st.rustBytes }
}

// ── the checks ────────────────────────────────────────────────────────────

// A plain model of the whole path, fed the same writes in the same order (as
// P4-rust-judge's), with the fairness rule when the form has it
// (probes/p4-perf/main): a call whose guard is current holds its row; asks
// on a held row wait, in order; the call's write (or its refusal) ends the
// hold, and the asks that waited are judged then; a hold ends after
// `holdSteps` steps in any case.
class Model {
  constructor(rows, keys, permille, stale, snap, hold, holdSteps) {
    this.snap = snap
    this.hold = hold
    this.holdSteps = holdSteps
    this.rows = rows
    this.keys = keys
    this.permille = permille
    this.stale = stale
    this.x = 0x9e3779b9
    this.y = 0x2545f491
    this.c = 0
    this.stepNo = 0
    this.fv = new Float64Array(rows) // the clients' versions, from the answers
    this.mv = new Float64Array(rows) // the log end
    this.mr = new Array(rows)
    this.dv = new Float64Array(rows) // as data holds them
    this.dr = new Array(rows)
    for (let i = 0; i < rows; i++) this.mr[i] = this.dr[i] = row0(i)
    this.seq = new Uint32Array(SLOTS)
    this.pending = new Map()
    this.inbox = []
    this.tail = []
    this.committed = 0
    this.folded = 0
    this.deferred = []
    this.arrived = []
    this.held = new Uint8Array(rows)
    this.holds = new Map() // row -> { tag, since, queue }
    this.callRows = new Map() // tag -> row
    this.answers = null
    this.calls = null
    this.recs = 0
    this.n = { netOk: 0, netNo: 0, jsOk: 0, jsNo: 0, jsRefused: 0, calls: 0, callsUp: 0, callNo: 0, held: 0, holdTimeouts: 0, deferred: 0, staleMade: 0 }
  }

  judge(i, field, value, guard, tag, js, kind) {
    const n = this.n
    if (this.mv[i] !== guard) {
      this.answers.push([tag, -1, kind])
      if (js) n.jsNo++
      else n.netNo++
      return
    }
    const seq = ++this.seq[slotOf(this.keys[i])]
    this.mv[i] = seq
    this.mr[i] = field === undefined ? structuredClone(value) : { ...this.mr[i], [field]: value }
    this.tail.push(i, field, value, seq)
    this.answers.push([tag, seq, kind])
    if (js) n.jsOk++
    else n.netOk++
    this.recs++
  }

  // One ask as it arrives, or as it leaves a hold (kind: who hears).
  arrive(a, kind) {
    const i = a.i
    if (a.kind === 'write') {
      if (this.hold && this.held[i]) return this.queue(a)
      return this.judge(i, a.field, a.value, a.guard, a.tag, false, kind)
    }
    if (this.hold) {
      if (this.held[i]) return this.queue(a)
      if (this.mv[i] !== a.guard) {
        this.answers.push([a.tag, -1, 'call'])
        this.n.callNo++
        return
      }
      this.held[i] = 1
      this.holds.set(i, { tag: a.tag, since: this.stepNo, queue: [] })
      this.callRows.set(a.tag, i)
    }
    this.n.callsUp++
    this.calls.push({ tag: a.tag, i, guard: a.guard, arg: a.arg })
  }

  queue(a) {
    this.holds.get(a.i).queue.push(a)
    this.n.held++
  }

  releaseCall(tag) {
    const i = this.callRows.get(tag)
    if (i === undefined) return
    this.callRows.delete(tag)
    this.releaseRow(i)
  }

  releaseRow(i) {
    const h = this.holds.get(i)
    if (h === undefined) return
    this.holds.delete(i)
    this.held[i] = 0
    for (const a of h.queue) {
      if (this.held[i]) {
        this.holds.get(i).queue.push(a)
        continue
      }
      this.arrive(a, a.kind === 'write' ? i : 'call')
    }
  }

  step(count) {
    this.answers = []
    this.calls = []
    this.recs = 0
    for (const w of this.inbox) {
      if (w.kind === 3) this.answers.push([w.tag, -1, 'call'])
      else this.judge(w.i, 'n', w.value, w.guard, w.tag, true, 'call')
      if (this.hold) this.releaseCall(w.tag)
    }
    this.inbox = []
    if (this.hold && this.holds.size > 0) {
      const due = [...this.holds.entries()].filter(([, h]) => h.since + this.holdSteps <= this.stepNo).map(([r, h]) => [r, h.tag]).sort((a, b) => a[0] - b[0])
      for (const [r, tag] of due) {
        this.callRows.delete(tag)
        this.releaseRow(r)
        this.n.holdTimeouts++
      }
    }
    const c0 = this.c
    const rowsOf = []
    for (let k = 0; k < count; k++) {
      let x = this.x
      x ^= x << 13
      x ^= x >>> 17
      x ^= x << 5
      this.x = x
      const i = (x >>> 0) % this.rows
      let call = false
      if (this.permille > 0) {
        let y = this.y
        y ^= y << 13
        y ^= y >>> 17
        y ^= y << 5
        this.y = y
        call = (y >>> 0) % 1000 < this.permille
      }
      const c = this.c
      let guard = this.fv[i]
      if (this.stale !== 0 && c % this.stale === 0) {
        guard = this.fv[i] - 1
        this.n.staleMade++
      }
      if (call) {
        this.pending.set(c, i)
        this.n.calls++
        this.arrive({ kind: 'call', tag: c, i, guard, arg: (c & 0xff) + 1 }, 'call')
      } else if ((c & 1) === 0) this.arrive({ kind: 'write', tag: c, i, field: 'n', value: c & 0xfffff, guard }, 'net')
      else this.arrive({ kind: 'write', tag: c, i, field: undefined, value: row0(c & 0xfffff), guard }, 'net')
      rowsOf.push(i)
      this.c++
    }
    for (const [tag, seq, kind] of this.answers) {
      let i
      if (kind === 'call') {
        i = this.pending.get(tag)
        this.pending.delete(tag)
      } else if (kind === 'net') i = rowsOf[tag - c0]
      else i = kind
      if (i !== undefined && seq >= 0) this.fv[i] = seq
    }
    this.committed += Math.ceil(this.recs / BATCH)
    for (const c of this.calls) {
      c.need = this.committed
      if (this.snap) {
        c.row = this.mr[c.i] // the row as applied at the end of the step
        c.ver = this.mv[c.i]
      }
      this.arrived.push(c)
    }
    this.stepNo++
  }

  fold() {
    const t = this.tail
    for (let j = 0; j < t.length; j += 4) {
      const i = t[j]
      this.dr[i] = t[j + 1] === undefined ? t[j + 2] : { ...this.dr[i], [t[j + 1]]: t[j + 2] }
      this.dv[i] = t[j + 3]
    }
    this.tail = []
    this.folded = this.committed
  }

  runCalls() {
    const out = []
    const list = this.deferred.concat(this.arrived)
    this.deferred = []
    this.arrived = []
    for (const c of list) {
      if (!this.snap && this.folded < c.need) {
        this.deferred.push(c)
        this.n.deferred++
        continue
      }
      const ver = this.snap ? c.ver : this.dv[c.i]
      const row = this.snap ? c.row : this.dr[c.i]
      if (ver !== c.guard) {
        out.push({ kind: 3, tag: c.tag })
        this.n.jsRefused++
        continue
      }
      out.push({ kind: 1, tag: c.tag, i: c.i, value: (row.n + c.arg) & 0xfffff, guard: ver })
    }
    return out
  }
}

const PLANTS = { applied: 1, trust: 2, fold: 3, nohold: 4, shadow: 5 }

function plantIt(ctx, plant, allowed) {
  const { addon, leader } = ctx
  if (!plant) return
  if (!allowed.includes(plant)) throw new Error(`p4-perf-best: no planted mistake named ${plant} here`)
  if (plant === 'fold') addon.plant(3, 97)
  else if (PLANTS[plant] !== undefined) addon.plant(PLANTS[plant], 0)
  else if (plant === 'skip') leader.store.plantSkip = 37
  else leader.plant = plant
}

// Lockstep, as P4-rust-judge's: each kernel step runs inline, so the order
// is fixed and the model can follow it exactly. The fold runs only every
// fourth step (calls that read through data wait for it), and on odd steps
// the calls' writes reach Rust one step late. Between folds, 64 rows are read
// through data every third step and must be the rows data was last told.
// Then everything drains, and every row, every version (the log end in Rust,
// and as data holds them) and every count must equal the model's.
async function check(ctx, steps, plant) {
  const { addon, leader, keys, opt, permille, rows } = ctx
  if (opt.view !== null) throw new Error('p4-perf-best: check is for forms with no view; vcheck checks views')
  const stale = 50
  plantIt(ctx, plant, ['applied', 'trust', 'fold', 'nohold', 'shadow', 'stale-app'])
  const holdSteps = Number(process.env.RJ_HOLD_STEPS ?? 64)
  const m = new Model(rows, keys, permille, stale, !!opt.rows, !!opt.hold, holdSteps)
  const held = [] // [due step, bytes]
  leader.send = (u8, n) => held.push([leader.stepNo + (leader.stepNo % 2 === 1 ? 2 : 1), u8.slice(0, n)])
  const mheld = []
  const deliver = (k) => {
    while (held.length > 0 && held[0][0] <= k) {
      const [, b] = held.shift()
      addon.handIn(b, b.length)
    }
    while (mheld.length > 0 && mheld[0][0] <= k) m.inbox.push(...mheld.shift()[1])
  }
  let early = 0
  let earlyReads = 0
  const one = (k, count, foldNow) => {
    deliver(k)
    leader.stepNo = k
    addon.step(count)
    m.step(count)
    leader.cycle(foldNow ? 3 : 2)
    if (foldNow) m.fold()
    const out = opt.mix ? m.runCalls() : []
    if (out.length > 0) mheld.push([k + (k % 2 === 1 ? 2 : 1), out])
    if (k % 3 === 1) {
      // Reads between folds: the rows as data was last told, not as applied.
      for (let j = 0; j < 64; j++) {
        const i = (k * 7919 + j * 104729) % rows
        earlyReads++
        if (JSON.stringify(leader.store.read(keys[i])) !== JSON.stringify(m.dr[i])) early++
      }
    }
  }
  for (let k = 0; k < steps; k++) one(k, BATCH, k % 4 === 3)
  let k = steps
  for (let g = 0; g < 200; g++) {
    one(k, 0, true)
    k++
    if (held.length === 0 && mheld.length === 0 && leader.deferred.length === 0 && m.deferred.length === 0 && m.inbox.length === 0 && m.holds.size === 0) {
      one(k, 0, true)
      k++
      break
    }
  }
  const vs = new Float64Array(rows)
  for (let from = 0; from < rows; from += addon.versions(vs.subarray(from), from));
  let rowsDiffer = 0
  let shapedDiffer = 0
  let dataVersionsDiffer = 0
  let rustVersionsDiffer = 0
  for (let i = 0; i < rows; i++) {
    const got = leader.node.get(keys[i]) // through data: the shaped decoder (best)
    if (JSON.stringify(got) !== JSON.stringify(m.mr[i])) shapedDiffer++
    if (leader.store.verOf(keys[i]) !== m.mv[i]) dataVersionsDiffer++
    if (JSON.stringify(leader.store.read(keys[i])) !== JSON.stringify(m.mr[i])) rowsDiffer++
    if (vs[i] !== m.mv[i]) rustVersionsDiffer++
  }
  const st = stats(addon)
  const n = m.n
  const r = {
    rows,
    steps,
    writes: steps * BATCH,
    model: n,
    rust: { netOk: st.netOk, netNo: st.netNo, jsOk: st.jsOk, jsNo: st.jsNo, jsRefusedAnswered: st.jsRefused, callsIn: st.callsIn, callsUp: st.callsUp, callNo: st.callNo, held: st.held, holdTimeouts: st.holdTimeouts, pendingCalls: st.pendingCalls, records: st.records, batches: st.committed },
    leader: { records: leader.records, batches: leader.batches, calls: leader.calls, deferred: leader.deferredN, jsRefused: leader.jsRefused },
    earlyReads,
    early,
    rowsDiffer,
    shapedDiffer,
    dataVersionsDiffer,
    rustVersionsDiffer,
    memo: memoCounts(ctx),
    memoDiffer: memoDiffers(ctx),
  }
  r.ok =
    r.memoDiffer === 0 &&
    early === 0 &&
    rowsDiffer === 0 &&
    shapedDiffer === 0 &&
    dataVersionsDiffer === 0 &&
    rustVersionsDiffer === 0 &&
    st.netOk === n.netOk &&
    st.netNo === n.netNo &&
    st.jsOk === n.jsOk &&
    st.jsNo === n.jsNo &&
    st.jsRefused === n.jsRefused &&
    st.callsIn === n.calls &&
    st.callsUp === n.callsUp &&
    st.callNo === n.callNo &&
    st.held === n.held &&
    st.holdTimeouts === n.holdTimeouts &&
    st.pendingCalls === 0 &&
    leader.jsRefused === n.jsRefused &&
    leader.deferredN === n.deferred &&
    leader.calls === n.callsUp &&
    leader.records === st.records &&
    st.records === n.netOk + n.jsOk &&
    st.committed === m.committed &&
    leader.batches === m.committed &&
    n.netNo + n.jsRefused + n.callNo >= n.staleMade &&
    n.staleMade > 0
  return r
}

// A served view, in lockstep (as probes/p4-perf/reads): each kernel step
// runs inline, data is told every fourth step, so a commit holds four steps
// and some rows change more than once in it. A sink keeps a copy of field n
// of every row as data was told it, checks each change record's prev against
// its copy, and takes the new value from the change record. Between folds,
// 64 rows are read through data every third step and must be the copy's.
// At the end every row's n, the copy and the view must equal a fresh read of
// every row from Rust (P4's decoder, no way).
async function vcheck(ctx, steps, plant) {
  const { addon, leader, keys, opt, rows, view, h } = ctx
  if (view === null) throw new Error('p4-perf-best: vcheck needs a view')
  plantIt(ctx, plant, ['skip', 'fold'])
  const s = leader.store
  const ids = opt.best
  const key = (i) => (ids ? i : keys[i])
  const nOf = (r) => (r === undefined ? undefined : r.n)
  const mirror = new Map()
  for (let i = 0; i < rows; i++) mirror.set(key(i), nOf(s.read(keys[i])))
  let prevBad = 0
  let changes = 0
  h.sink({
    apply(b) {
      for (const d of b.rows) {
        changes++
        if (d.op !== 'add' && nOf(d.prev) !== mirror.get(d.key)) prevBad++
        if (d.op === 'remove') mirror.delete(d.key)
        else mirror.set(d.key, nOf(d.row))
      }
    },
  })
  let early = 0
  for (let k = 0; k < steps; k++) {
    addon.step(BATCH)
    leader.cycle(k % 4 === 3 ? 3 : 2)
    if (k % 3 === 1) {
      for (let j = 0; j < 64; j++) {
        const i = (k * 7919 + j * 104729) % rows
        if (nOf(leader.node.get(key(i))) !== mirror.get(key(i))) early++
      }
    }
  }
  for (let g = 0; g < 8; g++) leader.cycle(3)
  let rowsDiffer = 0
  let mirrorDiffer = 0
  let sum = 0
  const fil = new Set()
  const ns = []
  for (let i = 0; i < rows; i++) {
    const r = s.read(keys[i])
    sum += r.n
    ns.push(r.n)
    if (r.n % 8 === 0) fil.add(key(i))
    if (nOf(leader.node.get(key(i))) !== r.n) rowsDiffer++
    if (mirror.get(key(i)) !== r.n) mirrorDiffer++
  }
  ns.sort((a, b) => b - a)
  const got = viewAnswer(view)
  let viewOk
  if (view.kind === 'sum' || view.kind === 'sumd') viewOk = got === sum
  else if (view.kind === 'filterk') {
    viewOk = got.size === fil.size
    for (const k of fil) if (!got.has(k)) viewOk = false
  } else viewOk = JSON.stringify(got) === JSON.stringify(ns.slice(0, 10))
  const st = stats(addon)
  const r = {
    rows,
    steps,
    records: leader.records,
    changes,
    early,
    rowsDiffer,
    mirrorDiffer,
    prevBad,
    view: { kind: view.kind, ok: viewOk, ...(view.kind === 'filterk' ? { rows: got.size } : view.kind.startsWith('sum') ? { sum: got } : { top: got }) },
    rust: { records: st.records, committed: st.committed, taken: st.taken },
    memo: memoCounts(ctx),
    memoDiffer: memoDiffers(ctx),
  }
  r.ok = r.memoDiffer === 0 && early === 0 && rowsDiffer === 0 && mirrorDiffer === 0 && prevBad === 0 && viewOk && changes > 0 && leader.records === st.records && st.records === steps * BATCH - st.netNo
  return r
}

// The kernel on its own thread, flat out, the main thread taking as in the
// rate runs (polling, or waiting for the wake): the timing's own code path,
// with real races. The judge keeps an audit of every write it judged, in
// order. At the end: every write taken named the version its row had just
// then, every write refused named another; the versions in Rust, in data and
// the audit's agree; with a view, its answer equals a fresh read of every
// row. It also counts how many calls had their write taken.
async function audit(ctx, steps, plant) {
  const { addon, leader, keys, rows, opt, view } = ctx
  plantIt(ctx, plant, ['trust', 'applied', 'nohold'])
  addon.audit(1)
  if (opt.wait) {
    start(ctx, 0, steps, () => drainAll(leader))
    while (addon.running()) await sleep(20)
  } else {
    start(ctx, 0, steps)
    while (addon.running()) {
      for (let k = 0; k < 64; k++) leader.cycle(3)
      await tick()
    }
  }
  addon.stop()
  for (let g = 0; g < 1000; g++) {
    leader.cycle(3)
    const st = stats(addon)
    if (st.committed === st.taken && leader.deferred.length === 0 && st.pendingCalls === 0) break
    addon.step(0)
  }
  leader.cycle(3)
  const cur = new Float64Array(rows)
  const buf = new Float64Array(4 * 65536)
  let entries = 0
  let takenBad = 0
  let refusedBad = 0
  let okNet = 0
  let okJs = 0
  for (;;) {
    const n = addon.audit(buf)
    if (n === 0) break
    for (let j = 0; j < n * 4; j += 4) {
      const i = buf[j]
      const guard = buf[j + 1]
      const ver = buf[j + 2]
      entries++
      if (ver < REFUSED_AT) {
        if (guard !== cur[i]) takenBad++
        cur[i] = ver
        if (buf[j + 3] === 1) okJs++
        else okNet++
      } else if (guard === cur[i]) refusedBad++
    }
  }
  const vs = new Float64Array(rows)
  for (let from = 0; from < rows; from += addon.versions(vs.subarray(from), from));
  let rustDiffer = 0
  let dataDiffer = 0
  let sum = 0
  for (let i = 0; i < rows; i++) {
    if (vs[i] !== cur[i]) rustDiffer++
    const r = leader.store.read(keys[i]) // the read gives the version as data holds it
    sum += r.n
    if (leader.store.verOf(keys[i]) !== cur[i]) dataDiffer++
  }
  let viewOk = true
  if (view !== null && (view.kind === 'sumd' || view.kind === 'sum')) viewOk = viewAnswer(view) === sum
  const st = stats(addon)
  const r = {
    rows,
    steps,
    entries,
    takenNet: okNet,
    takenJs: okJs,
    takenWithAnOldVersion: takenBad,
    refusedWithTheCurrentVersion: refusedBad,
    rustVersionsDiffer: rustDiffer,
    dataVersionsDiffer: dataDiffer,
    viewOk,
    calls: { in: st.callsIn, up: st.callsUp, writesTaken: st.jsOk, writesRefused: st.jsNo, refusedInJs: st.jsRefused, refusedInRust: st.callNo, takenShare: round(st.jsOk / Math.max(1, st.callsIn), 4) },
    hold: opt.hold ? { held: st.held, meanSteps: st.held > 0 ? round(st.heldWait / st.held, 2) : 0, maxSteps: st.heldMax, timeouts: st.holdTimeouts } : null,
    rust: { netOk: st.netOk, netNo: st.netNo, records: st.records, committed: st.committed, taken: st.taken, wakes: st.wakes },
    leader: { records: leader.records, calls: leader.calls, deferred: leader.deferredN, jsRefused: leader.jsRefused },
    memo: memoCounts(ctx),
    memoDiffer: memoDiffers(ctx),
  }
  r.ok = r.memoDiffer === 0 && takenBad === 0 && refusedBad === 0 && rustDiffer === 0 && dataDiffer === 0 && viewOk && okNet === st.netOk && okJs === st.jsOk && leader.records === st.records && st.committed === st.taken && entries > 0
  return r
}

// The memo, in lockstep (probes/p4-perf/memo). Each kernel step runs inline
// and the model follows it, as in check; data is told every fourth step, so
// between takes reads must show the rows as data was last told. After every
// step 256 fixed rows and 64 others are read by key through data's get. Each
// read must equal the model's row as data was last told it, and give its
// version. A row whose version, as data knows it, has not moved since its
// last read must give the same object; one whose version moved, a new one.
// With a view, rows are compared with fresh reads (the stand-in's values are
// hashed there), versions still with the model.
// At the end, after a last take, every row is read again the same way, the
// memo's rows must equal fresh reads, and a view must equal a fresh read.
async function mcheck(ctx, steps, plant) {
  const { addon, leader, keys, opt, rows, view } = ctx
  if (!opt.memo) throw new Error('p4-perf-memo: mcheck is for the memo forms')
  const s = leader.store
  if (plant === 'nodrop') s.plantNoDrop = true
  else if (plant === 'nokeep') s.plantNoKeep = true
  else if (plant) throw new Error(`p4-perf-memo: no planted mistake named ${plant} here`)
  const m = new Model(rows, keys, 0, 50, false, false, 64)
  const lastRow = new Array(rows)
  const lastVer = new Float64Array(rows).fill(-1)
  const hot = Math.min(256, rows)
  const c = { reads: 0, wrong: 0, versionWrong: 0, same: 0, sameNotKept: 0, moved: 0, movedButKept: 0 }
  // With a view the stand-in writes hashed values (O_HASHED), which the model
  // does not make: there each row is compared with a fresh read (P4's
  // decoder, no way), and its version with the model's.
  const readOne = (i) => {
    const r = leader.node.get(keys[i])
    c.reads++
    if (s.verOf() !== m.dv[i]) c.versionWrong++
    if (JSON.stringify(r) !== JSON.stringify(view === null ? m.dr[i] : s.read(keys[i]))) c.wrong++
    if (lastVer[i] >= 0) {
      if (lastVer[i] === m.dv[i]) {
        c.same++
        if (r !== lastRow[i]) c.sameNotKept++
      } else {
        c.moved++
        if (r === lastRow[i]) c.movedButKept++
      }
    }
    lastRow[i] = r
    lastVer[i] = m.dv[i]
  }
  for (let k = 0; k < steps; k++) {
    addon.step(BATCH)
    m.step(BATCH)
    const foldNow = k % 4 === 3
    leader.cycle(foldNow ? 3 : 2)
    if (foldNow) m.fold()
    for (let j = 0; j < hot; j++) readOne((j * 7919) % rows)
    for (let j = 0; j < 64; j++) readOne((k * 7919 + j * 104729 + 1) % rows)
  }
  for (let g = 0; g < 8; g++) leader.cycle(3)
  m.fold()
  for (let i = 0; i < rows; i++) readOne(i)
  let viewOk = true
  if (view !== null) {
    const ids = opt.best
    const fil = new Set()
    let sum = 0
    for (let i = 0; i < rows; i++) {
      const r = s.read(keys[i])
      sum += r.n
      if (r.n % 8 === 0) fil.add(ids ? i : keys[i])
    }
    const got = viewAnswer(view)
    if (view.kind === 'filterk') {
      viewOk = got.size === fil.size
      for (const k of fil) if (!got.has(k)) viewOk = false
    } else if (view.kind === 'sum' || view.kind === 'sumd') viewOk = got === sum
  }
  const st = stats(addon)
  const r = { rows, steps, writes: steps * BATCH, records: leader.records, ...c, viewOk, memo: memoCounts(ctx), memoDiffer: memoDiffers(ctx), rust: { records: st.records, committed: st.committed } }
  r.ok = c.wrong === 0 && c.versionWrong === 0 && c.sameNotKept === 0 && c.movedButKept === 0 && c.same > 0 && c.moved > 0 && viewOk && r.memoDiffer === 0 && s.drops > 0 && leader.records === st.records && st.records === m.n.netOk && st.committed === m.committed
  return r
}

// ── main ──────────────────────────────────────────────────────────────────

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [addonPath, form, mode, rowsArg, extra] = process.argv.slice(2)
  const rows = Number(rowsArg ?? 10_000)
  const MODES = ['check', 'vcheck', 'audit', 'mcheck', 'rate', 'paced', 'memory']
  if (!addonPath || !parseForm(form ?? '') || !MODES.includes(mode) || !(rows > 0)) {
    console.error(`usage: node bm.mjs <addon> base|best:B|B-mix[+${VIEWS.join('|+')}] ${MODES.join('|')} <rows> [steps|run]`)
    process.exit(2)
  }
  const tLoad = performance.now()
  const ctx = await setup(addonPath, form, rows, mode === 'check' || mode === 'audit' || mode === 'mcheck' ? 50 : 0)
  const head = { probe: 'p4-perf-memo', form, mode, rows, calls: ctx.permille, opts: ctx.opt.opts, addon: basename(addonPath), node: process.version, loadS: round((performance.now() - tLoad) / 1000, 2), viewSetupS: ctx.viewSetupS }
  const plant = process.env.RJ_PLANT || null
  let r
  if (mode === 'check' || mode === 'vcheck' || mode === 'audit' || mode === 'mcheck') {
    const fn = mode === 'check' ? check : mode === 'vcheck' ? vcheck : mode === 'mcheck' ? mcheck : audit
    r = await fn(ctx, Number(extra ?? (mode === 'audit' ? 4000 : 2000)), plant)
    console.log(JSON.stringify({ ...head, plant, holdSteps: Number(process.env.RJ_HOLD_STEPS ?? 64), ...r }))
    if (!r.ok) {
      console.log(`FAILED p4-perf-memo ${mode}: ${form} at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    if (mode === 'audit') console.log(`ok p4-perf-memo audit: ${form} at ${rows} rows, ${r.entries} writes judged on the kernel's thread, the order holds; calls taken ${r.calls.writesTaken} of ${r.calls.in}`)
    else if (mode === 'mcheck') console.log(`ok p4-perf-memo mcheck: ${form} at ${rows} rows, ${r.reads} reads by key; each equals the row data was last told, the same object while its version stays (${r.same}), a new one when it moves (${r.moved})`)
    else if (mode === 'check') console.log(`ok p4-perf-memo check: ${form} at ${rows} rows, ${r.writes} writes, ${r.rust.records} records; rows, versions and counts equal the model`)
    else console.log(`ok p4-perf-memo vcheck: ${form} at ${rows} rows, ${r.records} records; the view, change records and reads equal fresh reads`)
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
