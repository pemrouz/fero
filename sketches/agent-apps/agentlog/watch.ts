// The watcher: shows each run's tool log live, and each run's summary.
//
//   node watch.ts <dump.json> [rule]
//
// It prints each call as it appears (`log <run> <seq> <tool> [error]`, or only a count when
// quiet) and `summary <run>: <calls> calls, tools <...>, <errors> errors` when one changes.
// Type `stop`: it waits until `summary` and `memv` have caught up with `runs` and `memory`,
// writes everything it reads to <dump.json> (with the order each run's calls first appeared
// in), and prints `dumped`.
import fs from 'node:fs'
import readline from 'node:readline'
import { fero } from '../../../server/index.ts'
import { HOSTS, PROJECT, summarise } from './shared.ts'

const dumpFile = process.argv[2]
const quiet = process.argv.includes('--quiet')
if (dumpFile === undefined) { console.error('usage: node watch.ts <dump.json> [--quiet]'); process.exit(2) }

const link = await fero.connect(PROJECT)
process.on('SIGINT', () => { link.close(); process.exit(0) })
const open = (name: string): any => fero(name, { hosts: HOSTS })
const [runs, summary, memory, memv] = await Promise.all(['runs', 'summary', 'memory', 'memv'].map(open))

let runRows: Record<string, any> = {}
let sumRows: Record<string, any> = {}
let memRows: Record<string, any> = {}
let memvRows: Record<string, any> = {}
const order: Record<string, string[]> = {}
const pictures = { runs: 0, summary: 0 }

;(runs.data as any).connect((v: Record<string, any>) => {
  runRows = v
  pictures.runs++
  for (const [run, r] of Object.entries(v)) {
    const seen = order[run] ??= []
    const fresh = Object.keys(r.calls ?? {}).filter((s) => !seen.includes(s)).sort()
    for (const s of fresh) {
      seen.push(s)
      const c = r.calls[s]
      if (!quiet) console.log(`log ${run} ${s} ${c.tool}${c.output?.error !== undefined ? ' error' : ''}`)
    }
  }
})
;(summary.data as any).connect((v: Record<string, any>) => { sumRows = v; pictures.summary++ })
;(memory.data as any).connect((v: Record<string, any>) => { memRows = v })
;(memv.data as any).connect((v: Record<string, any>) => { memvRows = v })

const said = new Map<string, string>()
const show = setInterval(() => {
  for (const [run, s] of Object.entries(summarise(sumRows))) {
    const line = `summary ${run}: ${s.calls} calls, tools ${s.tools.join(',')}, ${s.errors} errors`
    if (said.get(run) !== line) { said.set(run, line); console.log(line) }
  }
}, 500)

const caughtUp = (): boolean => {
  let calls = 0
  for (const r of Object.values(runRows)) calls += Object.keys(r.calls ?? {}).length
  if (Object.keys(sumRows).length !== calls) return false
  for (const [k, m] of Object.entries(memRows)) if (JSON.stringify(memvRows[k]?.ops) !== JSON.stringify(m.ops)) return false
  for (const [k, m] of Object.entries(memvRows)) if (m.gone !== true && memRows[k] === undefined) return false
  return true
}

readline.createInterface({ input: process.stdin }).on('line', (line) => {
  if (line.trim() !== 'stop') return
  clearInterval(show)
  const end = Date.now() + 20_000
  const wait = setInterval(() => {
    if (!caughtUp() && Date.now() < end) return
    clearInterval(wait)
    // Calls out of the agent's order: a seq that first appeared after a higher one.
    const outOfOrder: string[] = []
    for (const [run, seqs] of Object.entries(order)) {
      for (let i = 1; i < seqs.length; i++) if ((seqs[i] as string) < (seqs[i - 1] as string)) outOfOrder.push(`${run} ${seqs[i]} after ${seqs[i - 1]}`)
    }
    fs.writeFileSync(dumpFile, JSON.stringify({ caughtUp: caughtUp(), runs: runRows, summary: sumRows, memory: memRows, memv: memvRows, order, outOfOrder, pictures }, null, 1))
    console.log(`dumped ${caughtUp() ? 'caught up' : 'NOT caught up'}`)
  }, 50)
})
console.log('watching')
