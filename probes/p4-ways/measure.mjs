// The two measures of probe P4, made to take any batch size and any work.
//
// They are copied from probes/p4/p4.mjs (`rate` and `paced`), so each way
// out is read the same way P4 was read:
// - rate: flat out, 2 s of warm-up, then 10 s counted; records a second.
// - paced: one batch every batch / 50,000 s for 60 s; every batch's time on
//   the main thread, garbage collection pauses inside it included.
//
// Two things change. The batch size is a parameter, not 256. And the work
// is passed in as three calls, so the same timer serves P4's whole path, the
// lane alone, and the judge with a worker:
//   make()   before the window: the stand-in writers make the batch
//   run()    the window: what the main thread does for one batch; returns
//            the records it took
//   after()  after the window: the writers hear the answers
// `run` may also set `split` (a time from performance.now()) to mark a point
// inside the window; the paced measure then reports the window up to it and
// from it apart.

import { PerformanceObserver, performance, constants as perf } from 'node:perf_hooks'
import { writeFileSync } from 'node:fs'

const GC_KIND = { [perf.NODE_PERFORMANCE_GC_MINOR]: 'minor', [perf.NODE_PERFORMANCE_GC_MAJOR]: 'major', [perf.NODE_PERFORMANCE_GC_INCREMENTAL]: 'incremental', [perf.NODE_PERFORMANCE_GC_WEAKCB]: 'weak' }

export function watchGc() {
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
export const round = (x, d = 4) => +x.toFixed(d)
export const mem = () => {
  const m = process.memoryUsage()
  return { heapMB: round(m.heapUsed / 1e6, 1), rssMB: round(m.rss / 1e6, 1) }
}
export function pct(sorted, q) {
  return sorted[Math.min(sorted.length - 1, Math.floor(q * (sorted.length - 1)))]
}

// A histogram in buckets of 0.5 µs up to 10 ms, and every value above it as
// it is, so several runs can be read as one (as probes/p4/judge.mjs does).
function histOf(d) {
  const hist = new Map()
  const over = []
  for (let i = 0; i < d.length; i++) {
    const bkt = Math.floor(d[i] * 2000)
    if (bkt < 20000) hist.set(bkt, (hist.get(bkt) ?? 0) + 1)
    else over.push(round(d[i], 4))
  }
  return { hist: [...hist.entries()].sort((x, y) => x[0] - y[0]), over }
}

// Records a second, flat out: batch after batch, yielding to the event loop
// every 16,384 records (P4: every 64 batches of 256). 2 s warm-up, 10 s.
// The reading is P4's: records over the wall time of the 10 s.
export async function rate(work, batch, warmS = 2, countS = 10) {
  const per = Math.max(1, Math.round((64 * 256) / batch))
  let records = 0
  let busy = 0 // time inside the windows, as the paced measure times them
  const go = async (ms) => {
    const t0 = performance.now()
    let t = t0
    while (t - t0 < ms) {
      for (let k = 0; k < per; k++) {
        work.make()
        const a = performance.now()
        records += work.run()
        busy += performance.now() - a
        work.after()
      }
      await tick()
      t = performance.now()
    }
    return t - t0
  }
  await go(warmS * 1000)
  const gc = watchGc()
  const r0 = records
  const b0 = busy
  const ms = await go(countS * 1000)
  const counted = records - r0
  const busyMs = busy - b0
  const g = await gc.stop()
  let gcMs = 0
  let gcMax = 0
  for (let i = 0; i < g.length; i += 3) {
    gcMs += g[i + 1]
    gcMax = Math.max(gcMax, g[i + 1])
  }
  return {
    batch,
    seconds: round(ms / 1000, 3),
    records: counted,
    recordsPerSecond: Math.round(counted / (ms / 1000)),
    // Not P4's reading: records a second of time inside the windows only
    // (for the lane alone, the lane's own rate, without making the records).
    recordsPerWindowSecond: Math.round(counted / (busyMs / 1000)),
    gc: { pauses: g.length / 3, totalMs: round(gcMs, 1), maxMs: round(gcMax, 2) },
  }
}

// Main-thread time per batch, paced: one batch of `batch` writes every
// batch / wps seconds, for `seconds`. The pacer is P4's.
export async function paced(work, batch, seconds = 60, wps = 50_000, rawFile = null) {
  const period = (batch / wps) * 1000
  const total = Math.round((seconds * 1000) / period)
  const s = new Float64Array(total)
  const e = new Float64Array(total)
  const m = new Float64Array(total) // the split inside the window, if run() sets one
  let records = 0
  const gc = watchGc()
  const t0 = performance.now() + 20
  let k = 0
  await new Promise((resolve) => {
    const step = () => {
      let now = performance.now()
      while (k < total && t0 + k * period <= now) {
        work.make()
        work.split = 0
        const a = performance.now()
        records += work.run()
        const b = performance.now()
        s[k] = a
        e[k] = b
        m[k] = work.split || b
        k++
        work.after()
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
  const d1 = new Float64Array(total)
  const d2 = new Float64Array(total)
  for (let i = 0; i < total; i++) {
    d[i] = e[i] - s[i]
    d1[i] = m[i] - s[i]
    d2[i] = e[i] - m[i]
  }
  const sorted = Float64Array.from(d).sort()
  const s1 = Float64Array.from(d1).sort()
  const s2 = Float64Array.from(d2).sort()
  const mean = (x) => x.reduce((a, b) => a + b, 0) / x.length
  let hasSplit = false
  for (let i = 0; i < total && !hasSplit; i++) hasSplit = m[i] !== e[i]

  // Each pause goes to the batch whose window it starts in, or between batches.
  let inside = 0
  let between = 0
  let insideMax = 0
  let betweenMax = 0
  let insideMs = 0
  for (let j = 0; j < g.length; j += 3) {
    const at = g[j]
    const dur = g[j + 1]
    let lo = 0
    let hi = total - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (s[mid] <= at) lo = mid
      else hi = mid - 1
    }
    if (s[lo] <= at && at <= e[lo]) {
      inside++
      insideMs += dur
      insideMax = Math.max(insideMax, dur)
    } else {
      between++
      betweenMax = Math.max(betweenMax, dur)
    }
  }
  if (rawFile) writeFileSync(rawFile, JSON.stringify({ start: Array.from(s, (x) => round(x, 4)), ms: Array.from(d, (x) => round(x, 4)), gc: g }))

  const kinds = {}
  for (let j = 0; j < g.length; j += 3) {
    const kind = GC_KIND[g[j + 2]] ?? String(g[j + 2])
    kinds[kind] ??= { n: 0, maxMs: 0 }
    kinds[kind].n++
    kinds[kind].maxMs = round(Math.max(kinds[kind].maxMs, g[j + 1]), 3)
  }
  return {
    batch,
    seconds,
    target: wps,
    batches: total,
    records,
    writesPerSecond: Math.round((total * batch) / (wall / 1000)),
    ms: {
      p50: round(pct(sorted, 0.5)),
      p90: round(pct(sorted, 0.9)),
      p99: round(pct(sorted, 0.99)),
      p999: round(pct(sorted, 0.999)),
      max: round(sorted[total - 1]),
      mean: round(mean(d)),
    },
    // The window cut at run()'s split: before it and after it (the same as
    // the whole when run() sets no split).
    split: !hasSplit ? null : { beforeP50: round(pct(s1, 0.5)), beforeP99: round(pct(s1, 0.99)), afterP50: round(pct(s2, 0.5)), afterP99: round(pct(s2, 0.99)), afterMean: round(mean(d2)), beforeHist: histOf(d1), afterHist: histOf(d2) },
    gc: { pauses: g.length / 3, inside, between, insideMs: round(insideMs, 2), insideMaxMs: round(insideMax, 3), betweenMaxMs: round(betweenMax, 3), kinds },
    ...histOf(d),
  }
}
