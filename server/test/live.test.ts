// What a process shares among the resources it opens (spec/SHELL.md 2.12), at a real server over
// loopback, in this process, with a client of its own on a socket: the first open that needs one
// starts it, later opens share it, and the last close ends it. A write is answered `done` and its
// row seen through `connect`, and call 4 names the resource. And a stream (spec/SURFACE.md 5.18,
// S1): the kernel reads call 8's `{ rows: false }`, and its leader takes a whole-row set and
// refuses a field write, an op, a guard and a remove `no-rows`, from the client and from the
// server's handle. One server a process, so this file of its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { FeroError, fero, op, type ServerOpened } from '../index.ts'
import { Main, currentMain } from '../main.ts'
import type { Ctx } from '../handler/ctx.ts'
import { health, settingsNow } from '../shell.ts'
import { liveClient } from '../../client/src/live.ts'
import { endAll, ownDir, port, until } from './real.ts'

// What this machine's variables say is no part of these tests.
for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RENDEZVOUS', 'FERO_RUN']) Reflect.deleteProperty(process.env, k)
const LIMIT = { timeout: 60_000 }
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-live-'))
after(() => {
  endAll()
  fs.rmSync(scratch, { recursive: true, force: true })
})

interface Lens { connect(fn: (value: unknown) => void): unknown }
/** What this file reads of a client's rows, or of one. */
interface Read { get(): Promise<unknown>, connect(): { ready: Promise<unknown>, value: unknown, disconnect(): void } }
const plain = (v: unknown): unknown => JSON.parse(JSON.stringify(v))

/** What a server of its own starts with: a dir and an address no other test has. */
const place = async (): Promise<{ project: string, hosts: string[], me: number, dir: string }> =>
  ({ project: 'live-test', hosts: [`127.0.0.1:${await port()}`], me: 0, dir: ownDir(scratch) })
const isConfig = (re: RegExp) => (e: unknown): boolean => e instanceof FeroError && e.code === 'config' && re.test(e.message)
/** Waits until both groups of `name` are led here. */
const led = (name: string): Promise<void> => until('both groups led here', () => health().groups.filter((g) => g.name === name && g.role === 'leads' && g.leader === 1).length === 2)

test('a server and a client in one process: each starts at its first open, a client\'s write is seen by both, and each ends at its own last close', LIMIT, async () => {
  const at = await place()
  assert.equal(settingsNow(), null)
  const listeners = (): number => process.listenerCount('SIGINT')
  const before = listeners()
  const served = await fero('orders', { server: true, ...at }) as ServerOpened
  await led('orders')
  const h = health()
  assert.ok(h.durable !== null, 'the journal\'s durable mark')
  assert.equal(listeners(), before + 1)
  assert.deepEqual(h.groups.filter((g) => g.name === 'orders').map((g) => g.group).sort(), [0, 1], 'both groups of orders, named')
  assert.ok(h.groups.every((g) => /^[0-9a-f]{32}$/.test(g.id)), 'each id in hex')

  assert.equal(liveClient(), null)
  // The project is the process's.
  const orders = await fero('orders', { hosts: at.hosts })
  assert.equal(liveClient()?.project, 'live-test')
  let rows: unknown = null
  ;(orders.data as Lens).connect((v) => { rows = v })
  await orders.set(['k1'], 41)
  await orders.set(['k2'], { qty: 2 })
  await until('the rows seen through connect', () => JSON.stringify(rows) === JSON.stringify({ k1: 41, k2: { qty: 2 } }))
  // The server's own view agrees.
  const seen: unknown[] = []
  const obj = {}
  Object.defineProperty(obj, 'v', { set: (x: unknown) => { seen.push(JSON.parse(JSON.stringify(x))) }, enumerable: true })
  ;(served.data as unknown as { connect(o: object, k: string): void }).connect(obj, 'v')
  await until('the server\'s view', () => JSON.stringify(seen.at(-1)) === JSON.stringify({ k1: 41, k2: { qty: 2 } }))

  await orders.close()
  assert.equal(liveClient(), null, 'the client ended')
  assert.ok(settingsNow() !== null, 'the server runs on')
  assert.equal(await served.close(), true)
  assert.equal(settingsNow(), null, 'and ended with its last')
  assert.equal(listeners(), before, 'Ctrl-C is Node\'s own again')
  assert.throws(() => health(), /no server runs/)
  // The rows are there for the next.
  const again = await fero('orders', { server: true, ...at }) as ServerOpened
  await until('its rows', () => JSON.stringify(again.data.get()) === JSON.stringify({ k1: 41, k2: { qty: 2 } }))
  await again.close()
})

test('rows a client kept are shown at once by a new link, and a get() beside it waits for the server\'s word on them, with news or with none (share.3; V5-116)', LIMIT, async () => {
  const at = await place()
  const served = await fero('kept', { server: true, ...at }) as ServerOpened
  await led('kept')
  const kept = await fero('kept', { hosts: at.hosts, hold: '1MB', linger: { ms: 0 } })
  const { data } = kept as unknown as { data: Read & Record<string, Read> }
  await kept.set(['a'], 1)
  await kept.set(['b'], 1)
  for (const [on, was] of [[data, { a: 1, b: 1 }], [data['a'] as Read, 1]] as const) {
    for (const news of [false, true]) {
      const old = on.connect()
      await old.ready
      old.disconnect()
      if (news) await served.set(['a'], 2)
      const link = on.connect()
      const got = on.get()
      await link.ready
      if (!news) assert.deepEqual(plain(link.value), was, 'the kept rows, at once')
      // With none, nothing but the word answers it.
      assert.deepEqual(plain(await got), news ? JSON.parse(JSON.stringify(was).replace(/1/, '2')) : was)
      link.disconnect()
      await served.set(['a'], 1)
    }
  }
  await kept.close()
  await served.close()
})

test('later opens share the server: a key given again is taken, one unlike what runs is config, naming both (config-cascade.3)', LIMIT, async () => {
  const at = await place()
  const both = [fero('orders', { server: true, ...at }), fero('totals', { server: true })]
  const [orders, totals] = await Promise.all(both) as [ServerOpened, ServerOpened]
  const main = currentMain()
  const more = await fero('bills', { server: true, ...at }) as ServerOpened
  assert.equal(currentMain(), main, 'one server')
  await assert.rejects(fero('x', { server: true, ...at, dir: path.join(scratch, 'other') }), isConfig(/dir ".*other", while this process runs with dir/))
  await assert.rejects(fero('x', { server: true, listen: false }), isConfig(/listen false, while this process runs with listen true/))
  await assert.rejects(fero('x', { hosts: at.hosts, project: 'other' }), isConfig(/project "other", while this process runs with project "live-test"/))
  assert.equal(liveClient(), null, 'a refused open starts nothing')
  const client = await fero('orders', { ...{ hosts: at.hosts }, project: 'live-test' })
  await assert.rejects(fero('x', { hosts: at.hosts, project: 'other' }), isConfig(/project "other"/))
  await client.close()
  await more.close()
  await totals.close()
  assert.equal(currentMain(), main, 'orders is open still')
  // An open in the same step as the last close keeps the server.
  const closed = orders.close()
  const next = fero('orders', { server: true })
  await closed
  assert.equal(currentMain(), main)
  await (await next).close()
  assert.equal(settingsNow(), null)
})

test('an open that is refused, and a start that fails, leave no server, and the next open starts one', LIMIT, async () => {
  const at = await place()
  const no = (more: Record<string, unknown>, re: RegExp): Promise<void> => assert.rejects(fero('orders', { server: true, ...at, ...more }), isConfig(re))
  await no({ copies: 3 }, /copies asks for 3 voters, and this cluster has 1 host/)
  await no({ methods: { m: 1 } }, /the method m, which is not a function/)
  await assert.rejects(fero('orders', { server: true, ...at, methods: { set: () => 1 } }), (e: unknown) => e instanceof FeroError && e.code === 'bad-name')
  await no({ listen: false }, /listen: false, which only a test world has yet/)
  await no({ validation: {} }, /the option validation/)
  await no({ run: 'x' }, /the option run/)
  await assert.rejects(fero('#x', { server: true, ...at }), (e: unknown) => e instanceof FeroError && e.code === 'bad-name')
  assert.equal(settingsNow(), null)
  assert.deepEqual(fs.readdirSync(at.dir), [], 'nothing was written')
  // The system's words are in the message (V5-61).
  await no({ dir: path.join(scratch, 'no', 'such', 'dir') }, /the server did not start: .*No such file or directory/)
  assert.equal(settingsNow(), null)
  // A fault of the line's is thrown as it was, and holds no process.
  const { open } = Main.prototype
  Main.prototype.open = () => { throw new Error('the line refused') }
  try { assert.throws(() => { void fero('orders', { server: true, ...at }) }, /the line refused/) } finally { Main.prototype.open = open }
  await until('the server ended', () => settingsNow() === null)
  await (await fero('orders', { server: true, ...at })).close()
})

test('a dir started at another address is the same root: its rows are there, and it starts again at its own (spec/DISK.md 2.9)', LIMIT, async () => {
  const at = await place()
  const first = await fero('orders', { server: true, ...at }) as ServerOpened
  await first.set(['k'], 1)
  await first.close()
  // The peer id is the root's id's, so its copies' configs name this server at any address.
  const moved = await fero('orders', { server: true, ...at, hosts: [`127.0.0.1:${await port()}`] }) as ServerOpened
  await until('its rows at the new address', () => JSON.stringify(moved.data.get()) === JSON.stringify({ k: 1 }))
  await moved.set(['k'], 2)
  await moved.close()
  assert.equal(settingsNow(), null)
  const again = await fero('orders', { server: true, ...at }) as ServerOpened
  await until('its rows at its own again', () => JSON.stringify(again.data.get()) === JSON.stringify({ k: 2 }))
  await again.close()
})

test('a client\'s open beside a server looks where that server is found', LIMIT, async () => {
  const served = await fero('orders', { server: true, ...await place(), rendezvous: `127.0.0.1:${await port()}` }) as ServerOpened
  await served.set(['k'], 1)
  const orders = await fero('orders') as unknown as { data: { k: { get(): Promise<unknown> } }, close(): Promise<boolean> }
  assert.equal(await orders.data.k.get(), 1)
  await orders.close()
  await served.close()
})

test('a server started beside a client is of the client\'s project, whatever a layer says', LIMIT, async () => {
  const at = await place()
  const { project, ...more } = at
  // No server is up yet, so this one waits.
  const reads = fero('orders', { hosts: at.hosts, project })
  const served = await fero('orders', { server: true, ...more }) as ServerOpened
  assert.equal(settingsNow()?.project, project)
  await (await reads).close()
  await served.close()
})

test('an open that waited for a start that failed goes on with its own settings', LIMIT, async (t) => {
  // A folder that can hold no rows.
  const d = fs.mkdtempSync(path.join(scratch, 'p-'))
  fs.writeFileSync(path.join(d, 'package.json'), '{}')
  fs.writeFileSync(path.join(d, '.fero'), '')
  const was = process.cwd()
  process.chdir(d)
  t.after(() => { process.chdir(was) })
  const at = await place()
  const folders = assert.rejects(fero('bills', { server: true }), isConfig(/no run could start in /))
  const orders = await fero('orders', { server: true, ...at }) as ServerOpened
  await folders
  assert.equal(settingsNow()?.dir, at.dir)
  await orders.close()
})

test('a deriver holds the server after the handles it was given are closed, until its stop()', LIMIT, async () => {
  const orders = await fero('orders', { server: true, ...await place() }) as ServerOpened
  const totals = await fero('totals', { server: true }) as ServerOpened
  const run = fero.derive(orders, totals, () => {})
  await orders.close()
  await totals.close()
  assert.ok(settingsNow() !== null)
  await run.stop()
  await until('the server ended', () => settingsNow() === null)
})

test('a method on the root reads its own write back, a row of the other group and every row, from this server\'s copy (spec/METHODS.md pick 6); one on a row reads its own write before it is kept, and calls at once to it run one by one (method-steps.1)', LIMIT, async () => {
  const at = await place()
  type Row = { get(o?: unknown): Promise<unknown>, set(v: unknown): PromiseLike<{ version: string }>, qty: Row, take(n: number): PromiseLike<number> }
  const served = await fero('orders', {
    server: true, ...at,
    methods: {
      async look(id: string, ctx: Ctx) {
        const root = ctx.data as Row & Record<string, Row>
        const row = root[id]!
        const was = await row.qty.get()
        const ack = await row.set({ qty: (was as number) - 1 })
        const now = await row.get({ version: true }) as { value: unknown, version: string }
        return { was, now: now.value, same: now.version === ack.version, other: await root.k2!.get(), rows: Object.keys(await root.get() as object).sort(), took: await row.take(1) }
      },
      take: {
        at: 'row',
        async run(n: number, ctx: Ctx) {
          const row = ctx.at as Row
          const was = await row.qty.get() as number
          if (was < n) throw new Error('sold out')
          await row.set({ qty: was - n })
          return await row.qty.get()
        },
      },
    },
  }) as ServerOpened
  await led('orders')
  const orders = await fero('orders', { hosts: at.hosts })
  // The rows are the server's own writes: a client writes them through a method alone.
  await served.set(['k1'], { qty: 9 })
  await served.set(['k2'], 'two')
  const data = orders.data as unknown as { look(id: string): PromiseLike<unknown>, k1: Row }
  assert.deepEqual(await data.look('k1'), { was: 9, now: { qty: 8 }, same: true, other: 'two', rows: ['k1', 'k2'], took: 7 })
  const all = await Promise.allSettled(Array.from({ length: 10 }, () => data.k1.take(1)))
  assert.deepEqual(all.map((r) => (r.status === 'fulfilled' ? r.value : (r.reason as FeroError).reason)).sort(), [0, 1, 2, 3, 4, 5, 6, 'sold out', 'sold out', 'sold out'])
  await orders.close()
  await served.close()
})

test('a stream: the leader takes a whole-row set, and refuses a field write, an op, a guard and a remove no-rows, from a client and from the server\'s handle (stream-rows.1, .2)', LIMIT, async () => {
  const at = await place()
  const served = await fero('ticks', { server: true, rows: false, ...at }) as ServerOpened
  await led('ticks')
  assert.throws(() => served.data, (e: unknown) => e instanceof FeroError && e.code === 'no-rows', 'the handle\'s data')
  const ticks = await fero('ticks', { hosts: at.hosts })
  const noRows = (e: unknown): boolean => e instanceof FeroError && e.code === 'no-rows' && e.outcome === 'refused'
  const refused = (h: PromiseLike<unknown>, what: string): Promise<void> => assert.rejects(Promise.resolve(h), noRows, what)
  for (const f of [ticks, served]) {
    const ack = await f.set(['k1'], { n: 1 })
    assert.equal(typeof ack.version, 'string', 'a whole-row set is taken')
    await refused(f.set(['k1', 'n'], 2), 'a field write')
    await refused(f.set(['k1'], op.merge({ n: 3 })), 'an op')
    await refused(f.set(['k1'], { n: 4 }, { if: { present: true } }), 'a guard')
    await refused(f.remove(['k1']), 'a remove')
    assert.equal(typeof (await f.set(['k2'], 5)).version, 'string', 'a set after the refusals is taken')
  }
  await ticks.close()
  await served.close()
})
