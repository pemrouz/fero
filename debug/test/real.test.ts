// The calls of real servers' lives (debug/DESIGN.md 5 bar 2): three servers under load, one killed.
// Each call that ran on any of them is cut out of its server's recording alone, as it is cut out of
// what a replay of the whole life by `io`'s example `trace` gives; and it does the same again alone,
// and again from a saved file in a process of its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { fero } from '../../server/index.ts'
import { endAll, port, release, repo } from '../../server/test/real.ts'
import { lineOf } from '../../world/calls.ts'
import { type App, appIn } from '../app.ts'
import { again } from '../again.ts'
import { type Cut, cut } from '../cut.ts'
import { FILE_HEAD } from '../disk.ts'
import { eventsOf } from '../events.ts'
import { GAVE, callOf, lineCalls } from '../front.ts'
import { alone } from '../host.ts'
import { type Line, keyOf } from '../log.ts'
import { save, textOf } from '../saved.ts'
import { Servers } from '../source.ts'

const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'io', '--example', 'trace'], { cwd: repo, stdio: 'inherit' })
if (built.status !== 0) throw new Error('cargo build -p io --example trace failed')
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-real-calls-'))
const servers: ChildProcess[] = []
after(() => { for (const s of servers) s.kill('SIGKILL'); endAll(); fs.rmSync(dir, { recursive: true, force: true }) })

const write = (name: string, text: string): string => {
  const file = path.join(dir, name)
  fs.writeFileSync(file, text)
  return file
}
const HEAD = `import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
const [me, hosts, dir] = process.argv.slice(2)
const at = { server: true, project: 'real-calls', hosts: hosts?.split(','), me: Number(me), dir }
`
const STOCK = write('stock.ts', `${HEAD}
await fero('stock', { ...at, check: (next) => next === undefined || !(next.left < 0) || 'none left', methods: {
  take: { at: 'row', async run(n, ctx) {
    const { left = 1000 } = await ctx.at.get() ?? {}
    await ctx.at.set({ left: left - n })
    return left - n
  } },
  // It waits for its own clock between what it asks, so nothing it was told says when it goes on.
  slow: { at: 'row', async run(n, ctx) {
    const was = await ctx.at.get()
    await new Promise((ok) => setTimeout(ok, 3))
    await ctx.at.set({ left: (was?.left ?? 1000) + n })
  } },
  move: async ([from, to, n], ctx) => {
    const left = await ctx.data[from].take(n)
    await new Promise((ok) => setTimeout(ok, 3))
    const was = await ctx.data[to].get()
    await ctx.data[to].set({ left: n, by: ctx.id(), at: ctx.now() })
    return [left, was === undefined, (await ctx.data[to].get()).left]
  },
  count: async (_, ctx) => Object.keys(await ctx.data.get()).length,
  both: async (n, ctx) => { await Promise.all([ctx.data.tea.take(1), ctx.data['slow' + n].slow(n), ctx.data['b' + n].set({ left: n })]) },
} })
await import(${JSON.stringify(path.join(dir, 'chat.ts'))})
console.log('up')
`)
const CHAT = write('chat.ts', `${HEAD}
await fero('chat', { ...at, rows: 'grouped', methods: {
  say: { at: 'partition', async run(text, ctx) {
    const n = Object.keys(await ctx.at.get() ?? {}).length
    await ctx.at['m' + n].set({ text })
    return n
  } },
} })
`)

type Any = any
/** The line calls 6 and 10 (SHAPES 10.1). */
const READ = 6, STEP = 10

/** The files of a folder's one front, the first written first. */
const front = (root: string): string[] => {
  const [start = ''] = fs.readdirSync(path.join(root, 'runs')), at = path.join(root, 'runs', start)
  return fs.readdirSync(at).filter((f) => f.startsWith('tape-0-')).sort((a, b) => Number(a.slice(7)) - Number(b.slice(7))).map((f) => path.join(at, f))
}
const nameOf = (c: Cut): string => `${c.link}.${c.ask}`
/** A call but for its reads, which are a function. */
const told = ({ read: _, ...call }: Cut): unknown => call

/** A tape file with what each read and each step's questions gave left out, as where there was no room for it. */
const without = (file: string): Uint8Array => {
  const w = new Writer(1 << 16)
  w.raw(fs.readFileSync(file).subarray(0, FILE_HEAD))
  for (const { kind, body } of eventsOf(file)) {
    const head = new Reader(body), call = kind === GAVE ? head.u8() : 0
    if (call === READ || call === STEP) head.varint()
    const b = call === READ || call === STEP ? Uint8Array.of(...body.subarray(0, head.at), 0) : body
    w.u8(kind)
    w.varint(b.length)
    w.raw(b)
  }
  return w.copy()
}

/** Whether a call ended in its server's life. */
const ended = (c: Cut): boolean => c.turns.some((t) => t.did.some((d) => d.kind === 'end' || d.kind === 'question' && d.question.end !== null))

test('each call of three real servers, one killed, does the same again, and again from its file alone', { timeout: 120_000 }, async () => {
  const hosts = (await Promise.all([port(), port(), port()])).map((p) => `127.0.0.1:${p}`)
  const dirs = hosts.map((_, me) => {
    const d = path.join(dir, 'servers', `m${me}`)
    fs.mkdirSync(d, { recursive: true })
    return d
  })
  await Promise.all(hosts.map(async (_, me) => {
    const s = servers[me] = spawn(process.execPath, ['--experimental-strip-types', '--no-warnings', STOCK, String(me), hosts.join(','), dirs[me] as string], { stdio: ['ignore', 'pipe', 'inherit'] })
    await once(s.stdout as NodeJS.ReadableStream, 'data')
  }))
  const at = { project: 'real-calls', hosts }
  const stock = await fero('stock', at) as Any, chat = await fero('chat', at) as Any
  const some = (n: number, from: number): Promise<PromiseSettledResult<unknown>[]> => Promise.allSettled(Array.from({ length: n }, (_, k) => {
    const i = from + k
    switch (i % 6) {
      case 0: return stock.data.move(['tea', `box${i}`, 1])
      case 1: return chat.data[`r${i % 4}`].say(`hi ${i}`)
      case 2: return stock.data.count()
      case 3: return stock.data.both(i)
      case 4: return stock.data[`slow${i % 20}`].slow(1)
      default: return stock.data.tea.take(i % 5 === 0 ? 100_000 : 1)
    }
  }))
  const before = await some(600, 0)
  const during = some(600, 600)
  await new Promise((ok) => { setTimeout(ok, 20) })
  servers[0]?.kill('SIGKILL')
  const all = [...before, ...await during, ...await some(600, 1200)]
  assert.ok(all.filter((x) => x.status === 'fulfilled').length > 500)
  await stock.close()
  await chat.close()
  await Promise.all(servers.slice(1).map(async (s) => { const end = once(s, 'exit'); s.kill('SIGTERM'); await end }))

  const out = path.join(dir, 'trace')
  const said = spawnSync(path.join(release, 'examples', 'trace'), ['--out', out, ...dirs], { encoding: 'utf8' }).stdout
  assert.match(said, /^ok trace: 3 servers, 3 lives, \d+ threads, 0 gaps$/m)
  const apps: Readonly<Record<string, App>> = { stock: await appIn(STOCK, 'stock', true), chat: await appIn(CHAT, 'chat', 'grouped') }
  const one = new Map<string, string>(), ran = new Map<string, number>(), red: string[] = []
  await alone(async (client) => {
    for (const s of ['s0', 's1', 's2']) {
      const bytes = (file: string): Uint8Array => new Uint8Array(fs.readFileSync(path.join(out, s, file)))
      const files = front(dirs[Number(s[1])] as string), calls = cut([...lineCalls(files)]), whole = !fs.existsSync(path.join(out, s, '1.end'))
      const replayed = cut(lineOf(bytes('1-0.tape'), bytes('1.lines'), 'group', whole)).filter(ended)
      // A replay of a killed life ends with the thread whose tape is the shortest, and the front's may go on past it.
      const known = new Set(replayed.map(nameOf)), both = calls.filter((c) => ended(c) && (whole || known.has(nameOf(c))))
      assert.equal(both.length, replayed.length, s)
      for (const [i, c] of both.entries()) assert.deepEqual(told(c), told(replayed[i] as Cut))
      for (const c of calls.slice(-5)) assert.deepEqual(told((callOf(files, c) as { call: Cut }).call), told(c))
      for (const [i, call] of calls.entries()) {
        // One that the kill cut short has nothing to be held to past there.
        if (!ended(call)) continue
        ran.set(s, (ran.get(s) ?? 0) + 1)
        try { one.set(call.method, textOf((await save(call as Cut, apps[call.table] as App, { client, patience: 40 })).saved)) } catch (e) { red.push(`${s} call ${i}, ${call.method}: ${(e as Error).message}`) }
      }
    }
  })
  assert.deepEqual(red, [])

  // And from a line of the log to the call that wrote it, for some lines of each kind of row whose asker is known.
  const log = new Servers(dirs), wrote = new Set<string>(), seen = new Map<string, number>()
  log.more()
  for (const l of log.lines()) {
    const kind = `${l.asked?.method} ${String(keyOf(l.record)[0]).replace(/\d+/, '')}`, n = (seen.get(kind) ?? 0) + 1
    seen.set(kind, n)
    if (l.asked === null || n > 20) continue
    const found = log.call(l)
    // The killed one's last 200 ms are on no disk.
    if (found === null && log.story(l).some((h) => h.server === dirs[0])) continue
    assert.ok(found !== null && 'call' in found, `${l.table} ${l.index}`)
    // One with no method on its line is its call's own write.
    assert.ok(l.asked.method === null ? ['both', 'move'].includes(found.call.method) : found.call.method === l.asked.method)
    wrote.add(found.call.method)
  }
  log.close()
  assert.deepEqual([...wrote].sort(), ['both', 'move', 'say', 'slow', 'take'])

  // A recording with no room for what a call was told says so, and so does one whose first file has gone.
  const [file = ''] = front(dirs[ran.has('s1') ? 1 : 2] as string), call = cut([...lineCalls([file])]).find(ended) as Cut, less = path.join(dir, 'less')
  fs.writeFileSync(less, without(file))
  assert.deepEqual(callOf([less], call), { lacks: 'room' })
  for (const d of dirs) for (const f of front(d)) if (f.endsWith('-0-0')) fs.rmSync(f)
  const late = new Servers(dirs)
  late.more()
  assert.deepEqual(late.call(late.lines().find((l) => l.asked?.method === 'say') as Line), { lacks: 'start' })
  late.close()
  assert.ok(ran.size > 1)
  assert.equal(one.size, 6)
  await Promise.all([...one].map(async ([method, text]) => {
    const r = await again(write(`${method}.case`, text), method === 'say' ? CHAT : STOCK)
    assert.deepEqual([r.differs, r.reached, r.repeats], [null, [], true], method)
  }))
})
