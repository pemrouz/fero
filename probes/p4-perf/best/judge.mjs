// Probe P4-perf, the stacked form: the readings, P4's way, for the stacked
// form and the baseline run in turn, and the tables of the README.
//
//   node judge.mjs [results dir]
//
// The reading (as P4's, fixed in probes/README.md, section P4):
// - Records a second: five runs of 10 s after 2 s of warm-up; the median run.
// - Main-thread time per batch: three runs of 60 s at 50,000 writes a second;
//   the 99th percentile over every batch of the three runs, pauses inside a
//   batch included. Read two ways: the window (the wake left out, as
//   P4-rust-judge read it), and with the wake counted (the window plus the
//   event loop's busy time since the window before, pauses between windows
//   left out).
// - The lines, at 1,000,000 rows: 500,000 records a second or more, and
//   0.3 ms a batch or less.
//
// Each batch's time is kept in buckets of 0.5 microseconds (exact above 10
// ms); the 99th percentile is read as the top of its bucket, so it can read
// high by at most 0.5 microseconds, never low.

import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const dir = process.argv[2] ?? join(here, 'results')
const read = (f) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : [])
const timing = read('timing.jsonl').filter((l) => l.mode !== 'load')
const reads = read('reads.jsonl')
const memory = read('memory.jsonl')

const LINE_RATE = 500_000
const LINE_P99 = 0.3
const fmt = (n) => Math.round(n).toLocaleString('en-US')
const ms = (x) => (x === null || x === undefined ? '-' : x.toFixed(3))
const x2 = (a, b) => (a / b).toFixed(2) + 'x'
const median = (a) => {
  const s = [...a].sort((p, q) => p - q)
  return s[Math.floor(s.length / 2)]
}
const span = (a, d = 2) => `${Math.min(...a).toFixed(d)} to ${Math.max(...a).toFixed(d)}`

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

function reading(form, rows) {
  const rate = timing.filter((l) => l.mode === 'rate' && l.rows === rows && l.form === form)
  const paced = timing.filter((l) => l.mode === 'paced' && l.rows === rows && l.form === form)
  const r = { form, rows, rateRuns: rate.length, pacedRuns: paced.length }
  if (rate.length > 0) {
    const rps = rate.map((x) => x.recordsPerSecond)
    r.rate = median(rps)
    r.rateRange = [Math.min(...rps), Math.max(...rps)]
    r.rateComplete = rate.length === 5 && rate.every((x) => x.seconds >= 9.99)
    r.cores = rate.map((x) => x.cores)
    r.gcMs = rate.map((x) => x.gc.totalMs)
    r.gcMax = rate.map((x) => x.gc.maxMs)
    r.mainNs = rate.map((x) => x.main.nsPerRecord)
    r.kernelNs = rate.map((x) => x.rust.nsPerRecord.busy)
    r.linkNs = rate.map((x) => x.rust.nsPerRecord.linkMake)
    r.kernelBusy = rate.map((x) => x.rust.busyShare)
    r.refused = rate.map((x) => x.rust.refusedNet / Math.max(1, x.rust.netWrites))
    r.boxCores = rate.map((x) => x.boxCores - x.cores.threads)
  }
  if (paced.length > 0) {
    r.pacedComplete = paced.length === 3 && paced.every((x) => x.seconds === 60 && x.complete && x.batches >= 11_000)
    r.p99 = p99Of(paced, 'hist', 'over')
    r.p99Wake = p99Of(paced, 'histWake', 'overWake')
    r.p99Runs = paced.map((x) => x.ms.p99)
    r.p99WakeRuns = paced.map((x) => x.msWithWake.p99)
    r.p50Runs = paced.map((x) => x.ms.p50)
    r.p50WakeRuns = paced.map((x) => x.msWithWake.p50)
    r.wakeP50 = paced.map((x) => x.wake.p50)
    r.wakeP99 = paced.map((x) => x.wake.p99)
    let w = 0
    let b = 0
    let recs = 0
    for (const x of paced) {
      w += x.ms.mean * x.batches
      b += x.batches
      recs += x.records
    }
    r.mean = w / b
    r.recsPerWindow = recs / b
    r.batches = b
    r.gcInside = paced.map((x) => x.gc.inside)
    r.over = paced.map((x) => x.windowsOver.window)
    r.overWake = paced.map((x) => x.windowsOver.withWake)
    r.multi = paced.map((x) => x.windowsWithMoreThanOneStep)
    r.pacedCores = paced.map((x) => x.cores)
    r.wps = paced.map((x) => x.writesPerSecond)
    r.lateMax = paced.map((x) => x.rust.lateMaxMs)
    r.heap = paced.map((x) => x.heapMB)
    r.rss = paced.map((x) => x.rssMB)
    r.boxPaced = paced.map((x) => x.boxCores - (x.cores ? x.cores.process : 0))
    r.callsRefusedInRust = paced.map((x) => x.rust.callsRefusedInRust)
    r.callsIn = paced.map((x) => x.rust.callsIn)
    r.held = paced.map((x) => x.rust.held)
  }
  return r
}

const out = []
const say = (s = '') => out.push(s)
let complete = true

const FORMS = [...new Set(timing.map((l) => l.form))]
const SIZES = [1_000_000, 10_000]
const R = {}
for (const f of FORMS) for (const rows of SIZES) R[`${f}@${rows}`] = reading(f, rows)
const get = (f, rows) => R[`${f}@${rows}`]

say('P4\'s two lines, the stacked form and the baseline in turn (results/timing.jsonl)')
for (const rows of SIZES) {
  say(`  ${fmt(rows)} rows`)
  for (const f of FORMS) {
    const r = get(f, rows)
    if (r.rateRuns === 0 && r.pacedRuns === 0) continue
    say(`    ${f}`)
    if (r.rateRuns > 0) {
      if (!r.rateComplete) complete = false
      say(`      ${fmt(r.rate)} records a second (median of ${r.rateRuns}; ${fmt(r.rateRange[0])} to ${fmt(r.rateRange[1])}); writes refused ${span(r.refused.map((x) => x * 100), 1)} %`)
      const c = (k) => r.cores.map((x) => x[k] ?? 0)
      const other = r.cores.map((x) => (x.v8 ?? 0) + (x.nodeOther ?? 0))
      say(`      cores flat out: main ${span(c('main'))}, kernel ${span(f.startsWith('base') ? c('rust') : c('fero-kernel'))}, link ${span(c('fero-link'))}, Node's and V8's other threads ${span(other)}, all threads ${span(c('threads'))}`)
      say(`      main ns a record ${span(r.mainNs, 0)}; kernel thread ns a record ${span(r.kernelNs, 0)} (busy ${span(r.kernelBusy)}); link ns a record ${span(r.linkNs, 0)}`)
      say(`      collecting in each 10 s: ${span(r.gcMs, 0)} ms, longest pause ${span(r.gcMax)} ms; the rest of the box: ${span(r.boxCores)} cores`)
    }
    if (r.pacedRuns > 0) {
      if (!r.pacedComplete) complete = false
      say(`      p99 a batch over ${fmt(r.batches)} windows: window ${ms(r.p99)} ms (runs ${r.p99Runs.map(ms).join(', ')}); with the wake ${ms(r.p99Wake)} ms (runs ${r.p99WakeRuns.map(ms).join(', ')})`)
      say(`      p50: window ${r.p50Runs.map(ms).join(', ')}; with the wake ${r.p50WakeRuns.map(ms).join(', ')}; the wake alone p50 ${r.wakeP50.map(ms).join(', ')}, p99 ${r.wakeP99.map(ms).join(', ')}; mean window ${ms(r.mean)} ms, ${r.recsPerWindow.toFixed(1)} records a window`)
      say(`      windows over 0.3 ms a run: ${r.over.join(', ')}, with the wake ${r.overWake.join(', ')}; pauses inside a window ${r.gcInside.join(', ')}; windows of two steps ${r.multi.join(', ')}`)
      say(`      paced cores: main ${span(r.pacedCores.map((x) => x.main), 3)}, process ${span(r.pacedCores.map((x) => x.process), 3)}; writes a second ${r.wps.map(fmt).join(', ')}; kernel late at most ${span(r.lateMax, 1)} ms; heap ${span(r.heap, 0)} MB, process ${span(r.rss, 0)} MB; the rest of the box ${span(r.boxPaced)} cores`)
      if (r.callsIn[0] > 0) say(`      calls: ${r.callsIn.map(fmt).join(', ')} in; refused at once in Rust ${r.callsRefusedInRust.join(', ')}; asks held behind a call ${r.held.join(', ')}`)
    }
    if (rows === 1_000_000 && r.rateRuns > 0 && r.pacedRuns > 0) {
      say(`      against P4's lines: rate ${r.rate >= LINE_RATE ? 'passes' : 'FAILS'}; batch ${r.p99 <= LINE_P99 ? 'passes' : 'FAILS'} as the window, ${r.p99Wake <= LINE_P99 ? 'passes' : 'FAILS'} with the wake counted`)
    }
  }
}
say()

// The stacked form against the baseline, form by form.
say('The stacked form against the baseline, run in turn')
const PAIRS = [['B', 'B'], ['B-mix', 'B-mix'], ['B+sumd', 'B+sumd']]
for (const rows of SIZES) {
  for (const [a] of PAIRS) {
    const b0 = get(`base:${a}`, rows)
    const b1 = get(`best:${a}`, rows)
    if (!b0 || !b1 || !b0.rate || !b1.rate || b0.p99 === undefined || b1.p99 === undefined) continue
    say(`  ${fmt(rows)} rows, ${a}: rate ${fmt(b1.rate)} against ${fmt(b0.rate)} (${x2(b1.rate, b0.rate)}); p99 window ${ms(b1.p99)} against ${ms(b0.p99)} ms; with the wake ${ms(b1.p99Wake)} against ${ms(b0.p99Wake)} ms`)
  }
}
say()

// What a served view adds: its form's mean window less the same addon's
// form with no view, per batch and per changed row.
say('What a served view adds (the mean window less the same form with no view)')
for (const rows of SIZES) {
  for (const f of FORMS.filter((x) => x.includes('+'))) {
    const v = get(f, rows)
    const base = get(f.slice(0, f.indexOf('+')), rows)
    if (!v || !base || v.mean === undefined || base.mean === undefined) continue
    const add = v.mean - base.mean
    say(`  ${fmt(rows)} rows, ${f}: ${ms(add)} ms a batch, ${fmt((add * 1e6) / v.recsPerWindow)} ns a changed row (mean ${ms(v.mean)} against ${ms(base.mean)} ms)`)
  }
}
say()

if (reads.length > 0) {
  say('A read by key, ns a read, the median of three runs (results/reads.jsonl)')
  for (const rows of [10_000, 1_000_000]) {
    for (const form of ['obj', 'base', 'best', 'best-slot']) {
      const rs = reads.filter((x) => x.rows === rows && x.form === form)
      if (rs.length === 0) continue
      const m = (k) => median(rs.map((x) => x.nsARead[k]))
      say(`  ${fmt(rows)} rows, ${form}: first ${fmt(m('first'))} (${span(rs.map((x) => x.nsARead.first), 0)}), again ${fmt(m('again'))}${rs[0].nsARead.missing !== undefined ? `, a key not there ${fmt(m('missing'))}` : ''} (${rs.length} runs)`)
    }
  }
  say()
}

if (memory.length > 0) {
  say('Memory at 1,000,000 rows, after setup and 3 s flat out, then full collections (results/memory.jsonl)')
  for (const m of memory) say(`  ${m.form}: heap ${m.afterRun.heapMB} MB, process ${m.afterRun.rssMB} MB, Rust's own count ${(m.rustBytes / 1e6).toFixed(0)} MB, huge pages ${m.afterRun.hugeMB} MB`)
  say()
}

if (!complete) say('note: some readings are incomplete (fewer runs than the reading asks)')
say('(provisional timing, cloud box, V5-41)')
console.log(out.join('\n'))
if (!complete) process.exit(1)
