// TEST-08's viewer on a real run's dirs (spec/SHELL.md 2.9): three `bare` servers on loopback, both
// leaders on server 1, `load` writing to servers 0 and 2 and `load --watch 1` on server 2; each
// server stopped cleanly and its dir kept; then `io`'s example `trace` and the viewer's check in
// its real mode. Its rows plant faults in what the check reads. It builds `bare`, `load` and the
// example by cargo, and runs on Linux alone. It runs twice (spec/SHELL.md 2.15), side by
// side, the servers with a kernel thread a group and with one for every group, and the writers
// write to both groups. A second run of each has its leader ended by SIGKILL while the writers
// write, and is read the same. Then two servers on one folder (spec/DISK.md 2.10), the one that
// holds the table killed and the other's log going on from its: two lives of one root.
import { before, test } from 'node:test'
import assert from 'node:assert/strict'
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, truncateSync } from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { type Path, follow, text } from '../follow.ts'
import { type Trace, readReal } from '../trace.ts'
import { check, checkTrace, isDone, sealLost } from '../view.ts'
import { ROOT, type Threads } from '../wasm.ts'
import { type Entry, logOf, replayRun } from '../debug.ts'

const RELEASE = path.join(process.env['CARGO_TARGET_DIR'] ?? path.join(ROOT, 'target'), 'release')
/**
 * The settings it runs, and what `bare` is told for each. `shared2`: two threads that `orders`' groups
 * share with `#sessions`' and `totals`', one of each on either (spec/SHELL.md 2.15).
 */
const SETTINGS = ['one', 'group', 'shared2'] as const satisfies readonly Threads[]
type Setting = typeof SETTINGS[number]
const told = (threads: Setting): Record<string, string> =>
  threads === 'shared2' ? { FERO_BARE_THREADS: 'shared', FERO_BARE_CORES: '2', FERO_BARE_MORE: '#sessions,totals' } : { FERO_BARE_THREADS: threads }
/** The writers' seconds and pace, taken before any run. */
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
    // `close` and not `exit`: its output is whole by then.
    this.ended = new Promise((ok) => this.p.on('close', (code) => ok(code)))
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

/** The example `trace` run on the three dirs: it ends ok, with every life and thread read and no gap. */
const traced = async (at: string, views: string, threads: Setting): Promise<void> => {
  const t = new Proc(path.join(RELEASE, 'examples', 'trace'), ['--out', views, ...[0, 1, 2].map((i) => path.join(at, `s${i}`))])
  assert.equal(await t.ended, 0, t.out)
  // Under `group` a life is a front and a thread for each of `orders`' two groups; under `shared2`, a front and two.
  assert.match(t.out, new RegExp(`^ok trace: 3 servers, 3 lives, ${threads === 'one' ? 3 : 9} threads, 0 gaps$`, 'm'))
  // What the viewer goes by for a lapse's hand-offs: how each life's groups sat on its threads.
  for (const s of [0, 1, 2]) assert.equal(readFileSync(path.join(views, `s${s}`, '1.threads'), 'utf8'), threads === 'shared2' ? 'shared 2' : threads)
}

/**
 * The real run, its dirs read by the example and the viewer: its trace and the writers' count. With
 * `kill`, the leader is ended by SIGKILL at half the writers' time and not started again.
 */
const realRun = async (at: string, threads: Setting, kill = false): Promise<{ tr: Trace, views: string, answered: number }> => {
  const hosts = (await ports()).map((p) => `127.0.0.1:${p}`)
  const servers: Proc[] = []
  const rest: Proc[] = []
  try {
    for (const i of [0, 1, 2]) {
      mkdirSync(path.join(at, `s${i}`))
      servers.push(new Proc(path.join(RELEASE, 'bare'), [path.join(at, `s${i}`), hosts.join(','), String(i)], { FERO_BARE_LEAD: '1', ...told(threads) }))
    }
    for (const s of servers) await s.line('up ', 60_000)
    await servers[1]?.line('lead 0 ', 60_000)
    await servers[1]?.line('lead 1 ', 60_000)
    // A writer whose link is not up in 200 ms goes to its next server, as on a busy machine. That is
    // never the leader: a write asked there may have its answer in the tape end a kill takes.
    const to = (k: number): string => [hosts[k], hosts[2 - k]].join(',')
    const load = (file: string, args: string[]): Proc => {
      const p = new Proc(path.join(RELEASE, file), args)
      rest.push(p)
      return p
    }
    const watch = load('load', [hosts[2] as string, String(SECONDS + 3), '--watch', '1'])
    await watch.line('pictured', 30_000)
    // Each row in a partition of its own (the last 1), so both groups take writes.
    const writers = [0, 2].map((k) => load('load', [to(k), String(SECONDS), '16', '64', '0', String(RATE), '1']))
    // By a process of its own: a timer here waits for the other run's check, which may hold this
    // process past the writers' end.
    if (kill) rest.push(new Proc('sh', ['-c', `sleep ${SECONDS / 2}; kill -9 ${servers[1]?.p.pid}`]))
    let answered = 0
    for (const w of writers) {
      assert.equal(await w.ended, 0, w.out)
      answered += Number(/^answered (\d+) /m.exec(w.out)?.[1] ?? Number.NaN)
    }
    assert.equal(await watch.ended, 0, watch.out)
    const live = servers.filter((s, i) => !kill || i !== 1)
    for (const s of live) s.p.stdin?.end()
    for (const s of live) {
      assert.equal(await s.ended, 0, s.out)
      assert.match(s.out, /^stopped true /m)
    }
    const views = path.join(at, 'views')
    await traced(at, views, threads)
    return { tr: readReal(views), views, answered }
  } finally {
    for (const p of [...rest, ...servers]) if (p.p.exitCode === null) p.p.kill('SIGKILL')
  }
}

before(() => {
  if (process.platform !== 'linux') return
  const built = spawnSync('cargo', ['build', '--release', '-p', 'io', '--bin', 'bare', '--bin', 'load', '--example', 'trace'], { cwd: ROOT, stdio: ['ignore', 'inherit', 'inherit'] })
  assert.equal(built.status, 0, 'cargo builds bare, load and the example trace')
})

test('TEST-08 on a real run: every write answered done is found once and in time order, from its arrival to the DELTA leaving', { concurrency: 2, skip: process.platform !== 'linux' && 'Linux only' }, async (t) => {
  await Promise.all(SETTINGS.flatMap((threads) => [
    t.test(`with --threads ${threads}`, (u) => oneRun(u, threads)),
    t.test(`with --threads ${threads}, its leader killed`, (u) => killedRun(u, threads)),
  ]))
})

test('two servers on one folder, the one that holds the table killed: the example and the viewer read both as lives of one root', { concurrency: 2, skip: process.platform !== 'linux' && 'Linux only' }, async (t) => {
  await Promise.all((['one', 'group'] as const).map((threads) => t.test(`with --threads ${threads}`, async (u) => {
    const at = mkdtempSync(path.join(os.tmpdir(), 'fero-real-folder-'))
    u.after(() => { rmSync(at, { recursive: true, force: true }) })
    const root = path.join(at, 'root'), views = path.join(at, 'views')
    mkdirSync(root)
    const procs: Proc[] = []
    const run = (file: string, args: string[], env: Record<string, string> = {}): Proc => {
      const p = new Proc(path.join(RELEASE, file), args, env)
      procs.push(p)
      return p
    }
    /** So many writes answered by the server at `host`. */
    const write = async (host: string): Promise<number> => {
      const w = run('load', [host, '1', '16', '64', '0', String(RATE), '1'])
      assert.equal(await w.ended, 0, w.out)
      return Number(/^answered (\d+) /m.exec(w.out)?.[1] ?? Number.NaN)
    }
    try {
      const [a, b] = (await ports()).map((p) => `127.0.0.1:${p}`) as [string, string, string]
      const first = run('bare', [root, a, '0'], told(threads))
      await first.line('lead 1 ', 60_000)
      const second = run('bare', [root, b, '0'], told(threads))
      await second.line('dials ', 60_000)
      await write(a)
      first.p.kill('SIGKILL')
      await second.line('lead 1 ', 60_000)
      const answered = await write(b)
      second.p.stdin?.end()
      assert.equal(await second.ended, 0, second.out)
      const read = run(path.join('examples', 'trace'), ['--out', views, root])
      assert.equal(await read.ended, 0, read.out)
      assert.match(read.out, new RegExp(`^ok trace: 1 servers, 2 lives, ${threads === 'one' ? 2 : 6} threads, 0 gaps$`, 'm'))
      const tr = readReal(views), r = checkTrace(tr)
      assert.equal(r.red, null)
      // The second's tapes are whole; the kill took the end of the first's.
      assert.equal(tr.writes().filter((w) => isDone(tr, follow(tr, w)) && w.link?.startsWith('0/2/')).length, answered)
      assert.ok([...tr.seals.values()].flat().some((x) => x.l === 1), 'writes the first sealed')
      const c = spawnSync(process.execPath, [path.join(ROOT, 'world', 'view.ts'), '--check', '--real', views], { encoding: 'utf8' })
      assert.equal(c.status, 0, c.stdout + c.stderr)
    } finally {
      for (const p of procs) if (p.p.exitCode === null) p.p.kill('SIGKILL')
    }
  })))
})

/**
 * A run whose leader was killed: every life replays the same as far as its tapes go, and every
 * write its clients were told is done is found, a seal the kill took counted and no part of the
 * check red (spec/DEBUGGER.md 4; spec/SHELL.md 2.15).
 */
const killedRun = async (t: { after: (f: () => void) => void, diagnostic: (m: string) => void }, threads: Setting): Promise<void> => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-real-kill-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  const { tr, answered } = await realRun(at, threads, true)
  const r = checkTrace(tr)
  assert.equal(r.red, null)
  assert.equal(r.counts.done - r.counts.own, answered, 'client writes followed done, against the writers\' answered')
  t.diagnostic(`${answered} writes, ${r.counts.lost} sealed on a lost tape end`)
  // The kill cut every tape of the leader's life and no other's.
  const ks = threads === 'one' ? [0] : [0, 1, 2]
  for (const s of [0, 1, 2]) for (const k of ks) assert.equal(tr.lostEnd({ s, l: 1, k }), s === 1, `server ${s} thread ${k}'s end`)
  assert.ok(tr.ends.every((e) => e.startsWith('server 1 ')), tr.ends.join('\n'))
  // Both terms sealed writes: the leader's before the kill, another server's after it.
  const by = new Set([...tr.seals.values()].flat().map((b) => b.s))
  assert.ok(by.has(1) && by.size >= 2, `sealed by servers ${[...by].join(', ')}`)
}

const oneRun = async (t: { after: (f: () => void) => void }, threads: Setting): Promise<void> => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-real-view-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  const { tr, views, answered } = await realRun(at, threads)
  const r = checkTrace(tr)
  assert.equal(r.red, null)
  // Every server stopped cleanly, so no write passes by a lost tape end (spec/DEBUGGER.md 4).
  assert.equal(r.counts.lost, 0)
  // What it must show, each at 1 or more, and the client writes held to the writers' own count.
  assert.ok(r.counts.done >= 1 && r.counts.forwards >= 1 && r.counts.delta >= 1, JSON.stringify(r.counts))
  assert.equal(r.counts.done - r.counts.own, answered, 'client writes followed done, against the writers\' answered')
  assert.equal(new Set([...tr.placed.values()].flat().map((x) => x.group)).size, 2, 'writes in both groups')
  // Only a life of several threads has anything between them; no life's line view stops early.
  if (threads === 'one') assert.deepEqual([r.counts.hands, r.counts.parts], [0, 0])
  else assert.ok(r.counts.hands >= 1 && r.counts.parts >= 1, JSON.stringify(r.counts))
  assert.deepEqual(tr.ends, [])
  // A link's writes are numbered as its client made them, whichever threads took them: by ask number.
  const asked = new Map<string, number>()
  for (const w of tr.writes()) {
    if (w.link === undefined) continue
    const first = Math.min(...(tr.arrivals.get(w.id) ?? []).filter((a) => `${a.s}/${a.l}/${a.link}` === w.link).map((a) => a.ask))
    assert.ok(first > (asked.get(w.link) ?? -1), `${w.label}: ask ${first} after ask ${asked.get(w.link)}`)
    asked.set(w.link, first)
  }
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
  // The order across servers: an apply on a server but the sealing one, moved to an earlier input
  // of its life. Moved to one whose own time is before the seal's but whose next Tick is not, the
  // order holds; moved to one whose next Tick is before the seal's, it is red.
  const moved = (n: (u: number, t: number, seal: number) => boolean): { q: Path, red: Path, green: Path, s: number, at: number, seal: number } | undefined => {
    for (const q of paths) {
      const pl = q.placed[0] as Path['placed'][number]
      const sl = q.seals.find((b) => b.key === pl.key)
      const x = q.applies.find((b) => sl !== undefined && b.s !== sl.s)
      if (sl === undefined || x === undefined) continue
      let red: number | undefined, green: number | undefined
      for (let k = 1; k <= x.n; k++) {
        const a = tr.at(x.s, x.l, x.k, k)
        const u = tr.upper(a)
        if (red === undefined && u < sl.t) red = k
        if (green === undefined && n(u, a.t, sl.t)) green = k
      }
      if (red === undefined || green === undefined) continue
      const to = (k: number): Path => ({ ...q, applies: q.applies.map((b) => (b === x ? { ...b, ...tr.at(x.s, x.l, x.k, k) } : b)) })
      return { q, red: to(red), green: to(green), s: x.s, at: tr.upper(tr.at(x.s, x.l, x.k, red)), seal: sl.t }
    }
    return undefined
  }
  const order = moved((u, t, sl) => t < sl && u >= sl)
  assert.ok(order !== undefined, 'an apply with an input to move it to, each way')
  assert.equal(check(tr, order.q), null)
  const rows: [string, Path, RegExp | null][] = [
    ['another version', { ...p, answers: [{ ...answer, version: { epoch: 0, seq: placed.seq + 1 } }] }, /: its answer: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['a DELTA at another position', { ...p, carried: p.carried.map((c) => (c === hit ? { ...c, seq: c.seq + 1 } : c)) }, /: its record: a DELTA on server \d life \d+(?: thread \d+)? link \d+ carries it at \d+:\d+ epoch 0, not \d+:\d+ epoch 0$/],
    ['a second answer', { ...p, answers: [answer, { ...answer }] }, /: its answer: 2 found to ask \d+ on link \d+ of server \d life \d+(?: thread \d+)?$/],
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
  // leaves it; under `group` the larger of its two groups' threads'. The check is ok, each write
  // whose seal went with the cut named by the leader's life and that thread, and every client
  // write still followed done.
  const runs = path.join(at, 's1', 'runs')
  const life = path.join(runs, readdirSync(runs)[0] as string)
  const tapes = readdirSync(life).flatMap((x) => {
    const m = /^tape-(\d+)-\d+$/.exec(x)
    return m === null ? [] : [{ thread: Number(m[1]), file: path.join(life, x), size: statSync(path.join(life, x)).size }]
  })
  const { thread, file, size } = tapes.sort((a, b) => b.size - a.size)[0] as (typeof tapes)[number]
  assert.equal(thread === 0, threads === 'one', `the thread cut: ${thread}`)
  const HEADER = 36, BUFFER = 65_536
  const cutAt = HEADER + Math.floor((size - HEADER) / BUFFER / 2) * BUFFER
  assert.ok(cutAt > HEADER && cutAt < size, `a buffer to cut in ${size} bytes`)
  truncateSync(file, cutAt)
  // Not into the folder of the run before, whose files would be read as this one's.
  const over = new Proc(path.join(RELEASE, 'examples', 'trace'), ['--out', views, path.join(at, 's1')])
  assert.equal(await over.ended, 1, over.out)
  assert.match(over.out, /^FAIL trace: .*s1: holds files already; give --out a new folder$/m)
  const cutViews = path.join(at, 'views-cut')
  await traced(at, cutViews, threads)
  const cut = readReal(cutViews)
  const rc = checkTrace(cut)
  assert.equal(rc.red, null)
  assert.ok(rc.counts.lost >= 1, JSON.stringify(rc.counts))
  assert.equal(rc.counts.done - rc.counts.own, answered, 'client writes followed done on the cut run')
  for (const w of cut.writes()) {
    const q = follow(cut, w)
    const lost = isDone(cut, q) ? sealLost(cut, q) : null
    if (lost !== null) assert.deepEqual([lost.s, lost.k], [1, thread], `${w.label}: the leader's life and thread`)
  }
  // With a thread a group, the front's tape holds takes whose part the cut thread's tape lost: the
  // life's line view stops at the first of them and says so, and the debugger's replay says it too.
  // With one thread, every line call after the cut went with it, and the view stops nowhere.
  const ends = threads === 'one' ? 0 : 1
  assert.equal(cut.ends.length, ends, cut.ends.join('\n'))
  const again = replayRun({ folder: cutViews, tr: cut, world: null })
  assert.equal(again.same, 3, again.lines.join('\n'))
  assert.equal(again.lines.filter((x) => new RegExp(`^server 1 life \\d+: same \\(\\d+ inputs on 3 threads, replayed by io's example trace; .*thread ${thread}\\b`).test(x)).length, ends, again.lines.join('\n'))
  const cc = spawnSync(process.execPath, [path.join(ROOT, 'world', 'view.ts'), '--check', '--real', cutViews], { encoding: 'utf8' })
  assert.equal(cc.status, 0, cc.stdout + cc.stderr)
  assert.match(cc.stdout, new RegExp(`^ok view: 1 traces, \\d+ writes, ${rc.counts.lost} sealed on a lost tape end$`, 'm'))
}
