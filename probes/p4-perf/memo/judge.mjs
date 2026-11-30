// Probe P4-perf, the memo of rows handed out: the readings against the
// reading fixed in README.md ("The reading, fixed before any run").
//
//   node judge.mjs [results dir] [the reading's sha256 now]
//
// Batches: three runs of 60 s a form, at 1,000,000 rows, 50,000 writes a
// second; the 99th percentile over every batch of a form's three runs (each
// batch kept in buckets of 0.5 microseconds and read at the top of its
// bucket, as probes/p4-perf/best's judge reads it), and the mean window over
// every batch. Reads: five runs of each form at each size; the median run.
//
// The passes:
//   1. best:B+memo0 and best:B+memo against best:B: the p99 of the window and
//      with the wake each at most best:B's plus the larger of 10 % and
//      0.002 ms; the mean window at most best:B's plus the larger of 10 % and
//      0.0005 ms. Both must pass.
//   2. At each size, the memo's median first read at most 10 % over the
//      stacked form's, its median read again at most the stacked form's. The
//      weak memo apart.
//   3. best:B+filterk+memo against best:B+filterk: the p99 of the window and
//      with the wake, and the mean window, each at most 10 % over.
// An incomplete batch run fails its form.

import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const dir = process.argv[2] ?? join(here, 'results')
const shaNow = process.argv[3] ?? null
const read = (f) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : [])
const timingAll = read('timing.jsonl')
const readsAll = read('reads.jsonl')
const timing = timingAll.filter((l) => l.mode === 'paced')
const reads = readsAll.filter((l) => l.mode === 'read')
const loads = timingAll.filter((l) => l.mode === 'load')

const ms = (x) => (x === null || x === undefined ? '-' : x.toFixed(4))
const median = (a) => {
  const s = [...a].sort((p, q) => p - q)
  return s[Math.floor(s.length / 2)]
}
const pass = (b) => (b ? 'pass' : 'FAIL')
const pctOver = (a, b) => `${a >= b ? '+' : ''}${(((a - b) / b) * 100).toFixed(1)} %`

// The value at rank floor(q * (n - 1)) of every batch of the runs.
function p99Of(runs, hk, ok) {
  const counts = new Map()
  const over = []
  let n = 0
  for (const r of runs) {
    let m = 0
    for (const [b, c] of r[hk]) {
      counts.set(b, (counts.get(b) ?? 0) + c)
      m += c
    }
    over.push(...r[ok])
    n += m + r[ok].length
  }
  const rank = Math.floor(0.99 * (n - 1))
  let seen = 0
  for (const b of [...counts.keys()].sort((x, y) => x - y)) {
    seen += counts.get(b)
    if (seen > rank) return (b + 1) / 2000
  }
  over.sort((x, y) => x - y)
  return over[rank - seen]
}

function batches(form) {
  const runs = timing.filter((l) => l.form === form && l.rows === 1_000_000)
  if (runs.length === 0) return null
  let w = 0
  let ww = 0
  let b = 0
  let recs = 0
  for (const x of runs) {
    w += x.ms.mean * x.batches
    ww += x.msWithWake.mean * x.batches
    b += x.batches
    recs += x.records
  }
  return {
    form,
    runs: runs.length,
    complete: runs.length === 3 && runs.every((x) => x.seconds === 60 && x.complete && x.batches >= 11_000),
    p99: p99Of(runs, 'hist', 'over'),
    p99Wake: p99Of(runs, 'histWake', 'overWake'),
    mean: w / b,
    meanWake: ww / b,
    batches: b,
    recsPerWindow: recs / b,
    p99Runs: runs.map((x) => x.ms.p99),
    p99WakeRuns: runs.map((x) => x.msWithWake.p99),
    meanRuns: runs.map((x) => x.ms.mean),
    p50Runs: runs.map((x) => x.ms.p50),
    gcInside: runs.map((x) => x.gc.inside),
    gcInsideMax: runs.map((x) => x.gc.insideMaxMs),
    gcMs: runs.map((x) => x.gc.totalMs),
    heap: runs.map((x) => x.heapMB),
    memo: runs.map((x) => x.memo),
    boxBusy: runs.map((x) => +(x.boxCores - (x.cores ? x.cores.process : 0)).toFixed(3)),
    wps: runs.map((x) => x.writesPerSecond),
  }
}

const out = []
const say = (s = '') => out.push(s)

say('P4-perf, the memo of rows handed out: the readings against the reading fixed in README.md')
say()
const shas = [...timingAll, ...readsAll].filter((l) => l.mode === 'reading')
for (const s of shas) say(`the reading's sha256 before the ${s.before} runs (${s.at}): ${s.sha256}`)
if (shaNow !== null) {
  const same = shas.length > 0 && shas.every((s) => s.sha256 === shaNow)
  say(`the reading's sha256 now: ${shaNow}: ${same ? 'unchanged since the runs (checked)' : 'CHANGED or not recorded'}`)
}
say()

// ── batches ──
const F = ['best:B', 'best:B+memo0', 'best:B+memo', 'best:B+filterk', 'best:B+filterk+memo']
const B = Object.fromEntries(F.map((f) => [f, batches(f)]))
say('Batches at 1,000,000 rows, paced at 50,000 writes a second, three runs of 60 s (measured, provisional)')
say('form | runs complete | p99 window | p99 with wake | mean window | mean with wake | per-run p99 | per-run mean | rows told a window | gc inside windows (max ms) | heap MB at end | box busy beside')
for (const f of F) {
  const r = B[f]
  if (r === null) {
    say(`${f} | no runs`)
    continue
  }
  say(`${f} | ${r.complete ? 'yes' : 'NO'} (${r.runs}, ${r.batches} batches) | ${ms(r.p99)} | ${ms(r.p99Wake)} | ${ms(r.mean)} | ${ms(r.meanWake)} | ${r.p99Runs.map(ms).join(', ')} | ${r.meanRuns.map(ms).join(', ')} | ${r.recsPerWindow.toFixed(1)} | ${r.gcInside.join(', ')} (${r.gcInsideMax.join(', ')}) | ${r.heap.join(', ')} | ${r.boxBusy.join(', ')}`)
}
say()
say('The memo in the batch runs: rows at the start, rows at the end, rows dropped (counted)')
for (const f of F.filter((f) => f.includes('memo'))) {
  const r = B[f]
  if (r === null) continue
  say(`${f}: ${r.memo.map((m) => (m ? `${m.atStart} -> ${m.held}, dropped ${m.drops}` : '-')).join('; ')}`)
}
say()

const within = (got, base, frac, floor) => got <= base + Math.max(frac * base, floor)
let p1 = null
if (B['best:B'] && B['best:B+memo0'] && B['best:B+memo']) {
  const base = B['best:B']
  const parts = []
  p1 = true
  for (const f of ['best:B+memo0', 'best:B+memo']) {
    const r = B[f]
    const a = within(r.p99, base.p99, 0.1, 0.002)
    const b = within(r.p99Wake, base.p99Wake, 0.1, 0.002)
    const c = within(r.mean, base.mean, 0.1, 0.0005)
    const ok = a && b && c && r.complete && base.complete
    p1 = p1 && ok
    const perRow = ((r.mean - base.mean) * 1e6) / r.recsPerWindow
    parts.push(`  ${f}: p99 window ${ms(r.p99)} against ${ms(base.p99)} (${pctOver(r.p99, base.p99)}, ${pass(a)}); with the wake ${ms(r.p99Wake)} against ${ms(base.p99Wake)} (${pctOver(r.p99Wake, base.p99Wake)}, ${pass(b)}); mean window ${ms(r.mean)} against ${ms(base.mean)} (${pctOver(r.mean, base.mean)}, ${pass(c)}); the mean's difference a changed row ${perRow.toFixed(1)} ns (arithmetic): ${pass(ok)}`)
  }
  say(`1. No added cost to a batch with nothing listening: ${pass(p1)}`)
  for (const p of parts) say(p)
} else say('1. No added cost to a batch with nothing listening: not all forms have runs')

let p3 = null
if (B['best:B+filterk'] && B['best:B+filterk+memo']) {
  const base = B['best:B+filterk']
  const r = B['best:B+filterk+memo']
  const a = r.p99 <= base.p99 * 1.1
  const b = r.p99Wake <= base.p99Wake * 1.1
  const c = r.mean <= base.mean * 1.1
  p3 = a && b && c && r.complete && base.complete
  say(`3. The effect on a filter view's batch at a million rows: ${pass(p3)}`)
  say(`  p99 window ${ms(r.p99)} against ${ms(base.p99)} (${pctOver(r.p99, base.p99)}, ${pass(a)}); with the wake ${ms(r.p99Wake)} against ${ms(base.p99Wake)} (${pctOver(r.p99Wake, base.p99Wake)}, ${pass(b)}); mean window ${ms(r.mean)} against ${ms(base.mean)} (${pctOver(r.mean, base.mean)}, ${pass(c)})`)
} else say('3. The effect on a filter view\'s batch: not all forms have runs')
say()

// ── reads ──
const RF = ['obj', 'best', 'memo', 'memow']
const R = {}
say('A read by key through data\'s get, ns a read, the median of five runs [the runs\' range] (measured, provisional)')
say('rows | form | first | again | a key not there | reads again that gave the first read\'s object | heap a row in the memo, bytes | heap a key in its index, bytes')
for (const rows of [10_000, 1_000_000]) {
  R[rows] = {}
  for (const f of RF) {
    const runs = reads.filter((l) => l.rows === rows && l.form === f)
    if (runs.length === 0) continue
    const fi = runs.map((x) => x.nsARead.first)
    const ag = runs.map((x) => x.nsARead.again)
    const mi = runs.map((x) => x.nsARead.missing).filter((x) => x !== undefined)
    const r = { runs: runs.length, first: median(fi), again: median(ag), missing: mi.length > 0 ? median(mi) : null, same: runs.map((x) => `${x.sameObject}/${x.of}`), heap: runs.map((x) => (x.memo ? x.memo.bytesARow : null)).filter((x) => x !== null), heapKey: runs.map((x) => (x.memo ? x.memo.bytesAKey : null)).filter((x) => x !== null) }
    R[rows][f] = r
    const rg = (a) => `[${Math.min(...a)} to ${Math.max(...a)}]`
    say(`${rows} | ${f} | ${r.first} ${rg(fi)} | ${r.again} ${rg(ag)} | ${r.missing ?? '-'} | ${[...new Set(r.same)].join(', ')} | ${r.heap.length > 0 ? `${median(r.heap)} [${Math.min(...r.heap)} to ${Math.max(...r.heap)}]` : '-'} | ${r.heapKey.length > 0 ? `${median(r.heapKey)} [${Math.min(...r.heapKey)} to ${Math.max(...r.heapKey)}]` : '-'}`)
  }
}
say()
let p2 = {}
for (const f of ['memo', 'memow']) {
  let ok = true
  const parts = []
  let have = true
  for (const rows of [10_000, 1_000_000]) {
    const b = R[rows]?.best
    const m = R[rows]?.[f]
    if (!b || !m) {
      have = false
      continue
    }
    const a = m.first <= b.first * 1.1
    const c = m.again <= b.again
    const allSame = m.same.every((s) => s.split('/')[0] === s.split('/')[1])
    ok = ok && a && c && allSame && m.runs === 5 && b.runs === 5
    const o = R[rows].obj
    parts.push(`  ${rows} rows: first ${m.first} against ${b.first} (${pctOver(m.first, b.first)}, ${pass(a)}); again ${m.again} against ${b.again} (${pass(c)}); every read again gave the first read's object: ${allSame ? 'yes (checked)' : 'NO'}. Recorded: again against twice data's own object read again (${o ? 2 * o.again : '-'} ns): ${o ? (m.again <= 2 * o.again ? 'within' : 'over') : '-'}; against 100 ns: ${m.again <= 100 ? 'within' : 'over'}`)
  }
  p2[f] = have ? ok : null
  say(`2. The added cost per read, ${f === 'memo' ? 'the memo' : 'the weak memo'}: ${have ? pass(ok) : 'not all forms have runs'}`)
  for (const p of parts) say(p)
}
say()
say(`Loads: ${loads.length} timed batch runs recorded the box's load before they ran.`)
say(`verdict: 1 ${p1 === null ? '-' : pass(p1)}; 2 memo ${p2.memo === null ? '-' : pass(p2.memo)}, weak memo ${p2.memow === null ? '-' : pass(p2.memow)}; 3 ${p3 === null ? '-' : pass(p3)}`)
console.log(out.join('\n'))
