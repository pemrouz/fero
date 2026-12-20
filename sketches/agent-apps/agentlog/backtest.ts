// agentlog's backtest: replay one recorded agent run against fresh clusters, once with the
// summary rule as recorded (v1) and once with it changed (v2: an empty search counts as an
// error), at full speed, and say in plain words what changed.
//
//   node backtest.ts [<check root>]     (default /tmp/fero-sketch-agentlog/check; run check.ts first)
//
// It reads <root>/rec/actions-a.jsonl and answers-a.jsonl (agent a's run, recorded by the
// check while two other agents ran and a leader was killed), and keeps each replay's servers'
// dirs in <root>/../bt-v1 and bt-v2 for `trace`. Ends `ok` or `FAIL <why>`.
import fs from 'node:fs'
import path from 'node:path'
import { fero, type Spawned } from '../../../server/index.ts'
import { summarise } from './shared.ts'

const checkRoot = process.argv[2] ?? '/tmp/fero-sketch-agentlog/check'
const rec = path.join(checkRoot, 'rec')
const scratch = path.dirname(checkRoot)
const here = import.meta.dirname

class Failed extends Error {}
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const until = async <T>(what: string, s: number, f: () => T | undefined): Promise<T> => {
  const end = Date.now() + s * 1000
  for (;;) {
    const v = f()
    if (v !== undefined) return v
    if (Date.now() > end) throw new Failed(`${what}: not within ${s} s`)
    await sleep(25)
  }
}
const lines = (c: Spawned): string[] => c.out.split('\n').slice(0, -1)
const readJsonl = (f: string): any[] => fs.readFileSync(f, 'utf8').split('\n').filter((l) => l.trim() !== '').map((l) => JSON.parse(l))

const live: Spawned[] = []

/** One replay: a fresh cluster under `rule`, agent a's actions at full speed, then the end state. */
const replay = async (rule: string): Promise<{ answers: any[], dump: any, ms: number }> => {
  const root = path.join(scratch, `bt-${rule}`)
  fs.rmSync(root, { recursive: true, force: true })
  fs.mkdirSync(root, { recursive: true })
  const servers = [1, 2, 3].map((n) => fero.spawn(path.join(here, 'server.ts'), [String(n), path.join(root, 'data'), rule]))
  live.push(...servers)
  for (const s of servers) await until('a server up', 30, () => (lines(s).some((l) => / up in /.test(l)) ? true : undefined))
  const watcher = fero.spawn(path.join(here, 'watch.ts'), [path.join(root, 'dump.json'), '--quiet'], { stdin: 'pipe' })
  live.push(watcher)
  await until('the watcher', 20, () => (lines(watcher).includes('watching') ? true : undefined))
  const t = Date.now()
  const agent = fero.spawn(path.join(here, 'agent.ts'), [path.join(rec, 'actions-a.jsonl'), path.join(root, 'answers-a.jsonl'), '0'])
  live.push(agent)
  const code = await agent.exited
  const ms = Date.now() - t
  if (code !== 0) throw new Failed(`the agent under ${rule} ended with code ${code}`)
  watcher.write('stop')
  await until('the watcher dump', 30, () => (lines(watcher).some((l) => l.startsWith('dumped')) ? true : undefined))
  const stops = await Promise.all([watcher, ...servers].map((c) => c.stop()))
  if (stops.some((c) => c !== 0)) throw new Failed(`a process under ${rule} did not stop cleanly: ${stops}`)
  return { answers: readJsonl(path.join(root, 'answers-a.jsonl')), dump: JSON.parse(fs.readFileSync(path.join(root, 'dump.json'), 'utf8')), ms }
}

/** The actions whose answers differ, in plain words, grouped by kind. */
const compareAnswers = (from: string, a: any[], to: string, b: any[], actions: any[]): string[] => {
  const out: string[] = []
  const byOp = new Map<string, string[]>()
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const x = JSON.stringify(a[i]?.answer), y = JSON.stringify(b[i]?.answer)
    if (x === y) continue
    const op = actions[i]?.op ?? '?'
    const list = byOp.get(op) ?? []
    list.push(`action ${i} (${op}${actions[i]?.fact !== undefined ? ' ' + actions[i].fact : ''}): ${from} answered ${x}, ${to} answered ${y}`)
    byOp.set(op, list)
  }
  if (byOp.size === 0) return [`  every one of ${a.length} answers is the same under ${from} and ${to}`]
  for (const [op, list] of byOp) {
    out.push(`  ${list.length} '${op}' answer(s) differ, for example:`)
    for (const l of list.slice(0, 3)) out.push(`    ${l}`)
  }
  return out
}

const run = async (): Promise<string[]> => {
  const actions = readJsonl(path.join(rec, 'actions-a.jsonl'))
  const recorded = readJsonl(path.join(rec, 'answers-a.jsonl'))
  const v1 = await replay('v1')
  const v2 = await replay('v2')
  const say: string[] = []
  say.push(`backtest: agent a's run, ${actions.length} actions, recorded at 60 ms a step beside two other agents and a leader kill;`)
  say.push(`replayed at full speed on fresh clusters: v1 (rule as recorded) in ${v1.ms} ms, v2 (an empty search counts as an error) in ${v2.ms} ms.`)

  say.push('1. The recording against the v1 replay (same code, other agents absent):')
  say.push(...compareAnswers('the recording', recorded, 'v1', v1.answers, actions))
  say.push('2. The v1 replay against the v2 replay (one deriver changed):')
  say.push(...compareAnswers('v1', v1.answers, 'v2', v2.answers, actions))

  // The end state: runs and memory must be the same (the change touches only the summary).
  say.push('3. End state, v1 against v2:')
  for (const res of ['runs', 'memory'] as const) {
    const same = JSON.stringify(v1.dump[res]) === JSON.stringify(v2.dump[res])
    say.push(`  ${res}: ${same ? 'the same' : 'DIFFERENT'}`)
    if (!same) throw new Failed(`${res} differs between v1 and v2, but only the summary deriver changed`)
  }
  const s1 = summarise(v1.dump.summary)['run-a'], s2 = summarise(v2.dump.summary)['run-a']
  say.push(`  summary of run-a: v1 ${s1?.calls} calls, ${s1?.errors} errors; v2 ${s2?.calls} calls, ${s2?.errors} errors`)
  const flipped = Object.keys(v1.dump.summary).filter((k) => v1.dump.summary[k].err !== v2.dump.summary[k]?.err).sort()
  const call = (k: string): any => v1.dump.runs['run-a'].calls[k.split(':')[1] as string]
  say.push(`  ${flipped.length} calls counted differently, all ${[...new Set(flipped.map((k) => call(k).tool))].join(', ')} with output ${[...new Set(flipped.map((k) => JSON.stringify(call(k).output)))].join(', ')}: ${flipped.slice(0, 6).join(', ')}${flipped.length > 6 ? ', ...' : ''}`)
  if (flipped.length === 0 || s1?.errors === s2?.errors) throw new Failed('the changed deriver changed nothing: the backtest saw no difference')
  // And against the recording's end state: run-a's log is the same; memory holds the other agents' work too.
  const checkDump = JSON.parse(fs.readFileSync(path.join(checkRoot, 'dump.json'), 'utf8'))
  say.push('4. End state, the recording against the v1 replay:')
  say.push(`  run-a's log: ${JSON.stringify(checkDump.runs['run-a']) === JSON.stringify(v1.dump.runs['run-a']) ? 'the same' : 'DIFFERENT'}`)
  say.push(`  run-a's summary: ${JSON.stringify(summarise(checkDump.summary)['run-a']) === JSON.stringify(s1) ? 'the same' : 'DIFFERENT'}`)
  say.push(`  red:visits: recorded ${checkDump.memory['red:visits']?.value} (agents a and b), replayed ${v1.dump.memory['red:visits']?.value} (agent a alone)`)
  if (JSON.stringify(checkDump.runs['run-a']) !== JSON.stringify(v1.dump.runs['run-a'])) throw new Failed('run-a\'s log differs between the recording and the v1 replay')
  return say
}

try {
  for (const l of await run()) console.log(l)
  console.log('ok')
} catch (e) {
  const why = e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)
  await Promise.allSettled(live.map((c) => c.stop()))
  console.log(`FAIL ${why}`)
  process.exitCode = 1
}
