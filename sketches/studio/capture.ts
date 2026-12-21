// SKETCH, throwaway. Nothing here is a promise, an API or a shape: it records one real run of
// the studio's demo app, Bramble (app/orders.ts), with a server killed and started again, and
// writes what the studio prototype (index.html beside it) reads, through prepare.mjs.
//
//   node sketches/studio/capture.ts [<out.json>]
//
// 1. Starts three servers (server.ts) and four clients (client.ts: two web checkouts, a staff
//    tablet and the kitchen's screen), and reads what they print on one clock: each server's health four times a
//    second, each method's stack when it throws, each write the deriver makes, and each
//    client's answers with what was asked and how long it took.
// 2. About 20 s in, kills the leader of orders/0 with SIGKILL; 10 s later starts it again on its
//    dir; lets the run go on, then stops the clients (they settle) and the servers, which print
//    their rows.
// 3. Runs `io`'s example `trace` on the three dirs, opens the folder with the debugger
//    (world/debug.ts): the log, each write's hops, each life's replay.
// 4. Replays every recorded call against two changed versions of app/orders.ts
//    (app/changes/), through the change sketch's compare.ts, and keeps both sides of each call.
//
// Needs the addon, `io`'s example `trace` and `data` linked, as the dashboard sketch does.
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import readline from 'node:readline'
import { follow } from '../../world/view.ts'
import { logOf, lostOf, open, replayRun, steps } from '../../world/debug.ts'
import { type Feed, replayReal } from '../ai-change/compare.ts'
import { readCall } from '../ai-change/words.ts'
import type { Handler } from '../../server/run.ts'
import { methods } from './app/orders.ts'
import * as roundTotals from './app/changes/round-totals.ts'
import * as maxQty from './app/changes/max-qty.ts'

const HERE = import.meta.dirname
const TOP = path.resolve(HERE, '..', '..')
const DASH = path.join(TOP, 'sketches', 'studio')
const TRACE_BIN = path.join(TOP, 'target', 'release', 'examples', 'trace')
const BASE = 47421
const OUT = process.argv[2] ?? path.join(HERE, 'data.json')
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-studio-'))
const began = Date.now()
const now = (): number => Date.now() - began
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

interface G { name: string | null, id: string, group: number, role: string, term: number, leader: number, commit: number, applied: number }
interface H { durable: number | null, groups: G[], links: number[], rss: number, cpu: number }
const events: { t: number, kind: string, s?: number, text: string }[] = []
const health: { t: number, s: number, cpu: number, rss: number, durable: number | null, links: number[], groups: [string, number, string, number, number, number, number][] }[] = []
const ops: Record<string, unknown>[] = []
const errs: Record<string, unknown>[] = []
const derived: Record<string, unknown>[] = []
const rows: { s: number, t: number, rows: unknown }[] = []
const seenRows: { s: number, at: number, res: string, key: string, value: unknown, t: number }[] = []
const say = (kind: string, text: string, s?: number): void => {
  events.push({ t: now(), kind, ...(s === undefined ? {} : { s }), text })
  console.log(`[${(now() / 1000).toFixed(1)} s] ${text}`)
}
const lines = (c: ChildProcess, on: (l: string) => void): void => {
  readline.createInterface({ input: c.stdout as NodeJS.ReadableStream }).on('line', on)
  readline.createInterface({ input: c.stderr as NodeJS.ReadableStream }).on('line', (l) => { console.log(`  stderr ${c.pid}: ${l}`) })
}

const latest = new Map<number, H>()
const procs = new Map<number, ChildProcess>()
const lifeOf = new Map<number, number>()
const startServer = (s: number): void => {
  const c = spawn(process.execPath, [path.join(DASH, 'server.ts'), String(s), root, String(BASE)], { stdio: ['ignore', 'pipe', 'pipe'] })
  procs.set(s, c)
  lifeOf.set(s, (lifeOf.get(s) ?? 0) + 1)
  say('start', `server ${s} started${(lifeOf.get(s) ?? 1) > 1 ? ' again on its dir' : ''}`, s)
  lines(c, (l) => {
    let m: RegExpExecArray | null
    if (l.startsWith('health ')) {
      const h = JSON.parse(l.slice(7)) as H
      latest.set(s, h)
      health.push({ t: now(), s, cpu: h.cpu, rss: h.rss, durable: h.durable, links: h.links, groups: h.groups.map((g) => [g.name ?? `#${g.id.slice(0, 6)}`, g.group, g.role, g.term, g.leader, g.commit, g.applied]) })
    } else if (l.startsWith('err ')) errs.push({ s, at: now(), ...JSON.parse(l.slice(4)) as object })
    else if (l.startsWith('derive ')) derived.push({ s, at: now(), ...JSON.parse(l.slice(7)) as object })
    else if (l.startsWith('rows ')) rows.push({ s, t: now(), rows: JSON.parse(l.slice(5)) })
    else if (l.startsWith('row ')) seenRows.push({ s, at: now(), ...JSON.parse(l.slice(4)) as { res: string, key: string, value: unknown, t: number } })
    else if ((m = /^server \d up in (\d+) ms/.exec(l)) !== null) say('up', `server ${s} up in ${m[1]} ms`, s)
    else if ((m = /^server \d open in (\d+) ms/.exec(l)) !== null) say('open', `server ${s} open in ${m[1]} ms`, s)
  })
  c.on('exit', (code, sig) => {
    latest.delete(s)
    say('exit', `server ${s} ended (${sig ?? `exit ${String(code)}`})`, s)
  })
}

const CLIENTS = ['web-checkout-1', 'web-checkout-2', 'staff-tablet', 'kitchen-screen']
const settled = new Set<string>()
const clients = new Map<string, ChildProcess>()
const startClient = (name: string): void => {
  const c = spawn(process.execPath, [path.join(DASH, 'client.ts'), name, String(BASE)], { stdio: ['pipe', 'pipe', 'pipe'] })
  clients.set(name, c)
  lines(c, (l) => {
    if (l === 'opened') say('client', `${name} linked`)
    else if (l.startsWith('op ')) { const o = JSON.parse(l.slice(3)) as { ms: number }; ops.push({ ...o, t: now() - o.ms }) }
    else if (l === 'settled') { settled.add(name); say('client', `${name} settled`) }
  })
}

const leaderOf = (name: string, group: number): number | null => {
  let best: { s: number, term: number } | null = null
  for (const [s, h] of latest) {
    const g = h.groups.find((x) => x.name === name && x.group === group)
    if (g?.role === 'leads' && (best === null || g.term > best.term)) best = { s, term: g.term }
  }
  return best?.s ?? null
}

// ---- 1 and 2: the run ----
for (const s of [1, 2, 3]) startServer(s)
await sleep(1500)
for (const c of CLIENTS) startClient(c)
await sleep(20000)
const victim = leaderOf('orders', 0) ?? 2
say('kill', `server ${victim} killed with SIGKILL, as a crash`, victim)
procs.get(victim)?.kill('SIGKILL')
await sleep(10000)
startServer(victim)
await sleep(13000)
for (const c of clients.values()) c.stdin?.write('stop\n')
say('client', 'clients told to stop')
for (let k = 0; k < 200 && settled.size < CLIENTS.length; k++) await sleep(100)
await sleep(500)
for (const c of procs.values()) c.kill('SIGINT')
for (const c of clients.values()) c.kill('SIGINT')
await sleep(2500)

// ---- 3: the recordings, through the debugger ----
const traceDir = path.join(root, 'trace')
const tr0 = performance.now()
const r = spawnSync(TRACE_BIN, ['--out', traceDir, ...[1, 2, 3].map((s) => path.join(root, String(s)))], { encoding: 'utf8' })
const traceSaid = `${r.stdout}${r.stderr}`.trim().split('\n').filter(Boolean)
console.log(traceSaid.slice(-3).join('\n'))
const o = open(traceDir)
const log = logOf(o.tr)
console.log(`log: ${log.entries.length} lines, ${log.logged} in the log`)
const entries = log.entries.map((e) => {
  const w = e.id === null ? undefined : log.writes.get(e.id)
  let hops: unknown[] = []
  let lost: unknown = null
  if (w !== undefined) {
    const p = follow(o.tr, w)
    hops = steps(o.tr, p).map((h) => [h.step, h.at === null ? null : h.at.s, h.at === null ? null : h.at.l, h.t, h.what, h.pos, h.who, h.cause === undefined ? null : [h.cause.s, h.cause.t]])
    const l = lostOf(o.tr, p)
    lost = l === null ? null : { lives: l.lives, why: l.why }
  }
  return { n: e.n, name: e.name, group: e.group, index: e.index, k: e.k, slot: e.slot, seq: e.seq, version: e.version, what: e.what, key: e.key, attempt: e.attempt, who: e.who, outcome: e.outcome, label: w?.label ?? null, invoked: w?.invoked ?? null, hops, lost }
})
const rep = replayRun(o)
console.log(rep.lines.join('\n'))
const traceMs = Math.round(performance.now() - tr0)

// Tape sizes per life.
const tapes: { s: number, l: number, bytes: number }[] = []
for (const d of fs.readdirSync(traceDir)) {
  const m = /^s(\d+)$/.exec(d)
  if (m === null) continue
  for (const f of fs.readdirSync(path.join(traceDir, d))) {
    const e = /^(\d+)\.tape$/.exec(f)
    if (e !== null) tapes.push({ s: Number(m[1]), l: Number(e[1]), bytes: fs.statSync(path.join(traceDir, d, f)).size })
  }
}

// ---- 4: two changes to app/orders.ts, every recorded call replayed against each ----
const src = (f: string): string => fs.readFileSync(path.join(HERE, 'app', f), 'utf8')
const changes: { id: string, title: string, file: string | null, handlers: Record<string, Handler> }[] = [
  { id: 'recorded', title: 'the code that ran', file: null, handlers: methods as unknown as Record<string, Handler> },
  { id: 'round-totals', title: 'Add up totals in cents, and accept a cart\'s lines', file: 'changes/round-totals.ts', handlers: roundTotals.methods as unknown as Record<string, Handler> },
  { id: 'max-qty', title: 'At most 20 of one item per order', file: 'changes/max-qty.ts', handlers: maxQty.methods as unknown as Record<string, Handler> },
]
const lives: { l: number, tape: Uint8Array, views: () => string | { sent: Uint8Array, lines: Uint8Array } }[][] = []
for (const name of fs.readdirSync(traceDir)) {
  const m = /^s(\d+)$/.exec(name)
  if (m === null) continue
  const dir = path.join(traceDir, name)
  const epochs = fs.readdirSync(dir).map((f) => /^(\d+)\.tape$/.exec(f)?.[1]).filter((x) => x !== undefined).map(Number).sort((a, b) => a - b)
  const f = (l: number, ext: string): Uint8Array => new Uint8Array(fs.readFileSync(path.join(dir, `${l}.${ext}`)))
  lives[Number(m[1])] = epochs.map((l) => ({ l, tape: f(l, 'tape'), views: () => (fs.existsSync(path.join(dir, `${l}.gap`)) ? fs.readFileSync(path.join(dir, `${l}.gap`), 'utf8') : { sent: f(l, 'sent'), lines: f(l, 'lines') }) }))
}
const feedOf = (h: Record<string, Handler>): Feed => ({
  sim: null as unknown as Feed['sim'],
  makeClient: () => { throw new Error('the app\'s methods make no own ask') },
  draws: (_f, make) => make(),
  tables: ((name: string) => (name === 'orders' ? h : null)) as Feed['tables'],
})
const tried: unknown[] = []
for (const c of changes) {
  const t0 = performance.now()
  const res = await replayReal(feedOf(c.handlers), Array.from(lives, (x) => x ?? []))
  const ms = Math.round(performance.now() - t0)
  const rows = res.diffs.map((d) => {
    const x = readCall('', d)
    return { s: d.server, l: d.life, link: d.link, ask: d.ask, path: d.path, arg: d.arg, differs: d.differs, moved: x.moved, was: x.was, now: x.now }
  })
  const n = rows.filter((x) => x.differs !== null).length
  console.log(`${c.id}: ${res.calls - n} of ${res.calls} calls the same, ${ms} ms${res.gaps.length > 0 ? `; gaps ${res.gaps.join('; ')}` : ''}`)
  tried.push({ id: c.id, title: c.title, file: c.file, source: c.file === null ? null : src(c.file), ms, calls: res.calls, gaps: res.gaps, rows })
}

fs.mkdirSync(path.dirname(OUT), { recursive: true })
fs.writeFileSync(OUT, JSON.stringify({
  project: 'bramble', began, took: now(), base: BASE, servers: [1, 2, 3].map((s) => ({ s, addr: `127.0.0.1:${BASE + s - 1}` })),
  source: { file: 'orders.ts', text: src('orders.ts') }, events, health, ops, errs, derived, rows, seen: seenRows, trace: { said: traceSaid.slice(-3), ms: traceMs, tapes }, log: entries, logged: log.logged, replay: rep, changes: tried,
}))
console.log(`wrote ${OUT}: ${(fs.statSync(OUT).size / 1e6).toFixed(1)} MB; dirs in ${root}`)
process.exit(0)
