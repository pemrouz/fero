// The readings of the other ways out, each against P4's same two lines.
//
//   node judge.mjs [results dir]
//
// Read as P4 was read (probes/README.md, "P3 and P4: readings fixed before
// the run"):
// - records a second: five runs of 10 s after 2 s of warm-up; the median run
// - main-thread time per batch: three runs of 60 s at 50,000 writes a second;
//   the 99th percentile over every batch of the three runs, pauses included
// - the lines, at 1,000,000 rows: 500,000 records a second; 0.3 ms a batch
// The runs keep each batch's time in buckets of 0.5 µs (exact above 10 ms);
// the 99th percentile is the top of its bucket, as probes/p4/judge.mjs reads
// it. None of these readings changes P4's verdict; they inform the owner.

import { readFileSync, existsSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const dir = process.argv[2] ?? join(here, 'results')
const load = (name) => {
  const f = join(dir, name)
  return existsSync(f) ? readFileSync(f, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((l) => l.mode !== 'load') : []
}
const LINE_RATE = 500_000
const LINE_P99 = 0.3
const fmt = (n) => Math.round(n).toLocaleString('en-US')
const ms = (x) => x.toFixed(3)

// The value at rank floor(q * (n - 1)) of every batch of the runs.
function q(runs, pick, qq = 0.99) {
  const counts = new Map()
  const over = []
  let n = 0
  for (const r of runs) {
    const h = pick(r)
    for (const [b, c] of h.hist) {
      counts.set(b, (counts.get(b) ?? 0) + c)
      n += c
    }
    over.push(...h.over)
    n += h.over.length
  }
  const rank = Math.floor(qq * (n - 1))
  let seen = 0
  for (const b of [...counts.keys()].sort((x, y) => x - y)) {
    seen += counts.get(b)
    if (seen > rank) return { n, ms: (b + 1) / 2000 }
  }
  over.sort((x, y) => x - y)
  return { n, ms: over[rank - seen] }
}
const whole = (r) => r
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)]
const range = (xs) => `${fmt(Math.min(...xs))} to ${fmt(Math.max(...xs))}`

const out = []
const say = (s = '') => out.push(s)
let incomplete = 0
const need = (rate, paced, what) => {
  const ok = rate.length === 5 && rate.every((r) => r.seconds >= 10) && paced.length === 3 && paced.every((r) => r.seconds === 60)
  if (!ok) {
    incomplete++
    say(`  ${what}: INCOMPLETE (${rate.length} of 5 rate runs, ${paced.length} of 3 paced runs)`)
  }
  return ok
}

// ── way 1: batch size ─────────────────────────────────────────────────────
const batch = load('batch.jsonl')
if (batch.length) {
  say('WAY 1: P4\'s whole path at four batch sizes')
  say('rows       batch  records a second (median of 5; range)     p99 a batch   p99 a record   median a batch   pauses inside   writes a second')
  for (const rows of [1_000_000, 10_000]) {
    for (const b of [256, 128, 64, 32]) {
      const rate = batch.filter((l) => l.mode === 'rate' && l.rows === rows && l.batch === b)
      const paced = batch.filter((l) => l.mode === 'paced' && l.rows === rows && l.batch === b)
      if (!need(rate, paced, `${fmt(rows)} rows, batch ${b}`)) continue
      const rps = rate.map((r) => r.recordsPerSecond)
      const p = q(paced, whole)
      const p50 = q(paced, whole, 0.5)
      say(`${fmt(rows).padEnd(10)} ${String(b).padStart(5)}  ${fmt(median(rps)).padStart(9)} (${range(rps)})`.padEnd(64) + `${ms(p.ms).padStart(8)} ms   ${(p.ms * 1000 / b).toFixed(2).padStart(6)} µs   ${ms(p50.ms).padStart(9)} ms   ${paced.map((r) => r.gc.inside).join(', ').padStart(12)}   ${paced.map((r) => fmt(r.writesPerSecond)).join(', ')}`)
    }
  }
  say(`The lines: ${fmt(LINE_RATE)} records a second; ${LINE_P99} ms a batch (P4 fixed the batch at 256).`)
  say()
}

// ── ways 2 and 3: the lane alone ──────────────────────────────────────────
const lane = load('lane.jsonl')
if (lane.length) {
  say('WAYS 2 AND 3: data\'s lane alone, batches of 256')
  say('rows       store     the lane\'s own records a second (median; range)   with making the records   p99 a batch   median a batch   pauses inside')
  for (const rows of [1_000_000, 10_000]) {
    for (const store of ['adopted', 'map', 'split', 'data5']) {
      const rate = lane.filter((l) => l.mode === 'rate' && l.rows === rows && l.store === store)
      const paced = lane.filter((l) => l.mode === 'paced' && l.rows === rows && l.store === store)
      if (!rate.length && !paced.length) continue
      if (!need(rate, paced, `${fmt(rows)} rows, ${store}`)) continue
      const own = rate.map((r) => r.recordsPerWindowSecond)
      const wall = rate.map((r) => r.recordsPerSecond)
      const p = q(paced, whole)
      const p50 = q(paced, whole, 0.5)
      say(`${fmt(rows).padEnd(10)} ${store.padEnd(8)}  ${fmt(median(own)).padStart(9)} (${range(own)})`.padEnd(73) + `${fmt(median(wall)).padStart(9)}   ${ms(p.ms).padStart(10)} ms   ${ms(p50.ms).padStart(9)} ms   ${paced.map((r) => r.gc.inside).join(', ')}`)
    }
  }
  say('The lane alone has no judge, no crossing and no decoder, so it is not read against the lines as a pass;')
  say(`what is left of each line for the rest of the path: ${LINE_P99} ms less the lane's p99 a batch, and 2 µs a record less the lane's own.`)
  say()
}

// ── way 4: the fold on a worker ───────────────────────────────────────────
const worker = load('worker.jsonl')
if (worker.length) {
  say('WAY 4: the judge and the hand-off on the main thread, the fold on a worker thread')
  for (const rows of [1_000_000, 10_000]) {
    const rate = worker.filter((l) => l.mode === 'rate' && l.rows === rows)
    for (const hand of ['ring', 'post']) {
      const paced = worker.filter((l) => l.mode === 'paced' && l.rows === rows && l.hand === hand)
      if (!need(hand === 'ring' ? rate : rate.slice(0, 5), paced, `${fmt(rows)} rows, ${hand}`)) continue
      const p = q(paced, whole)
      const before = q(paced, (r) => r.split.beforeHist)
      const after = q(paced, (r) => r.split.afterHist)
      const after50 = q(paced, (r) => r.split.afterHist, 0.5)
      const afterMean = paced.reduce((a, r) => a + r.split.afterMean * r.batches, 0) / paced.reduce((a, r) => a + r.batches, 0)
      say(`${fmt(rows)} rows, hand-off by ${hand}:`)
      if (hand === 'ring') {
        const rps = rate.map((r) => r.recordsPerSecond)
        const own = rate.map((r) => r.recordsPerWindowSecond)
        say(`  records a second the worker folds, flat out: ${fmt(median(rps))} (median of 5; ${range(rps)}); the main thread's own work alone would allow ${fmt(median(own))}`)
      }
      say(`  main-thread time per batch, p99: ${ms(p.ms)} ms over ${fmt(p.n)} batches; up to the hand-off (judge, crossing, versions): ${ms(before.ms)} ms`)
      say(`  the hand-off alone: mean ${(afterMean * 1000).toFixed(1)} µs, median ${(after50.ms * 1000).toFixed(1)} µs, p99 ${(after.ms * 1000).toFixed(1)} µs a batch`)
      say(`  pauses inside a batch: ${paced.map((r) => r.gc.inside).join(', ')}; the longest pause on the main thread: ${paced.map((r) => Math.max(r.gc.insideMaxMs, r.gc.betweenMaxMs).toFixed(2)).join(', ')} ms; main heap ${paced.map((r) => r.heapMB).join(', ')} MB`)
      say(`  the worker's fold per batch (its own thread; not on the main thread): p99 ${paced.map((r) => r.worker.foldP99.toFixed(3)).join(', ')} ms`)
    }
  }
  say()
}

if (incomplete) say(`${incomplete} reading(s) incomplete`)
console.log(out.join('\n'))
if (incomplete) process.exit(1)
