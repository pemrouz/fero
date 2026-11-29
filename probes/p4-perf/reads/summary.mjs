// Probe P4-perf, reads and served views: the README's tables, from the kept
// runs (results/timing.jsonl, results/reads.jsonl, results/memory.jsonl).
//
//   node summary.mjs [results dir]
//
// For each form: records a second (the median of five), the 99th percentile
// a batch as the window and with the wake counted, the mean window, and what
// the view adds to the mean window of its base (A or B with no view), per
// batch and per record told.

import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { reading } from './judge.mjs'

const here = dirname(fileURLToPath(import.meta.url))
const dir = process.argv[2] ?? join(here, 'results')
const read = (f) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), 'utf8').split('\n').filter((l) => l.startsWith('{')).map((l) => JSON.parse(l)) : [])
const timing = read('timing.jsonl').filter((l) => l.probe === 'p4-perf-reads')
const memory = read('memory.jsonl').filter((l) => l.probe === 'p4-perf-reads')
const side = read('side.jsonl').filter((l) => l.probe === 'p4-perf-reads')

const fmt = (n) => (n === undefined || n === null ? '-' : Math.round(n).toLocaleString('en-US'))
const ms = (x) => (x === null || x === undefined ? '-' : x >= 10 ? x.toFixed(1) : x.toFixed(3))
const VIEWS = ['sum', 'sumd', 'top', 'topi', 'filter', 'filterk']
const viewOf = (f) => f.split('+').find((t) => VIEWS.includes(t)) ?? null
const baseOf = (f) => f.split('+')[0]

const forms = [...new Set(timing.map((l) => l.form))]
for (const rows of [10_000, 1_000_000]) {
  console.log(`\n### ${fmt(rows)} rows\n`)
  console.log('| Form | Records a second | p99 window | p99 with the wake | Mean window | The view adds, a batch | ns a changed row | Collecting a 60 s run | Heap, process |')
  console.log('|---|---:|---:|---:|---:|---:|---:|---:|---:|')
  for (const form of forms) {
    const r = reading(timing, form, rows)
    if (r.rateRuns === undefined && r.pacedRuns === undefined) continue
    const base = reading(timing, baseOf(form), rows)
    const add = viewOf(form) !== null && r.mean !== undefined && base.mean !== undefined ? r.mean - base.mean : null
    const per = add !== null ? (add * 1e6) / r.recordsPerBatch : null
    console.log(`| \`${form}\` | ${fmt(r.rate)} | ${ms(r.p99)} | ${ms(r.p99Wake)} | ${ms(r.mean)} | ${add === null ? '' : ms(add)} | ${per === null ? '' : fmt(per)} | ${fmt(r.gcMs)} ms | ${r.heapMB} MB, ${r.rssMB} MB |`)
  }
}

if (memory.length > 0) {
  console.log('\n### Memory after 3 s flat out, full collections\n')
  console.log('| Form | Rows | Heap before, after | Process before, after | Rust holds | Columns |')
  console.log('|---|---:|---:|---:|---:|---:|')
  for (const m of memory) {
    console.log(`| \`${m.form}\` | ${fmt(m.rows)} | ${m.before.heapMB}, ${m.after.heapMB} MB | ${m.before.rssMB}, ${m.after.rssMB} MB | ${m.rustMB} MB | ${m.columnsMB} MB |`)
  }
}

if (side.length > 0) {
  console.log('\n### data 4\'s ordered view at a million rows, one short run each\n')
  for (const s of side) {
    if (s.timedOut) console.log(`- \`${s.form}\`: did not finish in 15 minutes`)
    else console.log(`- \`${s.form}\`: ${s.batches} windows for ${s.steps} steps; window p50 ${ms(s.ms.p50)} ms, max ${ms(s.ms.max)} ms; collecting ${fmt(s.gc.totalMs)} ms; the view built in ${s.viewSetupS} s`)
  }
}
