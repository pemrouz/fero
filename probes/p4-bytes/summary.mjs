// Probe P4-bytes: the tables of the README, printed from the kept runs.
//
//   node summary.mjs [results/timing.jsonl] [results/measures.jsonl]
//
// P4's two lines are read by judge.mjs, not here. This prints the medians and
// ranges of the rest: where the main thread's time goes, the reads by key,
// the copy at two rates, Rust alone, and memory.

import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const read = (f) => readFileSync(f, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((l) => l.probe === 'p4-bytes')
const timing = read(process.argv[2] ?? join(here, 'results', 'timing.jsonl'))
const measures = read(process.argv[3] ?? join(here, 'results', 'measures.jsonl'))
const SIZES = [10_000, 1_000_000]
const fmt = (n) => (n === null || n === undefined ? '-' : typeof n === 'number' ? n.toLocaleString('en-US', { maximumFractionDigits: 3 }) : String(n))
const med = (xs) => {
  const s = [...xs].sort((a, b) => a - b)
  return s[Math.floor((s.length - 1) / 2)]
}
const range = (xs) => `${fmt(Math.min(...xs))} to ${fmt(Math.max(...xs))}`
const out = []
const say = (s = '') => out.push(s)

say('## P4\'s lines, run by run (the reading is judge.mjs)')
for (const rows of SIZES) {
  const rate = timing.filter((l) => l.mode === 'rate' && l.rows === rows)
  const paced = timing.filter((l) => l.mode === 'paced' && l.rows === rows)
  if (rate.length) {
    say(`${fmt(rows)} rows, rate: median ${fmt(med(rate.map((r) => r.recordsPerSecond)))} (${range(rate.map((r) => r.recordsPerSecond))}); gc ms a 10 s run ${range(rate.map((r) => r.gc.totalMs))}, longest ${range(rate.map((r) => r.gc.maxMs))}; apply thread ns a record ${range(rate.map((r) => r.rust.applyNsPerRecord))}; hand-in waits ${rate.map((r) => r.rust.handInWaits).join(', ')}; heap MB ${range(rate.map((r) => r.heapMB))}, rss MB ${range(rate.map((r) => r.rssMB))}`)
  }
  if (paced.length) {
    say(`${fmt(rows)} rows, paced: p50 ${paced.map((r) => r.ms.p50).join(', ')}; p90 ${paced.map((r) => r.ms.p90).join(', ')}; p99 ${paced.map((r) => r.ms.p99).join(', ')}; p99.9 ${paced.map((r) => r.ms.p999).join(', ')}; max ${paced.map((r) => r.ms.max).join(', ')}; mean ${paced.map((r) => r.ms.mean).join(', ')} ms`)
    say(`  pauses inside a batch ${paced.map((r) => r.gc.inside).join(', ')}, between ${paced.map((r) => r.gc.between).join(', ')}, longest between ${paced.map((r) => r.gc.betweenMaxMs).join(', ')} ms; p99 without batches with a pause ${paced.map((r) => r.notInTheReading.p99WithoutGcBatches).join(', ')}; batches at or over 0.3 ms ${paced.map((r) => r.hist.filter(([b]) => b >= 600).reduce((a, [, c]) => a + c, 0) + r.over.length).join(', ')} of ${paced.map((r) => r.batches).join(', ')}; heap MB ${range(paced.map((r) => r.heapMB))}, rss MB ${range(paced.map((r) => r.rssMB))}`)
  }
}

say()
say('## Where the main thread\'s time goes, ns a record (parts; flat out; not the reading)')
for (const l of measures.filter((m) => m.mode === 'parts')) {
  const n = l.nsPerRecord
  say(`${fmt(l.rows)} rows, apply on ${l.apply}, versions in ${l.versions}: writers ${n.writers}, take ${n.take}, tell data ${n.tellData}, versions ${n.versions}, judge ${n.judge}, hand in ${n.handIn}; main total ${n.mainTotal}; encoding alone ${l.encodeOnlyNsPerRecord}; apply thread ${fmt(l.applyThreadNsPerRecord)}; heap MB ${l.heapMB}, rss MB ${l.rssMB}`)
}
for (const l of measures.filter((m) => m.mode === 'paced' && m.form === 'main')) {
  say(`${fmt(l.rows)} rows, P4's batch line with the apply on the main thread (one run): p50 ${l.ms.p50}, p99 ${l.ms.p99}, mean ${l.ms.mean} ms`)
}
for (const l of measures.filter((m) => m.mode === 'paced' && m.partsMsPerBatch)) {
  const p = l.partsMsPerBatch
  say(`${fmt(l.rows)} rows, paced as in the reading, each part timed (ms a batch, the mean): take ${p.take}, tell data ${p.tellData}, versions ${p.versions}, judge ${p.judge}, hand in ${p.handIn}; the batch p50 ${l.ms.p50}, p99 ${l.ms.p99}, mean ${l.ms.mean}`)
}

say()
say('## A read by key, ns a read (median of 3 runs, range)')
for (const rows of SIZES) {
  const rs = measures.filter((m) => m.mode === 'reads' && m.rows === rows)
  if (!rs.length) continue
  const k = Object.keys(rs[0].nsPerRead)
  say(`${fmt(rows)} rows (${fmt(rs[0].reads)} reads a run): ` + k.map((x) => `${x} ${fmt(med(rs.map((r) => r.nsPerRead[x])))} (${range(rs.map((r) => r.nsPerRead[x]))})`).join('; '))
}

say()
say('## Rust alone, flat out')
for (const l of measures.filter((m) => m.mode === 'apply')) say(`${fmt(l.rows)} rows: ns a record ${l.nsPerRecord.join(', ')}`)

say()
say('## A copy applying records (one run of 20 s each)')
for (const l of measures.filter((m) => m.mode === 'copy')) {
  const m = l.main
  say(`${fmt(l.rows)} rows, ${l.kind} at ${fmt(l.target)}: fed ${fmt(l.fed.recordsPerSecond)}/s; rust thread ${l.rustThread.nsPerRecord} ns a record, ${fmt(l.rustThread.busyShare * 100)} % busy, batch p50 ${l.rustThread.msPerBatch.p50} p99 ${l.rustThread.msPerBatch.p99} ms` +
    (m ? `; main ${m.nsPerRecord} ns a record, ${fmt(m.busyShare * 100)} % busy, batch p50 ${m.msPerBatch.p50} p99 ${m.msPerBatch.p99} ms, behind at end ${fmt(m.behindAtEnd)}` : '') +
    `; view ${fmt(l.viewOk)}; built in ${l.buildS} s; gc ${l.gc.totalMs} ms (longest ${l.gc.maxMs}); heap MB ${l.heapMB}, rss MB ${l.rssMB}`)
}

say()
say('## Memory with the rows held (one run each, after full collections)')
for (const l of measures.filter((m) => m.mode === 'memory')) {
  say(`${fmt(l.rows)} rows, ${l.form}: rss ${l.after.rssMB} MB (${l.rssBytesPerRow} B a row), heap ${l.after.heapMB} MB (${l.heapBytesPerRow} B a row), Rust's count ${fmt(l.rustBytesPerRow)} B a row`)
}
console.log(out.join('\n'))
