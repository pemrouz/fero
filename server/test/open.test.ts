// J-open (server/DESIGN.md 5.3; 2.10, as built at S5): the open on Node, on a scripted line.
// A server marker opens a server by call 8, anything else is the client's open (open.1); a
// server's open resolves on kind 10 for its number, not at call 8 (open.2); destroy() closes
// at the last handle (open.6); listen: false is one voter (open.8); under a world an unbound
// name is refused before any call (world.1); and a server's options unlike the founding are
// refused `config` (pick 22).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import { Main, useMain } from '../main.ts'
import { OPENED } from '../items.ts'
import { opened, scripted, settle, take, type Script } from './stub.ts'
import { FeroError } from '../../client/src/error.ts'

/** A world, a scripted line and a main thread of `voters`, around `fn`. */
const withMain = async (voters: number, fn: (line: Script, m: Main) => Promise<void>, bound: (name: string) => boolean = () => true): Promise<void> => {
  const { line, done } = scripted(bound)
  const m = new Main({ founding: { voters }, print: () => {} })
  useMain(m)
  try {
    await fn(line, m)
  } finally {
    useMain(null)
    done()
  }
}

/** What a promise came to, once the microtasks have run: its value, its error, or 'waiting'. */
const outcome = async <T>(p: Promise<T>): Promise<T | Error | 'waiting'> => {
  let out: T | Error | 'waiting' = 'waiting'
  p.then((v) => { out = v }, (e: unknown) => { out = e instanceof Error ? e : new Error(String(e)) })
  await settle()
  return out
}

const code = (x: unknown): string => (x instanceof FeroError ? x.code : x instanceof Error ? `error: ${x.message}` : String(x))

test('a server marker opens a server by call 8; a bare name or server: false is the client\'s open (open.1)', async () => {
  await withMain(3, async (line) => {
    const p = fero('orders', { server: true })
    assert.deepEqual(line.calls, [{ call: 'open', name: 'orders', opts: Uint8Array.of(8, 0) }])
    line.calls.length = 0
    // listen alone is a server's marker too.
    void fero('totals', { listen: true })
    assert.deepEqual(line.names(), ['open'])
    line.calls.length = 0
    // The client's open, with no client in this process: refused there, with no call 8.
    assert.match(code(await outcome(fero('totals'))), /no client runs in this process/)
    assert.match(code(await outcome(fero('totals', { server: false, listen: false }))), /no client runs in this process/)
    assert.deepEqual(line.calls, [])
    void p
  })
})

test('a server\'s open resolves on kind 10 for its number, not at call 8 (open.2)', async () => {
  await withMain(3, async (line, m) => {
    const a = fero('totals', { server: true })
    const p = fero('orders', { server: true })
    assert.equal(await outcome(p), 'waiting', 'resolved at call 8')
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    assert.equal(await outcome(p), 'waiting', 'resolved by another resource\'s kind 10')
    line.takes.push(take([OPENED, opened(2)]))
    m.turn()
    const h = await outcome(p) as ServerOpened
    assert.equal(h.name, 'orders')
    assert.equal((await outcome(a) as ServerOpened).name, 'totals')
    // A second open of an open name makes no call 8 and resolves at once.
    line.calls.length = 0
    assert.equal((await outcome(fero('orders', { server: true })) as ServerOpened).name, 'orders')
    assert.deepEqual(line.calls, [])
  })
})

test('a second open while the first waits joins its wait, with no second call 8', async () => {
  await withMain(3, async (line, m) => {
    const p = fero('orders', { server: true })
    const q = fero('orders', { server: true })
    assert.deepEqual(line.names(), ['open'])
    assert.equal(await outcome(q), 'waiting')
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    assert.equal((await outcome(p) as ServerOpened).name, 'orders')
    assert.equal((await outcome(q) as ServerOpened).name, 'orders')
  })
})

test('destroy() ends one handle; the last closes the resource (open.6)', async () => {
  await withMain(3, async (line, m) => {
    const p = fero('orders', { server: true })
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    const a = await outcome(p) as ServerOpened
    const b = await outcome(fero('orders', { server: true })) as ServerOpened
    line.calls.length = 0
    assert.equal(await a.destroy(), true)
    assert.equal(await a.destroy(), false)
    assert.deepEqual(line.calls, [], 'closed while a handle is left')
    assert.equal(await b.destroy(), true)
    assert.deepEqual(line.calls, [{ call: 'close', res: 1 }])
    assert.equal(m.number('orders'), undefined)
  })
})

test('listen: false is one voter: it opens in a world of one, and is refused in a world of three (open.8)', async () => {
  await withMain(1, async (line, m) => {
    const p = fero('orders', { server: true, listen: false })
    assert.deepEqual(line.names(), ['open'])
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    assert.equal((await outcome(p) as ServerOpened).name, 'orders')
    // With no listen: false, a server's open asks for the world's own voters.
    assert.equal(code(await outcome(fero('totals', { server: true }))), 'waiting')
  })
  await withMain(3, async (line) => {
    const e = await outcome(fero('orders', { server: true, listen: false }))
    assert.equal(code(e), 'config')
    assert.match((e as FeroError).message, /listen asks for 1 voter, and this world has 3/)
    assert.deepEqual(line.calls, [])
  })
})

test('a live founding holds its hosts, each a voter: listen: false or copies unlike them refused config (H8, pick 13)', async () => {
  const { line, done } = scripted(() => true)
  const m = new Main({ founding: { voters: 3, hosts: ['a:1', 'b:1', 'c:1'] }, print: () => {} })
  useMain(m)
  try {
    for (const [opts, detail] of [
      [{ server: true, listen: false }, /listen asks for 1 voter, and this cluster has 3 hosts/],
      [{ server: true, copies: 5 }, /copies asks for 5 voters, and this cluster has 3 hosts/],
    ] as const) {
      const e = await outcome(fero('orders', opts))
      assert.equal(code(e), 'config')
      assert.match((e as FeroError).message, detail)
    }
    assert.deepEqual(line.calls, [])
    assert.equal(code(await outcome(fero('orders', { server: true, copies: 3 }))), 'waiting')
    assert.deepEqual(line.names(), ['open'])
  } finally {
    useMain(null)
    done()
  }
  assert.throws(() => new Main({ founding: { voters: 1, hosts: ['a:1', 'b:1'] } }), /voters are not its hosts/)
})

test('under a world, a name it does not bind is refused unbound before any call (world.1)', async () => {
  await withMain(3, async (line) => {
    assert.equal(code(await outcome(fero('nowhere', { server: true }))), 'unbound')
    assert.equal(code(await outcome(fero('nowhere'))), 'unbound')
    assert.deepEqual(line.calls, [])
  }, (name) => name === 'orders')
})

test('a server\'s options unlike the founding, or not taken in slice 1a, are refused config (pick 22)', async () => {
  await withMain(3, async (line) => {
    const refusedFor = async (opts: Record<string, unknown>, detail: RegExp): Promise<void> => {
      const e = await outcome(fero('orders', opts))
      assert.equal(code(e), 'config', JSON.stringify(opts))
      assert.match((e as FeroError).message, detail)
    }
    await refusedFor({ server: true, copies: 1 }, /copies asks for 1 voter, and this world has 3/)
    await refusedFor({ server: true, copies: 2 }, /copies 2/)
    await refusedFor({ server: true, standbys: 1 }, /standbys 1/)
    await refusedFor({ server: true, data: { a: 1 } }, /a data seed/)
    await refusedFor({ server: true, hosts: 's0' }, /the option hosts/)
    await refusedFor({ server: true, validation: {} }, /the option validation/)
    await refusedFor({ server: 'yes', listen: true }, /server that is not true/)
    await refusedFor({ server: true, listen: 'no' }, /listen that is not true or false/)
    await refusedFor({ server: true, listen: false, copies: 3 }, /copies 3 with listen: false/)
    assert.deepEqual(line.calls, [])
    // As the world is founded, dir and methods are taken.
    void fero('orders', { server: true, copies: 3, standbys: 0, dir: '/d', methods: {} })
    assert.deepEqual(line.names(), ['open'])
  })
})

test('options that are not an object are refused config, an array too, with no call', async () => {
  await withMain(3, async (line) => {
    for (const opts of [null, 'server', 7, true, [], [{ server: true }]]) {
      const e = await outcome(fero('orders', opts as unknown as Record<string, unknown>))
      assert.equal(code(e), 'config', JSON.stringify(opts))
    }
    assert.deepEqual(line.calls, [])
  })
})

test('a server\'s name is refused bad-name when empty or fero\'s own; outside a world or with no main thread, refused', async () => {
  await withMain(3, async (line) => {
    assert.equal(code(await outcome(fero('', { server: true }))), 'bad-name')
    assert.equal(code(await outcome(fero('#sessions', { server: true }))), 'bad-name')
    assert.deepEqual(line.calls, [])
    useMain(null)
    assert.match(code(await outcome(fero('orders', { server: true }))), /no server's main thread runs/)
  })
  // Outside a world the open asks no more (H8): it needs a running main thread, as under one.
  assert.match(code(await outcome(fero('orders', { server: true }))), /no server's main thread runs/)
})

test('a system resource opens with no handle, and its kind 10 is the main thread\'s own', async () => {
  await withMain(3, async (line, m) => {
    m.system('#sessions')
    m.system('#sessions')
    assert.deepEqual(line.calls, [{ call: 'open', name: '#sessions', opts: Uint8Array.of(8, 0) }])
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    assert.equal(m.number('#sessions'), 1)
  })
})
