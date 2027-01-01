// A table removed and opened again in one life (spec/DROP.md 3): its server's recording is cut into
// calls past the removal, and a call to the new table does the same again, as one to the old does.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero } from '../../server/index.ts'
import { endAll, ownDir, port, until } from '../../server/test/real.ts'
import { again, keep } from '../again.ts'
import { cut } from '../cut.ts'
import { type Found, callOf, lineCalls } from '../front.ts'

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-debug-drop-'))
after(() => { endAll(); fs.rmSync(dir, { recursive: true, force: true }) })

const SHOP = `import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
const [dir, host] = process.argv.slice(2)
const orders = () => fero('orders', { server: true, project: 'dropped', hosts: [host], me: 0, dir, methods: {
  place: async (n, ctx) => { const was = await ctx.data.o1.get(); await ctx.data.o1.set({ n }); return was?.n ?? 'new' },
} })
await orders()
await fero('shop', { server: true, methods: { clear: async () => { await fero.drop('orders'); await orders() } } })
console.log('up')
`

test('a call to a table whose name was removed before does the same again', { timeout: 120_000 }, async () => {
  const shop = path.join(dir, 'shop.ts'), root = ownDir(dir), host = `127.0.0.1:${await port()}`
  fs.writeFileSync(shop, SHOP)
  const child = fero.spawn(shop, [root, host])
  await until('the server up', () => child.out.includes('up'), 60_000)
  type Root = { data: Record<string, (arg?: unknown) => Promise<unknown>>, close: () => Promise<unknown> }
  const at = { hosts: host, project: 'dropped' }, open = async (name: string): Promise<Root> => await fero(name, at) as unknown as Root
  const first = await open('orders'), all = await open('shop'), told: unknown[] = []
  for (const n of [1, 2]) told.push(await first.data['place']?.(n))
  await first.close()
  await all.data['clear']?.()
  const next = await open('orders')
  for (const n of [3, 4]) told.push(await next.data['place']?.(n))
  assert.deepEqual(told, ['new', 1, 'new', 3])
  await all.close()
  await next.close()
  child.child.kill('SIGTERM')
  await child.exited

  const [start = ''] = fs.readdirSync(path.join(root, 'runs')), runs = path.join(root, 'runs', start)
  const files = fs.readdirSync(runs).filter((f) => f.startsWith('tape-0-')).map((f) => path.join(runs, f))
  const calls = cut([...lineCalls(files)])
  assert.deepEqual(calls.map((c) => c.method), ['place', 'place', 'clear', 'place', 'place'])
  // The server's own client asks what the new table is, as it asked of the first.
  assert.deepEqual(calls.map((c) => c.turns.flatMap((t) => t.told).filter((x) => x.kind === 'learned').length), [1, 0, 0, 1, 0])
  for (const [i, call] of calls.entries()) if (call.method === 'place') {
    const { text } = await keep(callOf(files, call) as Extract<Found, { call: unknown }>, shop, []), file = path.join(dir, `${i}.case`)
    fs.writeFileSync(file, text)
    const { differs, threw } = await again(file, shop)
    assert.deepEqual([differs, threw], [null, null], text)
  }
})
