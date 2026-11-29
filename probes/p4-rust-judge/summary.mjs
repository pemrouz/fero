// The tables of probes/p4-rust-judge/README.md, from the kept runs.
//
//   node summary.mjs
//
// It reads results/timing.jsonl (P4's two lines in each form),
// results/measures.jsonl (where the time goes, and memory) and
// results/extras.jsonl (the two ways not asked), and prints medians and
// ranges. The readings themselves are printed by judge.mjs.

import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const load = (f) => {
  const p = join(here, 'results', f)
  return existsSync(p) ? readFileSync(p, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((j) => j.mode !== 'load') : []
}
const fmt = (n) => (typeof n === 'number' ? n.toLocaleString('en-US') : String(n))
const med = (xs) => {
  const s = [...xs].sort((a, b) => a - b)
  return s[Math.floor((s.length - 1) / 2)]
}
const range = (xs) => `${fmt(Math.min(...xs))} to ${fmt(Math.max(...xs))}`
const r1 = (x) => Math.round(x * 10) / 10
const r3 = (x) => Math.round(x * 1000) / 1000

// p99 over the runs pooled, as judge.mjs reads it.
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
    if (seen > rank) return (b + 1) / 2000
  }
  over.sort((x, y) => x - y)
  return over[rank - seen]
}

function lines(runs, title) {
  const forms = [...new Set(runs.map((r) => r.form))]
  console.log(`\n## ${title}\n`)
  for (const form of forms) {
    for (const rows of [10000, 1000000]) {
      const rate = runs.filter((r) => r.form === form && r.rows === rows && r.mode === 'rate')
      const paced = runs.filter((r) => r.form === form && r.rows === rows && r.mode === 'paced')
      if (rate.length === 0 && paced.length === 0) continue
      console.log(`${form} at ${fmt(rows)} rows`)
      if (rate.length > 0) {
        const rps = rate.map((r) => r.recordsPerSecond)
        console.log(`  rate: median ${fmt(med(rps))} (${range(rps)}), ${rate.length} runs`)
        console.log(`  rate: main thread busy ${range(rate.map((r) => r3(r.main.busyShare)))}, ${range(rate.map((r) => r.main.nsPerRecord))} ns a record in its windows`)
        console.log(`  rate: Rust thread busy ${range(rate.map((r) => r3(r.rust.busyShare)))}, waiting ${range(rate.map((r) => r3(r.rust.waitShare)))}`)
        const parts = ['make', 'jsJudge', 'judge', 'commit', 'out', 'answer', 'busy']
        console.log(`  rate: Rust ns a record (median): ${parts.map((p) => `${p} ${r1(med(rate.map((r) => r.rust.nsPerRecord[p])))}`).join(', ')}`)
        const second = rate.filter((r) => r.rust.secondThread)
        if (second.length > 0) console.log(`  rate: second thread: apply ${range(second.map((r) => r.rust.secondThread.applyNsPerRecord))} ns a record, busy ${range(second.map((r) => r3(r.rust.secondThread.busyShare)))}`)
        console.log(`  rate: gc ${range(rate.map((r) => r.gc.totalMs))} ms in 10 s, longest ${range(rate.map((r) => r.gc.maxMs))} ms; heap ${range(rate.map((r) => r.heapMB))} MB, rss ${range(rate.map((r) => r.rssMB))} MB`)
        if (rate[0].calls > 0) console.log(`  rate: calls ${range(rate.map((r) => r.calls))}, judged in JS and refused there ${range(rate.map((r) => r.rust.jsRefusedInJs))}, refused again in Rust ${range(rate.map((r) => r.rust.jsNo))}`)
      }
      if (paced.length > 0) {
        console.log(`  paced: p99 pooled ${p99Of(paced).toFixed(4)} ms; runs ${paced.map((r) => r.ms.p99).join(', ')}; medians ${paced.map((r) => r.ms.p50).join(', ')}; means ${paced.map((r) => r.ms.mean).join(', ')}`)
        const atOrOver = paced.map((r) => {
          let n = 0
          for (const [b, c] of r.hist) if ((b + 1) / 2000 > 0.3) n += c
          return n + r.over.length
        })
        console.log(`  paced: windows ${paced.map((r) => r.batches).join(', ')}; over 0.3 ms ${atOrOver.join(', ')}; two steps in one ${paced.map((r) => r.windowsWithMoreThanOneStep).join(', ')}; empty wakes ${paced.map((r) => r.emptyWakes).join(', ')}`)
        console.log(`  paced: p99.9 ${paced.map((r) => r.ms.p999).join(', ')}; max ${paced.map((r) => r.ms.max).join(', ')}; over 10 ms ${paced.map((r) => r.over.length).join(', ')}`)
        console.log(`  paced: pauses inside ${paced.map((r) => r.gc.inside).join(', ')}, between ${paced.map((r) => r.gc.between).join(', ')}, longest between ${paced.map((r) => r.gc.betweenMaxMs).join(', ')} ms`)
        console.log(`  paced: writes a second ${paced.map((r) => fmt(r.writesPerSecond)).join(', ')}; Rust busy ${paced.map((r) => r3(r.rust.busyShare)).join(', ')}; Rust judge ns a write ${paced.map((r) => r.rust.judgeNsPerWrite).join(', ')}; Rust busy ns a record ${paced.map((r) => r.rust.nsPerRecord.busy).join(', ')}; kernel late max ${paced.map((r) => r.rust.lateMaxMs).join(', ')} ms`)
        console.log(`  paced: heap ${range(paced.map((r) => r.heapMB))} MB, rss ${range(paced.map((r) => r.rssMB))} MB`)
      }
    }
  }
}

const timing = load('timing.jsonl')
if (timing.length > 0) lines(timing, 'P4\'s two lines')

const measures = load('measures.jsonl')
if (measures.length > 0) {
  console.log('\n## Where the time goes\n')
  const forms = [...new Set(measures.map((r) => r.form))]
  for (const form of forms) {
    for (const rows of [10000, 1000000]) {
      const parts = measures.filter((r) => r.form === form && r.rows === rows && r.mode === 'parts')
      const flat = measures.filter((r) => r.form === form && r.rows === rows && r.mode === 'flat')
      const memory = measures.filter((r) => r.form === form && r.rows === rows && r.mode === 'memory')
      if (parts.length > 0) {
        const keys = Object.keys(parts[0].parts.msPerBatch)
        const ms = keys.map((k) => `${k} ${r3(med(parts.map((r) => r.parts.msPerBatch[k] * 1000)) / 1000)}`)
        console.log(`${form} ${fmt(rows)} paced parts (ms a batch, median of ${parts.length}): ${ms.join(', ')}; calls a batch ${med(parts.map((r) => r.parts.callsPerBatch))}; window median ${parts.map((r) => r.ms.p50).join(', ')}, p99 ${parts.map((r) => r.ms.p99).join(', ')}`)
      }
      if (flat.length > 0) {
        const keys = Object.keys(flat[0].mainNsPerRecord)
        console.log(`${form} ${fmt(rows)} flat main ns a record (median of ${flat.length}): ${keys.map((k) => `${k} ${med(flat.map((r) => r.mainNsPerRecord[k]))}`).join(', ')}; gc ${med(flat.map((r) => r.gcNsPerRecord))}; rate ${range(flat.map((r) => r.recordsPerSecond))}`)
        const rk = Object.keys(flat[0].rust.nsPerRecord)
        console.log(`${form} ${fmt(rows)} flat Rust ns a record: ${rk.map((k) => `${k} ${med(flat.map((r) => r.rust.nsPerRecord[k]))}`).join(', ')}; busy ${range(flat.map((r) => r.rust.busyShare))}`)
      }
      for (const m of memory) console.log(`${form} ${fmt(rows)} memory: before ${JSON.stringify(m.beforeRun)}, after ${JSON.stringify(m.afterRun)}, Rust ${fmt(m.rustBytes)} bytes`)
    }
  }
}

const extras = load('extras.jsonl')
if (extras.length > 0) lines(extras, 'Two ways not asked')
