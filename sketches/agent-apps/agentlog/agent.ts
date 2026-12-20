// A fake agent: it follows a script of actions (one JSON line each) and writes each action's
// answer to another file (one JSON line each). No model: the script says which tool it "called"
// and what came back.
//
//   node agent.ts <actions.jsonl> <answers.jsonl> [pace-ms]
//
// It prints `progress <run> logged <n> lost <k>` now and then, and at the end
//   finished <json: { run, logged: [seq...], remembered: [id...], lost, retries }>
// `logged` is every call it was told was logged (its write was answered done).
import fs from 'node:fs'
import { FeroError, fero } from '../../../server/index.ts'
import { HOSTS, PROJECT, seqName } from './shared.ts'

const [actionsFile, answersFile, paceArg] = process.argv.slice(2)
if (actionsFile === undefined || answersFile === undefined) {
  console.error('usage: node agent.ts <actions.jsonl> <answers.jsonl> [pace-ms]')
  process.exit(2)
}
const PACE = Number(paceArg ?? 40)
const actions = fs.readFileSync(actionsFile, 'utf8').split('\n').filter((l) => l.trim() !== '').map((l) => JSON.parse(l))

const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const link = await fero.connect(PROJECT)
process.on('SIGINT', () => { link.close(); process.exit(0) })
const runs = await fero('runs', { hosts: HOSTS })
const summary = await fero('summary', { hosts: HOSTS })
const memory = await fero('memory', { hosts: HOSTS })
const memv = await fero('memv', { hosts: HOSTS })

// Live pictures: memv for facts with their versions, summary for the run's summary.
let facts: Record<string, any> = {}
let sums: Record<string, any> = {}
const liveFacts = (memv.data as any).connect((v: Record<string, any>) => { facts = v })
const liveSums = (summary.data as any).connect((v: Record<string, any>) => { sums = v })

const until = async (what: string, s: number, f: () => boolean): Promise<void> => {
  const end = Date.now() + s * 1000
  while (!f()) {
    if (Date.now() > end) throw new Error(`${what}: not within ${s} s`)
    await sleep(10)
  }
}

/** Retries a write that may not have landed (unknown, timeout, a failover) until it is answered. */
const OK_AGAIN = new Set(['unknown', 'timeout', 'wrong-cluster', 'lapsed', 'destroyed', 'no-leader'])
let retries = 0
const retry = async <T>(f: () => Promise<T>): Promise<T> => {
  const end = Date.now() + 25_000
  for (;;) {
    try { return await f() } catch (e) {
      if (!(e instanceof FeroError) || Date.now() > end || (e.outcome !== 'unknown' && !OK_AGAIN.has(e.code))) throw e
      retries++
      await sleep(100)
    }
  }
}

let run = ''
let agent = ''
const logged: number[] = []
const remembered: string[] = []
let lost = 0

/** Read-modify-write on one fact, guarded by the version read from memv. */
const remember = async (fact: string, id: string, think: number): Promise<any> => {
  const end = Date.now() + 25_000
  for (;;) {
    const cur = facts[fact]
    if (think > 0) await sleep(think)   // the agent "thinks" between its read and its write
    const live = cur !== undefined && cur.gone !== true
    if (live && (cur.ops as string[]).includes(id)) {   // an `unknown` that had landed: done, once
      remembered.push(id)
      return { fact, value: cur.value }
    }
    const next = { value: (live ? cur.value : 0) + 1, ops: [...(live ? cur.ops : []), id].slice(-200), by: agent }
    const version = cur === undefined ? '10' : cur.v
    try {
      await memory.set([fact], next, { if: { version } })
      remembered.push(id)
      // Wait for the mirror to show it, so the next read starts from here.
      await until(`memv showing ${id}`, 10, () => (facts[fact]?.ops ?? []).includes(id))
      return { fact, value: next.value }
    } catch (e) {
      if (Date.now() > end) throw e
      if (e instanceof FeroError && e.code === 'conflict') {
        // We lost the race: someone wrote since our read. Wait for the mirror to move, then again.
        lost++
        const now = (e as any).current as string
        await until(`memv at ${now}`, 10, () => facts[fact]?.v === now || (facts[fact] !== undefined && facts[fact].v !== version)).catch(() => {})
        continue
      }
      if (e instanceof FeroError && (e.outcome === 'unknown' || OK_AGAIN.has(e.code))) {
        retries++
        await sleep(200)
        continue
      }
      throw e
    }
  }
}

const answer = async (a: any): Promise<any> => {
  switch (a.op) {
    case 'start':
      run = a.run
      agent = a.agent
      await retry(() => runs.set([run], { agent: a.agent, team: a.team, calls: {} }))
      return { started: run }
    case 'call':
      await retry(() => runs.set([run, 'calls', seqName(a.seq)], { tool: a.tool, input: a.input, output: a.output, at: a.seq }))
      logged.push(a.seq)
      return { logged: a.seq }
    case 'remember':
      return await remember(a.fact, a.id, a.think ?? 0)
    case 'recall': {
      const f = facts[a.fact]
      return f === undefined || f.gone === true ? { fact: a.fact, none: true } : { fact: a.fact, value: f.value }
    }
    case 'forget': {
      for (;;) {
        const cur = facts[a.fact]
        if (cur === undefined || cur.gone === true) return { fact: a.fact, none: true }
        try {
          await memory.remove([a.fact], { if: { version: cur.v } })
          await until(`memv showing ${a.fact} gone`, 10, () => facts[a.fact]?.gone === true)
          return { fact: a.fact, forgot: true }
        } catch (e) {
          if (e instanceof FeroError && e.code === 'conflict') { lost++; await sleep(50); continue }
          if (e instanceof FeroError && (e.outcome === 'unknown' || OK_AGAIN.has(e.code))) { retries++; await sleep(200); continue }
          throw e
        }
      }
    }
    case 'summary': {
      const mine = (): any[] => Object.values(sums).filter((r: any) => r.run === run)
      await until(`the summary covering ${logged.length} calls of ${run}`, 20, () => mine().length >= logged.length)
      const rs = mine()
      return { run, calls: rs.length, tools: [...new Set(rs.map((r) => r.tool))].sort(), errors: rs.reduce((s, r) => s + r.err, 0) }
    }
    case 'end':
      await retry(() => runs.set([run, 'ended'], true))
      return { ended: run }
  }
  throw new Error(`unknown action ${JSON.stringify(a)}`)
}

await liveFacts.ready
await liveSums.ready
const out = fs.openSync(answersFile, 'w')
// A watchdog. It also keeps the process alive: when a leader dies, a write's promise can stay
// open with nothing else holding Node's event loop, and Node then exits (code 13) mid-await.
let current = { i: -1, since: Date.now(), said: false }
setInterval(() => {
  if (!current.said && Date.now() - current.since > 5000) {
    current.said = true
    console.log(`stuck at action ${current.i} (${actions[current.i]?.op}) for 5 s`)
  }
}, 500)
for (const [i, a] of actions.entries()) {
  let ans: any
  current = { i, since: Date.now(), said: false }
  try { ans = await answer(a) } catch (e) {
    ans = { failed: e instanceof FeroError ? e.code : String((e as Error).message ?? e) }
  }
  fs.writeSync(out, JSON.stringify({ i, op: a.op, answer: ans }) + '\n')
  if (a.op === 'call' && a.seq % 10 === 0) console.log(`progress ${run} logged ${logged.length} lost ${lost}`)
  if (PACE > 0) await sleep(PACE)
}
fs.closeSync(out)
console.log(`finished ${JSON.stringify({ run, logged, remembered, lost, retries })}`)
link.close()
process.exit(0)
