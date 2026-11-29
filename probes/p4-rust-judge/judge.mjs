// Probe P4-rust-judge: P4's two lines, read the same way, for each form of
// this probe. The reading is P4's, fixed in probes/README.md before P4 ran
// ("P3 and P4: readings fixed before the run"); this script is P4-bytes's
// judge.mjs, which is P4's, with a loop over the forms. It does not change
// P4's own reading or verdict.
//
//   node judge.mjs [results/timing.jsonl]
//
// The reading:
// - Records a second: five runs of 10 s after 2 s of warm-up; the median run.
// - Main-thread time per batch: three runs of 60 s at 50,000 writes a second;
//   the 99th percentile over every batch of the three runs, pauses included.
// - Two sizes, 10,000 and 1,000,000 rows. The 1,000,000-row numbers decide.
// - The lines: at 1,000,000 rows, 500,000 records a second or more, and a
//   99th percentile of 0.3 ms a batch or less.
//
// The runs keep each batch's time in buckets of 0.5 microseconds (exact above
// 10 ms). The 99th percentile is read as the top of its bucket, so it can only
// read high, never low, by at most 0.5 microseconds.

import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const file = process.argv[2] ?? join(here, 'results', 'timing.jsonl')
const lines = readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l))

const LINE_RATE = 500_000
const LINE_P99 = 0.3
const DECIDES = 1_000_000
const SIZES = [10_000, 1_000_000]
const FORMS = [
  ['A', 'A-R: rows as data\'s objects, by id; Rust judges'],
  ['B', 'B-R: rows as bytes in Rust; Rust judges and applies'],
  ['B-mix', 'B-R with 10 % method calls judged in JavaScript'],
]
const fmt = (n) => n.toLocaleString('en-US')

// The value at rank floor(q * (n - 1)) of every batch of the runs, as in p4.mjs.
function p99Of(runs) {
  const counts = new Map()
  const over = []
  let n = 0
  for (const r of runs) {
    for (const [b, c] of r.hist) counts.set(b, (counts.get(b) ?? 0) + c)
    over.push(...r.over)
    n += r.batches
  }
  const rank = Math.floor(0.99 * (n - 1))
  let seen = 0
  for (const b of [...counts.keys()].sort((x, y) => x - y)) {
    seen += counts.get(b)
    if (seen > rank) return { n, ms: (b + 1) / 2000 }
  }
  over.sort((x, y) => x - y)
  return { n, ms: over[rank - seen] }
}

const out = []
const say = (s = '') => out.push(s)
let complete = true
const verdicts = []
for (const [form, name] of FORMS) {
  say(`${form}: ${name}`)
  const result = {}
  for (const rows of SIZES) {
    const rate = lines.filter((l) => l.mode === 'rate' && l.rows === rows && l.form === form)
    const paced = lines.filter((l) => l.mode === 'paced' && l.rows === rows && l.form === form)
    const okRate = rate.length === 5 && rate.every((r) => r.seconds >= 10)
    const okPaced = paced.length === 3 && paced.every((r) => r.seconds === 60 && r.batches >= 11_000)
    if (!okRate || !okPaced) {
      complete = false
      say(`  ${fmt(rows)} rows: INCOMPLETE (${rate.length} of 5 rate runs, ${paced.length} of 3 paced runs)`)
      continue
    }
    const rps = rate.map((r) => r.recordsPerSecond).sort((a, b) => a - b)
    const med = rps[2]
    const p = p99Of(paced)
    result[rows] = { med, p99: p.ms }
    say(`  ${fmt(rows)} rows`)
    say(`    records a second: ${fmt(med)} (median of 5; the runs: ${rps.map(fmt).join(', ')})`)
    say(`    main-thread time per batch, p99: ${p.ms.toFixed(4)} ms over ${fmt(p.n)} batches (the runs alone: ${paced.map((r) => r.ms.p99.toFixed(4)).join(', ')} ms)`)
    say(`    paced at: ${paced.map((r) => fmt(r.writesPerSecond)).join(', ')} writes a second; windows holding two steps: ${paced.map((r) => r.windowsWithMoreThanOneStep).join(', ')}`)
    say(`    pauses inside a batch: ${paced.map((r) => r.gc.inside).join(', ')}; between batches: ${paced.map((r) => r.gc.between).join(', ')}; the longest inside: ${paced.map((r) => r.gc.insideMaxMs).join(', ')} ms`)
    say(`    batches at or over each run's p99 with a pause inside: ${paced.map((r) => `${r.gc.ofThemWithAPause} of ${r.gc.batchesAtOrOverP99}`).join(', ')}`)
  }
  if (result[DECIDES]) {
    const { med, p99 } = result[DECIDES]
    const slow = med < LINE_RATE
    const long = p99 > LINE_P99
    say(`  at ${fmt(DECIDES)} rows: ${fmt(med)} records a second against the line of ${fmt(LINE_RATE)}: ${slow ? 'UNDER the line (fails)' : 'over the line (passes)'}`)
    say(`  at ${fmt(DECIDES)} rows: p99 ${p99.toFixed(4)} ms a batch against the line of ${LINE_P99} ms: ${long ? 'OVER the line (fails)' : 'under the line (passes)'}`)
    verdicts.push(`${form}: ${slow || long ? 'does not pass' : 'passes'} P4's two lines (rate ${slow ? 'fails' : 'passes'}, batch ${long ? 'fails' : 'passes'})`)
  }
  say()
}
if (!complete) {
  say('verdict: none, the runs are incomplete')
  console.log(out.join('\n'))
  process.exit(1)
}
for (const v of verdicts) say(v)
say('(provisional timing, cloud box, V5-41)')
console.log(out.join('\n'))
