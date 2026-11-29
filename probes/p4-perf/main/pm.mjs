// Probe P4-perf, the main thread: P4-rust-judge's form B-R (rows held as
// bytes in Rust; Rust judges the built-in check and applies), with the main
// thread's cost per batch pushed down. Each way is a switch on the form, so
// each can be measured alone against the baseline:
//
//   B, B-mix   the baseline: P4-rust-judge's forms B and B-mix (10 % of the
//              writes a method call judged in JavaScript; RJ_CALLS sets
//              another share in a thousand)
//   +wait      the flat-out runs wait for a wake instead of polling
//   +uv        the wake is an async handle of the event loop's own, whose
//              callback calls the function, not Node's thread-safe function
//   +e2, +e4   one wake per 2 or 4 steps
//   +armed     a wake only when JavaScript has taken since the last one
//   +lean      lean notices (flags, key, version) while nothing listens to
//              the source, and then nothing is told per row; while something
//              listens, the notices carry the bytes, as the baseline's do
//              (the probe decides at setup, since its sink is attached there)
//   +fetch     with +lean: lean notices even while something listens; the
//              rows are fetched from Rust in one crossing when first read
//   +view      a sink listens to the source and reads every changed row
//   +rows      each call brings its row's bytes and version up from Rust
//              (P4-rust-judge's B-mix-rows)
//   +hold      the fairness rule: a call holds its row's place in line
//
//   node pm.mjs <addon> <form> check <rows> [steps]   lockstep: rows equal a plain model
//   node pm.mjs <addon> <form> audit <rows> [steps]   the kernel on its own thread: the order holds
//   node pm.mjs <addon> <form> rate  <rows> [run]     P4's rate line: flat out, 2 s warm-up, 10 s counted
//   node pm.mjs <addon> <form> paced <rows> [run]     P4's batch line: 50,000 writes a second, 60 s
//   node pm.mjs <addon> <form> parts <rows> [run]     paced 20 s, each part of a batch timed
//
// Each prints one JSON line. DATA_DIR names the data checkout. RJ_PLANT
// plants a known mistake for check and audit; the check must then fail.
// RJ_HOLD_STEPS sets the steps after which a hold ends (64). RJ_WARM,
// RJ_COUNT and RJ_SECONDS shorten the timed modes for a smoke run.
//
// The paced runs read each batch two ways. The window (as P4-rust-judge):
// from the wake's first line of JavaScript to its last. The wake counted:
// the main thread's busy time from the end of one window to the end of the
// next, read from the event loop's own idle time (taken in Rust with each
// take; it moves only while the loop waits), less the garbage collection
// pauses that fell between windows. That is the window plus the wake's
// dispatch and the loop's own work around it.

import { createRequire } from 'node:module'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { PerformanceObserver, performance, constants as perf } from 'node:perf_hooks'
import { BATCH, SLOTS, dataDir, slotOf } from '../../p4/p4.mjs'
import { In, Out } from './codec.mjs'
import { install } from './backing.mjs'

const row0 = (n) => ({ name: 'user', n, tags: ['a', 'b'] })
const REFUSED_AT = 1e19 // an audit's version at or over this is 2^64 - 1: refused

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

const TOKENS = ['wait', 'uv', 'e2', 'e4', 'armed', 'lean', 'fetch', 'view', 'rows', 'hold']

function parseForm(form) {
  const [base, ...rest] = form.split('+')
  if (base !== 'B' && base !== 'B-mix') return null
  const o = { base, mix: base === 'B-mix' }
  for (const t of rest) {
    if (!TOKENS.includes(t)) return null
    o[t] = true
  }
  if ((o.rows || o.hold) && !o.mix) return null
  if (o.fetch && !o.lean) return null
  // Lean notices while nothing listens; with a listener, only with +fetch.
  o.leanNotices = !!o.lean && (!o.view || !!o.fetch)
  o.wake = { kind: o.uv ? 1 : 0, every: o.e4 ? 4 : o.e2 ? 2 : 1, armed: o.armed ? 1 : 0 }
  return o
}

// ── the leader's main thread ──────────────────────────────────────────────

class Leader {
  constructor(addon, opt, node, store) {
    this.a = addon
    this.mix = opt.mix
    this.lean = opt.leanNotices
    this.node = node
    this.store = store
    this.onVersion = null
    this.buf = new Uint8Array(8 << 20) // the buffer the caller owns, for take
    this.ids = new Uint32Array(16)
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
    const r = this.res
    if (this.lean) return this.store.tellLean(this.node, this.buf, n, r[7], this.onVersion)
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

// ── setup ─────────────────────────────────────────────────────────────────

async function setup(addonPath, form, rows, stale = 0) {
  const opt = parseForm(form)
  const addon = createRequire(import.meta.url)(addonPath)
  const permille = opt.mix ? Number(process.env.RJ_CALLS ?? 100) : 0
  const opts = (opt.rows ? 2 : 0) | (opt.leanNotices ? 4 : 0) | (opt.hold ? 8 : 0)
  addon.setup(rows, 1, permille, stale, opts, Number(process.env.RJ_HOLD_STEPS ?? 64))
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  // No cache of made rows: each call reads a random row once, so a cache
  // would only grow (P4-bytes found it has no bound).
  const { h, node, store } = install(D, addon, { cache: false })
  const leader = new Leader(addon, opt, node, store)
  // +view: a sink that reads every changed row, as a served view must.
  const view = { commits: 0, rows: 0, sum: 0, mirror: null, prevBad: 0 }
  if (opt.view) {
    h.sink({
      apply(b) {
        view.commits++
        const rs = b.rows
        for (let i = 0; i < rs.length; i++) {
          const d = rs[i]
          const row = d.row
          view.rows++
          if (row !== undefined) view.sum += row.n
          if (view.mirror !== null) {
            const was = view.mirror.get(d.key)
            if (JSON.stringify(d.prev) !== JSON.stringify(was)) view.prevBad++
            if (d.op === 'remove') view.mirror.delete(d.key)
            else view.mirror.set(d.key, row)
          }
        }
      },
    })
  }
  return { addon, D, keys, leader, opt, permille, form, rows, view }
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
    view: ctx.opt.view ? { commits: ctx.view.commits, rows: ctx.view.rows, fetches: leader.store.fetches } : null,
    parts,
    hist: hd.hist,
    over: hd.over,
    histWake: hw.hist,
    overWake: hw.over,
    histWakePerBatch: hb.hist,
    overWakePerBatch: hb.over,
  }
}

// ── the check ─────────────────────────────────────────────────────────────

// A plain model of the whole path, fed the same writes in the same order (as
// P4-rust-judge's), with the fairness rule when the form has it: a call
// whose guard is current holds its row; asks on a held row wait, in order;
// the call's write (or its refusal) ends the hold, and the asks that waited
// are judged then; a hold ends after `holdSteps` steps in any case.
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

function plantIt(ctx, plant, allowed) {
  const { addon, leader } = ctx
  if (!plant) return
  if (!allowed.includes(plant)) throw new Error(`p4-perf-main: no planted mistake named ${plant} here`)
  if (plant === 'applied') addon.plant(1, 0)
  else if (plant === 'trust') addon.plant(2, 0)
  else if (plant === 'fold') addon.plant(3, 97)
  else if (plant === 'nohold') addon.plant(4, 0)
  else if (plant === 'fetch-live') addon.plant(5, 0)
  else leader.plant = plant
}

// Lockstep, as P4-rust-judge's: each kernel step runs inline, so the order
// is fixed and the model can follow it exactly. The fold runs only every
// fourth step (calls wait for it), and on odd steps the calls' writes reach
// Rust one step late. Then everything drains, and every row, every version
// (the log end in Rust, and as data holds them) and every count must equal
// the model's. With +view, the sink's copy of every row must too, and every
// change record's prev must be the row the sink held before.
async function check(ctx, steps, plant) {
  const { addon, leader, keys, opt, permille, rows, view } = ctx
  const stale = 50
  plantIt(ctx, plant, ['applied', 'trust', 'stale-app', 'fold', 'nohold'])
  if (opt.view) {
    view.mirror = new Map()
    for (let i = 0; i < rows; i++) view.mirror.set(keys[i], row0(i))
  }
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
  const one = (k, count, foldNow) => {
    deliver(k)
    leader.stepNo = k
    addon.step(count)
    m.step(count)
    leader.cycle(foldNow ? 3 : 2)
    if (foldNow) m.fold()
    const out = opt.mix ? m.runCalls() : []
    if (out.length > 0) mheld.push([k + (k % 2 === 1 ? 2 : 1), out])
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
  let dataVersionsDiffer = 0
  let rustVersionsDiffer = 0
  let viewDiffer = 0
  for (let i = 0; i < rows; i++) {
    const got = leader.node.get(keys[i])
    if (JSON.stringify(got) !== JSON.stringify(m.mr[i])) rowsDiffer++
    if (leader.store.verOf(keys[i]) !== m.mv[i]) dataVersionsDiffer++
    if (vs[i] !== m.mv[i]) rustVersionsDiffer++
    if (opt.view && JSON.stringify(view.mirror.get(keys[i])) !== JSON.stringify(m.mr[i])) viewDiffer++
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
    view: opt.view ? { commits: view.commits, rows: view.rows, prevBad: view.prevBad, rowsDiffer: viewDiffer, fetches: leader.store.fetches } : null,
    rowsDiffer,
    dataVersionsDiffer,
    rustVersionsDiffer,
  }
  r.ok =
    rowsDiffer === 0 &&
    dataVersionsDiffer === 0 &&
    rustVersionsDiffer === 0 &&
    viewDiffer === 0 &&
    view.prevBad === 0 &&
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

// The kernel on its own thread, flat out, the main thread taking as in the
// rate runs (polling, or with +wait waiting for the wake): the timing's own
// code path, with real races. The judge keeps an audit of every write it
// judged, in order. At the end: every write taken named the version its row
// had just then, every write refused named another; the versions in Rust,
// in data and the audit's agree; with +view the sink's copy equals every
// row and every prev was the row the sink held. It also counts how many
// calls had their write taken: the fairness reading.
async function audit(ctx, steps, plant) {
  const { addon, leader, keys, rows, opt, view } = ctx
  plantIt(ctx, plant, ['trust', 'applied', 'nohold', 'fetch-live'])
  addon.audit(1)
  if (opt.view) {
    view.mirror = new Map()
    for (let i = 0; i < rows; i++) view.mirror.set(keys[i], row0(i))
  }
  if (opt.wait) {
    let done = false
    const wake = () => {
      for (let g = 0; g < 64; g++) {
        leader.cycle(3)
        if (leader.lastBatches === 0 && leader.res[3] === 0 && leader.deferred.length === 0) break
      }
    }
    addon.start(0, BATCH, 50_000, steps, wake, opt.wake.kind, 1, 1)
    while (!done) {
      await sleep(20)
      done = !addon.running()
    }
  } else {
    addon.start(0, BATCH, 50_000, steps)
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
  let viewDiffer = 0
  for (let i = 0; i < rows; i++) {
    if (vs[i] !== cur[i]) rustDiffer++
    leader.node.get(keys[i])
    if (leader.store.verOf(keys[i]) !== cur[i]) dataDiffer++
    if (opt.view && JSON.stringify(view.mirror.get(keys[i])) !== JSON.stringify(leader.store.read(keys[i]))) viewDiffer++
  }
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
    view: opt.view ? { prevBad: view.prevBad, rowsDiffer: viewDiffer, rows: view.rows } : null,
    calls: { in: st.callsIn, up: st.callsUp, writesTaken: st.jsOk, writesRefused: st.jsNo, refusedInJs: st.jsRefused, refusedInRust: st.callNo, takenShare: round(st.jsOk / Math.max(1, st.callsIn), 4) },
    hold: opt.hold ? { held: st.held, meanSteps: st.held > 0 ? round(st.heldWait / st.held, 2) : 0, maxSteps: st.heldMax, timeouts: st.holdTimeouts } : null,
    rust: { netOk: st.netOk, netNo: st.netNo, records: st.records, committed: st.committed, taken: st.taken },
    leader: { records: leader.records, calls: leader.calls, deferred: leader.deferredN, jsRefused: leader.jsRefused },
  }
  r.ok = takenBad === 0 && refusedBad === 0 && rustDiffer === 0 && dataDiffer === 0 && viewDiffer === 0 && view.prevBad === 0 && okNet === st.netOk && okJs === st.jsOk && leader.records === st.records && st.committed === st.taken
  return r
}

// ── main ──────────────────────────────────────────────────────────────────

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [addonPath, form, mode, rowsArg, extra] = process.argv.slice(2)
  const rows = Number(rowsArg ?? 10_000)
  const MODES = ['check', 'audit', 'rate', 'paced', 'parts']
  if (!addonPath || !parseForm(form ?? '') || !MODES.includes(mode) || !(rows > 0)) {
    console.error(`usage: node pm.mjs <addon> B|B-mix[+${TOKENS.join('|+')}] ${MODES.join('|')} <rows> [steps|run]`)
    process.exit(2)
  }
  const tLoad = performance.now()
  const ctx = await setup(addonPath, form, rows, mode === 'check' || mode === 'audit' ? 50 : 0)
  const head = { probe: 'p4-perf-main', form, mode, rows, calls: ctx.permille, node: process.version, loadS: round((performance.now() - tLoad) / 1000, 2) }
  const plant = process.env.RJ_PLANT || null
  let r
  if (mode === 'check') {
    r = await check(ctx, Number(extra ?? 2000), plant)
    console.log(JSON.stringify({ ...head, plant, holdSteps: Number(process.env.RJ_HOLD_STEPS ?? 64), ...r }))
    if (!r.ok) {
      console.log(`FAILED p4-perf-main check: ${form} at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4-perf-main check: ${form} at ${rows} rows, ${r.writes} writes, ${r.rust.records} records, rows and versions equal the model`)
  } else if (mode === 'audit') {
    r = await audit(ctx, Number(extra ?? 4000), plant)
    console.log(JSON.stringify({ ...head, plant, ...r }))
    if (!r.ok) {
      console.log(`FAILED p4-perf-main audit: ${form} at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4-perf-main audit: ${form} at ${rows} rows, ${r.entries} writes judged on the kernel's thread, the order holds; calls taken ${r.calls.writesTaken} of ${r.calls.in}`)
  } else if (mode === 'rate') {
    r = await rate(ctx, Number(process.env.RJ_WARM ?? 2), Number(process.env.RJ_COUNT ?? 10))
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else if (mode === 'paced') {
    r = await paced(ctx, Number(process.env.RJ_SECONDS ?? 60))
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else {
    r = await paced(ctx, Number(process.env.RJ_SECONDS ?? 20), 50_000, true)
    for (const key of ['hist', 'over', 'histWake', 'overWake', 'histWakePerBatch', 'overWakePerBatch']) delete r[key]
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  }
  process.exit(0)
}
