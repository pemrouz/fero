// The readings of P4's whole path with rows named by id, each form against
// P4's same two lines.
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
const DECIDES = 1_000_000
const FORMS = ['p4', 'a', 'b', 'b-map']
const NAME = { p4: "P4's path, unchanged", a: 'a, the same key strings', b: 'b, number keys by index', 'b-map': "b-map, number keys in data 4's Map" }
const fmt = (n) => Math.round(n).toLocaleString('en-US')
const ms = (x) => x.toFixed(3)

// The value at rank floor(q * (n - 1)) of every batch of the runs.
function q(runs, qq = 0.99) {
  const counts = new Map()
  const over = []
  let n = 0
  for (const r of runs) {
    for (const [b, c] of r.hist) {
      counts.set(b, (counts.get(b) ?? 0) + c)
      n += c
    }
    over.push(...r.over)
    n += r.over.length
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
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)]
const lo = (xs) => Math.min(...xs)
const hi = (xs) => Math.max(...xs)

const out = []
const say = (s = '') => out.push(s)
let incomplete = 0
const timing = load('timing.jsonl')
const result = {}

say('P4\'S WHOLE PATH, EACH ROW NAMED BY A NUMBER ID ON THE FOLD PATH')
say('rows       form    records a second (median of 5; range)   p99 a batch   median a batch   p99, the runs alone        pauses inside   writes a second')
for (const rows of [DECIDES, 10_000]) {
  for (const form of FORMS) {
    const rate = timing.filter((l) => l.mode === 'rate' && l.rows === rows && l.form === form)
    const paced = timing.filter((l) => l.mode === 'paced' && l.rows === rows && l.form === form)
    const ok = rate.length === 5 && rate.every((r) => r.seconds >= 10) && paced.length === 3 && paced.every((r) => r.seconds === 60 && r.batches >= 11_000)
    if (!ok) {
      incomplete++
      say(`${fmt(rows).padEnd(10)} ${form.padEnd(6)}  INCOMPLETE (${rate.length} of 5 rate runs, ${paced.length} of 3 paced runs)`)
      continue
    }
    const rps = rate.map((r) => r.recordsPerSecond)
    const p = q(paced)
    const p50 = q(paced, 0.5)
    const med = median(rps)
    result[`${rows} ${form}`] = { med, p99: p.ms, p50: p50.ms, rate, paced }
    say(
      `${fmt(rows).padEnd(10)} ${form.padEnd(6)} ${fmt(med).padStart(9)} (${fmt(lo(rps))} to ${fmt(hi(rps))})`.padEnd(60) +
        `${ms(p.ms)} ms`.padStart(12) +
        `${ms(p50.ms)} ms`.padStart(16) +
        `   ${paced.map((r) => ms(r.ms.p99)).join(', ')}`.padEnd(27) +
        `${paced.map((r) => r.gc.inside).join(', ')}`.padStart(13) +
        `   ${paced.map((r) => fmt(r.writesPerSecond)).join(', ')}`,
    )
  }
}
say('The lines, at 1,000,000 rows: 500,000 records a second; 0.3 ms a batch at the 99th percentile.')
say()

say('GARBAGE COLLECTION AND MEMORY')
say('rows       form    flat out: collecting in 10 s (range)   longest pause   paced: pauses a run   longest   heap (MB)       rss (MB)')
for (const rows of [DECIDES, 10_000]) {
  for (const form of FORMS) {
    const r = result[`${rows} ${form}`]
    if (!r) continue
    const gcMs = r.rate.map((x) => x.gc.totalMs)
    const gcMax = r.rate.map((x) => x.gc.maxMs)
    const heap = [...r.rate, ...r.paced].map((x) => x.heapMB)
    const rss = [...r.rate, ...r.paced].map((x) => x.rssMB)
    say(
      `${fmt(rows).padEnd(10)} ${form.padEnd(6)} ${(median(gcMs) / 1000).toFixed(2)} s (${(lo(gcMs) / 1000).toFixed(2)} to ${(hi(gcMs) / 1000).toFixed(2)})`.padEnd(56) +
        `${lo(gcMax).toFixed(1)} to ${hi(gcMax).toFixed(1)} ms`.padEnd(16) +
        `${r.paced.map((x) => x.gc.pauses).join(', ')}`.padEnd(22) +
        `${hi(r.paced.map((x) => Math.max(x.gc.insideMaxMs, x.gc.betweenMaxMs))).toFixed(1)} ms`.padEnd(10) +
        `${fmt(lo(heap))} to ${fmt(hi(heap))}`.padEnd(16) +
        `${fmt(lo(rss))} to ${fmt(hi(rss))}`,
    )
  }
}
say()

const parts = load('parts.jsonl')
if (parts.length) {
  const KEYS = ['writers', 'names', 'judge', 'handIn', 'take', 'decode', 'lane', 'total']
  const table = (title, pick, extra) => {
    say(title)
    say('rows       form    ' + KEYS.map((k) => k.padStart(8)).join('') + (extra ? '  between' : ''))
    for (const rows of [DECIDES, 10_000]) {
      for (const form of FORMS) {
        const ps = parts.filter((l) => l.rows === rows && l.form === form)
        if (!ps.length) continue
        say(`${fmt(rows).padEnd(10)} ${form.padEnd(6)}  ` + KEYS.map((k) => median(ps.map((p) => pick(p)[k])).toFixed(0).padStart(8)).join('') + (extra ? median(ps.map((p) => pick(p).between)).toFixed(0).padStart(9) : '') + `   (${ps.length} runs)`)
      }
    }
  }
  table('WHERE THE TIME GOES: nanoseconds a record, each part the median of three runs (not part of the reading)', (p) => p.nsPerRecord)
  say("names: each write's key to its id (forms a, b, b-map); judge: the rest of the judge and the encoder; handIn and take: the two crossings with the addon's work; decode: the fold less the lane.")
  say()
  if (parts.every((p) => p.gcNsPerRecord)) {
    table('THE SAME, WITHOUT THE GARBAGE COLLECTION PAUSES THAT FELL IN EACH PART', (p) => p.nsPerRecordWithoutPauses)
    say()
    table('THE PAUSES, FILED UNDER THE PART THEY FELL IN (between: pauses that began outside every counted batch)', (p) => p.gcNsPerRecord, true)
    say()
  }
}

const liveRuns = load('live.jsonl')
if (liveRuns.length) {
  say('THE HEAP EACH FORM KEEPS: after 3 s flat out and two full collections (not part of the reading)')
  say('rows       form    live heap    rss')
  for (const rows of [DECIDES, 10_000]) {
    for (const form of FORMS) {
      const l = liveRuns.find((x) => x.rows === rows && x.form === form)
      if (l) say(`${fmt(rows).padEnd(10)} ${form.padEnd(6)} ${`${l.liveHeapMB} MB`.padStart(10)} ${`${l.rssMB} MB`.padStart(10)}`)
    }
  }
  say()
}

const reads = load('reads.jsonl')
if (reads.length) {
  say('A READ BY KEY: data\'s own read of a random row, nanoseconds a read, the median of three runs (not part of the reading)')
  const WAYS = [
    ['key', 'store a, the key held'],
    ['key-new', 'store a, the key a new string'],
    ['id-key', 'store b, the key held, then the id table'],
    ['id-new', 'store b, the key a new string, then the id table'],
    ['id', 'store b, the id held'],
  ]
  say('way                                                  10,000 rows   1,000,000 rows')
  for (const [w, label] of WAYS) {
    const at = (rows) => {
      const rs = reads.filter((l) => l.way === w && l.rows === rows).map((l) => l.nsPerRead)
      return rs.length ? `${median(rs).toFixed(1)} ns (${rs.length})` : 'none'
    }
    say(`${label.padEnd(52)} ${at(10_000).padStart(12)} ${at(DECIDES).padStart(16)}`)
  }
  say()
}

say('AGAINST P4\'S TWO LINES, AT 1,000,000 ROWS')
for (const form of FORMS) {
  const r = result[`${DECIDES} ${form}`]
  if (!r) {
    say(`${NAME[form]}: no reading, the runs are incomplete`)
    continue
  }
  const slow = r.med < LINE_RATE
  const long = r.p99 > LINE_P99
  say(`${NAME[form]}: ${fmt(r.med)} records a second, ${slow ? 'UNDER 500,000: fails' : 'over 500,000: passes'}; p99 ${ms(r.p99)} ms a batch, ${long ? 'OVER 0.3 ms: fails' : 'under 0.3 ms: passes'}; ${slow || long ? 'does not pass both lines' : 'PASSES both lines'}`)
}
say('All times provisional (cloud box, V5-41). P4 stays killed: these readings inform the owner.')
console.log(out.join('\n'))
if (incomplete) process.exit(1)
