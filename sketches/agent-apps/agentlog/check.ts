// agentlog's check: three servers, a watcher and three fake agents, a leader killed mid-run.
//
//   node check.ts [<root>]       (root: a scratch folder, default /tmp/fero-sketch-agentlog/check)
//
// Promises it holds:
//   1. each run's log has every call its agent was told was logged, once, in the agent's order;
//   2. a memory update from a stale read is refused (`conflict`), never lost: the shared fact's
//      value equals the number of updates answered done, each update's id is in it once, and the
//      racing agents lost at least one race;
//   3. the summaries (the deriver's, the agents', each server's) match the logs at the end;
//   4. 1 to 3 hold with the leader of `runs`' group 0 killed by SIGKILL mid-run and started again.
// It keeps agent a's actions and answers in <root>/rec/ for the backtest. Ends `ok` or `FAIL <why>`.
import fs from 'node:fs'
import path from 'node:path'
import { fero, type Spawned } from '../../../server/index.ts'
import { script, seqName, summarise, summariseRuns } from './shared.ts'

const root = process.argv[2] ?? '/tmp/fero-sketch-agentlog/check'
fs.rmSync(root, { recursive: true, force: true })
const dataRoot = path.join(root, 'data')
const rec = path.join(root, 'rec')
fs.mkdirSync(dataRoot, { recursive: true })
fs.mkdirSync(rec, { recursive: true })
const here = import.meta.dirname
const began = Date.now()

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
const lastMatch = (c: Spawned, re: RegExp): RegExpExecArray | undefined => {
  let m: RegExpExecArray | undefined
  for (const l of lines(c)) { const x = re.exec(l); if (x !== null) m = x }
  return m
}

// The leader of a group, by what the servers print (as examples/01/check.ts finds it).
const servers = new Map<number, Spawned>()
const startServer = (n: number): Spawned => {
  const s = fero.spawn(path.join(here, 'server.ts'), [String(n), dataRoot])
  servers.set(n, s)
  return s
}
const upIn = (n: number): true | undefined => (lastMatch(servers.get(n) as Spawned, /^server \d up in/) !== undefined ? true : undefined)
const groupsOf = (n: number): Map<string, { leads: boolean, leader: number, term: number }> => {
  const out = new Map<string, { leads: boolean, leader: number, term: number }>()
  for (const l of lines(servers.get(n) as Spawned)) {
    const a = /^leads (\w+\/\d) \(term (\d+)\)$/.exec(l)
    const b = /^follows (\w+\/\d) \(leader (\d+), term (\d+)\)$/.exec(l)
    if (a !== null) out.set(a[1] as string, { leads: true, leader: n, term: Number(a[2]) })
    else if (b !== null) out.set(b[1] as string, { leads: false, leader: Number(b[2]), term: Number(b[3]) })
  }
  return out
}
const leaderOf = (group: string, live: readonly number[]): number | undefined => {
  for (const n of live) {
    const mine = groupsOf(n).get(group)
    if (mine?.leads !== true) continue
    if (live.some((m) => m !== n && groupsOf(m).get(group)?.leader === n && groupsOf(m).get(group)?.term === mine.term)) return n
  }
  return undefined
}

const AGENTS = [
  { name: 'a', team: 'red' },
  { name: 'b', team: 'red' },   // a and b share `red:visits` and race on it
  { name: 'c', team: 'blue' },
]
const CALLS = 120
let watcher: Spawned | null = null
const agents: Spawned[] = []

const run = async (): Promise<string> => {
  for (const n of [1, 2, 3]) startServer(n)
  for (const n of [1, 2, 3]) await until(`server ${n} up`, 30, () => upIn(n))
  await until('a leader for every runs group', 15, () => (leaderOf('runs/0', [1, 2, 3]) !== undefined && leaderOf('runs/1', [1, 2, 3]) !== undefined ? true : undefined))

  watcher = fero.spawn(path.join(here, 'watch.ts'), [path.join(root, 'dump.json'), '--quiet'], { stdin: 'pipe' })
  await until('the watcher', 20, () => (lines(watcher as Spawned).includes('watching') ? true : undefined))

  for (const a of AGENTS) {
    const file = path.join(rec, `actions-${a.name}.jsonl`)
    fs.writeFileSync(file, script(a.name, a.team, CALLS, `${a.team}:visits`).map((x) => JSON.stringify(x)).join('\n') + '\n')
    agents.push(fero.spawn(path.join(here, 'agent.ts'), [file, path.join(rec, `answers-${a.name}.jsonl`), '60'], { stdin: 'pipe' }))
  }

  // Kill the leader of runs/0 once the agents are a third of the way in.
  const loggedSoFar = (): number => agents.reduce((s, c) => s + Number(lastMatch(c, /^progress \S+ logged (\d+)/)?.[1] ?? 0), 0)
  await until('the agents logging 20 calls', 30, () => (loggedSoFar() >= 20 ? true : undefined))
  const victim = leaderOf('runs/0', [1, 2, 3]) as number
  const killedAt = loggedSoFar()
  ;(servers.get(victim) as Spawned).child.kill('SIGKILL')
  await (servers.get(victim) as Spawned).exited
  const others = [1, 2, 3].filter((n) => n !== victim)
  const t = Date.now()
  const after = await until('a new leader of runs/0', 15, () => leaderOf('runs/0', others))
  const failover = Date.now() - t
  await sleep(1000)
  startServer(victim)
  await until(`server ${victim} up again`, 30, () => upIn(victim))
  const backAt = loggedSoFar()

  // The agents' records.
  const records = await Promise.all(agents.map((c, i) => until(`agent ${AGENTS[i]?.name} finished`, 45, () => {
    const m = lastMatch(c, /^finished (.*)$/)
    return m === undefined ? undefined : JSON.parse(m[1] as string) as { run: string, logged: number[], remembered: string[], lost: number, retries: number }
  })))
  for (const c of agents) await c.exited

  // What the watcher reads, once caught up.
  ;(watcher as Spawned).write('stop')
  await until('the watcher dump', 30, () => (lines(watcher as Spawned).some((l) => l.startsWith('dumped')) ? true : undefined))
  const dump = JSON.parse(fs.readFileSync(path.join(root, 'dump.json'), 'utf8'))
  if (dump.caughtUp !== true) throw new Failed('the watcher: summary or memv never caught up with runs and memory')

  // 1. Every call told logged is in its run's row once, as the script said, in the agent's order.
  for (const [i, r] of records.entries()) {
    const row = dump.runs[r.run]
    if (row === undefined) throw new Failed(`run ${r.run}: no row`)
    const want = script(AGENTS[i]?.name as string, AGENTS[i]?.team as string, CALLS, '').filter((x) => x.op === 'call')
    const have = Object.keys(row.calls).sort()
    const told = r.logged.map(seqName)
    if (told.join() !== want.map((x) => seqName(x.seq)).join()) throw new Failed(`run ${r.run}: the agent was told ${told.length} of ${want.length} calls logged`)
    if (have.join() !== told.join()) throw new Failed(`run ${r.run}: the log holds ${have.length} calls, the agent was told ${told.length} logged; extra ${have.filter((s) => !told.includes(s))}, missing ${told.filter((s) => !have.includes(s))}`)
    for (const w of want) {
      const c = row.calls[seqName(w.seq)]
      if (JSON.stringify([c.tool, c.input, c.output]) !== JSON.stringify([w.tool, w.input, w.output])) throw new Failed(`run ${r.run} call ${w.seq}: logged ${JSON.stringify(c)}, not what the agent called`)
    }
    if (row.ended !== true) throw new Failed(`run ${r.run}: not ended`)
  }
  if (dump.outOfOrder.length > 0) throw new Failed(`the watcher saw calls out of the agents' order: ${dump.outOfOrder.slice(0, 5).join('; ')}`)

  // 2. The shared fact: every update answered done is in it once; the value is their count.
  const shared = dump.memory['red:visits']
  const doneIds = [...records[0]!.remembered, ...records[1]!.remembered].filter((id) => !id.endsWith('-s1'))
  if (shared === undefined) throw new Failed('red:visits is missing')
  if (shared.value !== doneIds.length) throw new Failed(`red:visits is ${shared.value}, but ${doneIds.length} updates were answered done: an update was lost or counted twice`)
  const ops = (shared.ops as string[])
  if (ops.length !== doneIds.length || ops.some((id) => !doneIds.includes(id))) throw new Failed(`red:visits holds ${ops.length} update ids, ${doneIds.length} were answered done`)
  const dup = ops.filter((id, i) => ops.indexOf(id) !== i)
  if (dup.length > 0) throw new Failed(`red:visits applied ${dup} twice`)
  for (const id of doneIds) if (!ops.includes(id)) throw new Failed(`update ${id} was answered done but is not in red:visits`)
  const lost = records[0]!.lost + records[1]!.lost
  if (lost === 0) throw new Failed('agents a and b never lost a race on red:visits: the race did not happen')
  for (const a of AGENTS) if (dump.memory[`${a.team}:scratch-${a.name}`] !== undefined) throw new Failed(`${a.team}:scratch-${a.name} was forgotten but is still there`)

  // 3. Summaries match the logs: the deriver's rows, each agent's own read, each server's.
  const fromLogs = summariseRuns(dump.runs, 'v1')
  const derived = summarise(dump.summary)
  if (JSON.stringify(derived) !== JSON.stringify(fromLogs)) throw new Failed(`the derived summary ${JSON.stringify(derived)} is not the logs' ${JSON.stringify(fromLogs)}`)
  for (const a of AGENTS) {
    const ans = fs.readFileSync(path.join(rec, `answers-${a.name}.jsonl`), 'utf8').trim().split('\n').map((l) => JSON.parse(l))
    const said = ans.find((x) => x.op === 'summary')?.answer
    const s = fromLogs[`run-${a.name}`]
    if (JSON.stringify(said) !== JSON.stringify({ run: `run-${a.name}`, ...s })) throw new Failed(`agent ${a.name} read its summary as ${JSON.stringify(said)}, the log gives ${JSON.stringify(s)}`)
    const failed = ans.filter((x) => x.answer?.failed !== undefined)
    if (failed.length > 0) throw new Failed(`agent ${a.name}: ${failed.length} actions failed, first ${JSON.stringify(failed[0])}`)
  }
  const want = JSON.stringify(fromLogs)
  for (const n of [1, 2, 3]) await until(`server ${n}'s summary equal to the logs'`, 20, () => (lastMatch(servers.get(n) as Spawned, /^summary (.*)$/)?.[1] === want ? true : undefined))

  const stops = await Promise.all([watcher as Spawned, ...[1, 2, 3].map((n) => servers.get(n) as Spawned)].map((c) => c.stop()))
  if (stops.some((c) => c !== 0)) throw new Failed(`a process did not stop cleanly: ${stops}`)
  const commits = JSON.parse(lastMatch(servers.get(after) as Spawned, /^commits (.*)$/)?.[1] ?? '{}')
  const calls = records.reduce((s, r) => s + r.logged.length, 0)
  return [
    `agentlog: 3 agents, ${calls} calls logged and found once in order; red:visits ${shared.value} from ${doneIds.length} updates, ${lost} lost races retried;`,
    `summaries ${Object.entries(fromLogs).map(([r, s]) => `${r} ${s.calls}/${s.tools.length}/${s.errors}`).join(', ')} agree on the deriver, the agents and 3 servers;`,
    `server ${victim} (leader of runs/0) killed at ${killedAt} calls, runs/0 led by server ${after} ${failover} ms later, back up at ${backAt} calls, commits runs/0 ${commits['runs/0']} runs/1 ${commits['runs/1']}, retries ${records.map((r) => r.retries).join('/')}; ${((Date.now() - began) / 1000).toFixed(1)} s`,
  ].join(' ')
}

try {
  console.log(await run())
  console.log('ok')
} catch (e) {
  const why = e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)
  await Promise.allSettled([...agents, ...(watcher === null ? [] : [watcher]), ...servers.values()].map((c) => c.stop()))
  console.log(`dirs kept in ${root}`)
  console.log(`FAIL ${why}`)
  process.exitCode = 1
}
