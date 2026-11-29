// Probe P4-perf, the main thread: the tables of the README, from the kept
// runs (results/timing.jsonl, side.jsonl, measures.jsonl, stress.jsonl).
//
//   node summary.mjs [results dir]

import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const dir = process.argv[2] ?? join(here, 'results')
const read = (f) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : [])
const runs = [...read('timing.jsonl'), ...read('side.jsonl')]
const measures = read('measures.jsonl')
const stress = read('stress.jsonl')
const formOf = (l) => (l.probe === 'p4-rust-judge' ? `orig:${l.form}` : l.form)
const fmt = (n) => Math.round(n).toLocaleString('en-US')
const f3 = (x) => (x === undefined || x === null ? '' : x.toFixed(3))
const range = (xs, f = (x) => x) => (xs.length === 0 ? '' : `${f(Math.min(...xs))} to ${f(Math.max(...xs))}`)
const med = (xs) => {
  const s = [...xs].sort((a, b) => a - b)
  return s[Math.floor(s.length / 2)]
}

function p99Of(rs, hk, ok) {
  const counts = new Map()
  const over = []
  let n = 0
  for (const r of rs) {
    if (!r[hk]) return null
    for (const [b, c] of r[hk]) {
      counts.set(b, (counts.get(b) ?? 0) + c)
      n += c
    }
    over.push(...r[ok])
    n += r[ok].length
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

const forms = [...new Set(runs.filter((l) => l.mode === 'rate' || l.mode === 'paced').map(formOf))]
const out = []
const say = (s = '') => out.push(s)

for (const rows of [1_000_000, 10_000]) {
  say(`### ${fmt(rows)} rows`)
  say()
  say('| Form | Records a second (median, range) | Cores: main, process | p99 window | p99 with the wake | per batch | p50 window | p50 with the wake | GC flat out (ms in 10 s) |')
  say('|---|---:|---|---:|---:|---:|---:|---:|---:|')
  for (const form of forms) {
    const rate = runs.filter((l) => l.mode === 'rate' && l.rows === rows && formOf(l) === form)
    const paced = runs.filter((l) => l.mode === 'paced' && l.rows === rows && formOf(l) === form)
    if (rate.length === 0 && paced.length === 0) continue
    const rps = rate.map((r) => r.recordsPerSecond)
    const cores = rate.map((r) => r.cores).filter(Boolean)
    const cells = [
      form,
      rate.length ? `${fmt(med(rps))} (${range(rps, fmt)})` : '',
      cores.length ? `${range(cores.map((c) => c.main), (x) => x.toFixed(2))}; ${range(cores.map((c) => c.process), (x) => x.toFixed(2))}` : '',
      paced.length ? f3(p99Of(paced, 'hist', 'over')) : '',
      paced.length ? f3(p99Of(paced, 'histWake', 'overWake')) : '',
      paced.length ? f3(p99Of(paced, 'histWakePerBatch', 'overWakePerBatch')) : '',
      paced.length ? range(paced.map((p) => p.ms.p50), f3) : '',
      paced.length && paced[0].msWithWake ? range(paced.map((p) => p.msWithWake.p50), f3) : '',
      rate.length ? range(rate.map((r) => r.gc.totalMs), (x) => x.toFixed(0)) : '',
    ]
    say(`| ${cells.join(' | ')} |`)
  }
  say()
}

// The Rust thread in the rate runs, and the paced runs' extras.
say('### The Rust thread, flat out (ns a record, median of the runs; busy share)')
say()
say('| Form | Rows | ns a record | busy | judge ns | out ns | refused in Rust (calls) | held writes, mean steps |')
say('|---|---:|---:|---|---:|---:|---:|---:|')
for (const form of forms) {
  for (const rows of [1_000_000, 10_000]) {
    const rate = runs.filter((l) => l.mode === 'rate' && l.rows === rows && formOf(l) === form)
    if (rate.length === 0) continue
    const r = rate.map((x) => x.rust)
    say(`| ${form} | ${fmt(rows)} | ${fmt(med(r.map((x) => x.nsPerRecord.busy)))} | ${range(r.map((x) => x.busyShare), (x) => x.toFixed(2))} | ${fmt(med(r.map((x) => x.nsPerRecord.judge)))} | ${fmt(med(r.map((x) => x.nsPerRecord.out)))} | ${r[0].callsRefusedInRust !== undefined ? fmt(med(r.map((x) => x.callsRefusedInRust))) : ''} | ${r[0].held !== undefined ? `${fmt(med(r.map((x) => x.held)))}, ${med(r.map((x) => x.heldMeanSteps))}` : ''} |`)
  }
}
say()

say('### Paced runs: calls and holds (sum of the three runs)')
say()
say('| Form | Rows | calls in | up | taken | refused in JS | refused in Rust at once | writes held | mean steps held | wakes | empty wakes |')
say('|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|')
for (const form of forms) {
  for (const rows of [1_000_000, 10_000]) {
    const paced = runs.filter((l) => l.mode === 'paced' && l.rows === rows && formOf(l) === form && l.probe === 'p4-perf-main')
    if (paced.length === 0) continue
    const s = (k) => paced.reduce((a, p) => a + (p.rust[k] ?? 0), 0)
    const held = s('held')
    const meanSteps = held > 0 ? (paced.reduce((a, p) => a + p.rust.heldMeanSteps * p.rust.held, 0) / held).toFixed(2) : ''
    say(`| ${form} | ${fmt(rows)} | ${fmt(s('callsIn'))} | ${fmt(s('callsUp'))} | ${fmt(s('jsOk'))} | ${fmt(s('jsRefusedInJs'))} | ${fmt(s('callsRefusedInRust'))} | ${fmt(held)} | ${meanSteps} | ${fmt(s('wakes'))} | ${fmt(paced.reduce((a, p) => a + p.emptyWakes, 0))} |`)
  }
}
say()

if (measures.length > 0) {
  say('### Where the time goes, paced 20 s (ms a batch, mean, median of the runs)')
  say()
  say('| Form | Rows | take | tell | calls: read | calls: the rest | hand in | window p50 | with the wake p50 |')
  say('|---|---:|---:|---:|---:|---:|---:|---:|---:|')
  const parts = measures.filter((m) => m.mode === 'parts')
  for (const form of [...new Set(parts.map((m) => m.form))]) {
    for (const rows of [10_000, 1_000_000]) {
      const ps = parts.filter((m) => m.form === form && m.rows === rows)
      if (ps.length === 0) continue
      const k = (key) => f3(med(ps.map((p) => p.parts.msPerBatch[key])))
      say(`| ${form} | ${fmt(rows)} | ${k('take')} | ${k('fold')} | ${k('read')} | ${k('calls')} | ${k('handIn')} | ${f3(med(ps.map((p) => p.ms.p50)))} | ${f3(med(ps.map((p) => p.msWithWake.p50)))} |`)
    }
  }
  say()
  for (const t of measures.filter((m) => m.mode === 'tellparts')) {
    say(`Telling data, the ladder at ${fmt(t.rows)} rows (hot; µs a batch; notices ${fmt(t.bytesPerBatch.full)} bytes a batch, lean ${fmt(t.bytesPerBatch.lean)}):`)
    for (const r of t.rungs) say(`- ${r.name}: ${r.usPerBatch}`)
    say()
  }
}

if (stress.length > 0) {
  say('### The 500-row stress, flat out (the threaded audit; three runs each)')
  say()
  say('| Form | calls | up | writes taken | share taken | refused in JS | writes refused in Rust | refused in Rust at once | plain writes taken | plain writes refused | writes held, mean steps |')
  say('|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|')
  for (const form of [...new Set(stress.filter((s) => s.mode === 'audit').map((s) => s.form))]) {
    const ss = stress.filter((s) => s.mode === 'audit' && s.form === form)
    const c = (k) => range(ss.map((s) => s.calls[k]), fmt)
    say(`| ${form} | ${c('in')} | ${c('up')} | ${c('writesTaken')} | ${range(ss.map((s) => s.calls.takenShare * 100), (x) => x.toFixed(1) + ' %')} | ${c('refusedInJs')} | ${c('writesRefused')} | ${c('refusedInRust')} | ${range(ss.map((s) => s.rust.netOk), fmt)} | ${range(ss.map((s) => s.rust.netNo), fmt)} | ${ss[0].hold ? `${range(ss.map((s) => s.hold.held), fmt)}, ${range(ss.map((s) => s.hold.meanSteps), (x) => x.toFixed(2))}` : ''} |`)
  }
  say()
}

console.log(out.join('\n'))
