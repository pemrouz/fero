// The first example's check (spec/SHELL.md 2.12, and "As built at H9" for its picks):
//
//   node examples/01/check.ts
//
// It starts the three servers and the client with fero.spawn, waits until the total counts,
// finds the leader of each group from what the servers print (their health, call 4), kills the
// leader of `orders`' group 0 with SIGKILL, and checks that:
//   - the total keeps counting within 10 s: every order up to 20 past the kill is in it or was
//     refused, and 20 more writes were answered `done` (a refused write is no count);
//   - every write the client saw answered is in the total exactly once;
//   - the killed server, started again on its dir, catches up: its total agrees.
// Then it stops all four with Ctrl-C, each of which must end cleanly, and prints `ok`. On a
// failure it prints `FAIL example 01: <why>`, keeps the servers' dirs, and ends with code 1.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../../server/index.ts'

/** The orders past the one made at the kill that must be in the total within 10 s: a second of writes. */
const ON_PAST_KILL = 20
const amount = (k: number): number => 1 + (k % 9)

// The sibling files, by this file's own ending: .ts here, .js in the packed install.
const ext = path.extname(import.meta.filename)
const file = (name: string): string => path.join(import.meta.dirname, name + ext)
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-example-01-'))
const began = Date.now()

class Failed extends Error {}
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
/** Waits for `f()` to give something, or fails: `what` not within `s` seconds. */
const until = async <T>(what: string, s: number, f: () => T | undefined): Promise<T> => {
  const end = Date.now() + s * 1000
  for (;;) {
    const v = f()
    if (v !== undefined) return v
    if (Date.now() > end) throw new Failed(`${what}: not within ${s} s`)
    await sleep(20)
  }
}
/** A child's whole lines so far. */
const lines = (c: Spawned): string[] => c.out.split('\n').slice(0, -1)
const secs = (ms: number): string => `${(ms / 1000).toFixed(1)} s`

const servers = new Map<number, Spawned>()
const startServer = (n: number): Spawned => {
  const s = fero.spawn(file('server'), [String(n), root])
  servers.set(n, s)
  return s
}
const upIn = (n: number): number | undefined => {
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^server \d up in (\d+) ms, pid \d+$/.exec(l)
    if (m !== null) return Number(m[1])
  }
  return undefined
}
/** Each server's latest line on each group: role, leader and term. */
const groupsOf = (n: number): Map<string, { leads: boolean, leader: number, term: number }> => {
  const out = new Map<string, { leads: boolean, leader: number, term: number }>()
  for (const l of lines(servers.get(n) as Spawned)) {
    const a = /^leads (\w+\/\d) \(term (\d+)\)$/.exec(l)
    const b = /^follows (\w+\/\d) \(leader (\d+), term (\d+)\)$/.exec(l)
    const c = /^no leader for (\w+\/\d) \(term (\d+)\)$/.exec(l)
    if (a !== null) out.set(a[1] as string, { leads: true, leader: n, term: Number(a[2]) })
    else if (b !== null) out.set(b[1] as string, { leads: false, leader: Number(b[2]), term: Number(b[3]) })
    else if (c !== null) out.set(c[1] as string, { leads: false, leader: 0, term: Number(c[2]) })
  }
  return out
}
/** The server that leads `group`: it says it leads in term T, and another says it follows it in T. */
const leaderOf = (group: string, live: readonly number[]): number | undefined => {
  for (const n of live) {
    const mine = groupsOf(n).get(group)
    if (mine?.leads !== true) continue
    if (live.some((m) => m !== n && groupsOf(m).get(group)?.leader === n && groupsOf(m).get(group)?.term === mine.term)) return n
  }
  return undefined
}
/** A server's last total line, as `<sum> from <count>`. */
const serverTotal = (n: number): string | undefined => {
  let last: string | undefined
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^total (\d+) from (\d+) orders$/.exec(l)
    if (m !== null) last = `${m[1]} from ${m[2]}`
  }
  return last
}

let client: Spawned | null = null
interface Counted { sum: number, count: number, made: number, allTo: number, done: number }
const counted = (): Counted | undefined => {
  let last: Counted | undefined
  for (const l of lines(client as Spawned)) {
    const m = /^total (\d+) from (\d+) orders; made (\d+); all to (\d+); done (\d+)$/.exec(l)
    if (m !== null) last = { sum: Number(m[1]), count: Number(m[2]), made: Number(m[3]), allTo: Number(m[4]), done: Number(m[5]) }
  }
  return last
}

const run = async (): Promise<string> => {
  // The three servers, each up.
  for (const n of [1, 2, 3]) startServer(n)
  for (const n of [1, 2, 3]) await until(`server ${n} up`, 30, () => upIn(n))

  // The client, and the total counting.
  client = fero.spawn(file('client'), [], { stdin: 'pipe' })
  await until('the total counting 20 orders', 30, () => ((counted()?.count ?? 0) >= 20 ? true : undefined))
  await sleep(2000)

  // Each group's leader, by what the servers print.
  const groups = ['orders/0', 'orders/1', 'totals/0', 'totals/1']
  const leaders = new Map<string, number>()
  for (const g of groups) leaders.set(g, await until(`the leader of ${g}`, 10, () => leaderOf(g, [1, 2, 3])))
  const victim = leaders.get('orders/0') as number

  // The kill.
  const atKillLine = counted() as Counted
  const atKill = atKillLine.made
  const killed = Date.now()
  ;(servers.get(victim) as Spawned).child.kill('SIGKILL')
  await (servers.get(victim) as Spawned).exited
  await until(`the total holding every order to ${atKill + ON_PAST_KILL}, and ${ON_PAST_KILL} more writes answered done, after server ${victim} was killed`, 10, () => { const c = counted(); return c !== undefined && c.allTo >= atKill + ON_PAST_KILL && c.done >= atKillLine.done + ON_PAST_KILL ? true : undefined })
  const countedOn = Date.now() - killed
  const others = [1, 2, 3].filter((n) => n !== victim)
  const after = await until('a leader of orders/0 again', 10, () => leaderOf('orders/0', others))

  // The killed server, started again on its own dir.
  startServer(victim)
  const up = await until(`server ${victim} up again`, 30, () => upIn(victim))
  await sleep(2000)

  // The end of the writing, and the client's record against the rows it reads.
  ;(client as Spawned).write('stop')
  await until('the client settled', 30, () => (lines(client as Spawned).includes('settled') ? true : undefined))
  const said = lines(client as Spawned)
  const record = JSON.parse((said.find((l) => l.startsWith('record ')) as string).slice(7)) as { made: number, done: number[], refused: Record<string, string> }
  const rows = JSON.parse((said.find((l) => l.startsWith('rows ')) as string).slice(5)) as Record<string, unknown>
  const final = /total (\d+) from (\d+) orders$/.exec(said.find((l) => l.startsWith('stopped: ')) as string)
  for (const k of record.done) {
    if (rows[`o:order-${k}`] !== amount(k)) throw new Failed(`order-${k} was answered done, but its row in the total is ${JSON.stringify(rows[`o:order-${k}`])}, not ${amount(k)}`)
    if (typeof rows[`s:order-${k}`] !== 'string') throw new Failed(`order-${k} was answered done, but the total has no record version for it`)
  }
  let sum = 0, count = 0
  for (const [key, v] of Object.entries(rows)) {
    const m = /^([os]):order-(\d+)$/.exec(key)
    const k = Number(m?.[2] ?? 0)
    if (m === null || k < 1 || k > record.made) throw new Failed(`the total has a row ${key}, which no order the client made gives`)
    if (m[1] === 's') {
      if (rows[`o:order-${k}`] === undefined) throw new Failed(`the total has ${key} with no o:order-${k}`)
      continue
    }
    if (v !== amount(k)) throw new Failed(`the total's ${key} is ${JSON.stringify(v)}, not ${amount(k)}`)
    sum += v
    count++
  }
  for (const [k, code] of Object.entries(record.refused)) {
    if (code !== 'unknown' && code !== 'timeout' && rows[`o:order-${k}`] !== undefined) throw new Failed(`order-${k} was refused ${code}, so not applied, but it is in the total`)
  }
  if (final === null || Number(final[1]) !== sum || Number(final[2]) !== count) throw new Failed(`the client printed a total of ${final?.[1]} from ${final?.[2]}, but its rows sum to ${sum} from ${count}`)
  const want = `${sum} from ${count}`
  for (const n of [1, 2, 3]) await until(`server ${n}'s total equal to the client's (${want}), last ${serverTotal(n) ?? 'none'}`, 30, () => (serverTotal(n) === want ? true : undefined))

  // Ctrl-C to all four: each stops cleanly.
  const stops = await Promise.all([client as Spawned, ...[1, 2, 3].map((n) => servers.get(n) as Spawned)].map((c) => c.stop()))
  const names = ['the client', 'server 1', 'server 2', 'server 3']
  stops.forEach((code, i) => { if (code !== 0) throw new Failed(`${names[i]} did not stop cleanly on Ctrl-C (exit code ${String(code)})`) })

  const refused = Object.keys(record.refused).length
  return [
    `example 01: ${record.made} orders, ${record.done.length} answered done, ${refused} refused; total ${sum} from ${count};`,
    `leaders ${groups.map((g) => `${g} ${leaders.get(g)}`).join(', ')}; server ${victim} killed at order ${atKill},`,
    `every order to ${atKill + ON_PAST_KILL} counted ${secs(countedOn)} later, orders/0 led by server ${after};`,
    `server ${victim} up again in ${up} ms and agrees; all four stopped cleanly; ${secs(Date.now() - began)}`,
  ].join(' ')
}

try {
  console.log(await run())
  fs.rmSync(root, { recursive: true, force: true })
  console.log('ok')
} catch (e) {
  const why = e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)
  await Promise.allSettled([...(client === null ? [] : [client]), ...servers.values()].map((c) => c.stop()))
  console.log(`servers' dirs kept in ${root}`)
  console.log(`FAIL example 01: ${why}`)
  process.exitCode = 1
}
