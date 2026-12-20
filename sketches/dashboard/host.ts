// SKETCH, throwaway (card 0021, the top-down track). Nothing here is a promise, an API or a
// shape: a stand-in for the hosted service's project view, run on this machine.
//
//   node sketches/dashboard/host.ts [--port 4180] [--base 47401]
//
// It plays the host: it starts the three servers and the client (server.ts, client.ts here),
// reads what they print, and serves one page (index.html) at http://127.0.0.1:<port>/ that
// shows the project live: its resources, groups and leaders; its servers and their health;
// writes and calls as they are answered; a timeline. The page can kill a server (SIGKILL, as a
// crash) and start it again, and can take the recordings: it copies the three dirs, runs
// `io`'s example `trace` on the copy (each life replayed, and checked to replay the same), and
// reads the result with the viewer (world/view.ts, real mode) to list each recorded write and
// follow one hop by hop. Everything the page shows comes from what the processes print or
// leave on disk; FINDINGS.md says what a real host would need the servers to give instead.
//
// Needs the addon (`cargo build --release -p node`), `io`'s example (`cargo build --release -p
// io --example trace`) and `data` linked (`node tools/data.mjs`).
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import readline from 'node:readline'
import { type Trace, type Write, follow, hops, readReal } from '../../world/view.ts'

const arg = (name: string, dflt: number): number => {
  const i = process.argv.indexOf(name)
  return i < 0 ? dflt : Number(process.argv[i + 1])
}
const PORT = arg('--port', 4180)
const BASE = arg('--base', 47401)
const HERE = import.meta.dirname
const TOP = path.resolve(HERE, '..', '..')
const TRACE_BIN = path.join(TOP, 'target', 'release', 'examples', 'trace')
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-dashboard-'))
const began = Date.now()
const now = (): number => Date.now() - began

// ---- The project's state, as the host reads it ----------------------------------------

interface Group { name: string | null, id: string, group: number, role: string, term: number, leader: number, commit: number, applied: number }
interface Health { durable: number | null, groups: Group[], links: number[], rss: number, cpu: number }
interface Server {
  n: number, port: number, pid: number | null, state: 'starting' | 'up' | 'down' | 'stopped'
  since: number, upMs: number | null, lives: number, health: Health | null, healthAt: number
  total: string, disk: number, child: ChildProcess | null, behind: boolean, startedAt: number
  /** Each life, in host time: started, up, ended and how. */
  history: { life: number, startedAt: number, upAt: number | null, endedAt: number | null, end: string | null }[]
}
const servers: Server[] = [1, 2, 3].map((n) => ({
  n, port: BASE + n - 1, pid: null, state: 'stopped', since: 0, upMs: null, lives: 0, health: null,
  healthAt: 0, total: '', disk: 0, child: null, behind: false, startedAt: 0, history: [],
}))
const client = {
  state: 'stopped', pid: null as number | null, made: 0, done: 0, calls: 0, callsOk: 0, allTo: 0,
  total: '', refused: {} as Record<string, number>, callRefused: {} as Record<string, number>,
  wMs: [] as number[], cMs: [] as number[], child: null as ChildProcess | null,
  worst: { k: 0, ms: 0, at: 0 },
}
/** A bucket a second: writes and calls answered, and of them refused. */
interface Bucket { t: number, w: number, c: number, wr: number, cr: number, wMax: number }
const series: Bucket[] = []
const recent: { t: number, kind: 'write' | 'call', id: number, answer: string, ms: number }[] = []
const timeline: { t: number, kind: 'info' | 'bad' | 'good', text: string }[] = []
const say = (kind: 'info' | 'bad' | 'good', text: string): void => {
  timeline.push({ t: now(), kind, text })
  console.log(`[${(now() / 1000).toFixed(1)} s] ${text}`)
}
const bucket = (): Bucket => {
  const t = Math.floor(now() / 1000)
  let b = series[series.length - 1]
  if (b === undefined || b.t !== t) {
    b = { t, w: 0, c: 0, wr: 0, cr: 0, wMax: 0 }
    series.push(b)
    if (series.length > 600) series.shift()
  }
  return b
}

const lines = (c: ChildProcess, on: (l: string) => void): void => {
  readline.createInterface({ input: c.stdout as NodeJS.ReadableStream }).on('line', on)
  readline.createInterface({ input: c.stderr as NodeJS.ReadableStream }).on('line', (l) => { console.log(`  stderr ${c.pid}: ${l}`) })
}

const startServer = (s: Server): void => {
  if (s.child !== null) return
  const c = spawn(process.execPath, [path.join(HERE, 'server.ts'), String(s.n), root, String(BASE)], { stdio: ['ignore', 'pipe', 'pipe'] })
  s.child = c
  s.pid = c.pid ?? null
  s.state = 'starting'
  s.since = now()
  s.startedAt = now()
  s.health = null
  s.upMs = null
  s.lives++
  s.history.push({ life: s.lives, startedAt: now(), upAt: null, endedAt: null, end: null })
  say('info', s.lives === 1 ? `server ${s.n} started` : `server ${s.n} started again on its dir`)
  lines(c, (l) => {
    let m: RegExpExecArray | null
    if (l.startsWith('health ')) {
      s.health = JSON.parse(l.slice(7)) as Health
      s.healthAt = now()
    } else if ((m = /^server \d up in (\d+) ms/.exec(l)) !== null) {
      s.upMs = Number(m[1])
      s.state = 'up'
      s.since = now()
      ;(s.history[s.history.length - 1] as Server['history'][number]).upAt = now()
      say('good', `server ${s.n} up in ${secs(Number(m[1]))}${Number(m[1]) > 2000 ? ' (it waited out its old life\'s lease on the dir)' : ''}`)
      if (s.lives > 1) s.behind = true
    } else if ((m = /^total (\d+) from (\d+) orders$/.exec(l)) !== null) s.total = `${m[1]} from ${m[2]}`
  })
  c.on('exit', (code, sig) => {
    const h = s.history[s.history.length - 1] as Server['history'][number]
    h.endedAt = now()
    h.end = sig ?? `exit ${String(code)}`
    s.child = null
    s.pid = null
    if (s.state !== 'down') say(sig === 'SIGINT' || code === 0 ? 'info' : 'bad', `server ${s.n} ended (${sig ?? `exit ${String(code)}`})`)
    s.state = s.state === 'down' ? 'down' : 'stopped'
    s.since = now()
    s.health = null
  })
}
const killServer = (s: Server): void => {
  if (s.child === null) return
  s.state = 'down'
  s.since = now()
  say('bad', `server ${s.n} killed with SIGKILL, as a crash`)
  s.child.kill('SIGKILL')
}

const startClient = (): void => {
  const c = spawn(process.execPath, [path.join(HERE, 'client.ts'), String(BASE)], { stdio: ['pipe', 'pipe', 'pipe'] })
  client.child = c
  client.pid = c.pid ?? null
  client.state = 'opening'
  lines(c, (l) => {
    let m: RegExpExecArray | null
    if (l === 'opened') {
      client.state = 'writing'
      say('good', 'client 1 linked and writing: an order every 50 ms, a call every 250 ms')
    } else if ((m = /^w (\d+) (\S+) (\d+)$/.exec(l)) !== null) {
      const b = bucket()
      b.w++
      const ms = Number(m[3])
      b.wMax = Math.max(b.wMax, ms)
      if (ms > client.worst.ms) client.worst = { k: Number(m[1]), ms, at: now() }
      client.wMs.push(ms)
      if (client.wMs.length > 400) client.wMs.shift()
      if (m[2] !== 'done') {
        b.wr++
        client.refused[m[2] as string] = (client.refused[m[2] as string] ?? 0) + 1
      }
      recent.push({ t: now(), kind: 'write', id: Number(m[1]), answer: m[2] as string, ms })
    } else if ((m = /^c (\d+) (\S+) (\d+)$/.exec(l)) !== null) {
      const b = bucket()
      b.c++
      const ms = Number(m[3])
      client.cMs.push(ms)
      if (client.cMs.length > 200) client.cMs.shift()
      if (m[2] === 'b1') client.callsOk++
      else {
        b.cr++
        client.callRefused[m[2] as string] = (client.callRefused[m[2] as string] ?? 0) + 1
      }
      recent.push({ t: now(), kind: 'call', id: Number(m[1]), answer: m[2] === 'b1' ? 'answered b1' : m[2] as string, ms })
    } else if ((m = /^total (\d+) from (\d+) orders; made (\d+); all to (\d+); done (\d+); calls (\d+)$/.exec(l)) !== null) {
      client.total = `${m[1]} from ${m[2]}`
      client.made = Number(m[3])
      client.allTo = Number(m[4])
      client.done = Number(m[5])
      client.calls = Number(m[6])
    } else if (l.startsWith('settled')) {
      client.state = 'settled'
      say('good', `client 1 ${l}`)
    }
    if (recent.length > 60) recent.shift()
  })
  c.on('exit', () => { client.child = null; client.pid = null; if (client.state !== 'settled') client.state = 'stopped' })
}

// ---- What the host works out from it: leaders, catch-up, disk ---------------------------

const secs = (ms: number): string => `${(ms / 1000).toFixed(1)} s`
const seenLeader = new Map<string, string>()
const watch = (): void => {
  const live = servers.filter((s) => s.state === 'up' && s.health !== null)
  // Each group's leader: a live server that says it leads, at the highest term said.
  const keys = new Set<string>()
  for (const s of live) for (const g of (s.health as Health).groups) keys.add(`${g.name ?? g.id.slice(0, 8)}/${g.group}`)
  for (const key of keys) {
    let best: { n: number, term: number } | null = null
    for (const s of live) {
      const g = (s.health as Health).groups.find((x) => `${x.name ?? x.id.slice(0, 8)}/${x.group}` === key)
      if (g?.role === 'leads' && (best === null || g.term > best.term)) best = { n: s.n, term: g.term }
    }
    const text = best === null ? 'none' : `server ${best.n} (term ${best.term})`
    const was = seenLeader.get(key)
    if (was !== text) {
      seenLeader.set(key, text)
      if (was !== undefined && !key.startsWith('#')) say(best === null ? 'bad' : 'info', best === null ? `${key}: no leader` : `${key}: led by ${text}`)
    }
  }
  // A restarted server has caught up when each of its groups has applied as far as the best other copy did 1 s ago.
  for (const s of servers) {
    if (!s.behind || s.state !== 'up' || s.health === null) continue
    const others = live.filter((o) => o !== s)
    const behind = (s.health.groups).some((g) => {
      const best = Math.max(0, ...others.map((o) => (o.health as Health).groups.find((x) => x.id === g.id && x.group === g.group)?.applied ?? 0))
      return g.applied + 20 < best
    })
    if (!behind) {
      s.behind = false
      say('good', `server ${s.n} caught up, ${secs(now() - s.startedAt)} after it was started again; total ${s.total}`)
    }
  }
}
setInterval(watch, 250)
const du = (dir: string): number => {
  let sum = 0
  try {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name)
      sum += e.isDirectory() ? du(p) : fs.statSync(p).blocks * 512
    }
  } catch { /* gone */ }
  return sum
}
setInterval(() => { for (const s of servers) s.disk = du(path.join(root, String(s.n))) }, 2000)

// ---- The recordings: a copy of the dirs, replayed by `trace`, read by the viewer --------

interface Life { s: number, l: number, tape: number, gap: string | null, first: number | null, last: number | null, ran: Server['history'][number] | null }
interface Replay { state: 'none' | 'running' | 'ready' | 'failed', at: number, copyAt: number, took: number, said: string, lives: Life[], writes: { i: number, who: string, label: string, key: string, slot: number, number: string, t: number }[], gaps: string[] }
let replay: Replay = { state: 'none', at: 0, copyAt: 0, took: 0, said: '', lives: [], writes: [], gaps: [] }
let traced: { tr: Trace, ws: Write[] } | null = null
const takeRecordings = (): void => {
  const t0 = Date.now()
  replay = { ...replay, state: 'running', at: now(), copyAt: now() }
  const snap = path.join(root, `snap-${now()}`)
  try {
    for (const s of servers) fs.cpSync(path.join(root, String(s.n)), path.join(snap, String(s.n)), { recursive: true })
    const out = path.join(snap, 'trace')
    const r = spawnSync(TRACE_BIN, ['--out', out, ...servers.map((s) => path.join(snap, String(s.n)))], { encoding: 'utf8' })
    const said = `${r.stdout}${r.stderr}`.trim().split('\n').filter(Boolean).slice(-2).join(' / ')
    if (r.status !== 0 && !fs.existsSync(out)) throw new Error(`trace: ${said}`)
    const tr = readReal(out)
    const ws = tr.writes()
    traced = { tr, ws }
    const lives: Replay['lives'] = []
    for (const d of fs.readdirSync(out)) {
      const m = /^s(\d+)$/.exec(d)
      if (m === null) continue
      for (const f of fs.readdirSync(path.join(out, d))) {
        const e = /^(\d+)\.tape$/.exec(f)
        if (e === null) continue
        const gap = path.join(out, d, `${e[1]}.gap`)
        lives.push({ s: Number(m[1]) + 1, l: Number(e[1]), tape: fs.statSync(path.join(out, d, f)).size, gap: fs.existsSync(gap) ? fs.readFileSync(gap, 'utf8').trim() : null, first: null, last: null, ran: null })
      }
    }
    lives.sort((a, b) => a.s - b.s || a.l - b.l)
    // How far each life's recording reaches, on its own clock: the first and last hop the viewer found on it.
    const seen = (at: { s: number, l: number, t: number }): void => {
      const life = lives.find((x) => x.s === at.s + 1 && x.l === at.l)
      if (life === undefined) return
      life.first = life.first === null ? at.t : Math.min(life.first, at.t)
      life.last = life.last === null ? at.t : Math.max(life.last, at.t)
    }
    for (const xs of tr.arrivals.values()) for (const a of xs) seen(a)
    for (const xs of tr.applies.values()) for (const a of xs) seen(a)
    for (const a of tr.answers) seen(a)
    // The epochs, in order, are the host's lives of that server in order.
    for (const s of servers) lives.filter((x) => x.s === s.n).forEach((x, k) => { x.ran = s.history[k] ?? null })
    const writes = ws.map((w, i) => {
      const a = tr.arrivals.get(w.id)?.[0]
      return { i, who: w.who, label: w.label, key: a?.key ?? '', slot: w.slot, number: w.number, t: w.invoked }
    })
    replay = { state: 'ready', at: now(), copyAt: replay.copyAt, took: Date.now() - t0, said, lives, writes, gaps: tr.gaps }
    say('info', `recordings taken and replayed in ${secs(Date.now() - t0)}: ${said}`)
  } catch (e) {
    replay = { ...replay, state: 'failed', said: String((e as Error).message ?? e) }
    say('bad', `recordings: ${replay.said}`)
  }
}

// ---- The page and its few calls ----------------------------------------------------------

const pct = (xs: number[], p: number): number | null => {
  if (xs.length === 0) return null
  const s = [...xs].sort((a, b) => a - b)
  return s[Math.min(s.length - 1, Math.floor(p * s.length))] as number
}
const state = (): unknown => ({
  project: 'sketch-dashboard', t: now(), root,
  servers: servers.map(({ child: _c, ...s }) => ({ ...s, stale: s.state === 'up' && now() - s.healthAt > 1000 })),
  client: { ...client, child: undefined, wMs: undefined, cMs: undefined, wP50: pct(client.wMs, 0.5), wP99: pct(client.wMs, 0.99), cP50: pct(client.cMs, 0.5), cP99: pct(client.cMs, 0.99) },
  series: series.slice(-120), recent: recent.slice(-24).reverse(), timeline: timeline.slice(-30).reverse(),
  replay: { ...replay, writes: undefined, count: replay.writes.length },
})
const send = (res: http.ServerResponse, code: number, body: unknown, type = 'application/json'): void => {
  res.writeHead(code, { 'content-type': type, 'cache-control': 'no-store' })
  res.end(typeof body === 'string' ? body : JSON.stringify(body))
}
http.createServer((req, res) => {
  const u = new URL(req.url ?? '/', 'http://x')
  let m: RegExpExecArray | null
  if (u.pathname === '/') return send(res, 200, fs.readFileSync(path.join(HERE, 'index.html'), 'utf8'), 'text/html; charset=utf-8')
  if (u.pathname === '/state') return send(res, 200, state())
  if (req.method === 'POST' && (m = /^\/(kill|start)\/([123])$/.exec(u.pathname)) !== null) {
    const s = servers[Number(m[2]) - 1] as Server
    if (m[1] === 'kill') killServer(s)
    else startServer(s)
    return send(res, 200, { ok: true })
  }
  if (req.method === 'POST' && u.pathname === '/recordings') {
    takeRecordings()
    return send(res, 200, { ok: replay.state === 'ready' })
  }
  if (u.pathname === '/writes') {
    const q = (u.searchParams.get('q') ?? '').toLowerCase()
    const list = replay.writes.filter((w) => q === '' || `${w.label} ${w.key} ${w.slot}:${w.number}`.toLowerCase().includes(q))
    return send(res, 200, { count: list.length, writes: u.searchParams.has('all') ? list : list.slice(0, 200) })
  }
  if ((m = /^\/hops\/(\d+)$/.exec(u.pathname)) !== null && traced !== null) {
    const w = traced.ws[Number(m[1])]
    if (w === undefined) return send(res, 404, { error: 'no such write' })
    const p = follow(traced.tr, w)
    return send(res, 200, { label: w.label, slot: w.slot, number: w.number, key: traced.tr.arrivals.get(w.id)?.[0]?.key ?? '', invoked: w.invoked, hops: hops(traced.tr, p) })
  }
  send(res, 404, { error: 'no such page' })
}).listen(PORT, '127.0.0.1', () => { console.log(`dashboard at http://127.0.0.1:${PORT}/ (dirs in ${root})`) })

const stopAll = (): void => {
  for (const s of servers) s.child?.kill('SIGINT')
  client.child?.kill('SIGINT')
  setTimeout(() => process.exit(0), 1500)
}
process.on('SIGINT', stopAll)
process.on('SIGTERM', stopAll)

for (const s of servers) startServer(s)
setTimeout(startClient, 1500)
