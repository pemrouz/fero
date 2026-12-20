// One of agentlog's three servers.
//
//   node server.ts <n> <root> [summary-rule]
//
// n is 1, 2 or 3; its dir is <root>/<n>. summary-rule is `v1` (the default) or `v2`, the
// backtest's changed deriver: v1 counts a call as an error when its output has `error`;
// v2 also counts a call whose output is empty (`{ hits: 0 }`).
//
// Resources:
//   runs     one row a run: { agent, team, started, calls: { c0001: {tool, input, output, at} } }
//            the agent makes the row, then logs each call as a field write below `calls`
//   summary  derived from runs: one row a call, `<run>:<seq>` -> { run, tool, err }
//            (a deriver sees one record at a time, so it writes facts; readers count them)
//   memory   one row a fact, `<team>:<name>` -> { value, ops, by }
//            agents write it whole, guarded by the version they read
//   memv     derived from memory: `<team>:<name>` -> { ...row, v: <version> } or { gone, v }
//            the one place a client reads a fact's version
//
// It prints its groups (as examples/01 does) and, when they change, each run's summary as it
// reads `summary`:  summary <json of { run: { calls, tools, errors } }>
import fs from 'node:fs'
import path from 'node:path'
import { fero, type ServerOpened } from '../../../server/index.ts'
import { HOSTS, PROJECT, isError, summarise } from './shared.ts'

const n = Number(process.argv[2])
const root = process.argv[3]
const rule = process.argv[4] ?? 'v1'
if (![1, 2, 3].includes(n) || root === undefined || !['v1', 'v2'].includes(rule)) {
  console.error('usage: node server.ts <1|2|3> <root> [v1|v2]')
  process.exit(2)
}
const dir = path.join(root, String(n))
fs.mkdirSync(dir, { recursive: true })

let stopServer: (() => void) | undefined
let stopping = false
const stop = (): void => {
  if (stopping) return
  stopping = true
  try {
    // Each group's commit index, so a check can see which groups took writes.
    console.log(`commits ${JSON.stringify(Object.fromEntries(server.health().groups.map((g) => [`${g.name}/${g.group}`, g.commit])))}`)
    stopServer?.()
  } catch { /* not started */ }
  console.log(`server ${n} stopped`)
  process.exit(0)
}
process.on('SIGINT', stop)
process.on('SIGTERM', stop)

const t0 = performance.now()
const server = await fero.server({ project: PROJECT, hosts: HOSTS, me: n - 1, dir })
stopServer = () => { server.stop() }

const runs = await fero('runs', { server: true }) as ServerOpened
const summary = await fero('summary', { server: true }) as ServerOpened
const memory = await fero('memory', { server: true }) as ServerOpened
const memv = await fero('memv', { server: true }) as ServerOpened
console.log(`server ${n} up in ${Math.round(performance.now() - t0)} ms, pid ${process.pid}, rule ${rule}`)

interface Entry { partition: string, version: string, value: any, rec: { type: string, path: string[], value: any } }

// The summary deriver. A run's row is made whole once, then each call is a field write
// `calls.<cNNNN>`; a whole-row set (a re-make) carries every call made so far.
const digest = (run: string, seq: string, call: any, e: Entry): void => {
  const err = isError(call?.output, rule) ? 1 : 0
  summary.set([`${run}:${seq}`], { run, seq, tool: String(call?.tool), err }, { from: e })
}
fero.derive(runs, summary, (e: Entry) => {
  const run = e.partition
  if (e.rec.type === 'remove') return
  if (e.value !== undefined) {
    for (const [seq, call] of Object.entries(e.value.calls ?? {})) digest(run, seq, call, e)
    return
  }
  const p = e.rec.path
  if (p.length === 2 && p[0] === 'calls') digest(run, p[1] as string, e.rec.value, e)
}, { name: 'summary' })

// The memory mirror: each fact with its version.
fero.derive(memory, memv, (e: Entry) => {
  if (e.rec.type === 'remove') { memv.set([e.partition], { gone: true, v: e.version }, { from: e }); return }
  if (e.value === undefined) return
  memv.set([e.partition], { ...e.value, v: e.version }, { from: e })
}, { name: 'memv' })

// Its groups, as it sees them.
const seen = new Map<string, string>()
setInterval(() => {
  for (const g of server.health().groups) {
    const key = `${g.name}/${g.group}`
    const line = g.role === 'leads' ? `leads ${key} (term ${g.term})`
      : g.leader > 0 ? `follows ${key} (leader ${g.leader}, term ${g.term})`
        : `no leader for ${key} (term ${g.term})`
    if (seen.get(key) !== line) { seen.set(key, line); console.log(line) }
  }
}, 100)

// Each run's summary as this server reads `summary`.
let rows: Record<string, any> = {}
const into = {}
Object.defineProperty(into, 'rows', { set: (v: Record<string, any>) => { rows = v }, enumerable: true })
;(summary.data as any).connect(into, 'rows')
let said = ''
setInterval(() => {
  const line = `summary ${JSON.stringify(summarise(rows))}`
  if (line !== said) { said = line; console.log(line) }
}, 250)

