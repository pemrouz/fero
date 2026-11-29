#!/usr/bin/env node
// Probe P3's judge. Reads the series in results/ and prints the verdict by the
// reading fixed before the run (probes/README.md, "P3 and P4").
//
//   node probes/p3/judge.mjs [<series.jsonl> ...]
//
// With no file it reads every results/*.jsonl. The reading:
// - Five counted runs; the reading of each timed step is its median. If any
//   step spread by more than 20 % of its median (largest less smallest), five
//   more ran, and the median of all ten is the reading.
// - Each build's time over the code lines of the crates it rebuilt, in
//   seconds per thousand lines, scaled to a kernel of 10,000 lines. The
//   seeds' time is added as measured.
// - Kill: a projected total over 30 s after the usual fixes. A series run on
//   a profile other than the repo's release profile counts as one with the
//   fixes; when there is one, it is the one judged.
import { readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const KERNEL = 10000
const BAR = 30
const SPREAD = 0.2
const STEPS = [['nativeS', 'the native build'], ['wasmS', 'the WASM build'], ['seedsS', '200 seeds, a new Node process']]

let paths = process.argv.slice(2)
if (paths.length === 0) {
  const dir = join(here, 'results')
  paths = readdirSync(dir).filter((f) => f.endsWith('.jsonl')).sort().map((f) => join(dir, f))
}
if (paths.length === 0) { console.error('no series in results/; run probes/p3/run.sh first'); process.exit(2) }

const median = (xs) => { const s = [...xs].sort((a, b) => a - b); return s.length % 2 ? s[s.length >> 1] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2 }
const spread = (xs) => (Math.max(...xs) - Math.min(...xs)) / median(xs)
const f2 = (x) => x.toFixed(2)
const pct = (x) => `${(x * 100).toFixed(1)} %`
const n0 = (x) => x.toLocaleString('en-US')

function read(path) {
  const rows = readFileSync(path, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l))
  const head = rows.find((r) => r.kind === 'series')
  const end = rows.find((r) => r.kind === 'end')
  const runs = rows.filter((r) => r.kind === 'run' && r.counted)
  const problems = []
  if (!head) problems.push('no series line')
  if (!end) problems.push('no end line: the series did not finish')
  else {
    if (!end.editedShaSame || !end.editedDiffersFromKept) problems.push('the edit was not seen in every timed build')
    if (!end.undone) problems.push('the edit was not undone')
    if (!end.cleanEqualsKept) problems.push("the clean seeds differ from P2's kept list")
  }
  const first = runs.slice(0, 5)
  const firstSpread = Object.fromEntries(STEPS.map(([k]) => [k, first.length ? spread(first.map((r) => r[k])) : 0]))
  const due = STEPS.some(([k]) => firstSpread[k] > SPREAD)
  if (runs.length !== 5 && runs.length !== 10) problems.push(`${runs.length} counted runs; the reading needs 5, or 10`)
  if (runs.length === 5 && due) problems.push('a step spread by more than 20 % and five more runs were due')
  return { path, head, end, runs, firstSpread, due, problems }
}

function reading(s) {
  const { head, runs } = s
  const steps = Object.fromEntries(STEPS.map(([k]) => { const xs = runs.map((r) => r[k]); return [k, { med: median(xs), min: Math.min(...xs), max: Math.max(...xs), spread: spread(xs) }] }))
  const lines = { nativeS: head.lines.native.total, wasmS: head.lines.wasm.total }
  const perK = { nativeS: steps.nativeS.med / (lines.nativeS / 1000), wasmS: steps.wasmS.med / (lines.wasmS / 1000) }
  const at = { nativeS: perK.nativeS * (KERNEL / 1000), wasmS: perK.wasmS * (KERNEL / 1000), seedsS: steps.seedsS.med }
  const projected = at.nativeS + at.wasmS + at.seedsS
  const today = median(runs.map((r) => r.totalS))
  return { steps, lines, perK, at, projected, today }
}

const series = paths.map(read)
const fixed = series.filter((s) => s.head?.fixes?.length)
const judged = fixed.length ? fixed[0] : series.find((s) => s.head?.profile === 'release') ?? series[0]

console.log('# Probe P3: the time to change\n')
console.log('Made by `judge.mjs` from the series in `results/`. **Provisional:** timed on a shared cloud box (V5-41), not on the quiet machine.\n')
for (const s of series) {
  const { head, runs } = s
  console.log(`## The \`${head?.profile}\` profile${s === judged ? ' (judged)' : ' (for reference)'}\n`)
  if (s.problems.length) { console.log(`Not a reading: ${s.problems.join('; ')}.\n`); continue }
  const r = reading(s)
  console.log(`- The usual fixes: ${head.fixes.length ? head.fixes.join(', ') : 'none made'}.`)
  console.log(`- The edit: rule \`${head.edit.rule}\`, one line in \`${head.edit.file}\`.`)
  console.log(`- ${runs.length} counted runs after one warm-up${runs.length === 10 ? ', since a step of the first five spread by more than 20 %' : ''}. ${head.rustc}; Node ${head.node}; ${head.cores} cores (${head.cpu}).`)
  console.log(`- The one-minute load average before each counted run: ${runs.map((x) => x.loadavg.split(' ')[0]).join(', ')}.\n`)
  console.log('| Step | Median s | Smallest | Largest | Spread | Code lines rebuilt | s per 1,000 lines | At 10,000 lines, s |')
  console.log('|---|---:|---:|---:|---:|---:|---:|---:|')
  for (const [k, label] of STEPS) {
    const st = r.steps[k]
    const lines = r.lines[k] ? n0(r.lines[k]) : '-'
    const perK = r.perK[k] !== undefined ? f2(r.perK[k]) : '-'
    console.log(`| ${label} | ${f2(st.med)} | ${f2(st.min)} | ${f2(st.max)} | ${pct(st.spread)} | ${lines} | ${perK} | ${f2(r.at[k])}${k === 'seedsS' ? ' (as measured)' : ''} |`)
  }
  console.log(`| **in all** | **${f2(r.today)}** (median of the runs' totals) | | | | | | **${f2(r.projected)}** |\n`)
  console.log(`Crates rebuilt: native ${Object.entries(head.lines.native).filter(([c]) => c !== 'total').map(([c, n]) => `${c} ${n0(n)}`).join(', ')}; WASM ${Object.entries(head.lines.wasm).filter(([c]) => c !== 'total').map(([c, n]) => `${c} ${n0(n)}`).join(', ')}.`)
  console.log(`Spread of the first five: ${STEPS.map(([k]) => `${k.replace('S', '')} ${pct(s.firstSpread[k])}`).join(', ')}.`)
  const undo = runs.map((x) => x.undoNativeS + x.undoWasmS)
  console.log(`Not judged: building the undo again, both builds, took ${f2(median(undo))} s (median).\n`)
}

if (judged.problems.length) {
  console.log(`verdict: none. The judged series is not a reading: ${judged.problems.join('; ')}.`)
  process.exit(1)
}
const r = reading(judged)
const kill = r.projected > BAR
console.log(`verdict: ${kill ? 'KILL' : 'pass'}. Projected to a kernel of ${n0(KERNEL)} lines, a one-line change to 200 seeds run again takes ${f2(r.projected)} s, against the line of ${BAR} s (the \`${judged.head.profile}\` profile${judged.head.fixes.length ? ', after the usual fixes' : ', no fixes needed'}).`)
if (kill) console.log('If killed: split the kernel by mechanism into several crates before slice 1, and measure again; still over, a card.')
