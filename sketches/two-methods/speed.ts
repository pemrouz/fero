// The speed runs (FRAME.md, items 2, 3 and 4), one app in one form on one cluster:
//   node speed.ts <app> <variant> <round> <out.jsonl>
import fs from 'node:fs'
import { apps } from './apps.ts'
import { cluster, sleep } from './cluster.ts'
import { loadOf, run } from './load.ts'

const [app = '', variant = '', round = '1', out = ''] = process.argv.slice(2)
const a = apps[app] as (typeof apps)[string]
const c = await cluster({ port: 47300 + Math.floor(Math.random() * 300) * 3, app, resource: a.resource, deep: a.deep === true, variant })
const l = loadOf(app, c.data)
const make = async (name: string, n: number): Promise<string[]> => {
  const keys = Array.from({ length: n }, (_, i) => `${name}${i}`)
  for (let i = 0; i < n; i += 64) await Promise.all(keys.slice(i, i + 64).map((k) => l.init(k)))
  return keys
}
const MS = 4000
const shapes: [string, number, number, Parameters<typeof run>[3]][] = [
  ['warm', 4, 2000, {}], ['hot', 1, MS, {}], ['twenty', 20, MS, {}], ['thousand', 1000, MS, {}],
  ['paced', 1, MS, { rate: 500 }], ['others', 1, MS, { others: 500 }],
]
for (const [shape, n, ms, o] of shapes) {
  const keys = await make(shape[0] as string, n)
  await sleep(300)
  const was = c.tally()
  const r = await run(l, keys, ms, o)
  await sleep(300)
  const now = c.tally()
  const bad = (await Promise.all(keys.map((k) => l.check(k)))).flat()
  const more = Object.fromEntries(['runs', 'clashes', 'gaveUp', 'holds', 'tries'].map((k) => [k, (now[k] ?? 0) - (was[k] ?? 0)]))
  if (shape !== 'warm') fs.appendFileSync(out, `${JSON.stringify({ app, variant, round: Number(round), shape, ...r, ...more, bad })}\n`)
}
await c.stop()
process.exit(0)
