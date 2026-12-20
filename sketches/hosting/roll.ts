// SKETCH, throwaway (card 0021, question 4, sketch 3). Nothing here is a promise or an API.
//
// A roll by hand: the three servers move from build 1 to build 2, one at a time, while the
// client writes and calls. It is what `fero deploy` would do for a project, done with what v5
// has today (slice 1): a stop by Ctrl-C (slice 1 builds no drain, so nothing is handed over
// first), a start on the new build, a wait until the server has caught up, then the next.
//
//   node sketches/hosting/roll.ts [--order 1,2,3 | --leaders-last] [--kill] [--gap <ms>] [--out <file>]
//
// --order        the servers' order (default 1,2,3)
// --leaders-last the server that leads the fewest groups first
// --kill         stop each server with SIGKILL instead of Ctrl-C, as a crash would
// --gap <ms>     wait this long between a server's stop and its start (default 0)
// --out <file>   write the summary as JSON there too
// --flap         after the first server is on build 2, kill it once with SIGKILL and start it
//                again, as a new build that crashes would, before the roll goes on
//
// It prints what it saw and a summary, and ends `ok roll` when every write and every call was
// answered with no refusal, or `roll found: <what>` otherwise. A sketch reports; it does not
// gate.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../../server/index.ts'

const args = process.argv.slice(2)
const opt = (name: string): string | undefined => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1] }
const kill = args.includes('--kill')
const gap = Number(opt('--gap') ?? 0)
const out = opt('--out')
const flap = args.includes('--flap')
const BASE = 47201
const amount = (k: number): number => 1 + (k % 9)
const here = import.meta.dirname
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'sketch-roll-'))
const t0 = Date.now()
const at = (): string => `${((Date.now() - t0) / 1000).toFixed(1)} s`
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const until = async <T>(what: string, s: number, f: () => T | undefined): Promise<T> => {
  const end = Date.now() + s * 1000
  for (;;) {
    const v = f()
    if (v !== undefined) return v
    if (Date.now() > end) throw new Error(`${what}: not within ${s} s`)
    await sleep(20)
  }
}
const lines = (c: Spawned): string[] => c.out.split('\n').slice(0, -1)

const servers = new Map<number, Spawned>()
const builds = new Map<number, number>()
const start = (n: number, build: number): Spawned => {
  const s = fero.spawn(path.join(here, 'server.ts'), [String(n), root, String(build), String(BASE)])
  servers.set(n, s)
  builds.set(n, build)
  return s
}
const upIn = (n: number): number | undefined => {
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^server \d build \d+ up in (\d+) ms/.exec(l)
    if (m !== null) return Number(m[1])
  }
  return undefined
}
const groupsOf = (n: number): Map<string, { leads: boolean, leader: number, term: number }> => {
  const g = new Map<string, { leads: boolean, leader: number, term: number }>()
  for (const l of lines(servers.get(n) as Spawned)) {
    const a = /^leads (\w+\/\d) \(term (\d+)\)$/.exec(l)
    const b = /^follows (\w+\/\d) \(leader (\d+), term (\d+)\)$/.exec(l)
    const c = /^no leader for (\w+\/\d) \(term (\d+)\)$/.exec(l)
    if (a !== null) g.set(a[1] as string, { leads: true, leader: n, term: Number(a[2]) })
    else if (b !== null) g.set(b[1] as string, { leads: false, leader: Number(b[2]), term: Number(b[3]) })
    else if (c !== null) g.set(c[1] as string, { leads: false, leader: 0, term: Number(c[2]) })
  }
  return g
}
const GROUPS = ['orders/0', 'orders/1', 'totals/0', 'totals/1']
const led = (n: number): string[] => GROUPS.filter((g) => groupsOf(n).get(g)?.leads === true)
const serverCount = (n: number): number => {
  let last = 0
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^total \d+ from (\d+) orders$/.exec(l)
    if (m !== null) last = Number(m[1])
  }
  return last
}
const serverTotal = (n: number): string | undefined => {
  let last: string | undefined
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^total (\d+) from (\d+) orders$/.exec(l)
    if (m !== null) last = `${m[1]} from ${m[2]}`
  }
  return last
}

let client: Spawned | null = null
const counted = (): { count: number, made: number, done: number } | undefined => {
  let last: { count: number, made: number, done: number } | undefined
  for (const l of lines(client as Spawned)) {
    const m = /^total \d+ from (\d+) orders; made (\d+); all to \d+; done (\d+)/.exec(l)
    if (m !== null) last = { count: Number(m[1]), made: Number(m[2]), done: Number(m[3]) }
  }
  return last
}

interface Step { server: number, led: string[], stopCode: number | null, stopMs: number, upMs: number, caughtUpMs: number, stepMs: number }
const steps: Step[] = []

const run = async (): Promise<Record<string, unknown>> => {
  for (const n of [1, 2, 3]) start(n, 1)
  for (const n of [1, 2, 3]) await until(`server ${n} up`, 30, () => upIn(n))
  client = fero.spawn(path.join(here, 'client.ts'), [String(BASE)], { stdin: 'pipe' })
  await until('the total counting 20 orders', 30, () => ((counted()?.count ?? 0) >= 20 ? true : undefined))
  await sleep(2000)
  for (const g of GROUPS) await until(`a leader of ${g}`, 10, () => ([1, 2, 3].some((n) => groupsOf(n).get(g)?.leads === true) ? true : undefined))

  let order = (opt('--order') ?? '1,2,3').split(',').map(Number)
  if (args.includes('--leaders-last')) order = [1, 2, 3].sort((a, b) => led(a).length - led(b).length || a - b)
  console.log(`${at()} roll order ${order.join(', ')}; leaders: ${[1, 2, 3].map((n) => `${n} leads ${led(n).join(' ') || 'nothing'}`).join('; ')}`)

  const rollStart = Date.now()
  const madeAtRoll = counted()?.made ?? 0
  for (const n of order) {
    const s = servers.get(n) as Spawned
    const leads = led(n)
    const t = Date.now()
    let stopCode: number | null
    if (kill) {
      s.child.kill('SIGKILL')
      stopCode = await s.exited
    } else {
      stopCode = await s.stop()
    }
    const stopMs = Date.now() - t
    if (gap > 0) await sleep(gap)
    const want = counted()?.count ?? 0
    start(n, 2)
    const up = await until(`server ${n} up on build 2`, 30, () => upIn(n))
    const upMs = Date.now() - t
    await until(`server ${n} caught up (count ${want}) with a leader for every group`, 30, () => {
      const g = groupsOf(n)
      return serverCount(n) >= want && GROUPS.every((x) => (g.get(x)?.leader ?? 0) > 0) ? true : undefined
    })
    const caughtUpMs = Date.now() - t
    steps.push({ server: n, led: leads, stopCode, stopMs, upMs, caughtUpMs, stepMs: caughtUpMs })
    if (flap && steps.length === 1) {
      const t2 = Date.now()
      ;(servers.get(n) as Spawned).child.kill('SIGKILL')
      await (servers.get(n) as Spawned).exited
      const want2 = counted()?.count ?? 0
      start(n, 2)
      await until(`server ${n} up again after its crash`, 30, () => upIn(n))
      await until(`server ${n} caught up again`, 30, () => (serverCount(n) >= want2 ? true : undefined))
      console.log(`${at()} server ${n} crashed on build 2 and came back ${Date.now() - t2} ms later`)
    }
    console.log(`${at()} server ${n} rolled: led ${leads.join(' ') || 'nothing'}; stop ${stopMs} ms (exit ${String(stopCode)}), up in ${up} ms, caught up ${caughtUpMs} ms after its stop`)
  }
  const rollMs = Date.now() - rollStart
  const madeAtEnd = counted()?.made ?? 0
  await sleep(2000)

  ;(client as Spawned).write('stop')
  await until('the client settled', 60, () => (lines(client as Spawned).includes('settled') ? true : undefined))
  const said = lines(client as Spawned)
  const record = JSON.parse((said.find((l) => l.startsWith('record ')) as string).slice(7)) as {
    made: number, done: number[], refused: Record<string, string>, writeMs: Record<string, number>, calls: Record<string, string>, callMs: Record<string, number>
  }
  const rows = JSON.parse((said.find((l) => l.startsWith('rows ')) as string).slice(5)) as Record<string, unknown>

  // What the record says.
  const problems: string[] = []
  for (const k of record.done) if (rows[`o:order-${k}`] !== amount(k)) problems.push(`order-${k} done but its total row is ${JSON.stringify(rows[`o:order-${k}`])}`)
  for (const key of Object.keys(rows)) {
    const m = /^([osb]):order-(\d+)$/.exec(key)
    if (m === null || Number(m[2]) > record.made) problems.push(`a row ${key} no order gives`)
  }
  const refusedWrites = Object.entries(record.refused)
  const callAnswers: Record<string, number> = {}
  for (const v of Object.values(record.calls)) callAnswers[v] = (callAnswers[v] ?? 0) + 1
  const failedCalls = Object.entries(record.calls).filter(([, v]) => !/^b\d+$/.test(v))
  const rollWrites = Object.entries(record.writeMs).filter(([k]) => Number(k) > madeAtRoll && Number(k) <= madeAtEnd).map(([, v]) => v)
  const rollCalls = Object.values(record.callMs)
  const slow = (xs: number[], ms: number): number => xs.filter((x) => x > ms).length
  const max = (xs: number[]): number => Math.round(Math.max(0, ...xs))
  // Which build derived each order.
  const byBuild: Record<string, number> = {}
  let firstB2 = Infinity, lastB1 = 0
  for (const [key, v] of Object.entries(rows)) {
    const m = /^b:order-(\d+)$/.exec(key)
    if (m === null) continue
    byBuild[`b${String(v)}`] = (byBuild[`b${String(v)}`] ?? 0) + 1
    const k = Number(m[1])
    if (v === 2) firstB2 = Math.min(firstB2, k)
    if (v === 1) lastB1 = Math.max(lastB1, k)
  }
  const totalsAgree: Record<string, string | undefined> = {}
  let sum = 0, count = 0
  for (const [key, v] of Object.entries(rows)) if (key.startsWith('o:')) { sum += Number(v); count++ }
  for (const n of [1, 2, 3]) {
    try { await until(`server ${n}'s total`, 15, () => (serverTotal(n) === `${sum} from ${count}` ? true : undefined)) } catch { problems.push(`server ${n}'s total is ${serverTotal(n) ?? 'none'}, not ${sum} from ${count}`) }
    totalsAgree[`server ${n}`] = serverTotal(n)
  }
  // The order in which builds derived, as runs: b1 x78, b2 x68, ...
  const runs: string[] = []
  let prev = '', len = 0
  for (let k = 1; k <= record.made; k++) {
    const b = rows[`b:order-${k}`]
    if (b === undefined) continue
    const s = `b${String(b)}`
    if (s === prev) { len++; continue }
    if (prev !== '') runs.push(`${prev} x${len}`)
    prev = s
    len = 1
  }
  if (prev !== '') runs.push(`${prev} x${len}`)
  const stops = await Promise.all([client as Spawned, ...[1, 2, 3].map((n) => servers.get(n) as Spawned)].map((c) => c.stop()))
  return {
    mode: kill ? 'SIGKILL' : 'Ctrl-C (no drain in slice 1)',
    gapMs: gap,
    order: steps.map((s) => s.server),
    steps,
    rollMs,
    writes: { made: record.made, done: record.done.length, refused: refusedWrites.length, refusedCodes: refusedWrites.map(([k, v]) => `${k}:${v}`).slice(0, 20) },
    writesDuringRoll: { count: rollWrites.length, maxMs: max(rollWrites), over1s: slow(rollWrites, 1000), over200ms: slow(rollWrites, 200) },
    calls: { made: Object.keys(record.calls).length, answers: callAnswers, failed: failedCalls.length, failedCodes: failedCalls.map(([k, v]) => `${k}:${v}`).slice(0, 20), maxMs: max(rollCalls), over1s: slow(rollCalls, 1000) },
    derivedBy: byBuild,
    derivedRuns: runs.join(', '),
    ordersBefore: { lastDerivedByBuild1: lastB1, firstDerivedByBuild2: firstB2 === Infinity ? null : firstB2, overlap: firstB2 < lastB1 },
    totals: totalsAgree,
    exits: stops,
    problems,
  }
}

try {
  const summary = await run()
  console.log(`summary ${JSON.stringify(summary)}`)
  if (out !== undefined) fs.writeFileSync(out, JSON.stringify(summary, null, 2) + '\n')
  fs.rmSync(root, { recursive: true, force: true })
  const w = summary['writes'] as { refused: number }
  const c = summary['calls'] as { failed: number }
  const p = summary['problems'] as string[]
  if (w.refused === 0 && c.failed === 0 && p.length === 0) console.log('ok roll')
  else console.log(`roll found: ${w.refused} writes refused, ${c.failed} calls failed, ${p.length} problems`)
} catch (e) {
  await Promise.allSettled([...(client === null ? [] : [client]), ...servers.values()].map((c) => c.stop()))
  console.log(`dirs kept in ${root}`)
  console.log(`FAIL roll: ${String((e as Error)?.message ?? e)}`)
  process.exitCode = 1
}
