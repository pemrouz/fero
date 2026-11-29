// Probe P4-perf, the Rust side: the tables, from the kept runs.
//
//   node summary.mjs [results/timing.jsonl] [results/measures.jsonl] [results/bench.jsonl]
//
// Read as P4 was read: records a second, the median of five 10 s rate runs;
// main-thread time per batch, the 99th percentile over every batch of three
// 60 s paced runs, read from buckets of 0.5 microseconds (top of the bucket,
// so it can read high by at most 0.5 microseconds, never low). Added: the
// same with each window's wake counted, the cores each kind of thread used,
// and how busy the box was while the runs ran.

import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const file = process.argv[2] ?? join(here, 'results', 'timing.jsonl')
const mfile = process.argv[3] ?? join(here, 'results', 'measures.jsonl')
const bfile = process.argv[4] ?? join(here, 'results', 'bench.jsonl')
const read = (f) => (existsSync(f) ? readFileSync(f, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : [])
const lines = read(file).filter((l) => l.mode !== 'load')
const fmt = (n) => Math.round(n).toLocaleString('en-US')
const med = (xs) => {
  const s = [...xs].sort((a, b) => a - b)
  return s.length % 2 ? s[(s.length - 1) >> 1] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2
}
const r1 = (x) => (Math.round(x * 10) / 10).toFixed(1)
const r2 = (x) => x.toFixed(2)
const r3 = (x) => x.toFixed(3)

// The value at rank floor(q * (n - 1)) of every batch of the runs, as p4.mjs.
function pOf(runs, q, hk = 'hist', ok = 'over') {
  const counts = new Map()
  const over = []
  let n = 0
  for (const r of runs) {
    for (const [b, c] of r[hk]) counts.set(b, (counts.get(b) ?? 0) + c)
    if (ok) over.push(...r[ok])
    n += r.batches
  }
  const rank = Math.floor(q * (n - 1))
  let seen = 0
  for (const b of [...counts.keys()].sort((x, y) => x - y)) {
    seen += counts.get(b)
    if (seen > rank) return (b + 1) / 2000
  }
  over.sort((x, y) => x - y)
  return over[rank - seen]
}

const labels = [...new Set(lines.map((l) => l.what))]
const sizes = [1_000_000, 10_000]
const base = {}
const out = []
const say = (s = '') => out.push(s)

for (const rows of sizes) {
  say(`## ${fmt(rows)} rows`)
  say()
  say('| Variant | Records a second (median of 5) | Range | Against the baseline | Main thread busy | Kernel thread busy | Rust ns a record | Cores in all (main, Rust) | Box busy (max) |')
  say('|---|---:|---|---:|---:|---:|---:|---|---:|')
  for (const label of labels) {
    const rate = lines.filter((l) => l.mode === 'rate' && l.rows === rows && l.what === label)
    if (rate.length === 0) continue
    const rps = rate.map((r) => r.recordsPerSecond)
    const m = med(rps)
    if (label === 'base') base[rows] = m
    const cores = (k) => med(rate.map((r) => r.cores?.[k] ?? 0))
    const rust = med(rate.map((r) => Object.entries(r.cores ?? {}).filter(([k]) => k === 'rust' || k.startsWith('fero-')).reduce((a, [, v]) => a + v, 0)))
    const ns = med(rate.map((r) => r.rust.nsPerRecord.busy))
    const kb = med(rate.map((r) => r.rust.busyShare))
    const flag = rate.length !== 5 ? ` (${rate.length} runs)` : ''
    say(`| ${label}${flag} | ${fmt(m)} | ${fmt(Math.min(...rps))} to ${fmt(Math.max(...rps))} | ${base[rows] ? r2(m / base[rows]) + 'x' : ''} | ${r3(med(rate.map((r) => r.main.busyShare)))} | ${r3(kb)} | ${r1(ns)} | ${r2(cores('process'))} (${r2(cores('main'))}, ${r2(rust)}) | ${r2(Math.max(...rate.map((r) => r.boxCores ?? 0)))} |`)
  }
  say()
  say('Rust ns a record by part, flat out (median of the rate runs; a group\'s own thread):')
  say()
  say('| Variant | Make (network) | Link wait | Parse | Lookup | Test and record | Commit | Apply | Answer | Kernel thread in all | Second thread | Link thread |')
  say('|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|')
  for (const label of labels) {
    const rate = lines.filter((l) => l.mode === 'rate' && l.rows === rows && l.what === label)
    if (rate.length === 0) continue
    const p = (k) => med(rate.map((r) => r.rust.nsPerRecord[k] ?? 0))
    const judge = p('judge')
    const parse = p('parse')
    const lookup = p('lookup')
    const two = med(rate.map((r) => r.rust.secondThread?.applyNsPerRecord ?? 0))
    const testRec = parse || lookup ? r1(judge - parse - lookup) : ''
    say(`| ${label} | ${r1(p('make') - p('linkWait'))} | ${r1(p('linkWait'))} | ${parse ? r1(parse) : ''} | ${lookup ? r1(lookup) : ''} | ${testRec || r1(judge) + ' (all judging)'} | ${r1(p('commit'))} | ${r1(p('out'))} | ${r1(p('answer'))} | ${r1(p('busy'))} | ${two ? r1(two) : ''} | ${p('linkMake') ? r1(p('linkMake')) : ''} |`)
  }
  say()
  say('| Variant | p99 a batch, the window (P4\'s reading) | The runs alone | p99 with the wake counted | Wake p50 / p99 | Median a batch | Over 0.3 ms (a run) | Pauses inside | Cores, paced | Heap, process | Box busy (max) |')
  say('|---|---:|---|---:|---|---:|---|---|---:|---|---:|')
  for (const label of labels) {
    const paced = lines.filter((l) => l.mode === 'paced' && l.rows === rows && l.what === label)
    if (paced.length === 0) continue
    const p99 = pOf(paced, 0.99)
    const p99w = pOf(paced, 0.99, 'bhist', null)
    const over = paced.map((r) => r.hist.filter(([b]) => b >= 600).reduce((a, [, c]) => a + c, 0) + r.over.length)
    const flag = paced.length !== 3 ? ` (${paced.length} runs)` : ''
    say(`| ${label}${flag} | ${r3(p99)} ms | ${paced.map((r) => r3(r.ms.p99)).join(', ')} | ${r3(p99w)} ms | ${r3(med(paced.map((r) => r.wake.p50)))} / ${r3(med(paced.map((r) => r.wake.p99)))} ms | ${r3(med(paced.map((r) => r.ms.p50)))} ms | ${over.join(', ')} | ${paced.map((r) => r.gc.inside).join(', ')} | ${r3(med(paced.map((r) => r.cores.process)))} | ${fmt(med(paced.map((r) => r.heapMB)))} MB, ${fmt(med(paced.map((r) => r.rssMB)))} MB | ${r2(Math.max(...paced.map((r) => r.boxCores ?? 0)))} |`)
  }
  say()
}

// Where the main thread's time goes, and memory (not the readings).
const ms = read(mfile)
if (ms.length > 0) {
  say('## Measures')
  say()
  for (const m of ms) {
    if (m.mode === 'parts') say(`- parts, ${m.what}, ${fmt(m.rows)} rows: ms a batch ${JSON.stringify(m.parts.msPerBatch)}; window p50 ${r3(m.ms.p50)}, p99 ${r3(m.ms.p99)}; wake p50 ${r3(m.wake.p50)}`)
    if (m.mode === 'flat') say(`- flat, ${m.what}, ${fmt(m.rows)} rows: ${fmt(m.recordsPerSecond)} a second; main ns a record ${JSON.stringify(m.mainNsPerRecord)}; GC ${m.gcNsPerRecord} ns a record`)
    if (m.mode === 'memory') say(`- memory, ${m.what}, ${fmt(m.rows)} rows: before ${JSON.stringify(m.beforeRun)}; after ${JSON.stringify(m.afterRun)}; Rust holds ${fmt(m.rustBytes / 1e6)} MB`)
  }
  say()
}

// The native bench (not the readings).
const bs = read(bfile)
if (bs.length > 0) {
  say('## The native bench (no Node; median of the runs)')
  say()
  say('| Rows | Options | Records a second | Kernel ns a record | Make | Parse | Lookup | Judge in all | Apply | Second thread | Link thread | Huge MB |')
  say('|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|')
  const keys = [...new Set(bs.map((b) => `${b.rows} ${b.opts}`))]
  for (const k of keys) {
    const g = bs.filter((b) => `${b.rows} ${b.opts}` === k)
    const p = (f) => med(g.map((b) => b.nsPerRecord[f]))
    say(`| ${fmt(g[0].rows)} | ${g[0].opts} | ${fmt(med(g.map((b) => b.recordsPerSecond)))} | ${r1(p('busy'))} | ${r1(p('make') - p('linkWait'))} | ${r1(p('parse'))} | ${r1(p('lookup'))} | ${r1(p('judge'))} | ${r1(p('out'))} | ${r1(p('apply2'))} | ${r1(p('linkMake'))} | ${med(g.map((b) => b.hugeMB))} |`)
  }
  say()
}
// P4's two lines, at a million rows, for each variant with both readings.
say('## Against P4\'s two lines, at a million rows (500,000 records a second; 0.3 ms a batch at the 99th percentile)')
say()
for (const label of labels) {
  const rate = lines.filter((l) => l.mode === 'rate' && l.rows === 1_000_000 && l.what === label)
  const paced = lines.filter((l) => l.mode === 'paced' && l.rows === 1_000_000 && l.what === label)
  if (rate.length !== 5 || paced.length !== 3) continue
  const m = med(rate.map((r) => r.recordsPerSecond))
  const p = pOf(paced, 0.99)
  const pw = pOf(paced, 0.99, 'bhist', null)
  say(`- ${label}: ${fmt(m)} records a second (${m >= 500_000 ? 'passes' : 'fails'}); p99 ${r3(p)} ms (${p <= 0.3 ? 'passes' : 'fails'}); with the wake ${r3(pw)} ms (${pw <= 0.3 ? 'under' : 'over'} 0.3)`)
}
say()
say('(provisional timing, cloud box, V5-41)')
console.log(out.join('\n'))
