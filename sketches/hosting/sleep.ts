// SKETCH, throwaway (card 0021, question 4, sketch 3). Nothing here is a promise or an API.
//
// A quiet project put to sleep and woken again, by hand, with what v5 has today (slice 1):
//
//   node sketches/hosting/sleep.ts [--quiet <ms>] [--out <file>]
//
// 1. Three servers and a client that makes 40 orders, then stops writing and leaves.
// 2. The host's quiet watch: no server's applied index moves for --quiet ms (3,000 unless
//    given). Slice 1 has no quiet groups (the healing stage's 2.9), so the watch reads what
//    the servers print. Meanwhile it reads each idle server's CPU time from /proc.
// 3. Sleep: Ctrl-C to each server. What is left is three dirs on disk; their size is read.
// 4. Wake: a stand-in front door listens on the three ports. A new client starts and makes 20
//    more orders. At the door's first connection the door starts the three servers. With
//    `--door hand` (the first form tried) the door then closes its ports and the servers take
//    them. With `--door proxy` (the default) the servers listen on ports of their own, 10 up,
//    and the door holds each client's connection until every server has opened its resources,
//    then pipes it through. The client's first `done` is timed from its start.
// 5. The client stops and settles; the total must hold all 60 orders, the 40 from before the
//    sleep among them.
//
// Then the same wake with the servers started before the client (a cold start, no door), for
// a baseline. It prints a summary and ends `ok sleep`, or `sleep found: <what>`.
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { execFileSync } from 'node:child_process'
import { fero, type Spawned } from '../../server/index.ts'

const args = process.argv.slice(2)
const opt = (name: string): string | undefined => { const i = args.indexOf(name); return i < 0 ? undefined : args[i + 1] }
const QUIET_MS = Number(opt('--quiet') ?? 3000)
const out = opt('--out')
const BASE = 47301
const PORTS = [BASE, BASE + 1, BASE + 2]
const doorMode = opt('--door') ?? 'proxy'
/** Where the servers listen: the public ports by hand, 10 up behind the proxy. */
const INNER = doorMode === 'proxy' ? BASE + 10 : BASE
const here = import.meta.dirname
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'sketch-sleep-'))
const t0 = Date.now()
const at = (): string => `${((Date.now() - t0) / 1000).toFixed(1)} s`
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const until = async <T>(what: string, s: number, f: () => T | undefined): Promise<T> => {
  const end = Date.now() + s * 1000
  for (;;) {
    const v = f()
    if (v !== undefined) return v
    if (Date.now() > end) throw new Error(`${what}: not within ${s} s`)
    await sleep(10)
  }
}
const lines = (c: Spawned): string[] => c.out.split('\n').slice(0, -1)
const amount = (k: number): number => 1 + (k % 9)

let servers = new Map<number, Spawned>()
const startServers = (): void => {
  servers = new Map()
  for (const n of [1, 2, 3]) servers.set(n, fero.spawn(path.join(here, 'server.ts'), [String(n), root, '1', String(INNER)]))
}
const openIn = (n: number): number | undefined => {
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^server \d open in (\d+) ms/.exec(l)
    if (m !== null) return Number(m[1])
  }
  return undefined
}
const upIn = (n: number): number | undefined => {
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^server \d build \d+ up in (\d+) ms/.exec(l)
    if (m !== null) return Number(m[1])
  }
  return undefined
}
const lastApplied = (n: number): number => {
  let v = -1
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^applied (\d+)$/.exec(l)
    if (m !== null) v = Number(m[1])
  }
  return v
}
const ticksOf = (file: string): number => {
  const f = fs.readFileSync(file, 'utf8').split(') ')[1]?.split(' ') ?? []
  return Number(f[11]) + Number(f[12])
}
const ticks = (pid: number): number => ticksOf(`/proc/${pid}/stat`)
/** Each thread's CPU ticks by its name, summed over threads of one name. */
const threadTicks = (pid: number): Record<string, number> => {
  const out: Record<string, number> = {}
  for (const t of fs.readdirSync(`/proc/${pid}/task`)) {
    try {
      const name = fs.readFileSync(`/proc/${pid}/task/${t}/comm`, 'utf8').trim()
      out[name] = (out[name] ?? 0) + ticksOf(`/proc/${pid}/task/${t}/stat`)
    } catch { /* ended */ }
  }
  return out
}
const GROUPS = ['orders/0', 'orders/1', 'totals/0', 'totals/1']
/** Whether every group has a leader that a server says it leads. */
const allLed = (): boolean => GROUPS.every((g) => [1, 2, 3].some((n) => lines(servers.get(n) as Spawned).some((l) => l === `leads ${g} (term ${l.split('term ')[1]?.slice(0, -1)})`)))
const HZ = 100

let client: Spawned | null = null
const firstDone = (c: Spawned): { sinceStart: number, took: number } | undefined => {
  for (const l of lines(c)) {
    const m = /^first done (\d+) ms after start, took (\d+) ms$/.exec(l)
    if (m !== null) return { sinceStart: Number(m[1]), took: Number(m[2]) }
  }
  return undefined
}
const counted = (c: Spawned): { count: number, done: number } | undefined => {
  let last: { count: number, done: number } | undefined
  for (const l of lines(c)) {
    const m = /^total \d+ from (\d+) orders; made \d+; all to \d+; done (\d+)/.exec(l)
    if (m !== null) last = { count: Number(m[1]), done: Number(m[2]) }
  }
  return last
}
const settle = async (c: Spawned): Promise<{ record: { made: number, done: number[], refused: Record<string, string>, calls: Record<string, string> }, rows: Record<string, unknown> }> => {
  c.write('stop')
  await until('the client settled', 60, () => (lines(c).includes('settled') ? true : undefined))
  const said = lines(c)
  const record = JSON.parse((said.find((l) => l.startsWith('record ')) as string).slice(7))
  const rows = JSON.parse((said.find((l) => l.startsWith('rows ')) as string).slice(5))
  await c.stop()
  return { record, rows }
}
const orderRows = (rows: Record<string, unknown>): number[] => Object.keys(rows).filter((k) => k.startsWith('o:order-')).map((k) => Number(k.slice(8))).sort((a, b) => a - b)

/** A front door standing in for a host's: it holds the ports while the project sleeps, and wakes it at the first dial. */
const door = async (): Promise<{ woke: Promise<number>, closed: Promise<void> }> => {
  const listeners: net.Server[] = []
  let wake: (t: number) => void = () => {}
  const woke = new Promise<number>((ok) => { wake = ok })
  let closedOk: () => void = () => {}
  const closed = new Promise<void>((ok) => { closedOk = ok })
  let fired = false
  for (const port of PORTS) {
    const s = net.createServer((sock) => {
      sock.destroy()
      if (fired) return
      fired = true
      wake(Date.now())
      let left = listeners.length
      for (const l of listeners) l.close(() => { if (--left === 0) closedOk() })
    })
    await new Promise<void>((ok, no) => { s.once('error', no); s.listen(port, '127.0.0.1', () => ok()) })
    listeners.push(s)
  }
  return { woke, closed }
}

/**
 * A front door that proxies: it listens on the public ports for good. At the first connection
 * while the project sleeps it calls `wake`, holds every connection until `ready` resolves, then
 * pipes each to its server's own port.
 */
const proxy = async (wake: () => Promise<void>): Promise<{ close: () => void, woke: () => number | null, asleep: () => void }> => {
  let ready: Promise<void> | null = null
  let wokeAt: number | null = null
  const socks = new Set<net.Socket>()
  const listeners: net.Server[] = []
  for (const [i, port] of PORTS.entries()) {
    const s = net.createServer((sock) => {
      socks.add(sock)
      sock.on('close', () => socks.delete(sock))
      sock.on('error', () => {})
      sock.pause()
      if (ready === null) {
        wokeAt = Date.now()
        ready = wake()
      }
      void ready.then(() => {
        const inner = net.connect(INNER + i, '127.0.0.1')
        inner.on('error', () => sock.destroy())
        sock.on('close', () => inner.destroy())
        inner.on('close', () => sock.destroy())
        sock.pipe(inner)
        inner.pipe(sock)
        sock.resume()
      })
    })
    await new Promise<void>((ok, no) => { s.once('error', no); s.listen(port, '127.0.0.1', () => ok()) })
    listeners.push(s)
  }
  return {
    close: () => { for (const l of listeners) l.close(); for (const x of socks) x.destroy() },
    woke: () => wokeAt,
    asleep: () => { ready = null; wokeAt = null },
  }
}

const run = async (): Promise<Record<string, unknown>> => {
  if (doorMode === 'proxy') return runProxy()
  const problems: string[] = []
  // 1. The project's first life: 40 orders.
  startServers()
  for (const n of [1, 2, 3]) await until(`server ${n} up`, 30, () => upIn(n))
  client = fero.spawn(path.join(here, 'client.ts'), [String(BASE), '40', '1'], { stdin: 'pipe' })
  await until('40 orders done and counted', 30, () => { const c = counted(client as Spawned); return c !== undefined && c.done >= 40 && c.count >= 40 ? true : undefined })
  const first = await settle(client)
  const lastWrite = Date.now()
  console.log(`${at()} 40 orders written; the client has left`)

  // 2. The quiet watch, and the idle cost.
  const pids = [1, 2, 3].map((n) => (servers.get(n) as Spawned).pid)
  let seen = [1, 2, 3].map(lastApplied)
  let still = Date.now()
  await until('the project quiet', 60, () => {
    const now = [1, 2, 3].map(lastApplied)
    if (now.some((v, i) => v !== seen[i])) { seen = now; still = Date.now() }
    return Date.now() - still >= QUIET_MS ? true : undefined
  })
  const quietAfter = Date.now() - lastWrite
  const c0 = pids.map(ticks)
  const th0 = pids.map(threadTicks)
  const w0 = Date.now()
  await sleep(10_000)
  const secs = (Date.now() - w0) / 1000
  const idleCpu = pids.map((p, i) => ((ticks(p) - (c0[i] as number)) / HZ) / secs)
  const th1 = pids.map(threadTicks)
  const byThread: Record<string, number> = {}
  th1.forEach((t, i) => { for (const [k, v] of Object.entries(t)) byThread[k] = (byThread[k] ?? 0) + (v - ((th0[i] as Record<string, number>)[k] ?? 0)) / HZ / secs / 3 })
  for (const k of Object.keys(byThread)) { if ((byThread[k] as number) < 0.0005) delete byThread[k]; else byThread[k] = Number((byThread[k] as number).toFixed(4)) }
  console.log(`${at()} idle CPU a server by thread: ${JSON.stringify(byThread)}`)
  console.log(`${at()} quiet ${quietAfter} ms after the last write; idle CPU a server ${idleCpu.map((x) => `${(x * 100).toFixed(1)} %`).join(', ')}`)

  // 3. Sleep.
  const s0 = Date.now()
  const stopCodes = await Promise.all([1, 2, 3].map((n) => (servers.get(n) as Spawned).stop()))
  const sleepMs = Date.now() - s0
  const bytes = Number(execFileSync('du', ['-sb', root], { encoding: 'utf8' }).split('\t')[0])
  const files = Number(execFileSync('sh', ['-c', `find ${root} -type f | wc -l`], { encoding: 'utf8' }).trim())
  console.log(`${at()} asleep: stopped in ${sleepMs} ms (exits ${stopCodes.join(', ')}); ${bytes} bytes in ${files} files on disk`)
  if (stopCodes.some((c) => c !== 0)) problems.push(`a server did not stop cleanly to sleep: ${stopCodes.join(', ')}`)

  // 4. Wake by the door.
  const d = await door()
  await sleep(1000)
  const c1 = Date.now()
  client = fero.spawn(path.join(here, 'client.ts'), [String(BASE), '20', '41'], { stdin: 'pipe' })
  const wokeAt = await d.woke
  await d.closed
  startServers()
  for (const n of [1, 2, 3]) await until(`server ${n} up after the wake`, 30, () => upIn(n))
  const upAt = Date.now()
  await until('every group led after the wake', 30, () => (allLed() ? true : undefined))
  const ledAt = Date.now()
  const fd = await until('the first done after the wake', 30, () => firstDone(client as Spawned))
  const doneAt = c1 + fd.sinceStart
  await until('60 orders counted', 30, () => { const c = counted(client as Spawned); return c !== undefined && c.done >= 20 && c.count >= 60 ? true : undefined })
  const second = await settle(client)
  const wake = {
    dialMs: wokeAt - c1,
    serversUpMs: upAt - wokeAt,
    everyGroupLedMs: ledAt - wokeAt,
    upIn: [1, 2, 3].map((n) => upIn(n)),
    firstDoneAfterDialMs: doneAt - wokeAt,
    firstDoneAfterClientStartMs: fd.sinceStart,
    firstWriteTookMs: fd.took,
  }
  console.log(`${at()} woken: the client dialled ${wake.dialMs} ms after its start; servers up ${wake.serversUpMs} ms after the dial; first done ${wake.firstDoneAfterDialMs} ms after the dial`)
  const held = orderRows(second.rows)
  if (held.length !== 60 || held[0] !== 1 || held[59] !== 60) problems.push(`after the wake the total holds orders ${held[0]}..${held[held.length - 1]} (${held.length}), not 1..60`)
  for (const k of held) if (second.rows[`o:order-${k}`] !== amount(k)) problems.push(`order-${k}'s row is wrong after the wake`)
  const bytesAfterWake = Number(execFileSync('du', ['-sb', root], { encoding: 'utf8' }).split('\t')[0])
  const refusedAfterWake = Object.entries(second.record.refused)
  const failedCalls = Object.entries(second.record.calls).filter(([, v]) => !/^b\d+$/.test(v))

  // 5. A cold start for a baseline: the servers first, then the client.
  await Promise.all([1, 2, 3].map((n) => (servers.get(n) as Spawned).stop()))
  const b0 = Date.now()
  startServers()
  for (const n of [1, 2, 3]) await until(`server ${n} up, cold`, 30, () => upIn(n))
  const coldUp = Date.now() - b0
  const c2 = Date.now()
  client = fero.spawn(path.join(here, 'client.ts'), [String(BASE), '10', '61'], { stdin: 'pipe' })
  const fd2 = await until('the first done, cold', 30, () => firstDone(client as Spawned))
  await until('10 orders done, cold', 30, () => { const c = counted(client as Spawned); return c !== undefined && c.done >= 10 && c.count >= 70 ? true : undefined })
  const third = await settle(client)
  const cold = { serversUpMs: coldUp, clientStartAfterUpMs: c2 - b0 - coldUp, firstDoneAfterClientStartMs: fd2.sinceStart, firstDoneAfterServerStartMs: c2 + fd2.sinceStart - b0 }
  console.log(`${at()} cold: servers up in ${coldUp} ms; the client's first done ${fd2.sinceStart} ms after its start`)
  if (orderRows(third.rows).length !== 70) problems.push(`after the cold start the total holds ${orderRows(third.rows).length} orders, not 70`)
  await Promise.all([1, 2, 3].map((n) => (servers.get(n) as Spawned).stop()))
  const bytesAfterCold = Number(execFileSync('du', ['-sb', root], { encoding: 'utf8' }).split('\t')[0])

  return {
    bytesAfterThreeLives: bytesAfterCold,
    firstLife: { done: first.record.done.length, refused: Object.keys(first.record.refused).length },
    quietMs: QUIET_MS,
    quietAfterLastWriteMs: quietAfter,
    idleCpuShare: idleCpu.map((x) => Number(x.toFixed(4))),
    idleCpuByThread: byThread,
    sleep: { stopMs: sleepMs, exits: stopCodes, bytesOnDisk: bytes, files },
    wake,
    afterWake: { bytesOnDisk: bytesAfterWake, orders: held.length, refused: refusedAfterWake.length, refusedCodes: refusedAfterWake.slice(0, 10), failedCalls: failedCalls.length },
    cold,
    problems,
  }
}

/** The whole sketch behind the proxy: the first life woken by the door too. */
const runProxy = async (): Promise<Record<string, unknown>> => {
  const problems: string[] = []
  let upAt = 0, openAt = 0
  const wake = async (): Promise<void> => {
    startServers()
    for (const n of [1, 2, 3]) await until(`server ${n} up`, 30, () => upIn(n))
    upAt = Date.now()
    for (const n of [1, 2, 3]) await until(`server ${n} open`, 30, () => openIn(n))
    openAt = Date.now()
  }
  const d = await proxy(wake)
  const life = async (orders: number, from: number): Promise<Record<string, unknown> & { rows: Record<string, unknown>, record: { refused: Record<string, string>, calls: Record<string, string> } }> => {
    const c0 = Date.now()
    client = fero.spawn(path.join(here, 'client.ts'), [String(BASE), String(orders), String(from)], { stdin: 'pipe' })
    const fd = await until('the first done', 30, () => firstDone(client as Spawned))
    const woke = d.woke() ?? c0
    await until(`${orders} orders done and counted`, 30, () => { const c = counted(client as Spawned); return c !== undefined && c.done >= orders && c.count >= from + orders - 1 ? true : undefined })
    const s = await settle(client)
    await until('every group led', 10, () => (allLed() ? true : undefined))
    return {
      dialMs: woke - c0,
      serversUpMs: upAt - woke,
      serversOpenMs: openAt - woke,
      firstDoneAfterDialMs: c0 + fd.sinceStart - woke,
      firstDoneAfterClientStartMs: fd.sinceStart,
      refused: Object.keys(s.record.refused).length,
      failedCalls: Object.values(s.record.calls).filter((v) => !/^b\d+$/.test(v)).length,
      rows: s.rows,
      record: s.record,
    }
  }
  const show = (x: Record<string, unknown>): Record<string, unknown> => Object.fromEntries(Object.entries(x).filter(([k]) => k !== 'rows' && k !== 'record'))

  // 1. The first life, woken from nothing by the door.
  const first = await life(40, 1)
  const lastWrite = Date.now()
  console.log(`${at()} 40 orders written; the client has left; first wake ${JSON.stringify(show(first))}`)

  // 2. The quiet watch, and the idle cost.
  const pids = [1, 2, 3].map((n) => (servers.get(n) as Spawned).pid)
  let seen = [1, 2, 3].map(lastApplied)
  let still = Date.now()
  await until('the project quiet', 60, () => {
    const now = [1, 2, 3].map(lastApplied)
    if (now.some((v, i) => v !== seen[i])) { seen = now; still = Date.now() }
    return Date.now() - still >= QUIET_MS ? true : undefined
  })
  const quietAfter = Date.now() - lastWrite
  const c0 = pids.map(ticks)
  const th0 = pids.map(threadTicks)
  const w0 = Date.now()
  await sleep(10_000)
  const secs = (Date.now() - w0) / 1000
  const idleCpu = pids.map((p, i) => ((ticks(p) - (c0[i] as number)) / HZ) / secs)
  const th1 = pids.map(threadTicks)
  const byThread: Record<string, number> = {}
  th1.forEach((t, i) => { for (const [k, v] of Object.entries(t)) byThread[k] = (byThread[k] ?? 0) + (v - ((th0[i] as Record<string, number>)[k] ?? 0)) / HZ / secs / 3 })
  for (const k of Object.keys(byThread)) { if ((byThread[k] as number) < 0.0005) delete byThread[k]; else byThread[k] = Number((byThread[k] as number).toFixed(4)) }
  console.log(`${at()} quiet ${quietAfter} ms after the last write; idle CPU a server ${idleCpu.map((x) => `${(x * 100).toFixed(1)} %`).join(', ')}; by thread ${JSON.stringify(byThread)}`)

  // 3. Sleep.
  const s0 = Date.now()
  const stopCodes = await Promise.all([1, 2, 3].map((n) => (servers.get(n) as Spawned).stop()))
  d.asleep()
  const sleepMs = Date.now() - s0
  const du = (): number => Number(execFileSync('du', ['-sb', root], { encoding: 'utf8' }).split('\t')[0])
  const bytes = du()
  console.log(`${at()} asleep: stopped in ${sleepMs} ms (exits ${stopCodes.join(', ')}); ${bytes} bytes on disk`)
  if (stopCodes.some((c) => c !== 0)) problems.push(`a server did not stop cleanly to sleep: ${stopCodes.join(', ')}`)

  // 4. The wake.
  await sleep(1000)
  const second = await life(20, 41)
  console.log(`${at()} woken: ${JSON.stringify(show(second))}`)
  const held = orderRows(second.rows)
  if (held.length !== 60 || held[0] !== 1 || held[59] !== 60) problems.push(`after the wake the total holds orders ${held[0]}..${held[held.length - 1]} (${held.length}), not 1..60`)
  for (const k of held) if (second.rows[`o:order-${k}`] !== amount(k)) problems.push(`order-${k}'s row is wrong after the wake`)
  const bytesAfterWake = du()

  // 5. A third life, for a second wake's numbers.
  await Promise.all([1, 2, 3].map((n) => (servers.get(n) as Spawned).stop()))
  d.asleep()
  await sleep(1000)
  const third = await life(10, 61)
  console.log(`${at()} woken again: ${JSON.stringify(show(third))}`)
  if (orderRows(third.rows).length !== 70) problems.push(`after the second wake the total holds ${orderRows(third.rows).length} orders, not 70`)
  await Promise.all([1, 2, 3].map((n) => (servers.get(n) as Spawned).stop()))
  d.close()
  const bytesAfterThree = du()
  const files = execFileSync('sh', ['-c', `cd ${root} && find . -type f -size +1M | sort`], { encoding: 'utf8' }).trim().split('\n')

  return {
    door: 'proxy',
    firstWake: show(first),
    quietMs: QUIET_MS,
    quietAfterLastWriteMs: quietAfter,
    idleCpuShare: idleCpu.map((x) => Number(x.toFixed(4))),
    idleCpuByThread: byThread,
    sleep: { stopMs: sleepMs, exits: stopCodes, bytesOnDisk: bytes },
    wake: show(second),
    wakeAgain: show(third),
    bytesAfterWake,
    bytesAfterThreeLives: bytesAfterThree,
    bigFilesAfterThreeLives: files,
    problems,
  }
}

try {
  const summary = await run()
  console.log(`summary ${JSON.stringify(summary)}`)
  if (out !== undefined) fs.writeFileSync(out, JSON.stringify(summary, null, 2) + '\n')
  fs.rmSync(root, { recursive: true, force: true })
  const p = summary['problems'] as string[]
  const w = (summary['afterWake'] ?? summary['wake']) as { refused: number, failedCalls: number }
  if (p.length === 0 && w.refused === 0 && w.failedCalls === 0) console.log('ok sleep')
  else console.log(`sleep found: ${p.length} problems, ${w.refused} writes refused, ${w.failedCalls} calls failed`)
} catch (e) {
  await Promise.allSettled([...(client === null ? [] : [client]), ...servers.values()].map((c) => c.stop()))
  console.log(`dirs kept in ${root}`)
  console.log(`FAIL sleep: ${String((e as Error)?.message ?? e)}`)
  process.exitCode = 1
}
