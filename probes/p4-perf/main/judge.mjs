// Probe P4-perf, the main thread: the readings, P4's way, for the baseline
// and each switch. P4's reading is fixed in probes/README.md ("P3 and P4:
// readings fixed before the run"); this is P4-rust-judge's judge.mjs with
// more forms and two more readings of each batch.
//
//   node judge.mjs [results dir]
//
// The reading:
// - Records a second: five runs of 10 s after 2 s of warm-up; the median run.
// - Main-thread time per batch: three runs of 60 s at 50,000 writes a second;
//   the 99th percentile over every batch of the three runs, pauses included.
//   Read three ways: the window (as P4-rust-judge read it, the wake left
//   out); with the wake counted (the main thread's busy time from the end of
//   one window to the end of the next, the pauses between windows left out);
//   and, for the forms that wake once per several steps, that time divided
//   by the steps the window held.
// - Two sizes, 10,000 and 1,000,000 rows. The lines: at 1,000,000 rows,
//   500,000 records a second or more, and 0.3 ms a batch or less.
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
const timing = read('timing.jsonl')
const side = read('side.jsonl')

const LINE_RATE = 500_000
const LINE_P99 = 0.3
const fmt = (n) => n.toLocaleString('en-US')
const ms = (x) => (x === null ? '-' : x.toFixed(3))

const formOf = (l) => (l.probe === 'p4-rust-judge' ? `orig:${l.form}` : l.form)

// The value at rank floor(q * (n - 1)) of every batch of the runs.
function p99Of(runs, hk, ok) {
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
  const rank = Math.floor(0.99 * (n - 1))
  let seen = 0
  for (const b of [...counts.keys()].sort((x, y) => x - y)) {
    seen += counts.get(b)
    if (seen > rank) return (b + 1) / 2000
  }
  over.sort((x, y) => x - y)
  return over[rank - seen]
}

function reading(lines, form, rows) {
  const rate = lines.filter((l) => l.mode === 'rate' && l.rows === rows && formOf(l) === form)
  const paced = lines.filter((l) => l.mode === 'paced' && l.rows === rows && formOf(l) === form)
  const r = { form, rows }
  if (rate.length > 0) {
    const rps = rate.map((x) => x.recordsPerSecond).sort((a, b) => a - b)
    r.rateRuns = rate.length
    r.rate = rps[Math.floor(rps.length / 2)]
    r.rateRange = [rps[0], rps[rps.length - 1]]
    // A run that waits for its wake counts 10 s by a timer, which may end a
    // hair early (9.999 s); its rate is over the time it measured.
    r.rateComplete = rate.length === 5 && rate.every((x) => x.seconds >= 9.99)
    const c = rate.map((x) => x.cores).filter(Boolean)
    if (c.length > 0) r.cores = { main: Math.min(...c.map((x) => x.main)) + ' to ' + Math.max(...c.map((x) => x.main)), process: Math.min(...c.map((x) => x.process)) + ' to ' + Math.max(...c.map((x) => x.process)) }
  }
  if (paced.length > 0) {
    r.pacedRuns = paced.length
    r.pacedComplete = paced.length === 3 && paced.every((x) => x.seconds === 60 && x.batches >= 2_900)
    r.p99 = p99Of(paced, 'hist', 'over')
    r.p99Wake = p99Of(paced, 'histWake', 'overWake')
    r.p99WakePerBatch = p99Of(paced, 'histWakePerBatch', 'overWakePerBatch')
    r.p99Runs = paced.map((x) => x.ms.p99)
    r.p50Runs = paced.map((x) => x.ms.p50)
    r.p50WakeRuns = paced.map((x) => (x.msWithWake ? x.msWithWake.p50 : null))
    r.batches = paced.reduce((a, x) => a + x.batches, 0)
    r.gcInside = paced.map((x) => x.gc.inside)
    r.multi = paced.map((x) => x.windowsWithMoreThanOneStep)
  }
  return r
}

const out = []
const say = (s = '') => out.push(s)
let complete = true

function block(title, lines, sizes) {
  say(title)
  const forms = [...new Set(lines.filter((l) => l.mode === 'rate' || l.mode === 'paced').map(formOf))]
  for (const form of forms) {
    say(`  ${form}`)
    for (const rows of sizes) {
      const r = reading(lines, form, rows)
      if (r.rateRuns === undefined && r.pacedRuns === undefined) continue
      const parts = [`    ${fmt(rows)} rows:`]
      if (r.rateRuns !== undefined) {
        if (!r.rateComplete) complete = false
        parts.push(`${fmt(r.rate)} records a second (median of ${r.rateRuns}; ${fmt(r.rateRange[0])} to ${fmt(r.rateRange[1])})${r.cores ? `, cores: main ${r.cores.main}, process ${r.cores.process}` : ''}`)
      }
      say(parts.join(' '))
      if (r.pacedRuns !== undefined) {
        if (!r.pacedComplete) complete = false
        say(`      p99 a batch over ${fmt(r.batches)} windows: window ${ms(r.p99)} ms (runs ${r.p99Runs.map(ms).join(', ')}); with the wake ${ms(r.p99Wake)} ms; with the wake, per batch ${ms(r.p99WakePerBatch)} ms`)
        say(`      p50 by run: window ${r.p50Runs.map(ms).join(', ')}; with the wake ${r.p50WakeRuns.map(ms).join(', ')}; pauses inside a window ${r.gcInside.join(', ')}; windows holding more than one step ${r.multi.join(', ')}`)
      }
      if (rows === 1_000_000 && r.rateRuns !== undefined && r.pacedRuns !== undefined) {
        const worst = Math.max(r.p99, r.p99Wake ?? 0)
        say(`      at 1,000,000 rows against P4's lines: rate ${r.rate >= LINE_RATE ? 'passes' : 'FAILS'}; batch ${r.p99 <= LINE_P99 ? 'passes' : 'FAILS'} as the window${r.p99Wake !== null ? `, ${r.p99Wake <= LINE_P99 ? 'passes' : 'FAILS'} with the wake counted` : ''}`)
        void worst
      }
    }
  }
  say()
}

block('P4\'s two lines, each switch and the baseline in turn (results/timing.jsonl)', timing, [10_000, 1_000_000])
if (side.length > 0) block('The side ways, at a million rows (results/side.jsonl)', side, [1_000_000])
if (!complete) say('note: some readings are incomplete (fewer runs than the reading asks)')
say('(provisional timing, cloud box, V5-41)')
console.log(out.join('\n'))
if (!complete) process.exit(1)
