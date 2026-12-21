// One author's methods under the races (FRAME.md, item 7): node race.ts <step|careful> <author> <app> <file> <out.jsonl>
// 64 callers on one partition for 3 seconds with 500 other writes a second; then the same on four
// partitions with a leader killed. Every answer is checked against what is stored.
import fs from 'node:fs'
import path from 'node:path'
import { cluster, sleep } from './cluster.ts'
import { loadOf, run, why } from './load.ts'

const [variant = '', author = '', app = '', file = '', out = ''] = process.argv.slice(2)
const deep = app === 'rooms' || app === 'order'
const c = await cluster({ port: 50300 + Math.floor(Math.random() * 2000) * 3, app, resource: app, deep, variant, from: path.join(import.meta.dirname, 'authors/adapt.ts'), env: { AUTHOR: file } })
const l = loadOf(app, c.data)
const both: object[] = []
for (const [shape, keys, ms] of [['hot', ['h0'], 3000], ['kill', ['k0', 'k1', 'k2', 'k3'], 5000]] as const) {
  if (shape === 'kill' && process.env['HOT'] !== undefined) continue
  why.clear()
  let bad: string[] = [], r: object = {}
  try {
    await Promise.all(keys.map((k) => l.init(k)))
    await sleep(200)
    const kill = shape === 'hot' ? null : (async () => { await sleep(1000 + Math.random() * 500); await c.kill(c.leader(0)) })()
    const ran = run(l, keys, ms, { others: 500 })
    const got = await Promise.race([ran, sleep(ms + 30_000).then(() => null)])
    await kill
    if (got === null) bad.push('callers left hanging')
    else { r = got; bad = (await Promise.all(keys.map((k) => l.check(k)))).flat() }
  } catch (e) { bad.push(`does not run: ${e instanceof Error ? e.message : String(e)}`) }
  both.push({ shape, ...r, bad, why: Object.fromEntries(why) })
}
fs.appendFileSync(out, `${JSON.stringify({ variant, author, app, runs: both })}\n`)
await Promise.race([c.stop(), sleep(3000)])
process.exit(0)
