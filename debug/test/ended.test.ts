// The call that ended its server (debug/DESIGN.md 2.4, 5 bar 7): a method's throw that nothing
// catches takes the process with it. The folder alone gives that call, the last that came up; a file
// keeps it; run again, the same code throws the same, and mended code does not. Where the server
// ended before the call did, it is run on to see what comes of it.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero } from '../../server/index.ts'
import { endAll, ownDir, port, until } from '../../server/test/real.ts'
import { again, fromOf, keep } from '../again.ts'
import { cut, hasEnd } from '../cut.ts'
import { type Found, callOf, lineCalls } from '../front.ts'

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-ended-'))
after(() => { endAll(); fs.rmSync(dir, { recursive: true, force: true }) })
const write = (name: string, text: string): string => {
  const file = path.join(dir, name)
  fs.writeFileSync(file, text)
  return file
}

/** A van is looked for some time after the row was read: of a row that says more than two, none is there. */
const SHOP = `import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
const [dir, host] = process.argv.slice(2)
const van = (row, to) => { setTimeout(() => { if (row.n > 2) throw new Error('no van to ' + to) }, 10) }
await fero('orders', { server: true, project: 'ended', hosts: [host], me: 0, dir, methods: {
  place: { at: 'row', async run(n, ctx) { await ctx.at.set({ n }) } },
  ship: { at: 'row', async run({ to }, ctx) { van(await ctx.at.get(), to); await ctx.at.set({ n: 0 }) } },
  round: async ({ to }, ctx) => { van(await ctx.data.o3.get(), to); await new Promise((ok) => { setTimeout(ok, 50) }); return 'sent' },
} })
console.log('up')
`

for (const method of ['ship', 'round'] as const) {
  test(`the call of a method on ${method === 'ship' ? 'a row' : 'the root'} that ended its server is in the folder, and throws the same again`, { timeout: 120_000 }, async () => {
    const shop = write(`${method}.ts`, SHOP), root = ownDir(dir), host = `127.0.0.1:${await port()}`
    const child = fero.spawn(shop, [root, host])
    await until('the server up', () => child.out.includes('up'), 60_000)
    type Methods = Record<string, (arg: unknown) => Promise<unknown>>
    const { data } = await fero('orders', { hosts: host, project: 'ended' }) as unknown as { data: Methods & Record<string, Methods> }
    for (let n = 1; n < 5; n++) await data[`o${n}`]?.['place']?.(n)
    const on = method === 'ship' ? data['o3'] as Methods : data
    on[method]?.({ to: 'Leeds' }).catch(() => {})
    assert.equal(await child.exited, 1)
    endAll()

    const [start = ''] = fs.readdirSync(path.join(root, 'runs')), at = path.join(root, 'runs', start)
    const files = fs.readdirSync(at).filter((f) => f.startsWith('tape-0-')).map((f) => path.join(at, f))
    const last = cut([...lineCalls(files)]).at(-1)
    assert.ok(last !== undefined)
    assert.deepEqual([last.method, last.arg], [method, { to: 'Leeds' }])

    const { text, differs, threw, reached } = await keep(fromOf(callOf(files, last) as Extract<Found, { call: unknown }>), shop, ['to'])
    assert.deepEqual([differs, reached, threw?.split('\n')[0]], [null, [], 'Error: no van to Leeds'])
    assert.doesNotMatch(text, /Leeds/)
    const file = write(`${method}.case`, text), same = await again(file, shop)
    assert.match(same.threw ?? '', new RegExp(`^Error: no van to Xxxxx\\n    at .*${method}.ts:3:`))
    const mended = await again(file, write(`mended-${method}.ts`, SHOP.replace('n > 2', 'n > 3')))
    assert.deepEqual([same.differs, mended.differs, mended.threw], [null, null, null])
    if (method === 'ship') return assert.deepEqual([same.now, mended.now], [null, null])
    // Its server ended before it did: it goes on to where the throw would end another, or to its own end.
    assert.ok(same.now !== null && mended.now !== null && !hasEnd(same.now))
    assert.equal(mended.now.turns.flatMap((t) => t.did).findLast((d) => d.kind === 'end')?.end.value, 'sent')
    // Code that now asks for more first comes to the throw as well.
    const more = await again(file, write('more.ts', SHOP.replace('ctx) => { van(await ctx.data.o3', "ctx) => { await ctx.data.o9.set({ n: 1 }); van(await ctx.data.o3")))
    assert.match(more.threw ?? '', /^Error: no van to Xxxxx/)
  })
}
