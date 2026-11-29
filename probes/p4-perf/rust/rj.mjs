// Probe P4-perf, the Rust side: form B-R (rows as bytes in Rust, the
// built-in check judged in Rust), with the ways this probe tries on the Rust
// side, read the way P4 was read.
//
// Copied from probes/p4-rust-judge/rj.mjs and cut to form B-R. It runs the
// baseline's addon unchanged (its runs are the baseline, taken in turn with
// this probe's) or this probe's addon with option bits (RJ_OPTS; see
// src/engine.rs, `O_*`). Added here:
// - the wake is counted: each paced window also gets the event loop's busy
//   time since the window before it (its wake), from the loop's own clock;
// - each thread's CPU time, from the system's own count (/proc), so the
//   cores a run used are measured, not added up from work shares;
// - huge pages held, from the system's own count;
// - several groups in one process (RJ_GROUPS, this probe's addon only):
//   each group has its own rows, its own kernel thread and its own source in
//   `data`; one main thread takes and tells for all of them.
//
//   B           rows as bytes in Rust; Rust judges and applies; the main thread
//               takes the notices and tells data which rows changed.
//   B-mix       as B, with 100 in 1,000 writes a method call (RJ_CALLS) that
//               JavaScript judges; Rust tests its write again.
//   B-two       B with the apply on a second Rust thread (option bit 1).
//   B-mix-rows  B-mix where each call brings its row up (option bit 2).
//
//   node rj.mjs <addon> <form> check <rows> [steps]   lockstep: rows equal a plain model
//   node rj.mjs <addon> <form> audit <rows> [steps]   the kernel on its own thread: the judge's order holds
//   node rj.mjs <addon> <form> rate  <rows> [run]     P4's rate line: flat out, 2 s warm-up, 10 s counted
//   node rj.mjs <addon> <form> paced <rows> [run]     P4's batch line: 50,000 writes a second, 60 s
//   node rj.mjs <addon> <form> parts <rows> [run]     paced 20 s, each part of the main thread's batch timed
//   node rj.mjs <addon> <form> flat  <rows> [run]     flat out 5 s, each part timed, in ns a record
//   node --expose-gc rj.mjs <addon> <form> memory <rows>
//
// Each prints one JSON line. DATA_DIR names the data checkout. RJ_OPTS sets
// this probe's option bits; RJ_GROUPS the groups (rows are split among them;
// paced, each group makes 50,000 writes a second); RJ_WHAT labels the run.
// RJ_PLANT plants a known mistake for check and audit (applied, trust,
// stale-app, fold); the check must then fail. RJ_WARM, RJ_COUNT and
// RJ_SECONDS shorten the timed modes for a smoke run; the readings use the
// defaults.

import { createRequire } from 'node:module'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { PerformanceObserver, performance, constants as perf } from 'node:perf_hooks'
import { readdirSync, readFileSync } from 'node:fs'
import { basename } from 'node:path'
import { BATCH, SLOTS, dataDir, slotOf } from '../../p4/p4.mjs'
import { In, Out } from './codec.mjs'
import { install } from './backing.mjs'

const row0 = (n) => ({ name: 'user', n, tags: ['a', 'b'] })
const REFUSED_AT = 1e19 // an audit's version at or over this is 2^64 - 1: refused

// The addon's counters (src/engine.rs, C_*), then its extra values. The
// baseline's addon has the first 23; this probe's five more.
const C0 = ['steps', 'busyNs', 'jsJudgeNs', 'makeNs', 'judgeNs', 'commitNs', 'outNs', 'answerNs', 'records', 'netOk', 'netNo', 'jsOk', 'jsNo', 'jsRefused', 'callsUp', 'lateMaxNs', 'waitNs', 'batches', 'takes', 'handIns', 'gets', 'wallNs', 'apply2Ns']
const C1 = [...C0, 'linkWaitNs', 'linkMakeNs', 'apply2LockNs', 'parseNs', 'lookupNs']
const TAIL = ['committed', 'taken', 'storeApplied', 'pendingCalls', 'rustBytes']
function stats(addon) {
  const s = new Float64Array(40)
  const n = addon.stats(s)
  const names = [...(n > C0.length + TAIL.length ? C1 : C0), ...TAIL]
  const o = {}
  names.forEach((k, i) => (o[k] = s[i]))
  for (const k of C1) o[k] ??= 0
  return o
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
// this probe's named threads (fero-kernel, fero-apply, fero-link); the
// baseline's threads, which have no names, as rust (made after setup
// began); V8's helpers (garbage collection, compiling); Node's others.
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
  o.process = round(all / 1e6 / wallMs, 3)
  return o
}

// The whole box's busy time (ns), from the system's own count: to see what
// else ran beside a timed run (the box is shared).
function boxBusy() {
  try {
    const f = readFileSync('/proc/stat', 'utf8').split('\n')[0].trim().split(/\s+/).slice(1).map(Number)
    // user nice system idle iowait irq softirq steal: all but idle and iowait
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

// ── the leader's main thread ──────────────────────────────────────────────

class Leader {
  constructor(addon, mix) {
    this.a = addon
    this.mix = mix
    this.buf = new Uint8Array(8 << 20) // the buffer the caller owns, for take
    this.ids = new Uint32Array(1 << 18)
    this.cb = new Uint8Array(1 << 20) // the calls
    this.res = new Float64Array(8)
    this.cin = new In(this.cb)
    this.out = new Out(1 << 20) // the hand-in buffer: the writes the calls make
    this.deferred = [] // calls that wait for the fold to reach what was committed when they came
    this.records = 0 // records folded (A) or told (B)
    this.batches = 0 // batches folded or told
    this.calls = 0
    this.deferredN = 0
    this.jsRefused = 0
    this.handed = 0
    this.lastBatches = 0
    this.plant = null
    this.send = (u8, n) => this.a.handIn(u8, n)
    this.snap = false // the calls bring their row up (B-mix-rows)
    this.t = null // parts: ms per part
    this.g = -1 // the group, when there are several: each take selects it first
  }

  // The main thread's work for one wake: take what committed (and the calls),
  // fold it (A) or tell data (B), run the calls, hand their writes in.
  cycle(what = 3) {
    const r = this.res
    if (this.g >= 0) this.a.select(this.g)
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
    if (this.g >= 0) this.a.select(this.g)
    this.a.take(this.buf, this.ids, this.cb, r, what)
    const b = performance.now()
    let recs = 0
    this.tLane = 0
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
      t.fold += c - b - this.tLane
      t.lane += this.tLane
      t.calls += d - c - this.tRead - this.tHand
      t.read += this.tRead
      t.handIn += this.tHand
      t.records += recs
      t.callsRun += r[3]
    }
    return recs
  }

  // The calls: each has a tag, a call id, the row's key, its id (A), the
  // version the caller last saw, and an argument.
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

  // One method call, judged here: it waits until the fold has reached what
  // was committed when it came; then the app's function reads the row from
  // data, the guard is tested against the version data holds, and the write
  // it makes goes down with that version as its guard, so Rust tests it again
  // at the log end, in one order with every other write.
  call(c) {
    const o = this.out
    if (this.plant !== 'stale-app') {
      if (this.batches < c.need) {
        this.deferred.push(c)
        this.deferredN++
        return 0
      }
    }
    const t = this.t !== null ? performance.now() : 0
    const row = this.snap ? c.row : this.readRow(c)
    const ver = this.snap ? c.ver : this.verOf(c)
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

// B-R: rows as bytes in Rust; data is told.
class LeaderB extends Leader {
  constructor(addon, mix, node, store) {
    super(addon, mix)
    this.node = node
    this.store = store
    this.onVersion = null
  }

  readRow(c) {
    return this.node.get(c.key)
  }

  verOf(c) {
    return this.store.verOf(c.key)
  }

  fold(bytes) {
    return this.store.tell(this.node, this.buf, bytes, this.onVersion)
  }
}

// ── setup ─────────────────────────────────────────────────────────────────

const FORMS = ['B', 'B-mix', 'B-two', 'B-mix-rows']

async function setup(addonPath, form, rows, stale = 0) {
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  // Threads before the addon is set up: any made after are Rust's (or
  // Node's, made lazily; those are named and counted apart).
  const before = new Set(threadTimes().keys())
  const addon = createRequire(import.meta.url)(addonPath)
  const mix = form.includes('-mix')
  const permille = mix ? Number(process.env.RJ_CALLS ?? 100) : 0
  const opts = Number(process.env.RJ_OPTS ?? 0) | (form === 'B-two' ? 1 : form === 'B-mix-rows' ? 2 : 0)
  const groups = Number(process.env.RJ_GROUPS ?? 1)
  if (groups > 1 && typeof addon.select !== 'function') throw new Error('p4-perf: several groups need this probe\'s addon')
  if (groups > 1 && mix) throw new Error('p4-perf: several groups are built for form B only')
  const per = Math.floor(rows / groups)
  const keys = new Array(per)
  for (let i = 0; i < per; i++) keys[i] = 'u' + i
  const leaders = []
  for (let g = 0; g < groups; g++) {
    if (groups > 1) addon.select(g)
    addon.setup(per, 1, permille, stale, opts)
    // No cache of made rows: each call reads a random row once, so a cache
    // would only grow (P4-bytes found it has no bound).
    const { node, store } = install(D, addon, { cache: false })
    const leader = new LeaderB(addon, mix, node, store)
    leader.snap = (opts & 2) !== 0
    if (groups > 1) leader.g = g
    leaders.push(leader)
  }
  if (groups > 1) addon.select(0)
  return { addon, D, keys, leader: leaders[0], leaders, mix, permille, form, rows: per, groups, opts, before }
}

// ── garbage collection and helpers (as P4's) ──────────────────────────────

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

// The Rust side over a window: ns a record of each part, and how busy its
// one thread was.
function rustOver(s0, s1, wallMs, groups = 1) {
  const d = (k) => s1[k] - s0[k]
  const recs = Math.max(1, d('records'))
  const writes = Math.max(1, d('netOk') + d('netNo') + d('callsUp'))
  return {
    steps: d('steps'),
    records: d('records'),
    netWrites: d('netOk') + d('netNo'),
    refusedNet: d('netNo'),
    callsUp: d('callsUp'),
    jsOk: d('jsOk'),
    jsNo: d('jsNo'),
    jsRefusedInJs: d('jsRefused'),
    nsPerRecord: {
      jsJudge: round(d('jsJudgeNs') / recs, 1),
      make: round(d('makeNs') / recs, 1),
      judge: round(d('judgeNs') / recs, 1),
      commit: round(d('commitNs') / recs, 1),
      out: round(d('outNs') / recs, 1),
      answer: round(d('answerNs') / recs, 1),
      busy: round(d('busyNs') / recs, 1),
      parse: round(d('parseNs') / recs, 1),
      lookup: round(d('lookupNs') / recs, 1),
      linkWait: round(d('linkWaitNs') / recs, 1),
      linkMake: round(d('linkMakeNs') / recs, 1),
    },
    judgeNsPerWrite: round(d('judgeNs') / writes, 1),
    busyShare: round(d('busyNs') / 1e6 / wallMs / groups, 4),
    secondThread: d('apply2Ns') > 0 ? { applyNsPerRecord: round(d('apply2Ns') / recs, 1), busyShare: round(d('apply2Ns') / 1e6 / wallMs, 4) } : null,
    waitShare: round(d('waitNs') / 1e6 / wallMs, 4),
    lateMaxMs: round(s1.lateMaxNs / 1e6, 3),
  }
}

// ── P4's two lines, in this form ──────────────────────────────────────────

// Every group's counters, added (the longest lateness kept).
function statsAll(ctx) {
  const { addon, leaders } = ctx
  if (leaders.length === 1) return stats(addon)
  let sum = null
  for (const l of leaders) {
    addon.select(l.g)
    const s = stats(addon)
    if (sum === null) sum = s
    else for (const k of Object.keys(s)) sum[k] = k === 'lateMaxNs' ? Math.max(sum[k], s[k]) : sum[k] + s[k]
  }
  addon.select(0)
  return sum
}

function eachGroup(ctx, fn) {
  for (const l of ctx.leaders) {
    if (l.g >= 0) ctx.addon.select(l.g)
    fn(l)
  }
  if (ctx.leaders.length > 1) ctx.addon.select(0)
}

const recordsOf = (ctx) => ctx.leaders.reduce((a, l) => a + l.records, 0)

// Records a second, flat out, as P4's rate(): each kernel thread makes and
// judges writes as fast as it can (it waits only when JavaScript is 16
// batches behind); the main thread takes and folds, yielding to the event
// loop every 64 cycles (of every group); 2 s warm-up, 10 s counted. A record
// counts once data has been told of it.
async function rate(ctx, warmS = 2, countS = 10) {
  const { addon, leaders } = ctx
  eachGroup(ctx, () => addon.start(0, BATCH, 50_000, 0))
  let busy = 0
  let polls = 0
  const run = async (ms) => {
    const t0 = performance.now()
    let t = t0
    while (t - t0 < ms) {
      for (let k = 0; k < 64; k++) {
        for (let j = 0; j < leaders.length; j++) {
          const leader = leaders[j]
          const a = performance.now()
          leader.cycle(3)
          if (leader.lastBatches > 0) busy += performance.now() - a
          else polls++
        }
      }
      await tick()
      t = performance.now()
    }
    return t - t0
  }
  await run(warmS * 1000)
  const gc = watchGc()
  const r0 = recordsOf(ctx)
  const b0 = busy
  const p0 = polls
  const c0 = ctx.leader.calls
  const s0 = statsAll(ctx)
  const th0 = threadTimes()
  const bx0 = boxBusy()
  const ms = await run(countS * 1000)
  const bx1 = boxBusy()
  const th1 = threadTimes()
  const s1 = statsAll(ctx)
  const records = recordsOf(ctx) - r0
  eachGroup(ctx, () => addon.stop())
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
    recordsPerSecond: Math.round(records / (ms / 1000)),
    calls: ctx.leader.calls - c0,
    main: { busyShare: round((busy - b0) / ms, 4), emptyPolls: polls - p0, nsPerRecord: round(((busy - b0) * 1e6) / Math.max(1, records), 1) },
    rust: rustOver(s0, s1, ms, leaders.length),
    cores: coresOver(th0, th1, ms, ctx.before),
    boxCores: round((bx1 - bx0) / 1e6 / ms, 3),
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), maxMs: round(gcMax, 2) },
  }
}

// Main-thread time per batch, paced: the kernel thread makes 256 writes every
// 5.12 ms for 60 s, judges and commits them, and wakes the main thread once
// per step. A batch's window is the wake's work: the take crossing, the fold
// (or telling data), and with calls, running them and the hand-in crossing.
// Garbage collection pauses inside a window count in it. A wake that finds
// no batch (an earlier wake took it) is not a window, and a window that took
// two batches counts once.
async function paced(ctx, seconds = 60, wps = 50_000, timed = false) {
  const { addon, leader, leaders } = ctx
  const period = (BATCH / wps) * 1000
  const total = Math.round((seconds * 1000) / period)
  const cap = (total + 64) * leaders.length
  const s = new Float64Array(cap)
  const e = new Float64Array(cap)
  const pe = new Float64Array(cap) // where the loop's last callback ended, before this window
  const wk = new Float64Array(cap) // the loop's busy time since then, outside every window: the wake
  const nb = new Uint8Array(cap)
  let k = 0
  let empty = 0
  if (timed) leader.t = { windows: 0, take: 0, fold: 0, lane: 0, calls: 0, read: 0, handIn: 0, records: 0, callsRun: 0 }
  const gc = watchGc()
  const s0 = statsAll(ctx)
  const th0 = threadTimes()
  const bx0 = boxBusy()
  const elu = performance.eventLoopUtilization
  let lastEnd = performance.now()
  let lastIdle = elu().idle
  const t0 = performance.now()
  const wakeOf = (l) => () => {
    // The loop's idle time does not move inside a callback, so this reading
    // is also the one at its end.
    const idle = elu().idle
    const a = performance.now()
    if (timed) l.timedCycle(3)
    else l.cycle(3)
    const b = performance.now()
    const busyBefore = a - lastEnd - (idle - lastIdle)
    const before = lastEnd
    lastEnd = b
    lastIdle = idle
    if (l.lastBatches === 0 && l.res[3] === 0) {
      empty++
      return
    }
    if (k < s.length) {
      s[k] = a
      e[k] = b
      pe[k] = before
      wk[k] = busyBefore
      nb[k] = l.lastSteps
      k++
    }
  }
  // Each group's steps start a share of a period apart.
  eachGroup(ctx, (l) => addon.start(1, BATCH, wps, total, wakeOf(l), Math.round(((Math.max(0, l.g) * period) / leaders.length) * 1000)))
  const anyRunning = () => {
    let r = false
    eachGroup(ctx, () => (r = r || addon.running() === 1))
    return r
  }
  // A kernel thread ends after its last step and leaves the system's list,
  // so each thread's time is read as it runs, once a second, and its last
  // reading kept. That reading is the harness's own work on the loop: it is
  // kept apart (`own`), so it is not counted as a window's wake.
  const th1 = threadTimes()
  const own = []
  const look = () => {
    const t = performance.now()
    for (const [tid, x] of threadTimes()) th1.set(tid, x)
    own.push(t, performance.now() - t)
  }
  while (anyRunning()) {
    await sleep(1000)
    look()
  }
  await sleep(50)
  look()
  const bx1 = boxBusy()
  const wall = performance.now() - t0
  const s1 = statsAll(ctx)
  eachGroup(ctx, () => addon.stop())
  const g = await gc.stop()
  const n = k
  const d = new Float64Array(n)
  let multi = 0
  for (let i = 0; i < n; i++) {
    d[i] = e[i] - s[i]
    if (nb[i] > 1) multi++
  }
  // The wake: the loop's busy time between the last callback and the
  // window, less any collection that fell there (counted apart, as P4 did)
  // and less the harness's own readings of the threads' times.
  {
    const order = []
    for (let j = 0; j < g.length; j += 3) order.push([g[j], g[j + 1]])
    for (let j = 0; j < own.length; j += 2) order.push([own[j], own[j + 1]])
    order.sort((x, y) => x[0] - y[0])
    let q = 0
    const idx = Array.from({ length: n }, (_, i) => i).sort((x, y) => s[x] - s[y])
    for (const i of idx) {
      while (q < order.length && order[q][0] < pe[i]) q++
      let r = q
      while (r < order.length && order[r][0] < s[i]) wk[i] -= order[r++][1]
      if (wk[i] < 0) wk[i] = 0
    }
  }
  const wsorted = Float64Array.from(wk.subarray(0, n)).sort()
  const both = new Float64Array(n)
  for (let i = 0; i < n; i++) both[i] = d[i] + wk[i]
  const bsorted = Float64Array.from(both).sort()
  const bhist = new Map()
  for (let i = 0; i < n; i++) {
    const bkt = Math.floor(both[i] * 2000)
    bhist.set(bkt, (bhist.get(bkt) ?? 0) + 1)
  }
  const sorted = Float64Array.from(d).sort()
  const p99 = pct(sorted, 0.99)
  const hist = new Map()
  const over = []
  for (let i = 0; i < n; i++) {
    const bkt = Math.floor(d[i] * 2000)
    if (bkt < 20000) hist.set(bkt, (hist.get(bkt) ?? 0) + 1)
    else over.push(round(d[i], 4))
  }
  const inBatch = new Float64Array(n)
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
    }
  }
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
    for (const key of ['take', 'fold', 'lane', 'calls', 'read', 'handIn']) parts.msPerBatch[key] = round(t[key] / t.windows, 5)
    parts.callsPerBatch = round(t.callsRun / t.windows, 2)
    parts.recordsPerBatch = round(t.records / t.windows, 2)
    leader.t = null
  }
  return {
    seconds,
    target: wps,
    batches: n,
    steps: s1.steps - s0.steps,
    emptyWakes: empty,
    windowsWithMoreThanOneStep: multi,
    records: recordsOf(ctx),
    calls: leader.calls,
    // Writes made over the kernel threads' own time from their first step to
    // the end of their last (all groups).
    writesPerSecond: Math.round(((s1.netOk + s1.netNo + s1.callsUp - s0.netOk - s0.netNo - s0.callsUp) * 1e9) / ((s1.wallNs - s0.wallNs) / leaders.length)),
    ms: {
      p50: round(pct(sorted, 0.5)),
      p90: round(pct(sorted, 0.9)),
      p99: round(p99),
      p999: round(pct(sorted, 0.999)),
      max: round(sorted[n - 1]),
      mean: round(d.reduce((a, b) => a + b, 0) / n),
    },
    harnessOnLoop: { readings: own.length / 2, maxMs: round(Math.max(0, ...own.filter((_, j) => j % 2 === 1)), 3) },
    wake: { p50: round(pct(wsorted, 0.5)), p90: round(pct(wsorted, 0.9)), p99: round(pct(wsorted, 0.99)), mean: round(wsorted.reduce((x, y) => x + y, 0) / Math.max(1, n)) },
    withWake: { p50: round(pct(bsorted, 0.5)), p99: round(pct(bsorted, 0.99)), p999: round(pct(bsorted, 0.999)), max: round(bsorted[n - 1]) },
    gc: { pauses: g.length / 3, inside, between, insideMs: round(insideMs, 2), insideMaxMs: round(insideMax, 3), betweenMaxMs: round(betweenMax, 3), batchesAtOrOverP99: top, ofThemWithAPause: topGc, kinds },
    rust: rustOver(s0, s1, wall, leaders.length),
    cores: coresOver(th0, th1, wall, ctx.before),
    boxCores: round((bx1 - bx0) / 1e6 / wall, 3),
    bhist: [...bhist.entries()].sort((x, y) => x[0] - y[0]),
    parts,
    hist: [...hist.entries()].sort((x, y) => x[0] - y[0]),
    over,
  }
}

// Where the main thread's time goes flat out, in ns a record (not the reading).
async function flat(ctx, warmS = 2, countS = 5) {
  const { addon, leader } = ctx
  addon.start(0, BATCH, 50_000, 0)
  const go = async (ms) => {
    const t0 = performance.now()
    while (performance.now() - t0 < ms) {
      for (let k = 0; k < 64; k++) leader.timedCycle(3)
      await tick()
    }
  }
  leader.t = { windows: 0, take: 0, fold: 0, lane: 0, calls: 0, read: 0, handIn: 0, records: 0, callsRun: 0 }
  await go(warmS * 1000)
  leader.t = { windows: 0, take: 0, fold: 0, lane: 0, calls: 0, read: 0, handIn: 0, records: 0, callsRun: 0 }
  const gc = watchGc()
  const s0 = stats(addon)
  const t0 = performance.now()
  const r0 = leader.records
  await go(countS * 1000)
  const wall = performance.now() - t0
  const s1 = stats(addon)
  const records = leader.records - r0
  addon.stop()
  const g = await gc.stop()
  let gcMs = 0
  for (let i = 0; i < g.length; i += 3) gcMs += g[i + 1]
  const t = leader.t
  const ns = {}
  for (const key of ['take', 'fold', 'lane', 'calls', 'read', 'handIn']) ns[key] = round((t[key] * 1e6) / Math.max(1, t.records), 1)
  ns.main = round(Object.values(ns).reduce((a, b) => a + b, 0), 1)
  leader.t = null
  return { seconds: round(wall / 1000, 3), records, recordsPerSecond: Math.round(records / (wall / 1000)), mainNsPerRecord: ns, gcNsPerRecord: round((gcMs * 1e6) / Math.max(1, records), 1), rust: rustOver(s0, s1, wall) }
}

// The process's memory with the rows held, after full collections.
async function memory(ctx) {
  const { addon, leader } = ctx
  const gc = globalThis.gc
  if (typeof gc !== 'function') throw new Error('p4-perf: memory needs node --expose-gc')
  gc()
  gc()
  const before = mem()
  addon.start(0, BATCH, 50_000, 0)
  const t0 = performance.now()
  while (performance.now() - t0 < 3000) {
    for (let k = 0; k < 64; k++) leader.cycle(3)
    await tick()
  }
  addon.stop()
  while (leader.cycle(3) > 0);
  gc()
  gc()
  await sleep(100)
  gc()
  const st = stats(addon)
  return { beforeRun: before, afterRun: mem(), rustBytes: st.rustBytes }
}

// ── the check ─────────────────────────────────────────────────────────────

// A plain model of the whole path, fed the same writes in the same order: the
// network's writes (P4's writers, with the same calls), judged one at a time
// at the log end; the calls run on the rows as data holds them, after the
// fold has reached what was committed when they came; their writes judged
// again when they arrive.
class Model {
  constructor(rows, keys, permille, stale, snap = false) {
    this.snap = snap
    this.rows = rows
    this.keys = keys
    this.permille = permille
    this.stale = stale
    this.x = 0x9e3779b9
    this.y = 0x2545f491
    this.c = 0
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
    this.lastBy = new Uint8Array(rows)
    this.n = { netOk: 0, netNo: 0, jsOk: 0, jsNo: 0, jsRefused: 0, calls: 0, deferred: 0, staleMade: 0, jsAfterNet: 0, netAfterJs: 0 }
  }

  judge(i, field, value, guard, tag, js, answers) {
    const n = this.n
    if (this.mv[i] !== guard) {
      answers.push([tag, -1, js])
      if (js) {
        n.jsNo++
        if (this.lastBy[i] === 1) n.jsAfterNet++
      } else {
        n.netNo++
        if (this.lastBy[i] === 2) n.netAfterJs++
      }
      return 0
    }
    const seq = ++this.seq[slotOf(this.keys[i])]
    this.mv[i] = seq
    this.mr[i] = field === undefined ? structuredClone(value) : { ...this.mr[i], [field]: value }
    this.tail.push(i, field, value, seq)
    answers.push([tag, seq, js])
    if (js) n.jsOk++
    else n.netOk++
    this.lastBy[i] = js ? 2 : 1
    return 1
  }

  step(count) {
    const answers = []
    let recs = 0
    for (const w of this.inbox) {
      if (w.kind === 3) answers.push([w.tag, -1, true])
      else recs += this.judge(w.i, 'n', w.value, w.guard, w.tag, true, answers)
    }
    this.inbox = []
    const c0 = this.c
    const rowsOf = []
    const calls = []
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
        calls.push({ tag: c, i, guard, arg: (c & 0xff) + 1 })
        this.n.calls++
      } else if ((c & 1) === 0) recs += this.judge(i, 'n', c & 0xfffff, guard, c, false, answers)
      else recs += this.judge(i, undefined, row0(c & 0xfffff), guard, c, false, answers)
      rowsOf.push(i)
      this.c++
    }
    for (const [tag, seq, js] of answers) {
      let i
      if (js) {
        i = this.pending.get(tag)
        this.pending.delete(tag)
      } else i = rowsOf[tag - c0]
      if (i !== undefined && seq >= 0) this.fv[i] = seq
    }
    this.committed += Math.ceil(recs / BATCH)
    for (const c of calls) {
      c.need = this.committed
      if (this.snap) {
        c.row = this.mr[c.i] // the row as applied at the end of the step
        c.ver = this.mv[c.i]
      }
      this.arrived.push(c)
    }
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

// Lockstep: each kernel step runs inline (`step`), so the order is fixed and
// the model can follow it exactly. To reach the paths that matter, the fold
// runs only every fourth step (calls wait for it), and on odd steps the
// calls' writes reach Rust one step late (after more of the network's
// writes). Then everything drains, and every row, every version (the log
// end in Rust, and as data holds them) and every count must equal the
// model's.
async function check(ctx, steps, plant) {
  const { addon, leader, keys, mix, permille, rows } = ctx
  const stale = 50
  if (plant === 'applied') addon.plant(1, 0)
  else if (plant === 'trust') addon.plant(2, 0)
  else if (plant === 'fold' && ctx.form.startsWith('B')) addon.plant(3, 97)
  else if (plant === 'fold' || plant === 'stale-app') leader.plant = plant
  else if (plant) throw new Error(`p4-perf: no planted mistake named ${plant}`)
  const m = new Model(rows, keys, permille, stale, ctx.form === 'B-mix-rows')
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
    const out = mix ? m.runCalls() : []
    if (out.length > 0) mheld.push([k + (k % 2 === 1 ? 2 : 1), out])
  }
  for (let k = 0; k < steps; k++) one(k, BATCH, k % 4 === 3)
  // Drain: no more network writes; fold every step until nothing waits.
  let k = steps
  for (let guard = 0; guard < 100; guard++) {
    one(k, 0, true)
    k++
    if (held.length === 0 && mheld.length === 0 && leader.deferred.length === 0 && m.deferred.length === 0 && m.inbox.length === 0) {
      one(k, 0, true)
      k++
      break
    }
  }
  // Compare.
  const vs = new Float64Array(rows)
  for (let from = 0; from < rows; from += addon.versions(vs.subarray(from), from));
  let rowsDiffer = 0
  let dataVersionsDiffer = 0
  let rustVersionsDiffer = 0
  const b = ctx.form.startsWith('B')
  for (let i = 0; i < rows; i++) {
    const got = b ? leader.node.get(keys[i]) : leader.node.get(i)
    if (JSON.stringify(got) !== JSON.stringify(m.mr[i])) rowsDiffer++
    const dv = b ? leader.store.verOf(keys[i]) : leader.vers[i]
    if (dv !== m.mv[i]) dataVersionsDiffer++
    if (vs[i] !== m.mv[i]) rustVersionsDiffer++
  }
  const st = stats(addon)
  const r = {
    rows,
    steps,
    writes: steps * BATCH,
    model: m.n,
    rust: { netOk: st.netOk, netNo: st.netNo, jsOk: st.jsOk, jsNo: st.jsNo, jsRefusedAnswered: st.jsRefused, callsUp: st.callsUp, pendingCalls: st.pendingCalls, records: st.records, batches: st.committed },
    leader: { records: leader.records, batches: leader.batches, calls: leader.calls, deferred: leader.deferredN, jsRefused: leader.jsRefused },
    rowsDiffer,
    dataVersionsDiffer,
    rustVersionsDiffer,
  }
  const n = m.n
  r.ok =
    rowsDiffer === 0 &&
    dataVersionsDiffer === 0 &&
    rustVersionsDiffer === 0 &&
    st.netOk === n.netOk &&
    st.netNo === n.netNo &&
    st.jsOk === n.jsOk &&
    st.jsNo === n.jsNo &&
    st.jsRefused === n.jsRefused &&
    st.callsUp === n.calls &&
    st.pendingCalls === 0 &&
    leader.jsRefused === n.jsRefused &&
    leader.deferredN === n.deferred &&
    leader.calls === n.calls &&
    leader.records === st.records &&
    st.records === n.netOk + n.jsOk &&
    st.committed === m.committed &&
    leader.batches === m.committed &&
    // Every stale guard is refused: a write's by Rust, a call's in JavaScript.
    n.netNo + n.jsRefused >= n.staleMade &&
    n.staleMade > 0
  return r
}

// The kernel on its own thread, flat out, the main thread folding as in the
// rate runs: the timing's own code path, with real races between the two
// threads. The judge keeps an audit of every write it judged, in order. At
// the end: every write taken named the version its row had just then, every
// write refused named another; the versions in Rust, in data and the audit's
// agree; and (A) every row in data equals a plain copy fed every record the
// fold decoded.
async function audit(ctx, steps, plant) {
  const { addon, keys, rows, leaders } = ctx
  eachGroup(ctx, () => {
    if (plant === 'trust') addon.plant(2, 0)
    else if (plant === 'applied') addon.plant(1, 0)
    else if (plant) throw new Error(`p4-perf: audit plants: trust, applied`)
    addon.audit(1)
  })
  eachGroup(ctx, () => addon.start(0, BATCH, 50_000, steps))
  const anyRunning = () => {
    let r = false
    eachGroup(ctx, () => (r = r || addon.running() === 1))
    return r
  }
  while (anyRunning()) {
    for (let k = 0; k < 64; k++) for (const l of leaders) l.cycle(3)
    await tick()
  }
  eachGroup(ctx, () => addon.stop())
  const results = []
  eachGroup(ctx, (leader) => {
    const sel = () => leader.g >= 0 && addon.select(leader.g)
    for (let g = 0; g < 1000; g++) {
      leader.cycle(3)
      sel()
      const st = stats(addon)
      if (st.committed === st.taken && leader.deferred.length === 0 && st.pendingCalls === 0) break
      addon.step(0)
    }
    leader.cycle(3)
    sel()
    // The audit, replayed.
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
    for (let i = 0; i < rows; i++) {
      if (vs[i] !== cur[i]) rustDiffer++
      leader.node.get(keys[i]) // the read gives the version as data holds it
      if (leader.store.verOf(keys[i]) !== cur[i]) dataDiffer++
    }
    const st = stats(addon)
    const r = {
      group: Math.max(0, leader.g),
      rows,
      steps,
      entries,
      takenNet: okNet,
      takenJs: okJs,
      takenWithAnOldVersion: takenBad,
      refusedWithTheCurrentVersion: refusedBad,
      rustVersionsDiffer: rustDiffer,
      dataVersionsDiffer: dataDiffer,
      rust: { netOk: st.netOk, netNo: st.netNo, jsOk: st.jsOk, jsNo: st.jsNo, callsUp: st.callsUp, records: st.records, committed: st.committed, taken: st.taken },
      leader: { records: leader.records, calls: leader.calls, deferred: leader.deferredN, jsRefused: leader.jsRefused },
    }
    r.ok = takenBad === 0 && refusedBad === 0 && rustDiffer === 0 && dataDiffer === 0 && okNet === st.netOk && okJs === st.jsOk && leader.records === st.records && st.committed === st.taken && entries > 0
    results.push(r)
  })
  if (results.length === 1) return results[0]
  return { groups: results, entries: results.reduce((a, r) => a + r.entries, 0), ok: results.every((r) => r.ok) }
}

// ── main ──────────────────────────────────────────────────────────────────

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [addonPath, form, mode, rowsArg, extra] = process.argv.slice(2)
  const rows = Number(rowsArg ?? 10_000)
  const MODES = ['check', 'audit', 'rate', 'paced', 'parts', 'flat', 'memory']
  if (!addonPath || !FORMS.includes(form) || !MODES.includes(mode) || !(rows > 0)) {
    console.error('usage: node rj.mjs <addon> B|B-mix|B-two|B-mix-rows check|audit|rate|paced|parts|flat|memory <rows> [steps|run]')
    process.exit(2)
  }
  const tLoad = performance.now()
  const ctx = await setup(addonPath, form, rows, mode === 'check' || mode === 'audit' ? 50 : 0)
  const head = { probe: 'p4-perf-rust', what: process.env.RJ_WHAT ?? '', addon: basename(addonPath), opts: ctx.opts, groups: ctx.groups, form, mode, rows, calls: ctx.permille, node: process.version, loadS: round((performance.now() - tLoad) / 1000, 2) }
  const plant = process.env.RJ_PLANT || null
  let r
  if (mode === 'check') {
    r = await check(ctx, Number(extra ?? 2000), plant)
    console.log(JSON.stringify({ ...head, plant, ...r }))
    if (!r.ok) {
      console.log(`FAILED p4-perf-rust check: ${form} at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4-perf-rust check: ${form} at ${rows} rows, ${r.writes} writes, ${r.rust.records} records, rows and versions equal the model`)
  } else if (mode === 'audit') {
    r = await audit(ctx, Number(extra ?? 4000), plant)
    console.log(JSON.stringify({ ...head, plant, ...r }))
    if (!r.ok) {
      console.log(`FAILED p4-perf-rust audit: ${form} at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4-perf-rust audit: ${form} at ${rows} rows, ${r.entries} writes judged on the kernel's thread, the order holds`)
  } else if (mode === 'rate') {
    r = await rate(ctx, Number(process.env.RJ_WARM ?? 2), Number(process.env.RJ_COUNT ?? 10))
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else if (mode === 'paced') {
    r = await paced(ctx, Number(process.env.RJ_SECONDS ?? 60))
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else if (mode === 'parts') {
    r = await paced(ctx, Number(process.env.RJ_SECONDS ?? 20), 50_000, true)
    delete r.hist
    delete r.over
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else if (mode === 'flat') {
    r = await flat(ctx)
    console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
  } else {
    r = await memory(ctx)
    console.log(JSON.stringify({ ...head, ...r }))
  }
}
