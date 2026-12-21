// One run by hand: node one.ts <app> <variant> [ms] [parts] [dials as JSON] [others] [fill] [rate]
import { apps } from './apps.ts'
import { cluster } from './cluster.ts'
import { loadOf, run } from './load.ts'

const [app = 'stock', variant = 'step', ms = '3000', parts = '1', dials = '{}', others = '', fill = '0', rate = ''] = process.argv.slice(2)
const a = apps[app] as (typeof apps)[string]
const c = await cluster({ port: 47300 + Math.floor(Math.random() * 300) * 3, app, resource: a.resource, deep: a.deep === true, variant, dials: JSON.parse(dials) })
const l = loadOf(app, c.data, Number(fill))
const keys = Array.from({ length: Number(parts) }, (_, i) => `p${i}`)
for (let i = 0; i < keys.length; i += 64) await Promise.all(keys.slice(i, i + 64).map((k) => l.init(k)))
const r = await run(l, keys, Number(ms), { ...(others === '' ? {} : { others: Number(others) }), ...(rate === '' ? {} : { rate: Number(rate) }) })
const bad = (await Promise.all(keys.map((k) => l.check(k)))).flat()
await new Promise((ok) => { setTimeout(ok, 300) })
console.log(app, variant, JSON.stringify(r))
console.log('servers', JSON.stringify(c.tally()))
console.log(bad.length === 0 ? 'no broken rule' : `BROKEN ${bad.length}: ${bad.slice(0, 5).join('; ')}`)
await c.stop()
process.exit(0)
