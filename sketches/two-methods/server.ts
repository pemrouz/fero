// One of an experiment cluster's servers:
//   node server.ts <me> <root> <first port> <project> <app> <variant> [<dials as JSON>]
import fs from 'node:fs'
import path from 'node:path'
import { deep, fero, methodsRun, tally } from '../../server/index.ts'
import { apps } from './apps.ts'

const [meText, root, port, project, app, variant, dials, from] = process.argv.slice(2) as string[]
const me = Number(meText)
const dir = path.join(root as string, String(me))
fs.mkdirSync(dir, { recursive: true })
const hosts = [0, 1, 2].map((i) => `127.0.0.1:${Number(port) + i}`)
const server = await fero.server({ project: project as string, hosts, me, dir })
process.on('SIGINT', () => { try { server.stop() } catch { /* not started */ } process.exit(0) })

const table: Record<string, any> = from === undefined || from === '' ? apps : (await import(from)).apps
const a = table[app as string]
if (a.deep === true) deep(a.resource)
methodsRun(a.resource, { form: variant === 'step' ? 'step' : 'plain', ...JSON.parse(dials ?? '{}') })
const h = await fero(a.resource, { server: true, methods: a[variant as string] })
await a.more?.(fero, h)
console.log(`ready ${process.pid}`)

let said = ''
setInterval(() => {
  const leads = server.health().groups.filter((g) => g.name === a.resource && g.role === 'leads').map((g) => `${g.group}@${g.term}`).join(' ')
  if (`leads ${leads}` !== said) console.log(said = `leads ${leads}`)
}, 50)
let last = ''
setInterval(() => {
  const now = JSON.stringify(tally)
  if (now !== last) console.log(`tally ${last = now}`)
}, 250)
