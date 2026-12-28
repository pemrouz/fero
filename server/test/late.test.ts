// What a server's JavaScript does outside a step, over the addon (spec/SHELL.md 2.8): a handler
// that waits on something not fero's, a timer or a fetch, and a handle used after its server's
// stop, once with another server running. And a fault in a step a wake started, in a child
// process, since it ends the process. One server a process, so this file is its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { FeroError, fero, type ServerOpened } from '../index.ts'
import type { Entry } from '../derive/derive.ts'
import type { Ctx } from '../run.ts'
import { port, until } from './real.ts'

const PROJECT = 'late-test'
const LIMIT = { timeout: 60_000 }
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-late-'))
type Server = Awaited<ReturnType<typeof fero.server>>
let server: Server | undefined
let link: Awaited<ReturnType<typeof fero.connect>> | undefined
after(() => {
  try { link?.close() } catch { /* none */ }
  try { server?.stop() } catch { /* none */ }
  fs.rmSync(scratch, { recursive: true, force: true })
})

const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

/** A server of one host, on a dir of its own, with `name` open and led. */
const serving = async (name: string, more: Record<string, unknown> = {}): Promise<{ s: Server, host: string, h: ServerOpened }> => {
  const host = `127.0.0.1:${await port()}`
  const s = await fero.server({ project: PROJECT, hosts: [host], me: 0, dir: fs.mkdtempSync(path.join(scratch, 'd-')) })
  server = s
  const h = await fero(name, { server: true, ...more }) as ServerOpened
  await until('both groups led', () => s.health().groups.filter((g) => g.name === name && g.role === 'leads').length === 2)
  return { s, host, h }
}

test('a handler that waits on a timer answers, and its later write leaves, as soon as it goes on: neither waits for the next wake', LIMIT, async () => {
  const { s, host } = await serving('orders', {
    methods: {
      async value() { await sleep(30); return 'v' },
      async write(_: unknown, ctx: Ctx) { await sleep(30); await (ctx.at as { set(v: unknown): PromiseLike<unknown> }).set(1); return 'w' },
      async many(_: unknown, ctx: Ctx) { await sleep(30); await ctx.batch([{ key: ['k'], value: 1 }]); return 'b' },
    },
  })
  const l = await fero.connect(PROJECT)
  link = l
  const orders = await fero('orders', { hosts: host })
  const row = (orders.data as unknown as { k: { value(): PromiseLike<string>, write(): PromiseLike<string>, many(): PromiseLike<string> } }).k
  const took: number[] = []
  for (const [f, v] of [[() => row.value(), 'v'], [() => row.write(), 'w'], [() => row.many(), 'b']] as const) {
    // Three of each, so that one the client's own lease renew steps by chance hides nothing.
    for (let k = 0; k < 3; k++) {
      const at = performance.now()
      assert.equal(await f(), v)
      took.push(Math.round(performance.now() - at))
    }
  }
  l.close()
  s.stop()
  assert.ok(Math.max(...took) < 1000, `each call in under a second, not ${took.join(', ')} ms`)
})

test('a handle of a stopped server never touches the server that came after it', LIMIT, async () => {
  const first = await serving('orders')
  await first.h.set(['k'], 'mine')
  const data = first.h.data
  first.s.stop()
  const { s, h } = await serving('items')
  await h.set(['k'], 'theirs')
  const destroyed = (e: unknown): boolean => e instanceof FeroError && e.code === 'destroyed' && e.outcome === 'refused'
  assert.throws(() => first.h.data, destroyed, 'data')
  assert.throws(() => JSON.stringify(data), /no server runs/, 'data read before the stop')
  await assert.rejects(Promise.resolve(first.h.set(['k'], 2)), destroyed, 'a write')
  assert.equal(await first.h.destroy(), true)
  assert.equal(await first.h.destroy(), false)
  assert.equal(s.health().groups.filter((g) => g.name === 'items').length, 2, 'items is still open')
  assert.equal(typeof (await h.set(['k'], 3)).version, 'string')
  s.stop()
  assert.equal(await h.destroy(), true, 'with no server running')
})

test('a handle that writes and is destroyed takes nothing from a deriver into the resource, nor from the handle it writes through (open.6)', LIMIT, async () => {
  const { s, h: orders } = await serving('orders')
  const totals = await fero('totals', { server: true }) as ServerOpened
  const ends: string[] = []
  const run = fero.derive(orders, totals, async (e: Entry) => {
    await totals.set([e.partition], e.value, { from: e }).then(() => ends.push('done'), (x: unknown) => ends.push(String((x as FeroError).code)))
  }, { name: 'copy' })
  // `totals` itself has made no write yet: another part of the app seeds a row and lets go.
  const seed = await fero('totals', { server: true }) as ServerOpened
  await seed.set(['seeded'], 1)
  await seed.destroy()
  await orders.set(['k'], 2)
  await until('the deriver\'s write ends', () => ends.length > 0)
  assert.equal(ends[0], 'done')
  await run.stop()
  s.stop()
})

test('a fault in a step that a wake started stops the process, as one in any other step', LIMIT, async () => {
  const at = (file: string): string => JSON.stringify(new URL(file, import.meta.url).href)
  // The fault is planted once the server is quiet, so the next turn is one that a wake starts.
  const src = `
    import { fero } from ${at('../index.ts')}
    import { Main } from ${at('../main.ts')}
    await fero.server({ project: 'late-test', hosts: ['127.0.0.1:${await port()}'], me: 0, dir: ${JSON.stringify(fs.mkdtempSync(path.join(scratch, 'd-')))} })
    const h = await fero('orders', { server: true })
    await h.set(['k'], 1)
    setTimeout(() => {
      Main.prototype.turn = () => { throw new Error('a planted fault') }
      void h.set(['k'], 2)
    }, 200)
    setTimeout(() => { console.log('still runs'); process.exit(0) }, 3000)
  `
  const r = spawnSync(process.execPath, ['--no-warnings', '--input-type=module', '-e', src], { encoding: 'utf8', timeout: 30_000 })
  assert.deepEqual([r.status, r.stdout], [1, ''], r.stderr)
  assert.match(r.stderr, /a planted fault/)
})
