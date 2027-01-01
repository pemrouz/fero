// J-open (server/DESIGN.md 5.3; 2.10): the open on Node, on a scripted line. A server marker
// opens a server by call 8, anything else is the client's open (open.1); a server's open
// resolves on kind 10 for its number, not at call 8 (open.2); close() closes at the last
// handle (open.6); listen: false is one voter (open.8); under a world an unbound name is
// refused before any call (world.1); and a server's options unlike the founding are refused
// `config`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import { Main, useMain } from '../main.ts'
import { OPENED } from '../items.ts'
import { aroundMain, opened, outcome, scripted, take } from './stub.ts'
import { FeroError } from '../../client/src/error.ts'
import { GROUPED, ROWS, STREAM } from '../../client/src/codec/answer.ts'

const code = (x: unknown): string => (x instanceof FeroError ? x.code : x instanceof Error ? `error: ${x.message}` : String(x))

test('a server marker opens a server by call 8; a bare name or server: false is the client\'s open (open.1)', async () => {
  await aroundMain({}, async (line) => {
    const p = fero('orders', { server: true })
    assert.deepEqual(line.calls, [{ call: 'open', name: 'orders', opts: Uint8Array.of(8, 0) }])
    line.calls.length = 0
    // listen alone is a server's marker too.
    void fero('totals', { listen: true })
    assert.deepEqual(line.names(), ['open'])
    line.calls.length = 0
    // The client's open, with no client in this process: refused there, with no call 8.
    assert.match(code(await outcome(fero('totals'))), /no client runs in this process/)
    assert.match(code(await outcome(fero('totals', { server: false }))), /no client runs in this process/)
    assert.match(code(await outcome(fero('totals', { server: undefined, dir: undefined }))), /no client runs in this process/, 'an option that is undefined is left out')
    // server: false keeps it a client whatever else is given, and a client takes no option of a server's.
    assert.match(String(await outcome(fero('totals', { server: false, listen: false }))), /a server's option on a client's open/)
    assert.deepEqual(line.calls, [])
    void p
  })
})

test('a server\'s open resolves on kind 10 for its number, not at call 8 (open.2)', async () => {
  await aroundMain({}, async (line, m) => {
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
  await aroundMain({}, async (line, m) => {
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

test('close() ends one handle; the last closes the resource (open.6)', async () => {
  await aroundMain({}, async (line, m) => {
    const p = fero('orders', { server: true })
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    const a = await outcome(p) as ServerOpened
    const b = await outcome(fero('orders', { server: true })) as ServerOpened
    line.calls.length = 0
    assert.equal(await a.close(), true)
    assert.equal(await a.close(), false)
    assert.deepEqual(line.calls, [], 'closed while a handle is left')
    assert.equal(await b.close(), true)
    assert.deepEqual(line.calls, [{ call: 'close', res: 1 }])
    assert.equal(m.number('orders'), undefined)
  })
})

test('close() while another open of the name waits is not the last: the resource stays open (open.6)', async () => {
  await aroundMain({}, async (line, m) => {
    const p = fero('orders', { server: true })
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    const a = await outcome(p) as ServerOpened
    line.calls.length = 0
    const q = fero('orders', { server: true })
    assert.equal(await a.close(), true)
    const b = await outcome(q) as ServerOpened
    assert.equal(b.name, 'orders')
    assert.deepEqual(line.calls, [])
    assert.equal(await b.close(), true)
    assert.deepEqual(line.calls, [{ call: 'close', res: 1 }])
  })
})

test('listen: false is one voter: it opens in a world of one, and is refused in a world of three (open.8)', async () => {
  await aroundMain({ founding: { voters: 1 } }, async (line, m) => {
    const p = fero('orders', { server: true, listen: false })
    assert.deepEqual(line.names(), ['open'])
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    assert.equal((await outcome(p) as ServerOpened).name, 'orders')
    // With no listen: false, a server's open asks for the world's own voters.
    assert.equal(code(await outcome(fero('totals', { server: true }))), 'waiting')
  })
  await aroundMain({}, async (line) => {
    const e = await outcome(fero('orders', { server: true, listen: false }))
    assert.equal(code(e), 'config')
    assert.match((e as FeroError).message, /listen asks for 1 voter, and this world has 3/)
    assert.deepEqual(line.calls, [])
  })
})

test('a live founding holds its hosts, each a voter: listen: false or copies unlike them refused config', async () => {
  const { line, done } = scripted(() => true)
  const m = new Main({ founding: { voters: 3, hosts: ['a:1', 'b:1', 'c:1'] }, print: () => {} })
  useMain(m)
  try {
    for (const [opts, detail] of [
      [{ server: true, listen: false }, /listen asks for 1 voter, and this cluster has 3 hosts/],
      [{ server: true, copies: 1 }, /copies asks for 1 voter, and this cluster has 3 hosts/],
      [{ server: true, copies: 5 }, /copies 5/],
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

test('a server among more hosts than a group has copies is refused config', async () => {
  const hosts = ['a:1', 'b:1', 'c:1', 'd:1', 'e:1']
  const { line, done } = scripted(() => true)
  useMain(new Main({ founding: { voters: 5, hosts }, print: () => {} }))
  try {
    for (const opts of [{ server: true }, { server: true, copies: 5 }]) {
      const e = await outcome(fero('orders', opts))
      assert.equal(code(e), 'config')
      assert.match((e as FeroError).message, /5 hosts/)
    }
    assert.deepEqual(line.calls, [])
  } finally {
    useMain(null)
    done()
  }
})

test('under a world, a name it does not bind is refused unbound before any call (world.1)', async () => {
  await aroundMain({ bound: (name) => name === 'orders' }, async (line) => {
    assert.equal(code(await outcome(fero('nowhere', { server: true }))), 'unbound')
    assert.equal(code(await outcome(fero('nowhere'))), 'unbound')
    assert.deepEqual(line.calls, [])
  })
})

test('a server\'s open whose log holds other rows is config, naming both, and closes; the next may say the log\'s word (resource-shape.1)', async () => {
  const words = [undefined, false, 'grouped'], said = ['rows: true', 'rows: false', 'rows: \'grouped\'']
  for (const [own, rows] of words.entries()) {
    for (const log of [ROWS, STREAM, GROUPED] as const) {
      await aroundMain({}, async (line, m) => {
        const open = (): Promise<unknown> => fero('orders', { server: true, rows }).catch((e: unknown) => e)
        const got = [open(), open()] as const
        line.calls.length = 0
        line.takes.push(take([OPENED, opened(1, log)]))
        m.turn()
        if (log === own) {
          assert.equal((await outcome(got[0]) as ServerOpened).name, 'orders')
          return
        }
        for (const e of await Promise.all(got)) {
          assert.equal(code(e), 'config')
          assert.match((e as FeroError).message, new RegExp(`${said[own]}, where its log holds ${said[log]}`))
        }
        assert.deepEqual(line.names().filter((n) => n !== 'take'), ['close'])
        assert.equal(m.isOpen('orders'), false)
        // Opened again with its log's word.
        const again = fero('orders', { server: true, rows: words[log] })
        line.takes.push(take([OPENED, opened(2, log)]))
        m.turn()
        assert.equal((await outcome(again) as ServerOpened).name, 'orders')
      })
    }
  }
})

test('a server\'s options unlike the founding, or not taken, are refused config', async () => {
  await aroundMain({}, async (line) => {
    const refusedFor = async (opts: Record<string, unknown>, detail: RegExp): Promise<void> => {
      const e = await outcome(fero('orders', opts))
      assert.equal(code(e), 'config', JSON.stringify(opts))
      assert.match((e as FeroError).message, detail)
    }
    await refusedFor({ server: true, copies: 1 }, /copies asks for 1 voter, and this world has 3/)
    await refusedFor({ server: true, copies: 2 }, /copies 2/)
    await refusedFor({ server: true, standbys: 1 }, /standbys 1/)
    await refusedFor({ server: true, rows: 'deep' }, /rows that is not true, false or 'grouped'/)
    await refusedFor({ server: true, data: { a: 1 } }, /the option data/)
    await refusedFor({ server: true, validation: {} }, /the option validation/)
    await refusedFor({ server: 'yes', listen: true }, /server that is not true/)
    await refusedFor({ server: true, listen: 'no' }, /listen that is not true or false/)
    await refusedFor({ server: true, listen: false, copies: 3 }, /copies 3 with listen: false/)
    assert.deepEqual(line.calls, [])
    // As the world is founded, methods are taken, and the process's keys are the runner's: passed over.
    void fero('orders', { server: true, copies: 3, standbys: 0, project: 'p', hosts: ['h:1'], me: 0, dir: '/d', methods: {} })
    assert.deepEqual(line.names(), ['open'])
  })
})

test('options that are not an object are refused config, an array too, with no call', async () => {
  await aroundMain({}, async (line) => {
    for (const opts of [null, 'server', 7, true, [], [{ server: true }]]) {
      const e = await outcome(fero('orders', opts as unknown as Record<string, unknown>))
      assert.equal(code(e), 'config', JSON.stringify(opts))
    }
    assert.deepEqual(line.calls, [])
  })
})

test('a server\'s name is refused bad-name when empty or fero\'s own, and refused in a world with no main thread', async () => {
  await aroundMain({}, async (line) => {
    assert.equal(code(await outcome(fero('', { server: true }))), 'bad-name')
    assert.equal(code(await outcome(fero('#sessions', { server: true }))), 'bad-name')
    assert.equal(code(await outcome(fero('a\ud800', { server: true }))), 'bad-name', 'half a letter')
    assert.deepEqual(line.calls, [])
    useMain(null)
    assert.match(code(await outcome(fero('orders', { server: true }))), /no server's main thread runs/)
  })
})

test('a system resource opens with no handle, and its kind 10 is the main thread\'s own', async () => {
  await aroundMain({}, async (line, m) => {
    m.system('#sessions')
    m.system('#sessions')
    assert.deepEqual(line.calls, [{ call: 'open', name: '#sessions', opts: Uint8Array.of(8, 0) }])
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    assert.equal(m.number('#sessions'), 1)
  })
})
