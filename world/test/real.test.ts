// TEST-08's viewer on a real run's dirs (spec/SHELL.md 2.9, "TEST-08's viewer on real dirs",
// pick 7): three `bare` servers on loopback, both leaders on server 1, `load` writing to servers 0
// and 2 and `load --watch 1` on server 2; each server stopped cleanly and its dir kept; then `io`'s
// example `trace` and the viewer's check in its real mode. Its rows plant faults in what the check
// reads. It builds `bare`, `load` and the example by cargo, and runs on Linux alone.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import { mkdtempSync, mkdirSync, readdirSync, rmSync, statSync, truncateSync } from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { type Path, type Trace, check, checkTrace, follow, isDone, readReal, sealLost, text } from '../view.ts'
import { ROOT } from '../wasm.ts'
import { type Entry, logOf } from '../debug.ts'

const RELEASE = path.join(ROOT, 'target', 'release')
/** The writers' seconds and pace, taken before any run (pick 7). */
const SECONDS = 3, RATE = 200

/** Three ports the system has free now. */
const ports = async (): Promise<number[]> => {
  const servers = await Promise.all([0, 1, 2].map(() => new Promise<net.Server>((ok) => {
    const s = net.createServer()
    s.listen(0, '127.0.0.1', () => ok(s))
  })))
  const out = servers.map((s) => (s.address() as net.AddressInfo).port)
  await Promise.all(servers.map((s) => new Promise((ok) => s.close(ok))))
  return out
}

/** A child whose output is kept, with a wait for a line that starts with a text. */
class Proc {
  readonly p: ChildProcess
  out = ''
  readonly ended: Promise<number | null>
  constructor(file: string, args: string[], env: Record<string, string> = {}) {
    this.p = spawn(file, args, { stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, ...env } })
    this.p.stdout?.on('data', (b: Buffer) => { this.out += b.toString() })
    this.p.stderr?.on('data', (b: Buffer) => { this.out += b.toString() })
    this.ended = new Promise((ok) => this.p.on('exit', (code) => ok(code)))
  }

  async line(start: string, ms: number): Promise<string> {
    const until = Date.now() + ms
    for (;;) {
      const l = this.out.split('\n').find((x) => x.startsWith(start))
      if (l !== undefined) return l
      if (this.p.exitCode !== null || Date.now() > until) throw new Error(`no '${start}' line: ${this.out.slice(-500)}`)
      await new Promise((ok) => setTimeout(ok, 50))
    }
  }
}

/** The real run, its dirs read by the example and the viewer: its trace and the writers' count. */
const realRun = async (at: string): Promise<{ tr: Trace, views: string, answered: number }> => {
  const built = spawnSync('cargo', ['build', '--release', '-p', 'io', '--bin', 'bare', '--bin', 'load', '--example', 'trace'], { cwd: ROOT, stdio: ['ignore', 'inherit', 'inherit'] })
  assert.equal(built.status, 0, 'cargo builds bare, load and the example trace')
  const hosts = (await ports()).map((p) => `127.0.0.1:${p}`)
  const servers: Proc[] = []
  const rest: Proc[] = []
  try {
    for (const i of [0, 1, 2]) {
      mkdirSync(path.join(at, `s${i}`))
      // `one` until the trace reader reads a life as several threads' tapes (spec/SHELL.md 2.15,
      // HT6); `bare` runs `group` unset since HT4, and each thread's tape would read as a life.
      servers.push(new Proc(path.join(RELEASE, 'bare'), [path.join(at, `s${i}`), hosts.join(','), String(i)], { FERO_BARE_LEAD: '1', FERO_BARE_THREADS: 'one' }))
    }
    for (const s of servers) await s.line('up ', 60_000)
    await servers[1]?.line('lead 0 ', 60_000)
    await servers[1]?.line('lead 1 ', 60_000)
    const to = (k: number): string => [hosts[k], ...hosts.filter((_, j) => j !== k)].join(',')
    const load = (file: string, args: string[]): Proc => {
      const p = new Proc(path.join(RELEASE, file), args)
      rest.push(p)
      return p
    }
    const watch = load('load', [hosts[2] as string, String(SECONDS + 3), '--watch', '1'])
    await watch.line('pictured', 30_000)
    const writers = [load('load', [to(0), String(SECONDS), '16', '64', '0', String(RATE)]), load('load', [to(2), String(SECONDS), '16', '64', '0', String(RATE)])]
    let answered = 0
    for (const w of writers) {
      assert.equal(await w.ended, 0, w.out)
      answered += Number(/^answered (\d+) /m.exec(w.out)?.[1] ?? Number.NaN)
    }
    assert.equal(await watch.ended, 0, watch.out)
    for (const s of servers) s.p.stdin?.end()
    for (const s of servers) {
      assert.equal(await s.ended, 0, s.out)
      assert.match(s.out, /^stopped true /m)
    }
    const views = path.join(at, 'views')
    const t = spawnSync(path.join(RELEASE, 'examples', 'trace'), ['--out', views, ...[0, 1, 2].map((i) => path.join(at, `s${i}`))], { encoding: 'utf8' })
    assert.equal(t.status, 0, t.stdout + t.stderr)
    assert.match(t.stdout, /^ok trace: 3 servers, 3 lives, 0 gaps$/m)
    return { tr: readReal(views), views, answered }
  } finally {
    for (const p of [...rest, ...servers]) if (p.p.exitCode === null) p.p.kill('SIGKILL')
  }
}

test('TEST-08 on a real run: every write answered done is found once and in time order, from its arrival to the DELTA leaving', { skip: process.platform !== 'linux' && 'Linux only' }, async (t) => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-real-view-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  const { tr, views, answered } = await realRun(at)
  const r = checkTrace(tr)
  assert.equal(r.red, null)
  // Every server stopped cleanly, so no write passes by a lost tape end (spec/DEBUGGER.md 4).
  assert.equal(r.counts.lost, 0)
  // What it must show, each at 1 or more, and the client writes held to the writers' own count.
  assert.ok(r.counts.done >= 1 && r.counts.forwards >= 1 && r.counts.delta >= 1, JSON.stringify(r.counts))
  assert.equal(r.counts.done - r.counts.own, answered, 'client writes followed done, against the writers\' answered')
  // The debugger's log (spec/DEBUGGER.md 8): each write the check followed done, listed once, done.
  const log = logOf(tr)
  for (const w of tr.writes()) {
    if (!isDone(tr, follow(tr, w))) continue
    const at = log.entries.filter((e) => e.id === w.id)
    assert.equal(at.length, 1, `${w.label}: listed once`)
    assert.equal((at[0] as Entry).outcome, 'done', `${w.label}'s outcome`)
  }

  // The lines: no call, no history line, no callback, no deriver; the DELTA leaving.
  const paths = tr.writes().map((w) => follow(tr, w)).filter((p) => isDone(tr, p))
  const p = paths.find((x) => x.forwards.length > 0 && x.second.some((y) => y.hit !== null && !y.picture)) as Path
  assert.ok(p !== undefined, 'a write forwarded and in another link\'s DELTA')
  const lines = text(tr, p)
  assert.match(lines[0] as string, /: a real run of 3 servers, from the ask's arrival to the DELTA leaving$/)
  assert.ok(lines.some((l) => / the ask arrives on link \d+ \(a client's\)/.test(l)))
  assert.ok(lines.some((l) => / a DELTA leaves on link \d+, sub \d+  \d+:\d+$/.test(l)))
  assert.ok(!lines.some((l) => /the call|its callback|told |deriver/.test(l)), lines.join('\n'))

  // The rows: each fault planted in what the check reads is red by its name.
  assert.equal(check(tr, p), null)
  const answer = p.answers[0] as Path['answers'][number]
  const placed = p.placed[0] as Path['placed'][number]
  const hit = p.second.find((y) => y.hit !== null && !y.picture)?.hit as NonNullable<Path['second'][number]['hit']>
  // The order across servers (pick 5): an apply on a server but the sealing one, moved to an
  // earlier input of its life. Moved to one whose own time is before the seal's but whose next
  // Tick is not, the order holds; moved to one whose next Tick is before the seal's, it is red.
  const moved = (n: (u: number, t: number, seal: number) => boolean): { q: Path, red: Path, green: Path, s: number, at: number, seal: number } | undefined => {
    for (const q of paths) {
      const pl = q.placed[0] as Path['placed'][number]
      const sl = q.seals.find((b) => b.key === pl.key)
      const x = q.applies.find((b) => sl !== undefined && b.s !== sl.s)
      if (sl === undefined || x === undefined) continue
      let red: number | undefined, green: number | undefined
      for (let k = 1; k <= x.n; k++) {
        const a = tr.at(x.s, x.l, k)
        const u = tr.upper(a)
        if (red === undefined && u < sl.t) red = k
        if (green === undefined && n(u, a.t, sl.t)) green = k
      }
      if (red === undefined || green === undefined) continue
      const to = (k: number): Path => ({ ...q, applies: q.applies.map((b) => (b === x ? { ...b, ...tr.at(x.s, x.l, k) } : b)) })
      return { q, red: to(red), green: to(green), s: x.s, at: tr.upper(tr.at(x.s, x.l, red)), seal: sl.t }
    }
    return undefined
  }
  const order = moved((u, t, sl) => t < sl && u >= sl)
  assert.ok(order !== undefined, 'an apply with an input to move it to, each way')
  assert.equal(check(tr, order.q), null)
  const rows: [string, Path, RegExp | null][] = [
    ['another version', { ...p, answers: [{ ...answer, version: { epoch: 0, seq: placed.seq + 1 } }] }, /: its answer: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['a DELTA at another position', { ...p, carried: p.carried.map((c) => (c === hit ? { ...c, seq: c.seq + 1 } : c)) }, /: its record: a DELTA on server \d life \d+ link \d+ carries it at \d+:\d+ epoch 0, not \d+:\d+ epoch 0$/],
    ['a second answer', { ...p, answers: [answer, { ...answer }] }, /: its answer: 2 found to ask \d+ on link \d+ of server \d life \d+$/],
    ['an apply whose time is before its seal\'s, its next Tick not', order.green, null],
    ['an apply whose next Tick is before its seal', order.red, new RegExp(`: out of time order: its seal before server ${order.s}'s apply \\(${order.seal} ms after ${order.at} ms\\)$`)],
  ]
  for (const [name, x, want] of rows) {
    const red = check(tr, x)
    if (want === null) assert.equal(red, null, name)
    else assert.match(red ?? 'green', want, name)
  }

  // The command, on the folder the example wrote.
  const c = spawnSync(process.execPath, [path.join(ROOT, 'world', 'view.ts'), '--check', '--real', views], { encoding: 'utf8' })
  assert.equal(c.status, 0, c.stdout + c.stderr)
  assert.match(c.stdout, /^ok view: 1 traces, \d+ writes$/m)
  const one = spawnSync(process.execPath, [path.join(ROOT, 'world', 'view.ts'), '--real', views, '--write', `${p.w.link as string}:1`], { encoding: 'utf8' })
  assert.equal(one.status, 0, one.stdout + one.stderr)
  assert.match(one.stdout, /^the write: server \d life \d+ link \d+'s write 1, /m)

  // A seal missing from the middle of the leader's tape is not a lost end: the leader's tape holds
  // later seals of that group, so the check stays red (spec/DEBUGGER.md 4, rule 1).
  const mid = paths.find((q) => q.seals.some((b) => b.s === 1) && paths.some((o) => o !== q && o.placed[0]?.group === q.placed[0]?.group && (o.placed[0]?.index ?? -1) > (q.placed[0]?.index ?? 0)))
  assert.ok(mid !== undefined, 'a write sealed by server 1 before another of its group')
  const kept = tr.seals.get(mid.w.id) ?? []
  tr.seals.set(mid.w.id, [])
  try {
    const q = follow(tr, mid.w)
    assert.equal(sealLost(tr, q), null)
    assert.match(check(tr, q) ?? 'green', /: its ask: no batch proposed holds it$/)
  } finally {
    tr.seals.set(mid.w.id, kept)
  }

  // A kill's lost buffer: the leader's tape file cut partway at a 64 KiB buffer, as a hard kill
  // leaves it. The check is ok, each write whose seal went with the cut named by the leader's life,
  // and every client write still followed done.
  const life = readdirSync(path.join(at, 's1')).find((x) => /^e\d+$/.test(x)) as string
  const tapes = readdirSync(path.join(at, 's1', life)).filter((x) => x.startsWith('tape-')).sort()
  const file = path.join(at, 's1', life, tapes[tapes.length - 1] as string)
  const HEADER = 36, BUFFER = 65_536
  const size = statSync(file).size
  const cutAt = HEADER + Math.floor((size - HEADER) / BUFFER / 2) * BUFFER
  assert.ok(cutAt > HEADER && cutAt < size, `a buffer to cut in ${size} bytes`)
  truncateSync(file, cutAt)
  const cutViews = path.join(at, 'views-cut')
  const ct = spawnSync(path.join(RELEASE, 'examples', 'trace'), ['--out', cutViews, ...[0, 1, 2].map((i) => path.join(at, `s${i}`))], { encoding: 'utf8' })
  assert.equal(ct.status, 0, ct.stdout + ct.stderr)
  assert.match(ct.stdout, /^ok trace: 3 servers, 3 lives, 0 gaps$/m)
  const cut = readReal(cutViews)
  const rc = checkTrace(cut)
  assert.equal(rc.red, null)
  assert.ok(rc.counts.lost >= 1, JSON.stringify(rc.counts))
  assert.equal(rc.counts.done - rc.counts.own, answered, 'client writes followed done on the cut run')
  for (const w of cut.writes()) {
    const q = follow(cut, w)
    const lost = isDone(cut, q) ? sealLost(cut, q) : null
    if (lost !== null) assert.equal(lost.s, 1, `${w.label}: the leader's life`)
  }
  const cc = spawnSync(process.execPath, [path.join(ROOT, 'world', 'view.ts'), '--check', '--real', cutViews], { encoding: 'utf8' })
  assert.equal(cc.status, 0, cc.stdout + cc.stderr)
  assert.match(cc.stdout, new RegExp(`^ok view: 1 traces, \\d+ writes, ${rc.counts.lost} sealed on a lost tape end$`, 'm'))
})
