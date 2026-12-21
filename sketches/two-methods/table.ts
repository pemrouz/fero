// The speed runs' table: node table.ts <speed.jsonl>. Each cell is the middle of the rounds.
import fs from 'node:fs'
const rows = fs.readFileSync(process.argv[2] as string, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l))
const mid = (l: number[]): number => [...l].sort((a, b) => a - b)[Math.floor(l.length / 2)] ?? NaN
const of = (app: string, v: string, shape: string, f: string): number => mid(rows.filter((r) => r.app === app && r.variant === v && r.shape === shape).map((r) => r[f]))
console.log('app      shape     A/s   B/s   A/B   A p50  B p50  A p99  B p99  A/B p99  A gave up  B gave up  A runs a call')
for (const app of [...new Set(rows.map((r) => r.app))]) for (const shape of ['hot', 'twenty', 'thousand', 'paced', 'others']) {
  const a = (f: string): number => of(app, 'step', shape, f), b = (f: string): number => of(app, 'careful', shape, f)
  const p = (n: number, w: number, d = 0): string => n.toFixed(d).padStart(w)
  console.log(app.padEnd(8), shape.padEnd(8), p(a('rate'), 6), p(b('rate'), 6), p(a('rate') / b('rate'), 5, 2), p(a('p50'), 6, 1), p(b('p50'), 6, 1), p(a('p99'), 6, 1), p(b('p99'), 6, 1), p(a('p99') / b('p99'), 7, 2), p(100 * a('busy') / a('calls'), 8, 2) + '%', p(100 * b('busy') / b('calls'), 8, 2) + '%', p(a('runs') / a('calls'), 8, 2))
}
const bad = rows.filter((r) => r.bad.length > 0)
console.log(`${rows.length} runs, ${bad.length} with a broken rule`)
for (const r of bad.slice(0, 10)) console.log(r.app, r.variant, r.round, r.shape, r.bad.slice(0, 2).join('; '))
