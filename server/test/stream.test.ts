// J-stream (spec/SURFACE.md 5.18, S1; server/DESIGN.md 2.10, checks 7 and 8): a server's open
// with `rows: false`, a stream, on a scripted line. `rows` is false or true, as if left out, and
// a stream takes no `methods`: anything else is `config` before any call. Call 8's options are
// `{ rows: false }` for a stream, else the empty object. A second open of the name in a life with
// another `rows` is `config` naming both, after a close too. A stream's handle throws `no-rows` on
// `data` (`stream-rows.2`).
// That the kernel reads the options, and its leader refuses a write a stream does not take, is
// live.test.ts's, on a real server.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import { lifeData } from '../backing.ts'
import { OPENED } from '../items.ts'
import { aroundMain, opened, outcome, take } from './stub.ts'
import { FeroError, hintOf } from '../../client/src/error.ts'

/** `{ rows: false }` as a value's bytes (SHAPES 8): an object of one field, `rows`, false. */
const ROWS_FALSE = Uint8Array.of(8, 1, 4, 0x72, 0x6f, 0x77, 0x73, 3)

/** The empty object as a value's bytes. */
const EMPTY = Uint8Array.of(8, 0)

const said = (x: unknown): string => (x instanceof FeroError ? `${x.code} ${x.outcome}: ${x.message}` : x instanceof Error ? `error: ${x.message}` : String(x))

/** Waits for `p`, refused `config` naming `named`, with `config`'s own hint: the open's `rows`
 * refusals add a detail and no words of their own. */
const config = async (p: PromiseLike<unknown>, named: string, why = named): Promise<void> => {
  const x = await outcome(p)
  assert.ok(said(x).startsWith('config refused: ') && said(x).includes(named), `${said(x)} (${why})`)
  assert.equal((x as FeroError).hint, hintOf('config'), why)
}

test('S1: rows: false opens a stream, call 8 carrying { rows: false }; rows: true or left out carries the empty object (2.10, check 8)', async () => {
  await aroundMain({}, async (line) => {
    void fero('ticks', { server: true, rows: false })
    void fero('orders', { server: true, rows: true })
    void fero('totals', { server: true })
    // rows alone is a server's marker, as any server key is.
    void fero('beats', { rows: false })
    assert.deepEqual(line.calls, [
      { call: 'open', name: 'ticks', opts: ROWS_FALSE },
      { call: 'open', name: 'orders', opts: EMPTY },
      { call: 'open', name: 'totals', opts: EMPTY },
      { call: 'open', name: 'beats', opts: ROWS_FALSE },
    ])
  })
})

test('S1: rows that is not true or false, and rows: false with methods, are refused config with no call (2.10, check 7)', async () => {
  await aroundMain({}, async (line) => {
    for (const rows of [0, 1, 'false', null, {}, []]) {
      await config(fero('ticks', { server: true, rows }), 'rows that is not true or false', JSON.stringify(rows))
    }
    for (const methods of [{}, { stamp: () => 1 }, 'x']) {
      await config(fero('ticks', { server: true, rows: false, methods }), 'methods with rows: false')
    }
    assert.deepEqual(line.calls, [])
    // rows: true is as if left out: it takes methods.
    void fero('orders', { server: true, rows: true, methods: {} })
    assert.deepEqual(line.calls, [{ call: 'open', name: 'orders', opts: EMPTY }])
  })
})

test('S1: a second open of the name with another rows is config naming both, while the first waits and once it is open; the same rows joins the first', async () => {
  await aroundMain({}, async (line, m) => {
    const ticks = fero('ticks', { server: true, rows: false })
    const orders = fero('orders', { server: true })
    assert.deepEqual(line.names(), ['open', 'open'])
    line.calls.length = 0
    // While the first waits for kind 10.
    await config(fero('ticks', { server: true }), 'rows: true, where its first open in this life gave rows: false')
    await config(fero('orders', { server: true, rows: false }), 'rows: false, where its first open in this life gave rows: true')
    assert.deepEqual(line.names(), [], 'a refused open makes no call')
    line.takes.push(take([OPENED, opened(1)], [OPENED, opened(2)]))
    m.turn()
    assert.equal((await outcome(ticks) as ServerOpened).name, 'ticks')
    assert.equal((await outcome(orders) as ServerOpened).name, 'orders')
    line.calls.length = 0
    // Once it is open.
    await config(fero('ticks', { server: true, rows: true }), 'rows: true, where its first open in this life gave rows: false')
    await config(fero('orders', { server: true, rows: false }), 'rows: false, where its first open in this life gave rows: true')
    assert.equal((await outcome(fero('ticks', { rows: false })) as ServerOpened).name, 'ticks', 'the same rows joins the first')
    assert.equal((await outcome(fero('orders', { server: true, rows: true })) as ServerOpened).name, 'orders', 'rows: true is as if left out')
    assert.deepEqual(line.calls, [], 'no second call 8')
  })
})

test('S1: a close keeps the first open\'s rows for the life: a reopen with another rows is config naming both, one with the same opens it again', async () => {
  await aroundMain({}, async (line, m) => {
    const ticks = fero('ticks', { server: true, rows: false })
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    await (await outcome(ticks) as ServerOpened).destroy()
    assert.deepEqual(line.calls.filter((x) => x.call === 'close'), [{ call: 'close', res: 1 }], 'the last handle closes it')
    line.calls.length = 0
    await config(fero('ticks', { server: true }), 'rows: true, where its first open in this life gave rows: false')
    assert.deepEqual(line.calls, [], 'a refused open makes no call')
    void fero('ticks', { server: true, rows: false })
    assert.deepEqual(line.calls, [{ call: 'open', name: 'ticks', opts: ROWS_FALSE }], 'the same rows opens it again')
  })
})

test('S1: a stream\'s handle throws no-rows on data, refused, with its detail and hint (stream-rows.2); a resource that keeps rows gives its data', async () => {
  await aroundMain({ data: lifeData() }, async (line, m) => {
    const ticks = fero('ticks', { server: true, rows: false })
    const orders = fero('orders', { server: true })
    line.takes.push(take([OPENED, opened(1)], [OPENED, opened(2)]))
    m.turn()
    const t = await outcome(ticks) as ServerOpened
    const o = await outcome(orders) as ServerOpened
    let e: unknown = null
    try { void t.data } catch (x) { e = x }
    assert.ok(e instanceof FeroError, said(e))
    assert.deepEqual([e.code, e.outcome, e.resource], ['no-rows', 'refused', 'ticks'])
    assert.match(e.message, /: data on a resource opened with rows: false$/)
    assert.match(e.hint, /^Publish with set\(\)/)
    assert.equal(typeof o.data, 'function', 'a resource that keeps rows gives its data (a lens of data\'s, which is a function)')
    // A second handle of the stream throws the same; a destroyed one throws destroyed first.
    const again = await outcome(fero('ticks', { server: true, rows: false })) as ServerOpened
    assert.throws(() => again.data, (x: unknown) => x instanceof FeroError && x.code === 'no-rows')
    await again.destroy()
    assert.throws(() => again.data, (x: unknown) => x instanceof FeroError && x.code === 'destroyed')
  })
})
