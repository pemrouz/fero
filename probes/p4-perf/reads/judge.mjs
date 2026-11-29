// Probe P4-perf, reads and served views: the readings, P4's way, for the
// baseline and each form, and the tables of reads and of making rows.
//
//   node judge.mjs [results dir]
//
// The reading (as P4's, fixed in probes/README.md; as P4-rust-judge's and
// probes/p4-perf/main's judge.mjs):
// - Records a second: five runs of 10 s after 2 s of warm-up; the median run.
// - Main-thread time per batch: three runs of 60 s at 50,000 writes a second;
//   the 99th percentile over every batch of the three runs, pauses included.
//   Read two ways: the window (the wake left out) and with the wake counted
//   (the main thread's busy time from the end of one window to the end of the
//   next, the pauses between windows left out).
// - Two sizes, 10,000 and 1,000,000 rows. The lines, at 1,000,000 rows:
//   500,000 records a second or more, and 0.3 ms a batch or less.
// Each batch's time is kept in buckets of 0.5 microseconds (exact above 10
// ms); the 99th percentile is read as the top of its bucket, so it can read
// high by at most 0.5 microseconds, never low.
//
// The reads (results/reads.jsonl): the median of three runs of each
// measure, and its range.

import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const dir = process.argv[2] ?? join(here, 'results')
const read = (f) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), 'utf8').split('\n').filter((l) => l.startsWith('{')).map((l) => JSON.parse(l)) : [])
const timing = read('timing.jsonl').filter((l) => l.probe === 'p4-perf-reads')
const reads = read('reads.jsonl')

const LINE_RATE = 500_000
const LINE_P99 = 0.3
const fmt = (n) => (n === undefined || n === null ? '-' : n.toLocaleString('en-US'))
const ms = (x) => (x === null || x === undefined ? '-' : x >= 10 ? x.toFixed(1) : x.toFixed(3))
const med = (xs) => {
  const s = [...xs].sort((a, b) => a - b)
  return s[Math.floor(s.length / 2)]
}

// The value at rank floor(q * (n - 1)) of every batch of the runs.
function pOf(runs, hk, ok, q = 0.99) {
  const counts = new Map()
  const over = []
  let n = 0
  for (const r of runs) {
    if (!r[hk]) return null
    let m = 0
    for (const [b, c] of r[hk]) {
      counts.set(b, (counts.get(b) ?? 0) + c)
      m += c
    }
    over.push(...r[ok])
    n += m + r[ok].length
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

export function reading(lines, form, rows) {
  const rate = lines.filter((l) => l.mode === 'rate' && l.rows === rows && l.form === form)
  const paced = lines.filter((l) => l.mode === 'paced' && l.rows === rows && l.form === form)
  const r = { form, rows }
  if (rate.length > 0) {
    const rps = rate.map((x) => x.recordsPerSecond).sort((a, b) => a - b)
    r.rateRuns = rate.length
    r.rate = med(rps)
    r.rateRange = [rps[0], rps[rps.length - 1]]
    r.rateComplete = rate.length === 5 && rate.every((x) => x.seconds >= 9.99)
    r.mainNs = med(rate.map((x) => x.main.nsPerRecord))
    r.mainBusy = med(rate.map((x) => x.main.busyShare))
    r.gcRate = med(rate.map((x) => x.gc.totalMs))
    const c = rate.map((x) => x.cores).filter(Boolean)
    if (c.length > 0) r.cores = [Math.min(...c.map((x) => x.process)), Math.max(...c.map((x) => x.process))]
  }
  if (paced.length > 0) {
    r.pacedRuns = paced.length
    r.pacedComplete = paced.length === 3 && paced.every((x) => x.seconds === 60 && x.batches >= 2_900)
    r.p99 = pOf(paced, 'hist', 'over')
    r.p99Wake = pOf(paced, 'histWake', 'overWake')
    r.p50 = pOf(paced, 'hist', 'over', 0.5)
    r.p50Wake = pOf(paced, 'histWake', 'overWake', 0.5)
    r.mean = med(paced.map((x) => x.ms.mean))
    r.p99Runs = paced.map((x) => x.ms.p99)
    r.batches = paced.reduce((a, x) => a + x.batches, 0)
    r.gcInside = paced.map((x) => x.gc.inside)
    r.gcMs = med(paced.map((x) => x.gc.totalMs))
    r.multi = paced.map((x) => x.windowsWithMoreThanOneStep)
    r.heapMB = med(paced.map((x) => x.heapMB))
    r.rssMB = med(paced.map((x) => x.rssMB))
    r.recordsPerBatch = med(paced.map((x) => x.records / Math.max(1, x.batches)))
    r.setupS = med(paced.map((x) => x.viewSetupS))
  }
  return r
}

function main() {
  const out = []
  const say = (s = '') => out.push(s)
  let complete = true

  if (timing.length > 0) {
    say("P4's two lines, each form and the baseline in turn (results/timing.jsonl)")
    const forms = [...new Set(timing.filter((l) => l.mode === 'rate' || l.mode === 'paced').map((l) => l.form))]
    for (const form of forms) {
      say(`  ${form}`)
      for (const rows of [10_000, 1_000_000]) {
        const r = reading(timing, form, rows)
        if (r.rateRuns === undefined && r.pacedRuns === undefined) continue
        const parts = [`    ${fmt(rows)} rows:`]
        if (r.rateRuns !== undefined) {
          if (!r.rateComplete) complete = false
          parts.push(`${fmt(r.rate)} records a second (median of ${r.rateRuns}; ${fmt(r.rateRange[0])} to ${fmt(r.rateRange[1])}); main ${fmt(r.mainNs)} ns a record, ${r.mainBusy} busy; collecting ${fmt(r.gcRate)} ms in 10 s${r.cores ? `; cores ${r.cores[0]} to ${r.cores[1]}` : ''}`)
        }
        say(parts.join(' '))
        if (r.pacedRuns !== undefined) {
          if (!r.pacedComplete) complete = false
          say(`      p99 a batch over ${fmt(r.batches)} windows: window ${ms(r.p99)} ms (runs ${r.p99Runs.map(ms).join(', ')}); with the wake ${ms(r.p99Wake)} ms`)
          say(`      p50: window ${ms(r.p50)}, with the wake ${ms(r.p50Wake)}; mean window ${ms(r.mean)} ms; ${ms(r.recordsPerBatch)} records a batch; pauses inside a window ${r.gcInside.join(', ')}; collecting ${fmt(r.gcMs)} ms a run; windows holding more than one step ${r.multi.join(', ')}; heap ${r.heapMB} MB, process ${r.rssMB} MB; the view built in ${r.setupS} s`)
        }
        if (rows === 1_000_000 && r.rateRuns !== undefined && r.pacedRuns !== undefined) {
          say(`      at 1,000,000 rows against P4's lines: rate ${r.rate >= LINE_RATE ? 'passes' : 'FAILS'}; batch ${r.p99 <= LINE_P99 ? 'passes' : 'FAILS'} as the window, ${r.p99Wake <= LINE_P99 ? 'passes' : 'FAILS'} with the wake counted`)
        }
      }
    }
    say()
  }

  if (reads.length > 0) {
    const group = (keyOf) => {
      const m = new Map()
      for (const l of reads) {
        const k = keyOf(l)
        if (k === null) continue
        if (!m.has(k)) m.set(k, [])
        m.get(k).push(l)
      }
      return m
    }
    const span = (xs) => {
      const s = [...xs].sort((a, b) => a - b)
      return `${fmt(med(s))} (${fmt(s[0])} to ${fmt(s[s.length - 1])})`
    }
    say('Reads by key through data, ns a read (results/reads.jsonl): first, again, a key not there, by slot when kept')
    for (const [k, ls] of group((l) => (l.mode === 'read' ? `${l.rows} ${l.form}` : null))) {
      const f = (x) => span(ls.map((l) => l.nsARead[x]).filter((v) => v !== undefined))
      say(`  ${k}: first ${f('first')}; again ${f('again')}${ls[0].nsARead.missing !== undefined ? `; missing ${f('missing')}` : ''}${ls[0].nsARead.bySlotKept !== undefined ? `; by slot ${f('bySlotKept')}` : ''}`)
    }
    say()
    say('Making a row from bytes in JavaScript, ns a row (results/reads.jsonl): kept, dropped, dropped after one field, after every field')
    for (const [k, ls] of group((l) => (l.mode === 'make' ? `${l.shape} ${l.rows} ${l.maker}` : null))) {
      const f = (x) => span(ls.map((l) => l.nsARow[x]))
      say(`  ${k} (${ls[0].bytesARow.tagged} B tagged, ${ls[0].bytesARow.json} B JSON): kept ${f('kept')}; dropped ${f('dropped')}; one ${f('one')}; all ${f('all')}`)
    }
    say()
    const mem = reads.filter((l) => l.mode === 'mem')
    if (mem.length > 0) {
      say('Heap a read row keeps (results/reads.jsonl), bytes, one run each')
      for (const l of mem) say(`  ${l.rows} ${l.form}: ${l.heapPerReadRow} B a row read (${l.read} read); the setup ${l.heapSetupMB} MB; columns ${l.columnsMB} MB`)
      say()
    }
    const rust = reads.filter((l) => l.mode === 'rust-encodings')
    if (rust.length > 0) {
      say('Rust: finding and setting one field, ns (results/reads.jsonl)')
      for (const [k, ls] of group((l) => (l.mode === 'rust-encodings' ? l.row : null))) {
        say(`  ${k} (${ls[0].bytes.tagged} B tagged, ${ls[0].bytes.json} B JSON): tagged ${span(ls.map((l) => l.nsAFieldSet.tagged))}; JSON ${span(ls.map((l) => l.nsAFieldSet.json))}`)
      }
      say()
    }
  }

  if (!complete) say('note: some readings are incomplete (fewer runs than the reading asks)')
  say('(provisional timing, cloud box, V5-41)')
  console.log(out.join('\n'))
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main()
