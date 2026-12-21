// The crash runs (FRAME.md, item 6): a cluster under load, its leader killed `n` times.
//   node kill.ts <app> <variant> <n> <out.jsonl> [others a second] [dials as JSON]
// Each kill has partitions of its own, checked after it; the server killed comes back on its dir.
import fs from 'node:fs'
import { apps } from './apps.ts'
import { cluster, sleep, until } from './cluster.ts'
import { loadOf, run } from './load.ts'

const [app = '', variant = '', times = '10', out = '', others = '0', dials = '{}'] = process.argv.slice(2)
const a = apps[app] as (typeof apps)[string]
const c = await cluster({ port: 48300 + Math.floor(Math.random() * 300) * 3, app, resource: a.resource, deep: a.deep === true, variant, dials: JSON.parse(dials) })
const l = loadOf(app, c.data)
for (let k = 0; k < Number(times); k++) {
  const keys = Array.from({ length: 4 }, (_, i) => `k${k}-${i}`)
  await Promise.all(keys.map((x) => l.init(x)))
  await sleep(200)
  let victim = -1
  const kill = (async () => {
    await sleep(700 + Math.random() * 600)
    victim = c.leader(k % 2)
    await c.kill(victim)
  })()
  const r = await run(l, keys, 6000, Number(others) > 0 ? { others: Number(others) } : {})
  await kill
  const bad = (await Promise.all(keys.map((x) => l.check(x)))).flat()
  fs.appendFileSync(out, `${JSON.stringify({ app, variant, dials, kill: k, victim, ...r, bad })}\n`)
  await c.start(victim)
  await until('its groups led again', 20, () => c.leader(0) >= 0 && c.leader(1) >= 0)
  await sleep(500)
}
await c.stop()
process.exit(0)
