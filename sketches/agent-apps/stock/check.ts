// The shop's check, end to end:
//
//   node check.ts [<scratch folder>]        (default: a new folder under the system's tmp)
//
// It writes an actions file (seeded, so the same each run), then:
//   run A: 3 servers, the shop running the actions, workers w1 and w2. When w1 is working a job,
//     it kills w1 with SIGKILL and starts w3. When the shop has answered 30 actions, it kills the
//     leader of `items` group 0 with SIGKILL and starts it again on its dir. It waits until the
//     shop is done and every job is done, and checks the promises:
//       1. no stock below zero; each item's end stock = its start minus its accepted orders; the
//          answers are the ones a one-at-a-time model of the shop gives;
//       2. every accepted order has exactly one job, every job is done, and done once: no two
//          `done` lines for one job, and the job w1 held when killed was done by another worker;
//       3. the low-stock list is exactly the items whose stock is under LOW;
//       4. all of this after the leader's kill and restart.
//   run B (the replay): a fresh cluster, the same actions file, two workers and no kills. Its
//     answers must equal run A's line for line, and its end state (items, low, the jobs and what
//     each is) run A's.
// It ends `ok` or `FAIL <why>` (exit code 1). The servers' dirs stay in the scratch folder for
// trace and the viewer.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../../../server/index.ts'
import { LOW } from './shared.ts'

const here = import.meta.dirname
const root = process.argv[2] ?? fs.mkdtempSync(path.join(os.tmpdir(), 'stock-check-'))
fs.rmSync(root, { recursive: true, force: true })
fs.mkdirSync(root, { recursive: true })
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
const has = (c: Spawned, re: RegExp): RegExpExecArray | undefined => {
  for (const l of lines(c)) { const m = re.exec(l); if (m !== null) return m }
  return undefined
}

// The actions: six items, then 100 orders, from a seeded draw.
let seed = 20261220
const rand = (n: number): number => { seed = (seed * 1103515245 + 12345) % 2147483648; return (seed >>> 16) % n }
const ITEMS = ['apple', 'pear', 'plum', 'fig', 'kiwi', 'lime']
const actions: any[] = ITEMS.map((item) => ({ op: 'seed', item, stock: 20 + rand(40) }))
for (let k = 1; k <= 100; k++) actions.push({ op: 'order', order: `o${k}`, item: ITEMS[rand(ITEMS.length)], qty: 1 + rand(4) })
const actionsFile = path.join(root, 'actions.jsonl')
fs.writeFileSync(actionsFile, actions.map((a) => JSON.stringify(a)).join('\n') + '\n')

// The model: the shop runs one action at a time, so each answer is known in advance.
const model = (): { answers: string[], stock: Record<string, number>, start: Record<string, number> } => {
  const stock: Record<string, number> = {}
  const start: Record<string, number> = {}
  const answers: string[] = []
  for (const a of actions) {
    if (a.op === 'seed') { stock[a.item] = a.stock; start[a.item] = a.stock; answers.push(JSON.stringify({ op: 'seed', item: a.item, ok: true })); continue }
    if ((stock[a.item] as number) >= a.qty) {
      stock[a.item] = (stock[a.item] as number) - a.qty
      answers.push(JSON.stringify({ op: 'order', order: a.order, ok: true, stock: stock[a.item] }))
    } else answers.push(JSON.stringify({ op: 'order', order: a.order, ok: false, why: 'out of stock' }))
  }
  return { answers, stock, start }
}
const want = model()

interface Run {
  name: string
  dirs: string
  servers: Map<number, Spawned>
  clients: Map<string, Spawned>
}
const all: Run[] = []
const startServer = (r: Run, n: number): Spawned => {
  const s = fero.spawn(path.join(here, 'server.ts'), [String(n), r.dirs])
  r.servers.set(n, s)
  return s
}
const startClient = (r: Run, name: string, file: string, args: string[]): Spawned => {
  const c = fero.spawn(path.join(here, file), args, { stdin: 'pipe' })
  r.clients.set(name, c)
  return c
}
/** Each server's latest view of each group: who leads it, in which term. */
const groupsOf = (s: Spawned, n: number): Map<string, { leads: boolean, leader: number, term: number }> => {
  const out = new Map<string, { leads: boolean, leader: number, term: number }>()
  for (const l of lines(s)) {
    const a = /^leads (\w+\/\d) \(term (\d+)\)$/.exec(l)
    const b = /^follows (\w+\/\d) \(leader (\d+), term (\d+)\)$/.exec(l)
    if (a !== null) out.set(a[1] as string, { leads: true, leader: n, term: Number(a[2]) })
    else if (b !== null) out.set(b[1] as string, { leads: false, leader: Number(b[2]), term: Number(b[3]) })
  }
  return out
}
const leaderOf = (r: Run, group: string): number | undefined => {
  for (const [n, s] of r.servers) {
    const mine = groupsOf(s, n).get(group)
    if (mine?.leads !== true) continue
    if ([...r.servers].some(([m, t]) => m !== n && groupsOf(t, m).get(group)?.leader === n && groupsOf(t, m).get(group)?.term === mine.term)) return n
  }
  return undefined
}
/** The shop's state, by a `dump` typed into it. */
let dumps = 0
const dump = async (shop: Spawned): Promise<any> => {
  const file = path.join(root, `dump-${++dumps}.json`)
  shop.write(`dump ${file}`)
  await until('the shop\'s state', 10, () => (lines(shop).includes(`dumped ${file}`) ? true : undefined))
  const st = JSON.parse(fs.readFileSync(file, 'utf8'))
  fs.rmSync(file)
  return st
}
/** Waits until every accepted order's job is done, and gives the state then. */
const settled = async (shop: Spawned, accepted: Set<string>, s: number): Promise<any> => {
  const end = Date.now() + s * 1000
  for (;;) {
    const st = await dump(shop)
    const open = [...accepted].filter((o) => st.jobs[o]?.done === undefined)
    if (open.length === 0) return st
    if (Date.now() > end) throw new Failed(`jobs not done within ${s} s: ${open.join(' ')}`)
    await sleep(500)
  }
}
/** Each `done <job>` line of every worker, counted. */
const doneLines = (r: Run): Map<string, string[]> => {
  const out = new Map<string, string[]>()
  for (const [name, c] of r.clients) {
    if (!name.startsWith('w')) continue
    for (const l of lines(c)) {
      const m = /^done (\S+)$/.exec(l)
      if (m !== null) out.set(m[1] as string, [...(out.get(m[1] as string) ?? []), name])
    }
  }
  return out
}

/** Promises 1 to 3 on one run's answers and end state. */
const promises = (r: Run, answersFile: string, st: any, killed: string | null, killedJob: string | null): string => {
  const got = fs.readFileSync(answersFile, 'utf8').split('\n').filter((l) => l !== '')
  if (got.length !== want.answers.length) throw new Failed(`${r.name}: ${got.length} answers, not ${want.answers.length}`)
  got.forEach((l, i) => { if (l !== want.answers[i]) throw new Failed(`${r.name}: answer ${i + 1} is ${l}, the model says ${want.answers[i]}`) })
  const accepted = new Map<string, { item: string, qty: number }>()
  for (const [i, l] of got.entries()) {
    const a = JSON.parse(l)
    if (a.op === 'order' && a.ok === true) accepted.set(a.order, { item: actions[i].item, qty: actions[i].qty })
    if (typeof a.stock === 'number' && a.stock < 0) throw new Failed(`${r.name}: ${a.order} answered stock ${a.stock}`)
  }
  // 1. Stock.
  for (const item of ITEMS) {
    const row = st.items[item]
    if (row === undefined) throw new Failed(`${r.name}: no row for ${item}`)
    if (row.stock < 0) throw new Failed(`${r.name}: ${item}'s stock is ${row.stock}`)
    const mine = [...accepted].filter(([, a]) => a.item === item)
    const taken = mine.reduce((s, [, a]) => s + a.qty, 0)
    if (row.stock !== (want.start[item] as number) - taken) throw new Failed(`${r.name}: ${item}'s stock is ${row.stock}, but ${want.start[item]} minus its accepted orders is ${(want.start[item] as number) - taken}`)
    const keys = Object.keys(row.taken).sort()
    const ours = mine.map(([o]) => o).sort()
    if (JSON.stringify(keys) !== JSON.stringify(ours)) throw new Failed(`${r.name}: ${item} took ${keys.join(' ')}, but the accepted orders are ${ours.join(' ')}`)
  }
  // 2. Jobs.
  const jobKeys = Object.keys(st.jobs).sort()
  const acceptedKeys = [...accepted.keys()].sort()
  if (JSON.stringify(jobKeys) !== JSON.stringify(acceptedKeys)) throw new Failed(`${r.name}: jobs ${jobKeys.join(' ')} are not the accepted orders ${acceptedKeys.join(' ')}`)
  const done = doneLines(r)
  for (const [o, a] of accepted) {
    const job = st.jobs[o]
    if (job.what?.item !== a.item || job.what?.qty !== a.qty) throw new Failed(`${r.name}: job ${o} is ${JSON.stringify(job.what)}, not ${JSON.stringify(a)}`)
    if (job.done === undefined) throw new Failed(`${r.name}: job ${o} is not done`)
    const by = done.get(o) ?? []
    if (by.length > 1) throw new Failed(`${r.name}: job ${o} was marked done by ${by.join(' and ')}`)
    if (by.length === 0 && job.done.by !== killed) throw new Failed(`${r.name}: job ${o} is done by ${job.done.by}, which never said so`)
    if (by.length === 1 && by[0] !== job.done.by) throw new Failed(`${r.name}: ${by[0]} said it did ${o}, but the row says ${job.done.by}`)
  }
  if (killedJob !== null) {
    const job = st.jobs[killedJob]
    if (job?.done === undefined || job.done.by === killed) throw new Failed(`${r.name}: the job ${killed} held when killed, ${killedJob}, was not done by another worker: ${JSON.stringify(job)}`)
  }
  // 3. The low-stock list.
  const lowWant: Record<string, number> = {}
  for (const item of ITEMS) if (st.items[item].stock < LOW) lowWant[item] = st.items[item].stock
  const sorted = (o: Record<string, unknown>): string => JSON.stringify(Object.fromEntries(Object.entries(o).sort()))
  if (sorted(st.low) !== sorted(lowWant)) throw new Failed(`${r.name}: the low-stock list is ${sorted(st.low)}, not ${sorted(lowWant)}`)
  return `${accepted.size} accepted, ${got.length - ITEMS.length - accepted.size} refused, ${accepted.size} jobs done once, low ${Object.keys(lowWant).length} items`
}

const startCluster = async (name: string): Promise<Run> => {
  const r: Run = { name, dirs: path.join(root, name), servers: new Map(), clients: new Map() }
  all.push(r)
  for (const n of [1, 2, 3]) startServer(r, n)
  for (const n of [1, 2, 3]) await until(`${name}: server ${n} ready`, 30, () => (has(r.servers.get(n) as Spawned, /^ready$/) ? true : undefined))
  return r
}
const stopRun = async (r: Run): Promise<void> => {
  const codes = await Promise.all([...r.clients.values(), ...r.servers.values()].map((c) => c.stop()))
  const names = [...r.clients.keys(), ...[...r.servers.keys()].map((n) => `server ${n}`)]
  codes.forEach((code, i) => { if (code !== 0 && code !== null) console.log(`note: ${r.name} ${names[i]} stopped with code ${code}`) })
}

const runA = async (): Promise<string> => {
  const r = await startCluster('a')
  const answers = path.join(root, 'a-answers.jsonl')
  const shop = startClient(r, 'shop', 'shop.ts', [actionsFile, answers, '40'])
  const w1 = startClient(r, 'w1', 'worker.ts', ['w1'])
  startClient(r, 'w2', 'worker.ts', ['w2'])

  // Kill w1 while it works a job.
  const working = await until('w1 working a job', 30, () => has(w1, /^working (\S+)$/))
  const killedJob = working[1] as string
  w1.child.kill('SIGKILL')
  await w1.exited
  startClient(r, 'w3', 'worker.ts', ['w3'])

  // Kill the leader of items/0 once 30 actions are answered, and start it again.
  await until('the shop answering 30 actions', 30, () => has(shop, /^answered 30$/))
  const victim = await until('the leader of items/0', 10, () => leaderOf(r, 'items/0'))
  const led = [...groupsOf(r.servers.get(victim) as Spawned, victim)].filter(([, g]) => g.leads).map(([k]) => k)
  const v = r.servers.get(victim) as Spawned
  v.child.kill('SIGKILL')
  await v.exited
  const killedAt = Date.now()
  startServer(r, victim)
  await until(`server ${victim} ready again`, 40, () => (has(r.servers.get(victim) as Spawned, /^ready$/) ? true : undefined))
  const backIn = Date.now() - killedAt

  // Mid-run, the low-stock list tracks the stock: some picture, within a second, agrees.
  await until('the shop answering 70 actions', 60, () => has(shop, /^answered 70$/))
  let agreed = false
  for (let i = 0; i < 10 && !agreed; i++) {
    const mid = await dump(shop)
    const lowWant = Object.fromEntries(Object.entries(mid.items).filter(([, v]: [string, any]) => v.stock < LOW).map(([k, v]: [string, any]) => [k, v.stock]).sort())
    agreed = JSON.stringify(lowWant) === JSON.stringify(Object.fromEntries(Object.entries(mid.low).sort()))
    if (!agreed) await sleep(100)
  }
  if (!agreed) throw new Failed('mid-run, the low-stock list never agreed with the stock within a second')

  await until('the shop done', 60, () => has(shop, /^shop done \d+$/))
  const accepted = new Set(fs.readFileSync(answers, 'utf8').split('\n').filter((l) => l !== '').map((l) => JSON.parse(l)).filter((a) => a.op === 'order' && a.ok).map((a) => a.order as string))
  const st = await settled(shop, accepted, 30)
  await sleep(300)
  const said = promises(r, answers, await dump(shop), 'w1', killedJob)
  fs.writeFileSync(path.join(root, 'a-state.json'), JSON.stringify(st))
  const retries = lines(shop).filter((l) => l.startsWith('retry ') || l.startsWith('order ')).length
  await stopRun(r)
  return `run A: ${said}; w1 killed on ${killedJob}; server ${victim} (leading ${led.join(' ')}) killed and ready again in ${(backIn / 1000).toFixed(1)} s; ${retries} shop retries`
}

const runB = async (): Promise<string> => {
  const r = await startCluster('b')
  const answers = path.join(root, 'b-answers.jsonl')
  const shop = startClient(r, 'shop', 'shop.ts', [actionsFile, answers, '0'])
  startClient(r, 'w1', 'worker.ts', ['w1'])
  startClient(r, 'w2', 'worker.ts', ['w2'])
  await until('the shop done', 60, () => has(shop, /^shop done \d+$/))
  const accepted = new Set(fs.readFileSync(answers, 'utf8').split('\n').filter((l) => l !== '').map((l) => JSON.parse(l)).filter((a) => a.op === 'order' && a.ok).map((a) => a.order as string))
  await settled(shop, accepted, 30)
  await sleep(300)
  const st = await dump(shop)
  promises(r, answers, st, null, null)
  // The replay: the same answers, and the same end state, but who did each job.
  if (fs.readFileSync(answers, 'utf8') !== fs.readFileSync(path.join(root, 'a-answers.jsonl'), 'utf8')) throw new Failed('the replay\'s answers differ from run A\'s')
  const a = JSON.parse(fs.readFileSync(path.join(root, 'a-state.json'), 'utf8'))
  const shape = (s: any): string => JSON.stringify({
    items: Object.fromEntries(Object.entries(s.items).sort().map(([k, v]: [string, any]) => [k, { stock: v.stock, taken: Object.fromEntries(Object.entries(v.taken).sort()) }])),
    low: Object.fromEntries(Object.entries(s.low).sort()),
    jobs: Object.fromEntries(Object.entries(s.jobs).sort().map(([k, v]: [string, any]) => [k, { what: v.what, done: v.done !== undefined }])),
  })
  if (shape(st) !== shape(a)) throw new Failed(`the replay's end state differs from run A's:\n A ${shape(a)}\n B ${shape(st)}`)
  await stopRun(r)
  return `run B (replay): ${accepted.size} accepted; answers and end state equal run A's`
}

try {
  console.log(await runA())
  console.log(await runB())
  console.log(`${((Date.now() - began) / 1000).toFixed(1)} s; dirs in ${root}`)
  console.log('ok')
} catch (e) {
  const why = e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)
  await Promise.allSettled(all.flatMap((r) => [...r.clients.values(), ...r.servers.values()]).map((c) => c.stop()))
  console.log(`dirs kept in ${root}`)
  console.log(`FAIL ${why}`)
  process.exitCode = 1
}
