// SKETCH, throwaway. Nothing here is a promise, an API or a shape: it records one real run of
// the first example with a kill, and writes what the studio prototype (index.html beside it)
// reads, as one JSON file.
//
//   node sketches/studio/capture.ts [<out.json>]
//
// 1. Starts this folder's three servers and its client (the dashboard sketch's, with a method
//    that throws below 0 and a client that makes two kinds of mistake now and then), and reads
//    what they print on one clock: each server's health four times a second, each write's and
//    call's answer and how long it took.
// 2. About 20 s in, kills the leader of orders/0 with SIGKILL; 10 s later starts it again on its
//    dir; lets the run go on, then stops the client (it settles) and the servers.
// 3. Runs `io`'s example `trace` on the three dirs, opens the folder with the debugger
//    (world/debug.ts): the log, each write's hops, each life's replay.
// 4. Replays every recorded `stamp` call against four changed versions of the method
//    (the change sketch's compare.ts), and keeps both sides of each call.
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

const HERE = import.meta.dirname
const TOP = path.resolve(HERE, '..', '..')
const DASH = path.join(TOP, 'sketches', 'studio')
const TRACE_BIN = path.join(TOP, 'target', 'release', 'examples', 'trace')
const BASE = 47411
const OUT = process.argv[2] ?? path.join(HERE, 'data.json')
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-studio-'))
const began = Date.now()
const now = (): number => Date.now() - began
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

interface G { name: string | null, id: string, group: number, role: string, term: number, leader: number, commit: number, applied: number }
interface H { durable: number | null, groups: G[], links: number[], rss: number, cpu: number }
const events: { t: number, kind: string, s?: number, text: string }[] = []
const health: { t: number, s: number, cpu: number, rss: number, durable: number | null, links: number[], groups: [string, number, string, number, number, number, number][] }[] = []
const writes: { k: number, t: number, ms: number, code: string }[] = []
const notes: { k: number, t: number, ms: number, code: string }[] = []
const calls: { j: number, t: number, ms: number, answer: string }[] = []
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
    } else if ((m = /^server \d up in (\d+) ms/.exec(l)) !== null) say('up', `server ${s} up in ${m[1]} ms`, s)
    else if ((m = /^server \d open in (\d+) ms/.exec(l)) !== null) say('open', `server ${s} open in ${m[1]} ms`, s)
  })
  c.on('exit', (code, sig) => {
    latest.delete(s)
    say('exit', `server ${s} ended (${sig ?? `exit ${String(code)}`})`, s)
  })
}

let settled = false
let client: ChildProcess | null = null
const startClient = (): void => {
  const c = spawn(process.execPath, [path.join(DASH, 'client.ts'), String(BASE)], { stdio: ['pipe', 'pipe', 'pipe'] })
  client = c
  lines(c, (l) => {
    let m: RegExpExecArray | null
    if (l === 'opened') say('client', 'client linked: an order every 50 ms, a stamp call every 250 ms')
    else if ((m = /^w (\d+) (\S+) (\d+)$/.exec(l)) !== null) writes.push({ k: Number(m[1]), t: now(), ms: Number(m[3]), code: m[2] as string })
    else if ((m = /^f (\d+) (\S+) (\d+)$/.exec(l)) !== null) notes.push({ k: Number(m[1]), t: now(), ms: Number(m[3]), code: m[2] as string })
    else if ((m = /^c (\d+) (\S+) (\d+)$/.exec(l)) !== null) calls.push({ j: Number(m[1]), t: now(), ms: Number(m[3]), answer: m[2] as string })
    else if (l.startsWith('settled')) {
      settled = true
      say('client', `client ${l}`)
    }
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
startClient()
await sleep(20000)
const victim = leaderOf('orders', 0) ?? 2
say('kill', `server ${victim} killed with SIGKILL, as a crash`, victim)
procs.get(victim)?.kill('SIGKILL')
await sleep(10000)
startServer(victim)
await sleep(13000)
client?.stdin?.write('stop\n')
say('client', 'client told to stop writing')
for (let k = 0; k < 200 && !settled; k++) await sleep(100)
await sleep(500)
for (const c of procs.values()) c.kill('SIGINT')
client?.kill('SIGINT')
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

// ---- 4: four changes to `stamp`, every recorded call replayed against each ----
interface Lens { set(v: unknown): PromiseLike<unknown> }
const stampOf = (body: (v: number) => { write: unknown, answer: unknown } | Error): Handler => (async (v: unknown, ctx: { at: unknown }) => {
  const x = body(v as number)
  if (x instanceof Error) throw x
  await (ctx.at as Lens).set(x.write)
  return x.answer
}) as unknown as Handler
const refuse = (v: number): Error | null => (v < 0 ? new Error(`stamp needs a value of 0 or more, got ${v}`) : null)
const WAS = 'stamp: async (v, ctx) => {\n  if (v < 0) throw new Error(`stamp needs a value of 0 or more, got ${v}`)\n  await ctx.at.set(v)\n  return \'b1\'\n}'
const changes: { id: string, title: string, code: { was: string, now: string }, handler: Handler }[] = [
  {
    id: 'stamp-tidy', title: 'Tidy stamp: name the value',
    code: { was: WAS, now: 'stamp: async (value, { at }) => {\n  if (value < 0) throw new Error(`stamp needs a value of 0 or more, got ${value}`)\n  await at.set(value)\n  return \'b1\'\n}' },
    handler: stampOf((v) => refuse(v) ?? { write: v, answer: 'b1' }),
  },
  {
    id: 'stamp-cap', title: 'Refuse a stamp above 150',
    code: { was: WAS, now: 'stamp: async (v, ctx) => {\n  if (v < 0) throw new Error(`stamp needs a value of 0 or more, got ${v}`)\n  if (v > 150) throw new Error(`stamp ${v} is past 150`)\n  await ctx.at.set(v)\n  return \'b1\'\n}' },
    handler: stampOf((v) => refuse(v) ?? (v > 150 ? new Error(`stamp ${v} is past 150`) : { write: v, answer: 'b1' })),
  },
  {
    id: 'stamp-clamp', title: 'Clamp a stamp below 0 to 0',
    code: { was: WAS, now: 'stamp: async (v, ctx) => {\n  await ctx.at.set(Math.max(0, v))\n  return \'b1\'\n}' },
    handler: stampOf((v) => ({ write: Math.max(0, v), answer: 'b1' })),
  },
  {
    id: 'stamp-echo', title: 'Answer with the stamped row',
    code: { was: WAS, now: 'stamp: async (v, ctx) => {\n  if (v < 0) throw new Error(`stamp needs a value of 0 or more, got ${v}`)\n  await ctx.at.set(v)\n  return { batch: \'b1\', stamped: v }\n}' },
    handler: stampOf((v) => refuse(v) ?? { write: v, answer: { batch: 'b1', stamped: v } }),
  },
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
const feedOf = (h: Handler): Feed => ({
  sim: null as unknown as Feed['sim'],
  makeClient: () => { throw new Error('stamp makes no own ask') },
  draws: (_f, make) => make(),
  tables: ((name: string) => (name === 'orders' ? { stamp: h } : null)) as Feed['tables'],
})
const tried: unknown[] = []
for (const c of [{ id: 'recorded', title: 'the code that ran', code: null, handler: stampOf((v) => refuse(v) ?? { write: v, answer: 'b1' }) }, ...changes]) {
  const t0 = performance.now()
  const res = await replayReal(feedOf(c.handler), Array.from(lives, (x) => x ?? []))
  const ms = Math.round(performance.now() - t0)
  const rows = res.diffs.map((d) => {
    const x = readCall('', d)
    return { s: d.server, l: d.life, link: d.link, ask: d.ask, path: d.path, arg: d.arg, differs: d.differs, moved: x.moved, was: x.was, now: x.now }
  })
  const n = rows.filter((x) => x.differs !== null).length
  console.log(`${c.id}: ${res.calls - n} of ${res.calls} calls the same, ${ms} ms${res.gaps.length > 0 ? `; gaps ${res.gaps.join('; ')}` : ''}`)
  tried.push({ id: c.id, title: c.title, code: c.code, ms, calls: res.calls, gaps: res.gaps, rows })
}

fs.mkdirSync(path.dirname(OUT), { recursive: true })
fs.writeFileSync(OUT, JSON.stringify({
  project: 'sketch-dashboard', took: now(), base: BASE, servers: [1, 2, 3].map((s) => ({ s, addr: `127.0.0.1:${BASE + s - 1}` })),
  events, health, writes, notes, calls, trace: { said: traceSaid.slice(-3), ms: traceMs, tapes }, log: entries, logged: log.logged, replay: rep, changes: tried,
}))
console.log(`wrote ${OUT}: ${(fs.statSync(OUT).size / 1e6).toFixed(1)} MB; dirs in ${root}`)
process.exit(0)
