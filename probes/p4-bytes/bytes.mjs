// Probe P4-bytes: READY 3.6's experiment on rows held as bytes in Rust.
//
// Rust holds the rows as bytes (key, version, value) and applies committed
// records to them. data reads the rows through its store, swapped for one
// backed by the addon (backing.mjs). JavaScript judges each write by the
// version guard, against the versions Rust holds (one crossing a batch), and
// tells data which rows changed.
//
//   node bytes.mjs <addon> check  <rows> <mode> [batches]   rows equal a model, data's own rows and views; ends `ok`
//   node bytes.mjs <addon> rate   <rows> [run]              P4's rate line, in this form: 2 s warm-up, 10 s counted
//   node bytes.mjs <addon> paced  <rows> [run]              P4's batch line, in this form: 50,000 writes a second, 60 s
//   node bytes.mjs <addon> parts  <rows> <mode> <versions>  where the main thread's time goes (not the reading)
//   node bytes.mjs <addon> reads  <rows> [run]              a read by key: first, cached, made each time; data's beside it
//   node bytes.mjs <addon> copy   <rows> <kind> <rps> [run] a copy applying records at a rate (kind: rust, bytes,
//                                                           bytes-view, objects, objects-view)
//   node bytes.mjs <addon> apply  <rows>                    Rust's apply alone, flat out (no JavaScript, no notices)
//   node bytes.mjs <addon> memory <rows> <form>             the process's memory with the rows held (form: bytes,
//                                                           bytes-view, objects, objects-versions, objects-view)
//
// mode: thread (Rust applies on a thread of its own; the reading's form) or
// main (Rust applies inside the take crossing, on the main thread).
// versions: rust (the judge asks Rust, one crossing a batch) or js (a Map in
// JavaScript, as P4 kept them). Each timed mode prints one JSON line. DATA_DIR
// names the data checkout. P4B_PLANT plants a known mistake for `check`
// (overlay, fold, tell, shadow); the check must then fail. P4B_WARM,
// P4B_COUNT and P4B_SECONDS shorten the timed modes for a smoke run.

import { createRequire } from 'node:module'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { PerformanceObserver, performance, constants as perf } from 'node:perf_hooks'
import { BATCH, SLOTS, Leader, Writers, dataDir, slotOf } from '../p4/p4.mjs'
import { Out } from './codec.mjs'
import { install } from './backing.mjs'

const MODES = { main: 0, thread: 1 }
const NO_OVERLAY = { get() {}, set() {}, delete() {} }

const userRow = (n) => ({ name: 'user', n, tags: ['a', 'b'] })

// ── the leader's main thread, in this form ────────────────────────────────

export class LeaderB {
  // addon: the rows and the stand-in for the kernel. node, store: data's
  // source and its byte store. thread: Rust applies on its own thread.
  constructor(addon, node, store, thread) {
    this.a = addon
    this.node = node
    this.store = store
    this.thread = thread
    this.overlay = new Map() // versions of rows judged and not yet heard applied
    this.slotSeq = new Uint32Array(SLOTS)
    this.streamNo = new Uint32Array(SLOTS)
    this.callId = 0
    this.out = new Out(4 << 20) // the hand-in buffer
    this.keys = new Out(1 << 16) // the batch's keys, for the versions crossing
    this.cur = new Float64Array(4096) // each write's row version, from Rust
    this.takeBuf = new Uint8Array(8 << 20) // the buffer the caller owns, for take
    this.ans = new Float64Array(4096)
    this.records = 0 // records handed in
    this.refused = 0
    this.batches = 0
    this.told = 0 // records applied and told to data
    this.vmap = null // versions held in JavaScript instead (parts only)
    this.plant = null
    this.parts = process.env.P4B_PARTS === '1' ? { batches: 0, take: 0, tellData: 0, versions: 0, judge: 0, handIn: 0 } : null
    // Versions held in JavaScript (parts only) hear each applied record.
    this.onVersion = null
  }

  useJsVersions(keys) {
    this.vmap = new Map()
    for (const k of keys) this.vmap.set(k, 0)
    this.onVersion = (key, ver) => {
      if (this.overlay.get(key) === ver) this.overlay.delete(key)
      this.vmap.set(key, ver)
    }
  }

  // The batch's row versions: one crossing, Rust looks each key up. Returns
  // how many handed-in batches Rust had not yet applied when it looked (-1
  // with versions held in JavaScript).
  versions(writes, n) {
    if (this.vmap !== null) {
      const cur = this.cur
      const vm = this.vmap
      for (let w = 0; w < n; w++) cur[w] = vm.get(writes[w].key)
      return -1
    }
    const ks = this.keys
    ks.p = 0
    for (let w = 0; w < n; w++) ks.text(writes[w].key)
    return this.a.versions(ks.u8, n, this.cur)
  }

  // Judges n writes by the version guard (judged-writes.1): the overlay of
  // writes judged and not yet heard applied, over Rust's versions. A write
  // that passes takes its slot's next sequence as its version and goes into
  // the hand-in buffer as a record (SHAPES 5.2, as P4's).
  judge(writes, n) {
    // The overlay holds the newest version of each row judged since it was
    // last cleared. Once Rust has applied every batch handed in (and looked
    // the versions up after that), its versions are the newest, and the
    // overlay is cleared. If Rust falls far behind, wait for it.
    if (this.overlay.size > 65536) this.a.wait()
    if (this.versions(writes, n) === 0) this.overlay.clear()
    const out = this.out
    out.p = 0
    // The check's planted mistakes: no overlay at all (P4's), or one that
    // forgets what earlier batches judged and Rust has not yet applied.
    const ov = this.plant === 'overlay' ? NO_OVERLAY : this.plant === 'carry' ? new Map() : this.overlay
    const cur = this.cur
    const seqs = this.slotSeq
    const ans = this.ans
    let passed = 0
    for (let w = 0; w < n; w++) {
      const wr = writes[w]
      const key = wr.key
      let v = ov.get(key)
      if (v === undefined) v = cur[w]
      if (v !== wr.guard) {
        ans[w] = -1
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

  handIn(passed) {
    if (passed > 0) {
      this.a.handIn(this.out.u8, this.out.p, passed)
      this.records += passed
      this.batches++
    }
  }

  // Takes the notices of what Rust applied (applying it first, when Rust
  // applies on the main thread) and tells data, as one commit.
  tell() {
    const n = this.a.take(this.takeBuf)
    if (n === 0) return 0
    const r = this.store.tell(this.node, this.takeBuf, n, this.onVersion)
    this.told += r
    return r
  }

  // One batch. With an apply thread: tell what it applied since the last
  // batch, then judge and hand in. On the main thread: judge, hand in, then
  // take (which applies) and tell, as P4's cycle.
  cycle(writes, n) {
    if (this.parts !== null) return this.timedCycle(writes, n)
    if (this.thread) {
      this.tell()
      const passed = this.judge(writes, n)
      this.handIn(passed)
      return passed
    }
    const passed = this.judge(writes, n)
    this.handIn(passed)
    this.tell()
    return passed
  }

  // The same cycle, with each part timed (P4B_PARTS=1; not in the reading:
  // the timers add a little to each part).
  timedCycle(writes, n) {
    const t = this.parts
    const now = () => performance.now()
    let a = now()
    let passed = 0
    const tellTimed = () => {
      const x = now()
      const m = this.a.take(this.takeBuf)
      const y = now()
      if (m > 0) this.told += this.store.tell(this.node, this.takeBuf, m, this.onVersion)
      const z = now()
      t.take += y - x
      t.tellData += z - y
    }
    if (this.thread) tellTimed()
    a = now()
    const inflight = this.versions(writes, n)
    const b = now()
    const save = this.versions
    this.versions = () => inflight
    passed = this.judge(writes, n)
    this.versions = save
    const c = now()
    this.handIn(passed)
    const d = now()
    if (!this.thread) tellTimed()
    t.versions += b - a
    t.judge += c - b
    t.handIn += d - c
    t.batches++
    return passed
  }
}

// ── setup ─────────────────────────────────────────────────────────────────

const loadAddon = (path) => createRequire(import.meta.url)(path)
const loadData = () => import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
const keysOf = (rows) => {
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  return keys
}

export async function setupB(addonPath, rows, mode, opts = {}) {
  const addon = loadAddon(addonPath)
  addon.setup(rows, mode)
  const D = await loadData()
  const { h, node, store } = install(D, addon, opts)
  const leader = new LeaderB(addon, node, store, mode >= 1)
  const keys = keysOf(rows)
  const writers = new Writers(rows, keys)
  return { addon, D, h, node, store, keys, leader, writers }
}

// data 4's own rows, as P4 set them up: a source of objects, its lane, and
// each row's version in a Map beside it.
export async function setupObjects(rows) {
  const D = await loadData()
  const keys = keysOf(rows)
  const init = {}
  for (let i = 0; i < rows; i++) init[keys[i]] = userRow(i)
  const h = D.$(init)
  const lane = D.lane(h, { origin: Symbol('p4-bytes'), onReject: (r) => { throw r.error } })
  const versions = new Map()
  for (let i = 0; i < rows; i++) versions.set(keys[i], 0)
  return { D, h, node: h[D.node], lane, versions, keys }
}

// ── garbage collection pauses, the measures' helpers (as P4's) ────────────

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
  return { heapMB: round(m.heapUsed / 1e6, 1), rssMB: round(m.rss / 1e6, 1), externalMB: round(m.external / 1e6, 1) }
}
function pct(sorted, q) {
  return sorted[Math.min(sorted.length - 1, Math.floor(q * (sorted.length - 1)))]
}
const ST = { recordsIn: 0, batches: 1, applied: 2, appliedRecords: 3, refused: 4, live: 5, told: 6, waiting: 7, rustBytes: 8, applyNs: 9, waits: 10, handIns: 11, takes: 12, gets: 13 }
function stats(addon) {
  const s = new Float64Array(14)
  addon.stats(s)
  const o = {}
  for (const [k, i] of Object.entries(ST)) o[k] = s[i]
  return o
}

// ── P4's two lines, in this form ──────────────────────────────────────────

// Records a second, flat out, as P4's rate(): batch after batch, yielding
// every 64 batches; 2 s warm-up, 10 s counted. A record counts once Rust has
// applied it and data has been told.
async function rate(ctx, warmS = 2, countS = 10) {
  const { leader, writers, addon } = ctx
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
  const r0 = leader.told
  const f0 = leader.refused
  const b0 = leader.batches
  const ms = await run(countS * 1000)
  const records = leader.told - r0
  const refused = leader.refused - f0
  const g = await gc.stop()
  let gcMs = 0
  let gcMax = 0
  for (let i = 0; i < g.length; i += 3) {
    gcMs += g[i + 1]
    gcMax = Math.max(gcMax, g[i + 1])
  }
  const st = stats(addon)
  return {
    seconds: round(ms / 1000, 3),
    records,
    refused,
    batches: leader.batches - b0,
    recordsPerSecond: Math.round(records / (ms / 1000)),
    writesPerSecond: Math.round((records + refused) / (ms / 1000)),
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), maxMs: round(gcMax, 2) },
    rust: { applyNsPerRecord: round(st.applyNs / Math.max(1, st.appliedRecords), 1), handInWaits: st.waits, rowsBytes: st.rustBytes },
  }
}

// Main-thread time per batch, paced, as P4's paced(): a batch of 256 writes
// every 5.12 ms for 60 s. A batch's window covers what the main thread must
// do for it: the take crossing and telling data of the batch before it (with
// an apply thread), the versions crossing, the judging, the hand-in
// crossing. The writers make the writes before it and hear the answers after.
async function paced(ctx, seconds = 60, wps = 50_000) {
  const { leader, writers, addon } = ctx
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
  const hist = new Map()
  const over = []
  for (let i = 0; i < total; i++) {
    const bkt = Math.floor(d[i] * 2000)
    if (bkt < 20000) hist.set(bkt, (hist.get(bkt) ?? 0) + 1)
    else over.push(round(d[i], 4))
  }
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
  const st = stats(addon)
  return {
    seconds,
    target: wps,
    batches: total,
    records: leader.records,
    told: leader.told,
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
    notInTheReading: { p99WithoutGcBatches: round(pct(clean, 0.99)), p99AfterFirst2s: round(pct(late, 0.99)) },
    gc: { pauses: g.length / 3, inside, between, insideMs: round(insideMs, 2), insideMaxMs: round(insideMax, 3), betweenMaxMs: round(betweenMax, 3), batchesAtOrOverP99: top, ofThemWithAPause: topGc, kinds },
    rust: { applyNsPerRecord: round(st.applyNs / Math.max(1, st.appliedRecords), 1), handInWaits: st.waits, rowsBytes: st.rustBytes },
    partsMsPerBatch: leader.parts === null ? null : Object.fromEntries(Object.entries(leader.parts).filter(([k]) => k !== 'batches').map(([k, v]) => [k, round(v / leader.parts.batches)])),
    hist: [...hist.entries()].sort((x, y) => x[0] - y[0]),
    over,
  }
}

// Where the main thread's time goes, per record (not part of the reading).
async function parts(ctx, warmS = 2, countS = 5) {
  const { leader, writers, addon } = ctx
  const t = { writers: 0, take: 0, tellData: 0, versions: 0, judge: 0, handIn: 0 }
  let recs = 0
  let batches = 0
  const one = (timed) => {
    const t0 = performance.now()
    writers.make(BATCH)
    const t1 = performance.now()
    let n = 0
    let t2 = t1
    if (leader.thread) n = addon.take(leader.takeBuf)
    t2 = performance.now()
    if (n > 0) leader.told += leader.store.tell(leader.node, leader.takeBuf, n, leader.onVersion)
    const t3 = performance.now()
    const inflight = leader.versions(writers.writes, BATCH)
    const t4 = performance.now()
    const passed = judgeOnly(leader, writers.writes, BATCH, inflight)
    const t5 = performance.now()
    leader.handIn(passed)
    const t6 = performance.now()
    let t7 = t6
    let t8 = t6
    if (!leader.thread) {
      n = addon.take(leader.takeBuf)
      t7 = performance.now()
      if (n > 0) leader.told += leader.store.tell(leader.node, leader.takeBuf, n, leader.onVersion)
      t8 = performance.now()
    }
    writers.answer(leader.ans, BATCH)
    if (timed) {
      t.writers += t1 - t0
      t.take += t2 - t1 + (t7 - t6)
      t.tellData += t3 - t2 + (t8 - t7)
      t.versions += t4 - t3
      t.judge += t5 - t4
      t.handIn += t6 - t5
      recs += passed
      batches++
    }
  }
  const go = async (ms, timed) => {
    const t0 = performance.now()
    while (performance.now() - t0 < ms) {
      for (let k = 0; k < 64; k++) one(timed)
      await tick()
    }
  }
  await go(warmS * 1000, false)
  const s0 = stats(addon)
  await go(countS * 1000, true)
  const s1 = stats(addon)
  const ns = {}
  for (const [k, v] of Object.entries(t)) ns[k] = round((v * 1e6) / recs, 1)
  ns.mainTotal = round(Object.values(ns).reduce((a, b) => a + b, 0), 1)
  const rustApply = leader.thread ? round((s1.applyNs - s0.applyNs) / Math.max(1, s1.appliedRecords - s0.appliedRecords), 1) : null
  // Of the judge, the encoding of records alone (P4's encoder), timed apart
  // on fresh writes: not part of the total above.
  const enc = new Out(4 << 20)
  let encMs = 0
  let encN = 0
  for (let k = 0; k < 2000; k++) {
    writers.make(BATCH)
    const ws = writers.writes
    const a = performance.now()
    enc.p = 0
    for (let w = 0; w < BATCH; w++) enc.record(0, 1 + w, 1, 1, ws[w].key, ws[w].field, ws[w].value)
    encMs += performance.now() - a
    encN += BATCH
  }
  return { batches, records: recs, nsPerRecord: ns, encodeOnlyNsPerRecord: round((encMs * 1e6) / encN, 1), applyThreadNsPerRecord: rustApply, made: leader.store.made_ }
}

// The judge's loop alone, with the versions already fetched (parts only).
function judgeOnly(leader, writes, n, inflight) {
  const save = leader.versions
  leader.versions = () => inflight
  try {
    return leader.judge(writes, n)
  } finally {
    leader.versions = save
  }
}

// ── reads by key ──────────────────────────────────────────────────────────

// A read by key through data's source (the kernel's get), on the byte store
// and on data 4's own rows: the first read (one crossing, a row made from
// bytes, then kept), the cached read (a Map lookup), a read that makes the
// row each time (no cache), a read of a key that is not there (the crossing
// and the lookup, nothing made), and data's held object row.
async function reads(addonPath, rows) {
  const b = await setupB(addonPath, rows, 0)
  const o = await setupObjects(rows)
  const n = Math.min(rows, 200_000)
  const rounds = rows <= 10_000 ? 20 : 1
  // n distinct keys in a random order (a seeded shuffle), and a second order
  let x = 0x2545f491
  const rnd = () => {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    return (x >>> 0) / 4294967296
  }
  const all = keysOf(rows)
  for (let i = all.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1))
    ;[all[i], all[j]] = [all[j], all[i]]
  }
  const first = all.slice(0, n)
  const again = first.slice()
  for (let i = again.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1))
    ;[again[i], again[j]] = [again[j], again[i]]
  }
  const missing = first.map((k) => k + 'x')
  const bs = b.node
  const os = o.node
  let sink = 0
  const time = (src, keys) => {
    const t0 = performance.now()
    for (let i = 0; i < keys.length; i++) {
      const r = src.get(keys[i])
      if (r !== undefined) sink += r.n
    }
    return performance.now() - t0
  }
  // Warm the code paths on other keys, then forget what that cached.
  const warm = all.slice(n, n + 2000).length > 0 ? all.slice(n, n + 2000) : all.slice(0, 2000)
  for (let i = 0; i < 5; i++) {
    time(bs, warm)
    time(os, warm)
    b.store.cache.clear()
  }
  const acc = { firstMs: 0, cachedMs: 0, madeMs: 0, missMs: 0, objectFirstMs: 0, objectAgainMs: 0 }
  let cacheRows = 0
  for (let r = 0; r < rounds; r++) {
    b.store.cache.clear()
    acc.firstMs += time(bs, first)
    cacheRows = b.store.cache.size
    acc.cachedMs += time(bs, again)
    b.store.caching = false
    b.store.cache.clear()
    acc.madeMs += time(bs, again)
    acc.missMs += time(bs, missing)
    b.store.caching = true
    acc.objectFirstMs += time(os, first)
    acc.objectAgainMs += time(os, again)
  }
  const per = (ms) => round((ms * 1e6) / (n * rounds), 1)
  return {
    reads: n * rounds,
    nsPerRead: {
      bytesFirst: per(acc.firstMs),
      bytesCached: per(acc.cachedMs),
      bytesMadeEachTime: per(acc.madeMs),
      bytesMissingKey: per(acc.missMs),
      objectsFirst: per(acc.objectFirstMs),
      objectsAgain: per(acc.objectAgainMs),
    },
    cacheRows,
    sink: sink % 1000,
  }
}

// ── a copy applying records ───────────────────────────────────────────────

// A stand-in for a leader elsewhere makes committed batches of 256 at a rate,
// on a thread of the addon's. kind:
// - rust: Rust applies them; no JavaScript in the path.
// - bytes, bytes-view: Rust applies them; the main thread takes the notices
//   every millisecond and tells data (with a served view: a running sum of an
//   app function over every row).
// - objects, objects-view: the main thread takes the committed batches every
//   millisecond, decodes them and folds them through data's lane into data
//   4's object rows (P4's fold), with or without the same view.
async function copy(addonPath, rows, kind, rps, seconds = 20) {
  const bytes = kind.startsWith('bytes') || kind === 'rust'
  const view = kind.endsWith('-view')
  const fn = (row) => row.n // the app function
  let ctx
  let leader = null
  let v = null
  const tBuild = performance.now()
  if (bytes) {
    ctx = await setupB(addonPath, rows, 1)
    if (view) v = ctx.h.map(fn).sum()
  } else {
    const addon = loadAddon(addonPath)
    addon.setup(rows, 3) // the addon holds no rows here: it carries the feeder
    const o = await setupObjects(rows)
    leader = new Leader(null, o.lane, o.versions)
    ctx = { addon, D: o.D, o }
    if (view) v = o.h.map(fn).sum()
  }
  const buildS = round((performance.now() - tBuild) / 1000, 2)
  const { addon } = ctx
  const gc = watchGc()
  const per = [] // main-thread ms per batch, one entry per take that held batches
  const perTake = []
  let busy = 0
  let told = 0
  let takes = 0
  let grew = 0
  const start = performance.now()
  const end = start + seconds * 1000
  addon.feedStart(kind === 'rust' ? 0 : bytes ? 1 : 2, rps)
  if (kind === 'rust') {
    await sleep(seconds * 1000)
  } else {
    let nb = bytes ? ctx.leader.takeBuf : null
    while (performance.now() < end) {
      await sleep(1)
      const a = performance.now()
      let recs = 0
      if (bytes) {
        let n
        for (;;) {
          try {
            n = addon.take(nb)
            break
          } catch (e) {
            // The main thread fell behind: more notices wait than the buffer holds.
            if (!/too small/.test(e.message) || nb.length >= 1 << 30) throw e
            nb = new Uint8Array(nb.length * 2)
            grew++
          }
        }
        if (n > 0) recs = ctx.store.tell(ctx.node, nb, n, null)
      } else {
        const n = addon.takeItems(leader.takeBuf)
        if (n > 0) recs = leader.fold(n)
      }
      const dt = performance.now() - a
      takes++
      if (recs > 0) {
        busy += dt
        told += recs
        per.push((dt * BATCH) / recs)
        perTake.push(dt)
      }
    }
  }
  const fs = new Float64Array(6)
  addon.feedStop(fs)
  const wallS = (performance.now() - start) / 1000
  const g = await gc.stop()
  const times = new Float64Array(fs[0])
  addon.feedTimes(times)
  times.sort()
  per.sort((p, q) => p - q)
  perTake.sort((p, q) => p - q)
  let gcMs = 0
  let gcMax = 0
  for (let i = 0; i < g.length; i += 3) {
    gcMs += g[i + 1]
    gcMax = Math.max(gcMax, g[i + 1])
  }
  // The view must equal a fresh sum over every row.
  let viewOk = null
  if (view) {
    if (bytes) addon.wait()
    let s = 0
    const src = bytes ? ctx.node : ctx.o.node
    src.each((k, r) => (s += r.n))
    viewOk = v[ctx.D.value] === s
  }
  const st = stats(addon)
  return {
    kind,
    target: rps,
    seconds: round(wallS, 2),
    buildS,
    fed: { batches: fs[0], records: fs[1], recordsPerSecond: Math.round(fs[1] / (fs[4] / 1e9)), lateMaxMs: round(fs[5] / 1e6, 3) },
    rustThread: {
      nsPerRecord: round(fs[3] / Math.max(1, fs[1]), 1),
      busyShare: round(fs[3] / fs[4], 4),
      msPerBatch: { p50: round(pct(times, 0.5) / 1e6), p99: round(pct(times, 0.99) / 1e6), max: round(times[times.length - 1] / 1e6) },
      makeNsPerRecord: round(fs[2] / Math.max(1, fs[1]), 1),
    },
    main: kind === 'rust' ? null : {
      told,
      behindAtEnd: fs[1] - told,
      bufferGrew: grew,
      takes,
      takesWithWork: per.length,
      busyShare: round(busy / (wallS * 1000), 4),
      nsPerRecord: round((busy * 1e6) / Math.max(1, told), 1),
      msPerBatch: { p50: round(pct(per, 0.5)), p99: round(pct(per, 0.99)), max: round(per[per.length - 1] ?? 0) },
      msPerTake: { p50: round(pct(perTake, 0.5)), p99: round(pct(perTake, 0.99)), max: round(perTake[perTake.length - 1] ?? 0) },
    },
    viewOk,
    refusedByFold: st.refused,
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), maxMs: round(gcMax, 2) },
  }
}

// ── Rust alone, flat out ──────────────────────────────────────────────────

// The apply in Rust with nothing else: committed batches made first, then
// applied back to back on one thread, no notices. Three passes.
function applyAlone(addonPath, rows) {
  const addon = loadAddon(addonPath)
  addon.setup(rows, 0)
  const r = new Float64Array(2)
  const ns = []
  for (let i = 0; i < 3; i++) {
    addon.applyBench(4000, r)
    ns.push(round(r[1] / r[0], 1))
  }
  return { records: r[0] * 3, nsPerRecord: ns, recordsPerSecond: ns.map((x) => Math.round(1e9 / x)) }
}

// ── memory ────────────────────────────────────────────────────────────────

async function memory(addonPath, rows, form) {
  const gcNow = globalThis.gc
  if (typeof gcNow !== 'function') throw new Error('p4-bytes: memory needs node --expose-gc')
  const D = await loadData()
  const addon = form.startsWith('bytes') ? loadAddon(addonPath) : null
  gcNow()
  const m0 = process.memoryUsage()
  const view = form.endsWith('-view')
  let keep
  let rustBytes = 0
  if (addon !== null) {
    // The rows in Rust and data's source over them; no keys kept in JavaScript.
    addon.setup(rows, 0)
    const { h } = install(D, addon)
    keep = [h, view ? h.map((r) => r.n).sum() : null]
    rustBytes = stats(addon).rustBytes
  } else {
    // data 4's own rows, as P4 held them; with the versions Map P4 kept beside them
    // when the form says so.
    const init = {}
    for (let i = 0; i < rows; i++) init['u' + i] = userRow(i)
    const h = D.$(init)
    let versions = null
    if (form === 'objects-versions') {
      versions = new Map()
      for (const k of Object.keys(init)) versions.set(k, 0)
    }
    keep = [h, versions, view ? h.map((r) => r.n).sum() : null]
  }
  for (let i = 0; i < 3; i++) gcNow()
  await sleep(200)
  gcNow()
  const m1 = process.memoryUsage()
  const mb = (x) => round(x / 1e6, 1)
  return {
    form,
    before: { rssMB: mb(m0.rss), heapMB: mb(m0.heapUsed) },
    after: { rssMB: mb(m1.rss), heapMB: mb(m1.heapUsed), externalMB: mb(m1.external) },
    rssBytesPerRow: Math.round((m1.rss - m0.rss) / rows),
    heapBytesPerRow: Math.round((m1.heapUsed - m0.heapUsed) / rows),
    rustBytesPerRow: rustBytes ? Math.round(rustBytes / rows) : null,
    held: keep.length,
  }
}

// ── the check ─────────────────────────────────────────────────────────────
// Runs batches through the whole path and compares, at every commit and at
// the end, with data 4's own rows fed the same records through its lane, and
// with a plain model fed the same writes one by one: every row, every
// version, every count, the change records a sink sees, and a served view.
// One write in 50 carries a wrong version, so the guard must refuse it. With
// an apply thread, a read made after Rust applied a batch and before data
// was told must see what data was told.

async function check(addonPath, rows, mode, batches, plant) {
  const planted = { mode: plant === 'shadow' ? 2 : mode }
  const ctx = await setupB(addonPath, rows, planted.mode)
  const { addon, D, h, node, store, keys, leader, writers } = ctx
  if (plant === 'fold') addon.plant(97)
  if (plant === 'overlay' || plant === 'carry') leader.plant = plant
  if (plant === 'tell') store.plantSkip = 3
  if (plant && !['overlay', 'carry', 'fold', 'tell', 'shadow'].includes(plant)) throw new Error(`p4-bytes: no planted mistake named ${plant}`)
  const o = await setupObjects(rows)
  // A served view with an app function, and a sink, on both sources.
  const fn = (row) => row.n
  const vb = h.map(fn).sum()
  const vo = o.h.map(fn).sum()
  const sig = (b) => b.rows.map((d) => `${d.op} ${String(d.key)} ${JSON.stringify(d.op === 'remove' ? null : d.row)} ${JSON.stringify(d.op === 'add' ? null : d.prev)}`).sort().join('\n')
  const seenB = []
  const seenO = []
  node.connect({ wantsOrder: false, origin: null, apply: (b) => seenB.push(sig(b)) })
  o.node.connect({ wantsOrder: false, origin: null, apply: (b) => seenO.push(sig(b)) })
  // A reader holds rows read before, through the cache.
  const held = keys.slice(0, Math.min(200, rows))
  for (const k of held) node.get(k)

  writers.stale = 50
  const mRows = new Map()
  const mVer = new Map()
  for (let i = 0; i < keys.length; i++) {
    mRows.set(keys[i], userRow(i))
    mVer.set(keys[i], 0)
  }
  const mSeq = new Uint32Array(SLOTS)
  let mPassed = 0
  let mRefused = 0
  let stale = 0
  let shadowReads = 0
  let shadowWrong = 0
  let viewsDiffer = 0
  const feedO = (buf, len) => {
    // the same records, decoded from the hand-in bytes, into data's own rows
    const recs = decodeRecords(buf, len)
    o.lane(recs)
  }
  let pendingO = [] // hand-in bytes data was not yet told of (apply thread)
  const feedPending = () => {
    if (pendingO.length === 0) return
    const recs = []
    for (const u8 of pendingO) recs.push(...decodeRecords(u8, u8.length))
    o.lane(recs) // one commit, as the byte form told them in one
    pendingO = []
  }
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
    if (leader.thread) {
      // Even batches: tell what was applied, judge, hand in with the apply
      // thread held, so the next batch is judged before this one is applied.
      // Odd batches: tell (nothing, while held), judge against the overlay,
      // hand in, let the thread apply both, and read rows it changed before
      // data is told.
      const told = leader.tell()
      if (told > 0) feedPending()
      if (vb[D.value] !== vo[D.value]) viewsDiffer++
      const passed = leader.judge(writers.writes, BATCH)
      if (b % 2 === 0) addon.hold(1)
      leader.handIn(passed)
      if (passed > 0) pendingO.push(leader.out.u8.slice(0, leader.out.p))
      if (b % 2 === 1) {
        addon.hold(0)
        addon.wait()
        for (let w = 0; w < BATCH; w += 37) {
          if (leader.ans[w] < 0) continue
          const k = writers.writes[w].key
          shadowReads++
          if (JSON.stringify(store.read(k)) !== JSON.stringify(o.node.get(k))) shadowWrong++
        }
      }
    } else {
      const passed = leader.judge(writers.writes, BATCH)
      leader.handIn(passed)
      leader.tell()
      if (passed > 0) feedO(leader.out.u8, leader.out.p)
      if (vb[D.value] !== vo[D.value]) viewsDiffer++
    }
    writers.answer(leader.ans, BATCH)
  }
  addon.hold(0)
  addon.wait()
  if (leader.tell() > 0) feedPending()

  // data's own write path, through the byte store: a field, a whole row, a
  // remove and an add, through data's lane on both sources.
  const extra = [
    { type: 0, key: [keys[1], 'n'], value: 4242 },
    { type: 0, key: [keys[2]], value: userRow(77) },
    { type: 2, key: [keys[3]] },
    { type: 1, key: ['new-row'], value: userRow(5) },
  ]
  D.lane(h, { onReject: (r) => { throw r.error } })(extra)
  o.lane(extra)
  for (const r of extra) {
    const k = r.key[0]
    if (r.type === 2) mRows.delete(k)
    else if (r.key.length === 2) mRows.set(k, { ...mRows.get(k), [r.key[1]]: r.value })
    else mRows.set(k, structuredClone(r.value))
  }

  let rowsDiffer = 0
  let objectRowsDiffer = 0
  let versionsDiffer = 0
  let heldStale = 0
  const allKeys = [...keys, 'new-row']
  for (const k of allKeys) {
    const want = JSON.stringify(mRows.get(k))
    if (JSON.stringify(store.read(k)) !== want) rowsDiffer++
    if (JSON.stringify(node.get(k)) !== want) heldStale++
    if (JSON.stringify(o.node.get(k)) !== want) objectRowsDiffer++
  }
  // Rust's versions against the model's
  const ks = new Out(16 << 20)
  for (const k of keys) ks.text(k)
  const vers = new Float64Array(keys.length)
  addon.versions(ks.u8, keys.length, vers)
  for (let i = 0; i < keys.length; i++) {
    if (i === 3) continue // removed by data's own write: no version
    if (vers[i] !== mVer.get(keys[i])) versionsDiffer++
  }
  let eachSum = 0
  let eachRows = 0
  node.each((k, r) => {
    eachSum += r.n
    eachRows++
  })
  let mSum = 0
  for (const r of mRows.values()) mSum += r.n
  const st = stats(addon)
  let commitsDiffer = Math.abs(seenB.length - seenO.length)
  for (let i = 0; i < Math.min(seenB.length, seenO.length); i++) if (seenB[i] !== seenO[i]) commitsDiffer++
  const r = {
    rows: keys.length,
    apply: leader.thread ? 'thread' : 'main',
    batches,
    writes: batches * BATCH,
    passed: leader.records,
    refused: leader.refused,
    modelPassed: mPassed,
    modelRefused: mRefused,
    staleGuardsMade: stale,
    told: leader.told,
    rowsDiffer,
    heldReadsStale: heldStale,
    objectRowsDiffer,
    versionsDiffer,
    commits: seenB.length,
    commitsDiffer,
    viewsDiffer,
    view: vb[D.value],
    objectView: vo[D.value],
    modelSum: mSum,
    eachRows,
    eachSum,
    size: store.size,
    shadowReads,
    shadowWrong,
    rust: st,
  }
  r.ok =
    rowsDiffer === 0 &&
    heldStale === 0 &&
    objectRowsDiffer === 0 &&
    versionsDiffer === 0 &&
    commitsDiffer === 0 &&
    viewsDiffer === 0 &&
    r.view === mSum &&
    r.objectView === mSum &&
    eachSum === mSum &&
    eachRows === mRows.size &&
    store.size === mRows.size &&
    leader.records === mPassed &&
    leader.refused === mRefused &&
    leader.told === mPassed &&
    st.recordsIn === mPassed &&
    st.appliedRecords === mPassed &&
    st.refused === 0 &&
    st.waiting === 0 &&
    mRefused >= stale &&
    stale > 0 &&
    shadowWrong === 0 &&
    (!leader.thread || shadowReads > 0)
  return r
}

// The records in a hand-in buffer, as data's lane takes them (the check's
// own decoder: plain, not fast).
function decodeRecords(u, len) {
  let p = 0
  const varint = () => {
    let v = 0
    let s = 0
    for (;;) {
      const b = u[p++]
      v += (b & 0x7f) * 2 ** s
      if (b < 0x80) return v
      s += 7
    }
  }
  const dec = new TextDecoder()
  const text = () => {
    const n = varint()
    const s = dec.decode(u.subarray(p, p + n))
    p += n
    return s
  }
  const value = () => {
    const t = u[p++]
    switch (t) {
      case 1: return null
      case 2: return undefined
      case 3: return false
      case 4: return true
      case 5: { const z = varint(); return (z % 2 === 0 ? z / 2 : -(z + 1) / 2) }
      case 6: { const v = new DataView(u.buffer, u.byteOffset + p, 8).getFloat64(0, true); p += 8; return v }
      case 7: return text()
      case 8: { const n = varint(); const o = {}; for (let i = 0; i < n; i++) { const k = text(); o[k] = value() } return o }
      case 9: { const n = varint(); const a = []; for (let i = 0; i < n; i++) a.push(value()); return a }
    }
    throw new Error(`p4-bytes: tag ${t}`)
  }
  const out = []
  while (p < len) {
    const rl = varint()
    const end = p + rl
    const kind = u[p++]
    varint() // sequence
    p += 8
    varint()
    varint()
    const nk = varint()
    const key = []
    for (let i = 0; i < nk; i++) key.push(u[p++] === 1 ? text() : varint())
    const type = kind & 3
    out.push(type === 2 ? { type, key } : { type, key, value: value() })
    p = end
  }
  return out
}

// ── main ──────────────────────────────────────────────────────────────────

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [addonPath, mode, rowsArg, a3, a4, a5] = process.argv.slice(2)
  const rows = Number(rowsArg ?? 10_000)
  const ok = ['check', 'rate', 'paced', 'parts', 'reads', 'copy', 'memory', 'apply']
  if (!addonPath || !ok.includes(mode) || !(rows > 0)) {
    console.error('usage: node bytes.mjs <addon.node> check|rate|paced|parts|reads|copy|memory <rows> ...')
    process.exit(2)
  }
  const head = { probe: 'p4-bytes', mode, rows, node: process.version }
  const tLoad = performance.now()
  if (mode === 'check') {
    const m = a3 ?? 'thread'
    const plant = process.env.P4B_PLANT || null
    const r = await check(addonPath, rows, MODES[m], Number(a4 ?? 2000), plant)
    console.log(JSON.stringify({ ...head, plant, ...r }))
    if (!r.ok) {
      console.log(`FAILED p4-bytes check at ${rows} rows, ${m}${plant ? ` (planted: ${plant})` : ''}`)
      process.exit(1)
    }
    console.log(`ok p4-bytes check: ${rows} rows, apply on ${m}, ${r.writes} writes, ${r.passed} applied, ${r.refused} refused, ${r.commits} commits; rows, versions, change records and the view equal data's own and the model`)
  } else if (mode === 'rate' || mode === 'paced') {
    const form = process.env.P4B_APPLY ?? 'thread' // the reading's form is thread; main is a side measure
    const ctx = await setupB(addonPath, rows, MODES[form])
    const loadS = round((performance.now() - tLoad) / 1000, 2)
    const r = mode === 'rate'
      ? await rate(ctx, Number(process.env.P4B_WARM ?? 2), Number(process.env.P4B_COUNT ?? 10))
      : await paced(ctx, Number(process.env.P4B_SECONDS ?? 60), 50_000)
    console.log(JSON.stringify({ ...head, form, loadS, run: Number(a3 ?? 0), ...r, ...mem() }))
  } else if (mode === 'parts') {
    const m = a3 ?? 'thread'
    const ctx = await setupB(addonPath, rows, MODES[m])
    if ((a4 ?? 'rust') === 'js') ctx.leader.useJsVersions(ctx.keys)
    const r = await parts(ctx)
    console.log(JSON.stringify({ ...head, apply: m, versions: a4 ?? 'rust', ...r, ...mem() }))
  } else if (mode === 'reads') {
    const r = await reads(addonPath, rows)
    console.log(JSON.stringify({ ...head, run: Number(a3 ?? 0), ...r, ...mem() }))
  } else if (mode === 'copy') {
    const r = await copy(addonPath, rows, a3, Number(a4), Number(process.env.P4B_SECONDS ?? 20))
    console.log(JSON.stringify({ ...head, run: Number(a5 ?? 0), ...r, ...mem() }))
  } else if (mode === 'apply') {
    console.log(JSON.stringify({ ...head, ...applyAlone(addonPath, rows), ...mem() }))
  } else {
    const r = await memory(addonPath, rows, a3 ?? 'bytes')
    console.log(JSON.stringify({ ...head, ...r }))
  }
  process.exit(0)
}
