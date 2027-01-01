// The log read from a server's folder (debug/DESIGN.md 2.3, bar 1): while a real server writes it,
// after a kill, and after a clean stop, its lines are what the server itself gives a reader of the
// whole log, and a row at each line is what the writes made of it.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../../server/index.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { draws } from '../../client/test/script.ts'
import { endAll, ownDir, port, until } from '../../server/test/real.ts'
import { Folder, Unreadable } from '../disk.ts'
import { eventsOf } from '../events.ts'
import { type Line, Log, NotHere, byMethod, keyOf } from '../log.ts'
import { Servers } from '../source.ts'

/** A thread's look at the clock, as a recording has it (SHAPES 11.10). */
const TICK = 3
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-debug-log-'))
after(() => { endAll(); fs.rmSync(scratch, { recursive: true, force: true }) })

const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', '..', 'server', 'index.ts'))}
const [dir, hosts, me] = process.argv.slice(2)
const at = { server: true, project: 'debug-test', hosts: hosts.split(','), me: Number(me), dir }
await fero('stock', at)
await fero('chat', { ...at, rows: 'grouped' })
await fero('seats', { ...at, methods: { take: { at: 'row', async run(who, ctx) {
  if (await ctx.at.get() !== undefined) throw new Error('taken')
  await ctx.at.set({ who })
}, }, sit: (who, ctx) => ctx.data.a2.take(who) } })
await fero('hits', { ...at, methods: {
  hit: { at: 'row', async run(n, ctx) { await ctx.at.set({ n, all: ((await ctx.at.get())?.all ?? 0) + 1 }); return n } },
  again: { at: 'row', async run(n, ctx) { await ctx.at.n.set(n); await ctx.at.also.set(n); return n } },
  // Not on a row, so it runs beside the others, and what it writes makes them run again.
  async beside(n, ctx) { for (let i = 0; i < 20; i++) await ctx.at['h' + i % 3].set({ n: -n, all: 0 }) },
} })
const notes = await fero('notes', at)
if (me === '0') await notes.set(['opened'], { by: me })
console.log('up')
`)

type Any = any
const plain = (v: unknown): unknown => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)))

/** A change as both sides say it: its row, version and time, what it did and where. */
const said = (l: Line): unknown => {
  const b = l.record.body
  return b.kind === 'change' && [l.time, versionText(0, l.record.seq), b.change.type, [...b.change.rows, ...b.change.path], plain(b.change.value)]
}

/** The whole log as the server gives it, each slot's records in order. */
const told = async (f: Any): Promise<unknown[]> => {
  const out: unknown[] = []
  for await (const e of f.data.changes({ from: 'earliest', to: 'latest' })) out.push([e.time, e.version, e.rec.type, [...e.rec.key], plain(e.rec.value)])
  return out
}

const byRow = (all: readonly unknown[]): Map<string, unknown[]> => {
  const rows = new Map<string, unknown[]>()
  for (const x of all as [number, string, string, string[]][]) {
    const k = String(x[3][0])
    rows.set(k, [...rows.get(k) ?? [], x])
  }
  return rows
}

test('the lines of a folder are the server\'s own log, as it writes, after a kill and once it stopped; each row at each line is what the writes left', { timeout: 120_000 }, async () => {
  const host = `127.0.0.1:${await port()}`, dir = ownDir(scratch)
  const start = (): Spawned => fero.spawn(SERVER, [dir, host, '0'])
  let server = start()
  await until('the server', () => server.out.includes('up'))
  const folder = new Folder(dir), log = new Log([folder])
  try {
    const at = { project: 'debug-test', hosts: [host] }
    const stock = await fero('stock', at) as Any, chat = await fero('chat', { ...at, rows: 'grouped' }) as Any
    const draw = draws(11)
    /** Each row's values as its writes were answered, the first before any. */
    const left = new Map<string, unknown[]>()
    const write = async (n: number): Promise<void> => {
      const grouped = draw(3) === 0
      const keys = grouped ? [`r${draw(2)}`, `m${draw(3)}`] : [`k${draw(5)}`]
      const all = left.get(keys.join('/')) ?? left.set(keys.join('/'), [undefined]).get(keys.join('/'))!
      const now = all.at(-1) as object | undefined
      const row = (grouped ? chat : stock).at(...keys)
      const kind = now === undefined ? 0 : draw(5)
      const next = kind < 2 ? { n, tag: 't'.repeat(draw(4) === 0 ? 3000 : 3) } : kind < 4 ? { ...now, n } : undefined
      await (kind < 2 ? row.set(next) : kind < 4 ? row.n.set(n) : row.remove())
      all.push(next)
    }
    const check = async (when: string): Promise<void> => {
      const want = { stock: byRow(await told(stock)), chat: byRow(await told(chat)) }
      let lines: Line[] = []
      const have = (): boolean => {
        log.more()
        lines = log.lines()
        return ['stock', 'chat'].every((t) => lines.filter((l) => l.table === t && said(l) !== false).length === [...want[t as 'stock'].values()].flat().length)
      }
      await until(`${when}: every line`, have, 5_000)
      for (const t of ['stock', 'chat'] as const) assert.deepEqual(byRow(lines.filter((l) => l.table === t).map(said).filter((x) => x !== false)), want[t], `${when}: ${t}`)
      for (const [name, all] of left) {
        const row = name.split('/')
        const mine = log.lines({ row }).filter((l) => l.record.body.kind === 'change')
        assert.equal(mine.length, all.length - 1, `${when}: ${name} has each of its writes`)
        for (const i of [0, draw(mine.length), mine.length - 1]) {
          const r = log.row(mine[i] as Line)
          assert.deepEqual([plain(r.prev), plain(r.row)], [all[i], all[i + 1]], `${when}: ${name} at its line ${i}`)
        }
        assert.deepEqual(log.lines({ row, last: 2 }), log.lines({ row }).slice(-2), `${when}: the last two of ${name}`)
      }
      assert.deepEqual(log.lines({ last: 7 }), lines.slice(-7), `${when}: the last seven`)
    }
    for (let n = 0; n < 60; n++) await write(n)
    await check('live')
    for (let n = 60; n < 90; n++) await write(n)
    await check('live, read on')
    server.child.kill('SIGKILL')
    await server.exited
    const dead = new Log([new Folder(dir)])
    dead.more()
    assert.ok(dead.lines().length >= log.lines().length, 'a killed server\'s folder has all it had while it ran')
    server = start()
    await until('the server again', () => server.out.includes('up'))
    for (let n = 90; n < 130; n++) await write(n)
    await check('after a kill')
    await Promise.all([stock.close(), chat.close()])
    const was = log.lines().length
    server.child.kill('SIGTERM')
    await server.exited
    const stopped = new Log([new Folder(dir)])
    stopped.more()
    assert.deepEqual(stopped.lines().map(said), log.lines().map(said), 'stopped: the same')
    assert.ok(stopped.lines().length >= was)
    assert.ok(stopped.lines({ table: 'stock' }).every((l) => l.table === 'stock' && keyOf(l.record).length === 1), 'one table\'s lines alone, and none of fero\'s own')
    assert.throws(() => stopped.row({ table: 'stock', group: 0, index: 9999, k: 0 }), NotHere)

    // The log of a start that others stand on is gone: that is said, and what is missing named.
    const logs = path.join(dir, 'data', '#log')
    const first = fs.readdirSync(logs).filter((n) => /^[0-9a-f]{16}-1$/.test(n)).sort((a, b) => fs.statSync(path.join(logs, a)).mtimeMs - fs.statSync(path.join(logs, b)).mtimeMs)[0] as string
    fs.renameSync(path.join(logs, first), path.join(scratch, 'away'))
    assert.throws(() => { new Folder(dir).more() }, (e: unknown) => e instanceof Unreadable && e.message.includes(first.slice(0, 16)))
  } finally {
    server.child.kill('SIGKILL')
    folder.close()
  }
})

test('who asked: a client\'s write or call, by its method\'s name, refused or not, and the server\'s own code', { timeout: 120_000 }, async () => {
  const host = `127.0.0.1:${await port()}`, dir = ownDir(scratch)
  const server = fero.spawn(SERVER, [dir, host, '0'])
  try {
    await until('the server', () => server.out.includes('up'))
    const at = { project: 'debug-test', hosts: [host] }
    const seats = await fero('seats', at) as Any, chat = await fero('chat', { ...at, rows: 'grouped' }) as Any
    await seats.data.a1.take('ann')
    await assert.rejects(seats.data.a1.take('bob'), /taken/)
    await seats.data.sit('cid')
    await chat.batch([{ key: ['r', 'x'], value: { n: 1 } }, { key: ['r', 'y'], value: { n: 2 } }])
    await Promise.all([seats.close(), chat.close()])
    server.child.kill('SIGTERM')
    await server.exited
    const servers = new Servers([dir])
    servers.more()
    assert.deepEqual(servers.lines().map((l) => [l.table, ...keyOf(l.record), l.record.body.kind, l.asked?.from, l.asked?.method]).sort(), [
      ['chat', 'r', 'x', 'change', 'client', null],
      ['chat', 'r', 'y', 'change', 'client', null],
      ['notes', 'opened', 'change', 'own', null],
      ['seats', 'a1', 'change', 'client', 'take'],
      ['seats', 'a1', 'outcome', 'client', 'take'],
      ['seats', 'a1', 'outcome', 'client', 'take'],
      ['seats', 'a2', 'change', 'own', 'take'],
      ['seats', 'a2', 'outcome', 'own', 'take'],
    ])
    for (const l of servers.lines()) assert.deepEqual(servers.story(l).map((h) => h.what), l.table === 'seats' ? ['asked', 'ended', 'logged'] : ['asked', 'logged'], 'one server, which led')
    const ends = servers.lines({ table: 'seats' }).map((l) => servers.story(l).find((h) => h.what === 'ended')!)
    assert.deepEqual(ends.map(({ code, value }) => [code === 0, value]), [[true, undefined], [true, undefined], [false, 'taken'], [true, undefined], [true, undefined]])
    assert.ok(servers.lines().every((l) => servers.story(l).every((h) => h.server === host)))
    // A server that stops in the tick of its last write led too: its recording ends with that tick.
    const last = servers.lines().reduce((a, b) => (b.time > a.time ? b : a)), runs = path.join(dir, 'runs')
    servers.close()
    for (const f of (fs.readdirSync(runs, { recursive: true }) as string[]).filter((f) => /tape-\d+-\d+$/.test(f)).map((f) => path.join(runs, f))) {
      const later = [...eventsOf(f)].find((e) => e.kind === TICK && new Reader(e.body, 8).u64OrBig() > last.time)
      if (later !== undefined) fs.truncateSync(f, later.at)
    }
    const short = new Servers([dir])
    short.more()
    assert.deepEqual(short.story(last).map((h) => h.what), ['asked', 'logged'])
    short.close()
  } finally {
    server.child.kill('SIGKILL')
  }
})

test('many calls at once on a few rows, some made to run again: each line names its own call', { timeout: 120_000 }, async () => {
  const host = `127.0.0.1:${await port()}`, dir = ownDir(scratch)
  const server = fero.spawn(SERVER, [dir, host, '0'])
  try {
    await until('the server', () => server.out.includes('up'))
    const hits = await fero('hits', { project: 'debug-test', hosts: [host] }) as Any
    const draw = draws(5)
    for (let round = 0; round < 6; round++) await Promise.all(Array.from({ length: 100 }, (_, i) => hits.data[`h${draw(3)}`][draw(3) === 0 && round > 0 ? 'again' : 'hit'](round * 100 + i)).concat(hits.data.beside(round + 1)))
    await hits.close()
    server.child.kill('SIGTERM')
    await server.exited
    const servers = new Servers([dir])
    servers.more()
    const lines = servers.lines({ table: 'hits' }).filter((l) => l.record.body.kind === 'change')
    let [known, ticks] = [0, 0]
    for (const [i, l] of lines.entries()) {
      // The root method's are its own asks.
      if (!byMethod(l.record)) {
        assert.equal(l.asked?.from, 'own')
        continue
      }
      if (lines[i - 1]?.time === l.time) ticks++
      if (l.asked === null) continue
      known++
      const value = (l.record.body as Any).change.value
      const end = servers.story(l).find((h) => h.what === 'ended')!
      assert.equal(end.value, value.n ?? value, `${l.index}.${l.k}: its own call`)
    }
    assert.ok(ticks > 100, `${ticks} lines in a tick with others`)
    const made = lines.filter((l) => byMethod(l.record)).length
    assert.ok(made > 600)
    assert.equal(known, made, 'each of them')
    servers.close()
  } finally {
    server.child.kill('SIGKILL')
  }
})

test('three servers, one killed while it writes: their folders together give the log once, and any two of them all of it', { timeout: 120_000 }, async () => {
  const hosts = await Promise.all([port(), port(), port()].map(async (p) => `127.0.0.1:${await p}`))
  const beside = path.dirname(ownDir(scratch))
  const dirs = hosts.map((_, i) => path.join(beside, `m${i}`))
  for (const d of dirs) fs.mkdirSync(d, { recursive: true })
  const start = (i: number): Spawned => fero.spawn(SERVER, [dirs[i] as string, hosts.join(','), String(i)])
  const servers = hosts.map((_, i) => start(i))
  const logOf = (at: readonly string[]): Log => {
    const log = new Log(at.map((d) => new Folder(d)))
    log.more()
    return log
  }
  /** Which of them logged the newest line. */
  const leaderOf = async (at: readonly string[]): Promise<number> => {
    const s = new Servers(at)
    let led: string | null = null
    await until('a leader on the recordings', () => {
      s.more()
      const line = s.lines({ table: 'stock', last: 1 })[0]
      led = line === undefined ? null : s.story(line).find((h) => h.what === 'logged')!.server
      return led !== null
    })
    s.close()
    return hosts.indexOf(led!)
  }
  try {
    await until('the servers', () => servers.every((s) => s.out.includes('up')))
    const stock = await fero('stock', { project: 'debug-test', hosts }) as Any
    const some = (from: number): Promise<unknown> => Promise.all(Array.from({ length: 200 }, (_, i) => stock.at(`k${i % 9}`).set({ n: from + i })))
    await some(0)
    // The one that leads, and a while later, since the last 200 ms of a killed server's recording go with it.
    const first = await leaderOf(dirs)
    await new Promise((ok) => { setTimeout(ok, 300) })
    const under = some(200)
    servers[first]!.child.kill('SIGKILL')
    await under
    await some(400)
    // The server this app reads from may be a moment behind the one that took its writes.
    let want = new Map<string, unknown[]>()
    await until('the server\'s own log has every write', async () => {
      want = byRow(await told(stock))
      return [...want.values()].flat().length >= 600
    }, 5_000)
    const live = dirs.filter((_, i) => i !== first)
    await until('the two that go on have it all', () => logOf(live).lines({ table: 'stock' }).length === [...want.values()].flat().length, 5_000)
    for (const at of [live, dirs, [...dirs].reverse()]) {
      const lines = logOf(at).lines({ table: 'stock' })
      assert.deepEqual(byRow(lines.map(said)), want, `${at.length} folders`)
      assert.equal(new Set(lines.map((l) => `${l.group}:${l.index}.${l.k}`)).size, lines.length, 'each line once')
    }
    const dead = logOf([dirs[first] as string]).lines({ table: 'stock' }).map(said)
    const all = new Set(logOf(live).lines({ table: 'stock' }).map((l) => JSON.stringify(said(l))))
    assert.ok(dead.length >= 200 && dead.every((l) => all.has(JSON.stringify(l))), 'the killed server\'s folder holds nothing the others do not')

    // Who asked, from any of the folders: each write came from this client, once at the least, and
    // the one in the log's term was led by a server it came to or was passed on to.
    const all3 = new Servers(dirs)
    // What the killed server took in its last 200 ms went with its recording, and so did who asked it:
    // none of the writes after the kill. Those a live server hands to its recording a little later.
    const written = ({ record: { body } }: Line): number => (body.kind === 'change' ? (plain(body.change.value) as { n: number }).n : 0)
    /** Where a line was logged, if a folder shows its ask come there. */
    const loggedAt = (l: Line): string | null => {
      const story = all3.story(l), { server } = story.find((h) => h.what === 'logged')!
      return story.some((h) => (h.what === 'asked' || h.what === 'passed on') && h.server === server) ? server : null
    }
    await until('who asked each write after the kill', () => {
      all3.more()
      return all3.lines({ table: 'stock' }).every((l) => written(l) < 400 || (l.asked !== null && loggedAt(l) !== null))
    }, 5_000)
    const names = new Set<string>()
    for (const l of all3.lines({ table: 'stock' })) {
      if (l.record.body.kind !== 'change') continue
      if (l.asked === null && written(l) >= 200 && written(l) < 400) continue
      assert.ok(l.asked?.from === 'client' && l.asked.method === null, 'a client asked')
      const story = all3.story(l), at = loggedAt(l)
      assert.ok(at !== null, JSON.stringify(story))
      names.add(at)
      for (const h of story) {
        if (h.what === 'asked') assert.ok(Math.abs(h.time - l.time) < 20_000)
      }
      assert.ok(story.some((h) => h.what === 'copied'), 'on another disk too')
    }
    assert.ok(names.size >= 2, 'two servers led in turn')
    all3.close()
    await stock.close()
  } finally {
    for (const s of servers) s.child.kill('SIGKILL')
  }
})
