// The calls of real servers' lives (debug/DESIGN.md 5 bar 2): three servers under load, one killed.
// Each call that ran on any of them is cut out of its server's recording, which `io`'s example
// `trace` replays, and does the same again alone, and again from a saved file in a process of its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero } from '../../server/index.ts'
import { endAll, port, release, repo } from '../../server/test/real.ts'
import { lineOf } from '../../world/calls.ts'
import { type App, appIn } from '../app.ts'
import { again } from '../again.ts'
import { type Cut, cut } from '../cut.ts'
import { alone } from '../host.ts'
import { save, textOf } from '../saved.ts'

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
  both: async (n, ctx) => { await Promise.all([ctx.data.tea.take(n), ctx.data['slow' + n].slow(n), ctx.data['b' + n].set({ left: n })]) },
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
      for (const [i, call] of cut(lineOf(bytes('1-0.tape'), bytes('1.lines'), 'group', !fs.existsSync(path.join(out, s, '1.end')))).entries()) {
        // One that the kill cut short has nothing to be held to past there.
        if (!ended(call)) continue
        ran.set(s, (ran.get(s) ?? 0) + 1)
        try { one.set(call.method, textOf((await save(call as Cut, apps[call.table] as App, { client, patience: 40 })).saved)) } catch (e) { red.push(`${s} call ${i}, ${call.method}: ${(e as Error).message}`) }
      }
    }
  })
  assert.deepEqual(red, [])
  assert.ok(ran.size > 1)
  assert.equal(one.size, 6)
  await Promise.all([...one].map(async ([method, text]) => {
    const r = await again(write(`${method}.case`, text), method === 'say' ? CHAT : STOCK)
    assert.deepEqual([r.differs, r.reached, r.repeats], [null, [], true], method)
  }))
})
