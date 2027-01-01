// A server that `node` alone starts, with nothing set (cli/DESIGN.md 2.2): its folder's own, which
// every command and a client find as they find `fero run`'s, over the same rows.
import test from 'node:test'
import assert from 'node:assert/strict'
import path from 'node:path'
import { until } from '../../server/test/real.ts'
import { ENTRY, lives, project } from './project.ts'

type Project = Awaited<ReturnType<typeof project>>
/** Starts the project's server file by `node` alone, and waits until its open is done. */
const node = async (p: Project, ...flags: string[]) => {
  const s = p.start(['server.ts', ...flags])
  await until('it is up', () => s.out.length > 0 || s.child.exitCode !== null)
  return s
}

test('node alone: a client and each command find it, a second is a run of its own, and fero run goes on with its rows', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  const a = await node(p)
  assert.deepEqual(a.out, ['hello v1'])
  assert.match(a.err.join('\n'), /^fero: this folder's server; its rows are kept in .*$/)
  assert.equal((await p.fero('set', 'orders', 'o-1', '{"qty":2}')).code, 0)
  const own = p.start(['client.ts'])
  assert.equal(await own.code, 0, own.err.join('\n'))
  assert.deepEqual(own.out, ['{"qty":2}'])
  const s = await p.state()
  assert.deepEqual([s?.run, s?.pid, s?.file, s?.servers.map((v) => [v.pid, v.state])], ['1', a.child.pid, path.join(p.dir, 'server.ts'), [[a.child.pid, 'up']]])
  assert.match((await p.fero('ls')).out, /^shop {2,}1 of 1 {2,}orders /m)
  assert.match((await p.fero('logs')).err, /node/)

  // A second start is the folder's next run, with rows of its own.
  const b = await node(p)
  assert.match(b.err.join('\n'), /^fero: run 2 of this folder, which FERO_RUN=2 joins; its rows are kept in .*$/)
  assert.equal((await p.fero('get', 'orders', 'o-1', '--as', '2')).code, 1)
  const joined = p.start(['client.ts', '--fero.run=2'])
  assert.equal(await joined.code, 0, joined.err.join('\n'))
  assert.deepEqual(joined.out, ['undefined'])

  // What that server starts is in its run.
  p.write('parent.ts', `import { fero } from ${ENTRY}
const orders: any = await fero('orders', { server: true })
await orders.set(['o-1'], 3)
const child = fero.spawn('client.ts')
await child.exited
await orders.close()
`)
  const parent = p.start(['parent.ts'])
  assert.equal(await parent.code, 0, parent.err.join('\n'))
  assert.match(parent.err.join('\n'), /run 3 of this folder/)
  assert.match(parent.out.join('\n'), /\] 3$/)
  // A client's process is in the client's run, so it serves no other.
  p.write('late.ts', `import { fero } from ${ENTRY}
await fero('orders')
await fero('orders', { server: true })
`)
  const late = p.start(['late.ts'])
  assert.equal(await late.code, 1)
  assert.match(late.err.join('\n'), /the run 1 of this folder is up already/)
  assert.match(late.err.join('\n'), /--fero\.run=<name> after its file/)

  // Ctrl-C on one, a kill of the other: each starts again on its rows, by either way.
  b.child.kill('SIGINT')
  assert.equal(await b.code, 0)
  a.child.kill('SIGKILL')
  await a.code
  assert.deepEqual(JSON.parse((await p.fero('ls', '--json')).out), [])
  const r = p.run()
  await until('ready', () => r.saw('ready') === 1 || r.child.exitCode !== null)
  assert.equal(r.err.join('\n'), '')
  assert.equal((await p.fero('get', 'orders', 'o-1')).out, '{ "qty": 2 }')
  assert.equal((await p.fero('set', 'orders', 'o-2', '1')).code, 0)
  r.child.kill('SIGINT')
  assert.equal(await r.code, 0)
  const again = await node(p)
  assert.deepEqual(JSON.parse((await p.fero('get', 'orders', '--json')).out), { 'o-1': { qty: 2 }, 'o-2': 1 })
  const { project: whole = '' } = await p.state() ?? {}
  again.child.kill('SIGTERM')
  assert.equal(await again.code, 0)
  assert.ok(!lives(again.child.pid ?? 0))

  // One that holds its door and can not answer yet, as while it starts after a kill, is not told as none.
  await p.silent(whole)
  const [ls, get, exec, logs] = await Promise.all([p.fero('ls'), p.fero('get', 'orders'), p.fero('exec', 'node', 'client.ts'), p.fero('logs')])
  assert.match(ls.err, /^shop is up and does not answer\./)
  assert.doesNotMatch(ls.err, /no folder's server runs/)
  for (const c of [get, exec, logs]) assert.match(c.err, /shop is up and does not answer/)
  // It does not hide the others, nor they it.
  await p.answering({ project: 'billing-00000000', run: '1', home: '/a/billing' }, 'bills')
  assert.equal((await p.fero('ls', 'billing/bills')).code, 0)
  await p.answering({ project: 'shop-00000000', run: '1', home: '/b/shop' }, 'orders')
  const two = await p.fero('ls')
  assert.match(two.err, new RegExp(`^${whole} is up and does not answer\\.`))
  assert.match(two.out, /^shop-00000000 .* \/b\/shop$/m)
  assert.match((await p.fero('ls', 'shop/orders')).err, new RegExp(`shop/orders may be .*${whole}, which does not answer`))
  assert.match((await p.fero('ls', 'other/bills')).err, /shop is up and does not answer/, 'which may hold it')
  await p.silent('other-00000000')
  assert.match((await p.fero('ls', 'other/bills')).err, /other is up and does not answer/)
})

test('node alone where it can not be the folder\'s own is refused, and says what to do', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  const half = await node(p, '--fero.me=0')
  assert.equal(await half.code, 1)
  assert.match(half.err.join('\n'), /fero: config \(refused\): no hosts and no dir, beside me from --fero\.me/)
  const r = p.run('--copies', '3')
  await until('three have their place', () => r.saw('start') === 1)
  r.child.kill('SIGINT')
  await r.code
  const one = await node(p)
  assert.equal(await one.code, 1)
  assert.match(one.err.join('\n'), /the rows in .* are of 3 servers, and this is one/)
  assert.deepEqual(JSON.parse((await p.fero('ls', '--json')).out), [])
  // Another project's server has no part in this one's rows, whether or not that one is up.
  const mine = await node(p, '--fero.run=own')
  const other = await node(p, '--fero.run=own', '--fero.project=other')
  assert.equal(await other.code, 1)
  assert.match(other.err.join('\n'), /is taken: by a server of this folder that fero can not ask, by one of another project, or by another program/)
  mine.child.kill('SIGINT')
  assert.equal(await mine.code, 0)
  const later = await node(p, '--fero.run=own', '--fero.project=other')
  assert.equal(await later.code, 1)
  assert.match(later.err.join('\n'), /it holds project "shop-\w+@own", not "other@own".*start this one beside it/s)
  // Rows in an older form stay as they are, and the way on is named.
  p.write('.fero/old/m1/e1/journal-1-1', 'rows')
  const old = await node(p, '--fero.run=old')
  assert.equal(await old.code, 1)
  assert.match(old.err.join('\n'), /dir-version \(refused\): .*journal-1-1.*Another version of fero wrote it\..* or start with no rows: fero run --as <name>/s)
  // With a name of its own it starts beside them.
  const beside = await node(p, '--fero.run=b')
  assert.match(beside.err.join('\n'), /run b of this folder/)
  beside.child.kill('SIGINT')
  assert.equal(await beside.code, 0)
})

test('a client whose run is not up says which other run is, and goes on once its own starts', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  await node(p, '--fero.run=fresh')
  const c = p.start(['client.ts'])
  await until('it says so', () => c.err.length > 0)
  assert.equal((await p.start(['client.ts', '--fero.run=fresh']).code), 0, 'as it was told')
  await node(p)
  assert.equal(await c.code, 0, c.err.join('\n'))
  assert.deepEqual([c.err, c.out], [['fero: still waiting for a server of this project\'s run 1. To join a run that is up, start this program with FERO_RUN=fresh.'], ['undefined']])
  // With its own run up, one that waits for a resource nobody opened is told of no other.
  p.write('menu.ts', `import { fero } from ${ENTRY}
await (await fero('menu', { connect: { wait: 1500 } })).close()
`)
  const menu = p.start(['menu.ts'])
  assert.equal(await menu.code, 0)
  assert.match(menu.err.join('\n'), /^fero: no server of menu in the project shop-\w+ answered in 1\.5 s[^\n]*$/)
})

test('a resource with methods is changed by them alone, and call runs one', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  p.write('server.ts', `import { fero, op } from ${ENTRY}
await fero('shop', { server: true, methods: {
  fill: { at: 'row', async run(n: number, ctx: any) { await ctx.at.set({ stock: n }) } },
  sell: { at: 'row', async run(n: number, ctx: any) {
    if (n < 1) throw new Error('sell 1 or more')
    return { left: (await ctx.at.stock.set(op.incr(-n))).value }
  } },
  motto: () => 'open late',
  greet: (who: unknown) => ({ hello: who }),
  crash: { at: 'row', run: () => process.exit(1) },
} })
console.log('up')
`)
  await node(p)
  const said = async (...words: string[]): Promise<[number | null, string]> => { const { code, out, err } = await p.fero(...words); return [code, out + err] }
  const only = 'fero: methods-only (refused)\n      Call one of its methods: fill, sell, motto, greet, crash.'
  assert.deepEqual(await said('set', 'shop', 'tea', 'stock', '5'), [1, only])
  assert.deepEqual(await said('remove', 'shop', 'tea'), [1, only])
  assert.deepEqual(await said('call', 'shop', 'tea', 'fill', '5'), [0, 'done  shop tea fill 5'])
  assert.deepEqual(await said('call', 'shop', 'tea', 'sell', '2'), [0, '{ "left": 3 }'])
  assert.deepEqual(await said('call', 'shop', 'tea', 'sell', '1', '--json'), [0, '{"left":2}'])
  assert.deepEqual(await said('call', 'shop', 'motto'), [0, 'open late'])
  assert.deepEqual(await said('call', 'shop', 'greet', 'Ann'), [0, '{ "hello": "Ann" }'], 'no row greet: a method of the whole resource, and its value')
  assert.deepEqual(await said('call', 'shop', 'greet', '"sell"'), [0, '{ "hello": "sell" }'], 'a method\'s name as text')
  assert.deepEqual(await said('call', 'shop', 'tea', 'sel'), [1, 'fero: no-such-method (refused)\n      Call one of its methods: fill, sell, motto, greet, crash.'], 'tea is no method')
  assert.match((await said('call', 'shop', 'tea', 'sell', '0'))[1], /^fero: threw \(refused\): sell 1 or more\n/)
  assert.deepEqual(await said('call', 'shop', 'tea', 'sel', '1'), [1, 'fero: no-such-method (refused)\n      Call one of its methods: fill, sell, motto, greet, crash.'])
  assert.deepEqual(await said('call', 'shop', 'sell'), [2, 'fero: sell is called on a row\n      Type fero call shop <row> sell [value]'])
  assert.deepEqual(await said('call', 'shop', 'tea', 'motto'), [2, 'fero: motto is called on the whole of shop\n      Type fero call shop motto [value]'])
  assert.deepEqual(await said('get', 'shop'), [0, 'row  stock\ntea  2'])
  assert.deepEqual(await said('call', 'shop', 'tea', 'crash'), [1, 'fero: no answer came, so it may have happened or not (unknown)\n      Read the row before you try again.'])
})
