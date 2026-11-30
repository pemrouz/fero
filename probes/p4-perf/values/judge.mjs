// Reads the timed runs against the reading fixed in README.md before the
// run, mechanically, and prints the verdict. Also writes results/more.txt:
// the groups to run 5 more times (a side of a case spread over 20 %).
//
// Changed once after the runs, before the verdict was written (README, "How
// the reading was applied"): a case read on two sets of 5 is judged by the
// class both sets agree on, as the reading says, not by the median of all 10;
// the runs shown count both sets; the code's checksums are compared file by
// file. The timed code did not change.
//
//   node judge.mjs <results dir>

import { readFileSync, writeFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { execFileSync } from 'node:child_process'

const dir = process.argv[2]
const read = (f) =>
  existsSync(join(dir, f))
    ? readFileSync(join(dir, f), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l))
    : []
const first = read('timing.jsonl')
const second = read('timing-more.jsonl')
const out = []
const say = (s = '') => out.push(s)

const median = (xs) => {
  const s = [...xs].sort((a, b) => a - b)
  const m = s.length >> 1
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2
}
const spread = (xs) => (Math.max(...xs) - Math.min(...xs)) / median(xs)
const pct = (x) => `${x >= 0 ? '+' : ''}${(x * 100).toFixed(1)} %`
const geo = (xs) => Math.exp(xs.reduce((a, x) => a + Math.log(x), 0) / xs.length)

// Which comparison a run belongs to, and its side.
const sideOf = (r) => {
  const u = r.shape === 'Fu' || r.shape === 'U'
  if (r.form === 'K2U1') return ['K', 'B']
  if (r.form === 'K1U2') return ['U', 'B']
  return [u ? 'U' : 'K', 'A']
}
const pathOf = (name) => name.split(':')[0]
const judged = (name) => /^p[1-6]:/.test(name) && !/^p5:[^:]+:o8:/.test(name)

// cases[cmp][case@rows] = { group, A: [], B: [], A2: [], B2: [] }
const cases = { K: new Map(), U: new Map() }
const recorded = { bytes: {}, made: {}, keys: {}, shapes: {} }
for (const [set, rows] of [['', first], ['2', second]]) {
  for (const r of rows) {
    if (r.probe !== 'p4-perf-values') continue
    const [cmp, side] = sideOf(r)
    for (const [name, v] of Object.entries(r.cases)) {
      const key = `${name}@${r.rows}`
      const m = cases[cmp]
      if (!m.has(key)) m.set(key, { group: `${r.path}:${r.shape}:${r.rows}`, A: [], B: [], A2: [], B2: [] })
      m.get(key)[side + set].push(v)
    }
    for (const [k, v] of Object.entries(r.bytes ?? {})) (recorded.bytes[`${r.path} ${r.form} ${k}`] ??= v)
    for (const [k, v] of Object.entries(r.made ?? {})) (recorded.made[`${r.form} ${k}@${r.rows}`] ??= v)
    for (const [k, v] of Object.entries(r.counts ?? {})) if (k.endsWith(':keys')) (recorded.keys[`${r.form} ${k}@${r.rows}`] ??= v)
    for (const [k, v] of Object.entries(r.shapes ?? {})) (recorded.shapes[`${r.form} ${k}@${r.rows}`] ??= v)
  }
}

// A case's class from B's side: 'tie', 'B' (B faster by 5 % or more) or 'A'.
const classOf = (a, b) => {
  const d = median(b) / median(a) - 1
  return Math.abs(d) < 0.05 ? 'tie' : d < 0 ? 'B' : 'A'
}

const more = new Set()
const readCase = (c) => {
  const r = { mA: median(c.A), mB: median(c.B), sA: spread(c.A), sB: spread(c.B), n: Math.min(c.A.length, c.B.length) }
  r.d = r.mB / r.mA - 1
  r.cls = classOf(c.A, c.B)
  r.wide = r.sA > 0.2 || r.sB > 0.2
  if (r.wide && c.A2.length > 0 && c.B2.length > 0) {
    r.cls2 = classOf(c.A2, c.B2)
    r.settled = r.cls2 === r.cls
    r.mA = median([...c.A, ...c.A2])
    r.mB = median([...c.B, ...c.B2])
    r.d = r.mB / r.mA - 1
    r.n += Math.min(c.A2.length, c.B2.length)
  } else if (r.wide) {
    r.settled = false
    more.add(c.group)
  } else r.settled = true
  return r
}

const NAMES = { K: ['K1 (K1U1)', 'K2 (K2U1)'], U: ['U1 (K1U1)', 'U2 (K1U2)'] }
const PATHS = ['p1', 'p2', 'p3', 'p4', 'p5', 'p6']
const verdicts = {}

for (const cmp of ['K', 'U']) {
  const [nA, nB] = NAMES[cmp]
  const read = new Map()
  for (const [k, c] of cases[cmp]) read.set(k, readCase(c))
  say(`== ${cmp === 'K' ? 'Key order' : 'undefined'}: A = ${nA}, B = ${nB}`)
  say('   ns an op: median of A (spread), median of B (spread), B over A less one, class')
  const byPath = {}
  for (const p of PATHS) byPath[p] = []
  for (const [k, r] of read) {
    const name = k.split('@')[0]
    if (!judged(name)) continue
    byPath[pathOf(name)].push([k, r])
  }
  for (const p of PATHS) {
    const rows = byPath[p].sort((x, y) => (x[0] < y[0] ? -1 : 1))
    if (rows.length === 0) continue
    say(`-- ${p.toUpperCase()}`)
    for (const [k, r] of rows) {
      const cls = r.settled ? r.cls : r.cls2 === undefined ? `${r.cls} (spread over 20 %: needs 5 more)` : `UNSETTLED (first set: ${r.cls}, second: ${r.cls2})`
      say(`   ${k.padEnd(34)} ${r.mA.toFixed(1).padStart(8)} (${pct(r.sA).padStart(7)})  ${r.mB.toFixed(1).padStart(8)} (${pct(r.sB).padStart(7)})  ${pct(r.d).padStart(8)}  ${cls}  [${r.n} runs a side]`)
    }
    say(`   path figure (geometric mean of B over A): ${geo(rows.map(([, r]) => r.mB / r.mA)).toFixed(3)}`)
  }
  // The decision, from a candidate's side. A case is a loss for it when its
  // class (both sets', when there are two) says the other form is faster by
  // 5 % or more, or when it is unsettled. A path figure is the geometric mean
  // of its time over the other's.
  const decide = (cand) => {
    const ratio = (r) => (cand === 'B' ? r.mB / r.mA : r.mA / r.mB)
    const other = cand === 'B' ? 'A' : 'B'
    const loss = (r) => !r.settled || r.cls === other
    const worse = []
    for (const p of PATHS) for (const [k, r] of byPath[p]) if (loss(r)) worse.push(`${k} ${r.settled ? pct(ratio(r) - 1) : 'unsettled'}`)
    const faster = []
    for (const p of ['p1', 'p2', 'p3']) {
      const rs = byPath[p]
      if (rs.length === 0) continue
      const g = geo(rs.map(([, r]) => ratio(r)))
      const lost = rs.some(([, r]) => loss(r))
      if (g <= 0.95 && !lost) faster.push(`${p.toUpperCase()} (${g.toFixed(3)})`)
    }
    return { wins: faster.length > 0 && worse.length === 0, faster, worse }
  }
  const b = decide('B')
  const a = decide('A')
  say()
  say(`   ${nB} as the winner: faster on ${b.faster.length ? b.faster.join(', ') : 'no server path'}; worse or unsettled in ${b.worse.length} case(s)${b.worse.length ? ': ' + b.worse.slice(0, 12).join('; ') + (b.worse.length > 12 ? '; ...' : '') : ''}`)
  say(`   ${nA} as the winner: faster on ${a.faster.length ? a.faster.join(', ') : 'no server path'}; worse or unsettled in ${a.worse.length} case(s)${a.worse.length ? ': ' + a.worse.slice(0, 12).join('; ') + (a.worse.length > 12 ? '; ...' : '') : ''}`)
  const v = b.wins ? `${nB} wins` : a.wins ? `${nA} wins (the draft)` : 'no clear winner: the draft stands'
  verdicts[cmp] = v
  say(`VERDICT ${cmp === 'K' ? 'key order' : 'undefined'}: ${v}`)
  say()
}

say('== Recorded, not judged')
say('-- Bytes a row (value only), by path, form, shape and key orders')
for (const [k, v] of Object.entries(recorded.bytes).sort()) say(`   ${k}: ${v}`)
say('-- Built decoder functions, by form, shape and key orders (P3)')
for (const [k, v] of Object.entries(recorded.made).sort()) say(`   ${k}: ${v}`)
say('-- Key orders the rows had, by form, shape and key orders (P5)')
for (const [k, v] of Object.entries(recorded.shapes).sort()) say(`   ${k}: ${v}`)
say('-- A row of the client read back after P4, its keys')
for (const [k, v] of Object.entries(recorded.keys).sort()) say(`   ${k}: ${v}`)
say('-- Rust\'s strict check alone (P1), and the view at 8 key orders (P5)')
for (const cmp of ['K', 'U'])
  for (const [k, c] of cases[cmp]) {
    const name = k.split('@')[0]
    if (judged(name)) continue
    say(`   ${k}: A ${median(c.A).toFixed(1)}, B ${median(c.B).toFixed(1)} (${pct(median(c.B) / median(c.A) - 1)})`)
  }
const loads = [...first, ...second].filter((r) => r.mode === 'load').map((r) => +r.loadavg.split(' ')[0])
if (loads.length) say(`-- The box before each timed run: load average ${Math.min(...loads)} to ${Math.max(...loads)} over ${loads.length} runs`)

// The code that ran must be the code fixed before the run.
const before = existsSync(join(dir, 'code-before-run.txt')) ? readFileSync(join(dir, 'code-before-run.txt'), 'utf8') : ''
const now = execFileSync('sh', [join(dir, '..', 'run.sh'), 'sums'], { encoding: 'utf8' })
const was = new Set(before.split('\n'))
const changed = now.split('\n').filter((l) => l !== '' && !was.has(l)).map((l) => l.split(/\s+/).pop())
say(`-- Files whose checksum differs from before the first timed run: ${before === '' ? 'no record' : changed.length ? changed.join(', ') : 'none'}`)

writeFileSync(join(dir, 'more.txt'), [...more].join('\n') + (more.size ? '\n' : ''))
say(more.size ? `-- Groups to run 5 more times: ${[...more].join(' ')}` : '-- No group needs more runs')
say()
say(`VERDICT key order: ${verdicts.K}`)
say(`VERDICT undefined: ${verdicts.U}`)
console.log(out.join('\n'))
