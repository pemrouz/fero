// A client process's live link on Node (spec/SHELL.md 2.12): the cut of a socket's bytes into
// frames, world.ts's dial, timer and child process, the hold on the process while app code waits
// ("A client started before its servers"), and their refusals under a world. The live client
// against a real server is the server's test (server/test/ live.test.ts), since only the server's
// tests may start one.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import net from 'node:net'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawn, type ChildProcess } from 'node:child_process'
import { pathToFileURL } from 'node:url'
import { Cutter, Sockets, TICK_MS, liveClient, startClient, stopClient, type SocketSink } from '../src/live.ts'
import { open } from '../src/index.ts'
import { ASK, CAP, HEAD, HELLO, beginFrame, readFrame, sealFrame } from '../src/codec/frame.ts'
import { Writer } from '../src/codec/num.ts'
import { putHello } from '../src/codec/link.ts'
import { readAsk } from '../src/codec/ask.ts'
import { type CheckAnswer, NO_LEADER_HINT } from '../src/codec/answer.ts'
import { putAnswer } from './server-half.ts'
import { slotOfStep } from '../src/codec/slot.ts'
import { DONE, NO_LEADER, RETRY } from '../src/codec/code.ts'
import { DIAL_MS, child, dial, hold, type Dialed, type Ends } from '../src/node.ts'
import { install, later, seeded, uninstall } from '../src/world.ts'

/** A frame's bytes as the cutter reads them: a header whose bytes 4 to 8 hold `len`, then `len` bytes of `fill`. */
const frame = (len: number, fill: number): Uint8Array => {
  const b = new Uint8Array(HEAD + len).fill(fill)
  new DataView(b.buffer).setUint32(4, len, true)
  return b
}
const cat = (...parts: Uint8Array[]): Uint8Array => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0))
  let at = 0
  for (const p of parts) { out.set(p, at); at += p.length }
  return out
}

test('the cutter gives each whole frame, however the bytes are split', () => {
  const a = frame(5, 1), b = frame(300, 2), c = frame(1, 3)
  const all = cat(a, b, c)
  for (const step of [1, 2, 7, 12, 13, 100, all.length]) {
    const cut = new Cutter()
    const got: Uint8Array[] = []
    for (let i = 0; i < all.length; i += step) got.push(...cut.push(all.subarray(i, i + step)))
    assert.deepEqual(got, [a, b, c], `cut in steps of ${step}`)
  }
})

test('each frame the cutter gives is a copy of its own: a later push does not change it', () => {
  const cut = new Cutter()
  const bytes = cat(frame(4, 9), frame(4, 8).subarray(0, 6))
  const [first] = cut.push(bytes)
  bytes.fill(0)
  assert.deepEqual(first, frame(4, 9))
  assert.deepEqual(cut.push(frame(4, 8).subarray(6)), [frame(4, 8)])
})

test('a header whose length is 0 or past the cap is given alone, so the reader refuses it; nothing after it is given', () => {
  for (const len of [0, CAP + 1, 0xffffffff]) {
    const cut = new Cutter()
    const bad = new Uint8Array(HEAD).fill(7)
    new DataView(bad.buffer).setUint32(4, len, true)
    const got = cut.push(cat(frame(2, 1), bad, frame(2, 3)))
    assert.deepEqual(got, [frame(2, 1), bad], `length ${len}`)
    assert.deepEqual(cut.push(frame(2, 4)), [], 'nothing after it')
  }
  // A frame at the cap exactly is a frame.
  const cut = new Cutter()
  const head = frame(0, 0)
  new DataView(head.buffer).setUint32(4, CAP, true)
  assert.deepEqual(cut.push(head), [], 'a frame at the cap waits for its body')
})

test('dial: a TCP link to a host and port; up, the bytes both ways, then down once when the other end closes', async () => {
  const heard: Uint8Array[] = []
  const server = net.createServer((s) => {
    s.on('data', (b: Uint8Array) => { heard.push(new Uint8Array(b)); s.end(Uint8Array.of(9, 8, 7)) })
  })
  await new Promise<void>((ok) => { server.listen(0, '127.0.0.1', ok) })
  const port = (server.address() as net.AddressInfo).port
  const said: string[] = []
  const got: number[] = []
  let ended!: () => void
  const down = new Promise<void>((ok) => { ended = ok })
  const link = dial(`127.0.0.1:${port}`, {
    up: () => { said.push('up'); link.write(Uint8Array.of(1, 2, 3)) },
    data: (b) => { got.push(...b) },
    down: () => { said.push('down'); ended() },
  })
  await down
  server.close()
  assert.deepEqual(said, ['up', 'down'])
  assert.deepEqual(got, [9, 8, 7])
  assert.deepEqual(heard, [Uint8Array.of(1, 2, 3)])
})

test('dial: a refused dial is a link down, with no up', async () => {
  const s = net.createServer()
  await new Promise<void>((ok) => { s.listen(0, '127.0.0.1', ok) })
  const port = (s.address() as net.AddressInfo).port
  await new Promise<void>((ok) => { s.close(() => { ok() }) })
  const said: string[] = []
  await new Promise<void>((ok) => {
    dial(`127.0.0.1:${port}`, { up: () => { said.push('up') }, data: () => {}, down: () => { said.push('down'); ok() } })
  })
  assert.deepEqual(said, ['down'])
})

test('dial: one the other side never answers is a link down after DIAL_MS, so it holds no process for minutes', { timeout: 30_000 }, async () => {
  // It listens for one, and never runs again to take any: the system leaves what comes past that waiting.
  const c = spawn(process.execPath, ['-e', 'const s = require(\'net\').createServer(); s.listen(0, \'127.0.0.1\', 1, () => { require(\'fs\').writeSync(1, String(s.address().port)); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0) })'], { stdio: ['ignore', 'pipe', 'inherit'] })
  const links: Dialed[] = []
  // One that is answered is no link down, however long it is up.
  const s = net.createServer((x) => { x.on('error', () => {}) })
  await new Promise<void>((ok) => { s.listen(0, '127.0.0.1', ok) })
  const said: string[] = []
  links.push(dial(`127.0.0.1:${(s.address() as net.AddressInfo).port}`, { up: () => { said.push('up') }, data: () => {}, down: () => { said.push('down') } }))
  try {
    const port = await new Promise<string>((ok) => { c.stdout.once('data', (b: Buffer) => { ok(b.toString()) }) })
    const t0 = performance.now()
    let ups = 0
    await new Promise<void>((ok) => { for (let i = 0; i < 5; i++) links.push(dial(`127.0.0.1:${port}`, { up: () => { ups++ }, data: () => {}, down: ok })) })
    const took = performance.now() - t0
    assert.ok(ups < 5, 'one was left waiting')
    assert.ok(took > DIAL_MS - 100 && took < DIAL_MS + 2000, `it went down after ${Math.round(took)} ms`)
    await new Promise((ok) => { setTimeout(ok, 200) })
    assert.deepEqual(said, ['up'])
  } finally {
    for (const l of links) l.close()
    s.close()
    c.kill('SIGKILL')
  }
})

test('later runs once; what it gives back stops it', async () => {
  let n = 0
  const stop = later(1, () => { n++ })
  later(5, () => { n += 10 })()
  await new Promise((ok) => { setTimeout(ok, 30) })
  stop()
  assert.equal(n, 1)
})

test('under a world no socket is dialed, no timer set, no child started, no process held, and no live client made', () => {
  install({ now: () => 0, fill: seeded(1n), binds: () => true })
  try {
    assert.throws(() => dial('127.0.0.1:1', { up() {}, data() {}, down() {} }), /no socket is dialed under a world/)
    assert.throws(() => later(1, () => {}), /no timer is set under a world/)
    assert.throws(() => child('x.ts', [], 'ignore'), /no child process is started under a world/)
    assert.throws(() => hold(), /no process is held under a world/)
    assert.throws(() => startClient('p'), /no client runs in this process; its runner gives it one/)
  } finally {
    uninstall()
  }
  // Nothing was left running: a live client may start now, and stop.
  startClient('p')
  assert.throws(() => startClient('p'), /already runs/)
  stopClient()
  stopClient()
})

// The links, on a dialer that is a record of what was asked of it.
interface Fake { address: string, ends: Ends, sent: Uint8Array[], closed: number }
const fakes = (): { dialer: (address: string, ends: Ends) => Dialed, made: Fake[], said: string[], sink: SocketSink } => {
  const made: Fake[] = []
  const said: string[] = []
  return {
    made,
    said,
    dialer: (address, ends) => {
      const f: Fake = { address, ends, sent: [], closed: 0 }
      made.push(f)
      // A socket that says nothing more once it is closed is not what a real one is: this one
      // leaves it to the row, so a link's owner is held to its own guards.
      return { write: (b) => { f.sent.push(b) }, close: () => { f.closed++ } }
    },
    sink: {
      up: (id) => { said.push(`up ${id}`) },
      deliver: (id, frame) => { said.push(`frame ${id} ${frame.length}`) },
      down: (id) => { said.push(`down ${id}`) },
    },
  }
}

test('links: each link is dialed by its address, its up and frames reach the client, and bytes go out on it', () => {
  const t = fakes()
  const sockets = new Sockets(t.sink, t.dialer)
  sockets.open(4, '127.0.0.1:1')
  sockets.open(5, '127.0.0.1:2')
  assert.deepEqual(t.made.map((f) => f.address), ['127.0.0.1:1', '127.0.0.1:2'])
  assert.equal(sockets.size, 2)
  t.made[1]?.ends.up()
  t.made[1]?.ends.data(cat(frame(3, 1), frame(2, 2).subarray(0, 5)))
  t.made[1]?.ends.data(frame(2, 2).subarray(5))
  assert.deepEqual(t.said, ['up 5', `frame 5 ${HEAD + 3}`, `frame 5 ${HEAD + 2}`])
  sockets.write(4, Uint8Array.of(1))
  sockets.write(9, Uint8Array.of(2))
  assert.deepEqual(t.made[0]?.sent, [Uint8Array.of(1)], 'a link that is not open takes nothing')
})

test('links: close ends the socket and forgets the link; an up that comes after is not the client\'s, and the down is said once', () => {
  const t = fakes()
  const sockets = new Sockets(t.sink, t.dialer)
  sockets.open(4, 'a:1')
  const f = t.made[0] as Fake
  sockets.close(4)
  assert.equal(f.closed, 1, 'the socket was closed')
  assert.equal(sockets.size, 0)
  sockets.close(4)
  assert.equal(f.closed, 1, 'a second close reaches no socket')
  f.ends.up()
  assert.deepEqual(t.said, [], 'an up from a link that is gone is not said')
  f.ends.down()
  f.ends.down()
  assert.deepEqual(t.said, ['down 4'], 'down is said once, however often the socket says it')
})

test('links: a down is said once and nothing comes after it, frames of the same push included', () => {
  const t = fakes()
  const sockets = new Sockets(t.sink, t.dialer)
  sockets.open(7, 'a:1')
  const ends = (t.made[0] as Fake).ends
  ends.up()
  ends.down()
  ends.down()
  ends.data(frame(1, 1))
  assert.deepEqual(t.said, ['up 7', 'down 7'])
  assert.equal(sockets.size, 0)
  // A down in the middle of a push stops the frames after it.
  const u = fakes()
  const more = new Sockets({ ...u.sink, deliver: (id, f) => { u.said.push(`frame ${id} ${f.length}`); (u.made[0] as Fake).ends.down() } }, u.dialer)
  more.open(8, 'a:1')
  ;(u.made[0] as Fake).ends.data(cat(frame(1, 1), frame(1, 2)))
  assert.deepEqual(u.said, [`frame 8 ${HEAD + 1}`, 'down 8'], 'the second frame of the push is not given')
})

test('links: closeAll ends every socket; a dial that throws is a link down at once', async () => {
  const t = fakes()
  const sockets = new Sockets(t.sink, t.dialer)
  sockets.open(1, 'a:1')
  sockets.open(2, 'a:2')
  sockets.closeAll()
  assert.deepEqual(t.made.map((f) => f.closed), [1, 1])
  assert.equal(sockets.size, 0)
  const said: string[] = []
  const bad = new Sockets({ up: () => {}, deliver: () => {}, down: (id) => { said.push(`down ${id}`) } }, () => { throw new Error('no port') })
  bad.open(3, 'nonsense')
  assert.deepEqual(said, [], 'not at once: in a microtask')
  await Promise.resolve()
  assert.deepEqual(said, ['down 3'])
})

test('the live client closes a link its reader refuses: a socket that sends a bad header sees its end', async () => {
  let ended!: () => void
  const closed = new Promise<void>((ok) => { ended = ok })
  const sockets: net.Socket[] = []
  const server = net.createServer((s) => {
    sockets.push(s)
    s.on('error', () => {})
    s.on('close', () => { ended() })
    s.once('data', () => { s.write(frame(0, 7)) })
  })
  await new Promise<void>((ok) => { server.listen(0, '127.0.0.1', ok) })
  const port = (server.address() as net.AddressInfo).port
  startClient('p')
  try {
    open('orders', { hosts: `127.0.0.1:${port}` }).catch(() => {})
    const limit = new Promise<string>((ok) => { setTimeout(() => { ok('open') }, 5000).unref() })
    assert.equal(await Promise.race([closed.then(() => 'closed'), limit]), 'closed', 'the client closed the link its reader refused')
  } finally {
    stopClient()
    for (const s of sockets) s.destroy()
    server.close()
  }
})

test('the last resource closed ends the live client, and not one before it; an open in the same step keeps it', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const srv = await doneServer(port)
  const at = { hosts: `127.0.0.1:${port}` }
  try {
    const a = startClient('p')
    const f = await open('orders', at), g = await open('orders', at), h = await open('totals', at)
    await f.close()
    await g.close()
    assert.equal(liveClient(), a, 'totals is open still')
    const closed = h.close()
    const again = open('orders', at)
    await closed
    assert.equal(liveClient(), a, 'the open came in the same step')
    await (await again).close()
    assert.equal(liveClient(), null)
    const b = startClient('p')
    assert.notEqual(b, a, 'another starts')
    await (await open('orders', at)).close()
    assert.equal(liveClient(), null)
  } finally {
    stopClient()
    srv.close()
  }
})

test('a stop ends what is in flight at once, as the last close() does: a write, a call, an open and a read are told closed (error-shape.3)', { timeout: 30_000 }, async () => {
  const srv = await notNowServer(NO_LEADER)
  startClient('p')
  const f = await open('orders', { hosts: srv.address })
  const told = async (p: PromiseLike<unknown>): Promise<unknown> => await p.then(() => 'done', (e: unknown) => (e as { code: string }).code)
  const ends = [
    told(f.set(['a', 'b'], 1)),
    told((f.data as { k: { add(): PromiseLike<unknown> } }).k.add()),
    told(open('later', { hosts: srv.address })),
    told((f.data as { a: { b: { get(): PromiseLike<unknown> } } }).a.b.get()),
  ]
  stopClient()
  assert.deepEqual(await Promise.all(ends), ['closed', 'closed', 'closed', 'closed'])
  assert.equal(await told(f.set(['a', 'b'], 2)), 'closed', 'a later write on the old handle')
  srv.close()
})

test('the tick is fine enough for the lease\'s renews and a call\'s deadline: 1 to 50 ms', () => {
  assert.ok(Number.isInteger(TICK_MS) && TICK_MS >= 1 && TICK_MS <= 50, `TICK_MS is ${TICK_MS}`)
})

/** The row's window and its bound, written on the page before the code (client DESIGN 2.4, "The wait after not now"). */
const NOT_NOW_WINDOW_MS = 500
const NOT_NOW_BOUND = NOT_NOW_WINDOW_MS / 50 + 1

/**
 * A server on loopback, written here, that knows no leader for a while: it answers the client's
 * HELLO, each hint `done` with a check of one member, itself, naming no leader, and each copy of
 * a write `code` with a retry after of 0, as the kernel does, for `NOT_NOW_WINDOW_MS` from the
 * first copy of that write it gets; then `done`. It counts each write's copies in its window.
 */
const notNowServer = async (code: number): Promise<{ address: string, copies: Map<string, number>, close: () => void }> => {
  const copies = new Map<string, number>()
  const first = new Map<string, number>()
  const sockets: net.Socket[] = []
  let address = ''
  const server = net.createServer((s) => {
    sockets.push(s)
    s.on('error', () => {})
    const cut = new Cutter()
    s.on('data', (bytes: Uint8Array) => {
      for (const f of cut.push(bytes)) {
        const out = new Writer(64)
        beginFrame(out)
        for (const m of readFrame(f).messages) {
          if (m.verb === HELLO) {
            putHello(out, { project: 'p', version: 1, lowest: 1, role: 'member', member: new Uint8Array(16).fill(9), disk: new Uint8Array(16), nonce: new Uint8Array(16).fill(7), hashes: [], folds: [] })
            continue
          }
          if (m.verb !== ASK) continue
          const a = readAsk(m.flags, m.body)
          const check: CheckAnswer | null = a.check === null ? null : {
            resource: new Uint8Array(16).fill(a.check.name.length), version: 1, incarnation: 1,
            layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2048, group: 1 }],
            groups: [0, 1].map((number) => ({ number, incarnation: 1, members: [{ peer: 1n, id: new Uint8Array(16).fill(1), address }], leader: NO_LEADER_HINT })),
          }
          const base = { ask: a.ask, stage: 0, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check, home: null }
          if (a.kind !== 'write' || a.item === null || a.item.kind !== 'write') {
            putAnswer(out, { ...base, code: DONE })
            continue
          }
          const key = `${a.numbers.stream}/${slotOfStep(a.item.write.change.rows[0] as string)}/${a.numbers.number}`
          const now = performance.now()
          const t0 = first.get(key) ?? now
          first.set(key, t0)
          if (now - t0 < NOT_NOW_WINDOW_MS) {
            copies.set(key, (copies.get(key) ?? 0) + 1)
            putAnswer(out, { ...base, code, retryAfter: 0 })
          } else {
            putAnswer(out, { ...base, code: DONE, version: { epoch: 0, seq: 1 } })
          }
        }
        sealFrame(out)
        s.write(out.copy())
      }
    })
  })
  await new Promise<void>((ok) => { server.listen(0, '127.0.0.1', ok) })
  address = `127.0.0.1:${(server.address() as net.AddressInfo).port}`
  return { address, copies, close: () => { for (const s of sockets) s.destroy(); server.close() } }
}

test('a copy refused no-leader or retry with a retry after of 0 waits before it goes again: over a real link, at most one copy a 50 ms and one more (client DESIGN 2.4)', async () => {
  for (const code of [NO_LEADER, RETRY]) {
    const srv = await notNowServer(code)
    startClient('p')
    try {
      const f = await open('orders', { hosts: srv.address })
      const done = await Promise.race([
        Promise.resolve(f.set(['k'], 1)).then(() => 'done'),
        new Promise<string>((ok) => { setTimeout(() => { ok('no answer') }, 5000).unref() }),
      ])
      assert.equal(done, 'done', `code ${code}: the write ends done once the server knows a leader`)
      // The lease's register and the order: each sent again while refused, never more often than the bound.
      assert.equal(srv.copies.size, 2, `code ${code}: two writes refused, ${[...srv.copies.keys()].join(', ')}`)
      for (const [key, n] of srv.copies) {
        assert.ok(n >= 2, `code ${code}, write ${key}: ${n} copy, so it never went again`)
        assert.ok(n <= NOT_NOW_BOUND, `code ${code}, write ${key}: ${n} copies in ${NOT_NOW_WINDOW_MS} ms, past ${NOT_NOW_BOUND}`)
      }
    } finally {
      stopClient()
      srv.close()
    }
  }
})

/**
 * A server on loopback, written here, at `port`: it answers the client's HELLO, and each ask
 * `done`, a check with a layout of one member, itself, as leader of both groups, a write with a
 * version. `close` ends its sockets and stops it listening.
 */
const doneServer = async (port: number): Promise<{ close: () => void }> => {
  const address = `127.0.0.1:${port}`
  const sockets: net.Socket[] = []
  const server = net.createServer((s) => {
    sockets.push(s)
    s.on('error', () => {})
    const cut = new Cutter()
    s.on('data', (bytes: Uint8Array) => {
      for (const f of cut.push(bytes)) {
        const out = new Writer(64)
        beginFrame(out)
        for (const m of readFrame(f).messages) {
          if (m.verb === HELLO) {
            putHello(out, { project: 'p', version: 1, lowest: 1, role: 'member', member: new Uint8Array(16).fill(9), disk: new Uint8Array(16), nonce: new Uint8Array(16).fill(7), hashes: [], folds: [] })
            continue
          }
          if (m.verb !== ASK) continue
          const a = readAsk(m.flags, m.body)
          const check: CheckAnswer | null = a.check === null ? null : {
            resource: new Uint8Array(16).fill(a.check.name.length), version: 1, incarnation: 1,
            layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2048, group: 1 }],
            groups: [0, 1].map((number) => ({ number, incarnation: 1, members: [{ peer: 1n, id: new Uint8Array(16).fill(1), address }], leader: 0 })),
          }
          const write = a.kind === 'write'
          putAnswer(out, { ask: a.ask, stage: 0, code: DONE, version: write ? { epoch: 0, seq: 1 + a.ask } : null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check, home: null })
        }
        sealFrame(out)
        s.write(out.copy())
      }
    })
  })
  await new Promise<void>((ok) => { server.listen(port, '127.0.0.1', ok) })
  return { close: () => { for (const s of sockets) s.destroy(); server.close() } }
}

/** A port on loopback that nothing listens on now. */
const freePort = async (): Promise<number> => {
  const s = net.createServer()
  await new Promise<void>((ok) => { s.listen(0, '127.0.0.1', ok) })
  const port = (s.address() as net.AddressInfo).port
  await new Promise<void>((ok) => { s.close(() => { ok() }) })
  return port
}

/**
 * A child Node process that starts the live client, opens `orders` on `address`, prints `opened`
 * once the open resolves, and then runs `last`. `opened` settles at that line, or
 * once the child ends without it. `exited` gives its output, its exit code and how long it ran, or
 * `null` for the code if it had not exited within `ms`.
 */
const client = (address: string, last: string, ms: number): { opened: Promise<void>, exited: Promise<{ code: number | null, out: string, ms: number }>, kill: () => void } => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-client-'))
  const file = path.join(dir, 'client.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    `import { startClient, stopClient } from ${src('live.ts')}`,
    `import { open } from ${src('index.ts')}`,
    'startClient(\'p\')',
    `const orders = await open('orders', { hosts: ${JSON.stringify(address)} })`,
    'console.log(\'opened\')',
    last,
  ].join('\n'))
  const t0 = performance.now()
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  let out = ''
  const opened = new Promise<void>((ok) => {
    c.stdout.on('data', (b: Buffer) => {
      out += b.toString()
      if (out.includes('opened')) ok()
    })
    c.on('close', () => { ok() })
  })
  c.stderr.on('data', (b: Buffer) => { out += b.toString() })
  const exited = new Promise<{ code: number | null, out: string, ms: number }>((ok) => {
    const timer = setTimeout(() => { ok({ code: null, out, ms: performance.now() - t0 }) }, ms)
    c.on('close', (code) => { clearTimeout(timer); ok({ code, out, ms: performance.now() - t0 }) })
  }).finally(() => { fs.rmSync(dir, { recursive: true, force: true }) })
  return { opened, exited, kill: () => { c.kill('SIGKILL') } }
}

test('a client started with no server up waits, dialing, and its open settles once a server starts 1 s later; then it exits by itself (2.12, "A client started before its servers")', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const c = client(`127.0.0.1:${port}`, 'stopClient()', 10_000)
  let srv: { close: () => void } | null = null
  try {
    await new Promise((ok) => { setTimeout(ok, 1000) })
    srv = await doneServer(port)
    const r = await c.exited
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
    assert.match(r.out, /^opened$/m, 'the open resolved')
    assert.ok(r.ms >= 1000, `the child waited for the server: ${Math.round(r.ms)} ms`)
  } finally {
    c.kill()
    srv?.close()
  }
})

test('an idle client holds no process: its open and a write resolved and nothing waiting, it exits by itself with its server up', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const srv = await doneServer(port)
  const c = client(`127.0.0.1:${port}`, 'await orders.set([\'k\'], 1)', 10_000)
  try {
    await c.opened
    const opened = performance.now()
    const r = await c.exited
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
    assert.match(r.out, /^opened$/m, 'the open resolved')
    const took = Math.round(performance.now() - opened)
    // Well under the lease's next renew, a third of its 10 s, which would let it go too.
    assert.ok(took < 2000, `within 2 s of its open: ${took} ms`)
  } finally {
    c.kill()
    srv.close()
  }
})

test('a write refused with no one reading it is one line, and the process runs on: it holds it no longer than its second, and after a close() no time (error-shape.2)', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const srv = await doneServer(port)
  const failed = 'orders.set([\'\'], 1)\n'
  const line = /^fero: set\(\) on orders\/ failed and nothing read its answer: invalid-key \(refused\): .*$/m
  const cs = [
    client(`127.0.0.1:${port}`, `${failed}setTimeout(() => { console.log('on') }, 1500)`, 10_000),
    client(`127.0.0.1:${port}`, failed, 10_000),
    client(`127.0.0.1:${port}`, `${failed}await orders.close()\nconsole.log('on')`, 10_000),
  ]
  try {
    const [on, last, closed] = await Promise.all(cs.map((c) => c.exited))
    for (const r of [on!, last!, closed!]) {
      assert.equal(r.code, 0, r.out)
      assert.match(r.out, line)
      assert.equal(r.out.match(/failed/g)?.length, 1, r.out)
    }
    assert.ok(on!.out.indexOf('failed') < on!.out.indexOf('\non\n'), 'said at its second, and the timer ran after it')
    assert.ok(closed!.out.indexOf('failed') > closed!.out.indexOf('\non\n'), 'the code after the close() ran first')
  } finally {
    for (const c of cs) c.kill()
    srv.close()
  }
})

test('a write refused at once by a client at rest is said too: it holds the process from its failure on, not from its next tick (error-shape.2)', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const srv = await doneServer(port)
  // At rest nothing holds the process but the timer: once it has run, the failure alone may.
  const c = client(`127.0.0.1:${port}`, 'setTimeout(() => { orders.set([\'\'], 1) }, 250)\n', 10_000)
  try {
    const r = await c.exited
    assert.deepEqual([r.code, /set\(\) on orders\/ failed and nothing read its answer: invalid-key/.test(r.out)], [0, true], r.out)
  } finally {
    c.kill()
    srv.close()
  }
})

/**
 * A server in a child process, at `port`, written here: it answers the client's HELLO and each
 * ask `done`, as `doneServer` does. With `killOnWrite` it ends itself with SIGKILL at the first
 * write it reads, before any answer: a leader killed with a write in flight. It passes over a
 * `CREDIT` (spec/SURFACE.md 5.19 pick 2), as Node does. It answers a `SUB`
 * with an empty picture, and with `pushAfterSub`, 300 ms later a write of row `k` as a `DELTA`
 * on the subscription of its group. Resolves once it listens, with the child.
 */
const serverProc = async (port: number, killOnWrite: boolean, pushAfterSub = false): Promise<ChildProcess> => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-server-'))
  const file = path.join(dir, 'server.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    'import net from \'node:net\'',
    `import { Cutter } from ${src('live.ts')}`,
    `import { ASK, HEAD, HELLO, SUB, beginFrame, readFrame, sealFrame } from ${src('codec/frame.ts')}`,
    `import { readSub } from ${src('codec/flow.ts')}`,
    `import { putDelta, putSnap } from ${src('../test/server-half.ts')}`,
    `import { slotOfStep } from ${src('codec/slot.ts')}`,
    `import { Writer } from ${src('codec/num.ts')}`,
    `import { putHello } from ${src('codec/link.ts')}`,
    `import { readAsk } from ${src('codec/ask.ts')}`,
    `import { putAnswer } from ${src('../test/server-half.ts')}`,
    `const address = '127.0.0.1:${port}'`,
    'const server = net.createServer((s) => {',
    '  s.on(\'error\', () => {})',
    '  const cut = new Cutter()',
    '  s.on(\'data\', (bytes) => {',
    '    for (const f of cut.push(bytes)) {',
    '      const out = new Writer(64)',
    '      beginFrame(out)',
    '      for (const m of readFrame(f).messages) {',
    '        if (m.verb === HELLO) {',
    '          putHello(out, { project: \'p\', version: 1, lowest: 1, role: \'member\', member: new Uint8Array(16).fill(9), disk: new Uint8Array(16), nonce: new Uint8Array(16).fill(7), hashes: [], folds: [] })',
    '          continue',
    '        }',
    '        if (m.verb === SUB) {',
    '          const sub = readSub(m.flags, m.body)',
    '          const place = []',
    '          for (let slot = sub.group * 2048; slot < sub.group * 2048 + 2048; slot++) place.push({ slot, at: { epoch: 0, seq: 0 } })',
    '          putSnap(out, { sub: sub.sub, first: true, last: true, place, at: { epoch: 0, index: 0, count: 0 }, rows: [] })',
    `          if (${JSON.stringify(pushAfterSub)} && sub.group === (slotOfStep('k') < 2048 ? 0 : 1)) {`,
    '            setTimeout(() => {',
    '              const d = new Writer(64)',
    '              beginFrame(d)',
    '              const change = { type: \'update\', rows: [\'k\'], path: [], at: null, value: 7 }',
    '              const rec = { seq: 1, more: new Uint8Array(0), body: { kind: \'change\', numbers: { stream: 1n, number: 1, floor: 0 }, change }, tail: new Uint8Array(0) }',
    '              putDelta(d, { sub: sub.sub, touched: [{ slot: slotOfStep(\'k\'), at: { epoch: 0, seq: 1 } }], whole: true, runs: [{ timeStep: 0, index: 1, records: [rec] }] })',
    '              sealFrame(d)',
    '              s.write(d.copy())',
    '            }, 300)',
    '          }',
    '          continue',
    '        }',
    '        if (m.verb !== ASK) continue',
    '        const a = readAsk(m.flags, m.body)',
    `        if (a.kind === 'write' && ${JSON.stringify(killOnWrite)}) process.kill(process.pid, 'SIGKILL')`,
    '        const check = a.check === null ? null : {',
    '          resource: new Uint8Array(16).fill(a.check.name.length), version: 1, incarnation: 1,',
    '          layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2048, group: 1 }],',
    '          groups: [0, 1].map((number) => ({ number, incarnation: 1, members: [{ peer: 1n, id: new Uint8Array(16).fill(1), address }], leader: 0 })),',
    '        }',
    '        const write = a.kind === \'write\'',
    '        putAnswer(out, { ask: a.ask, stage: 0, code: 0, version: write ? { epoch: 0, seq: 1 + a.ask } : null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check, home: null })',
    '      }',
    // A frame of the client's CREDITs alone gets no answer: a frame holds a message or more.
    '      if (out.n === HEAD) continue',
    '      sealFrame(out)',
    '      s.write(out.copy())',
    '    }',
    '  })',
    '})',
    `server.listen(${port}, '127.0.0.1', () => { console.log('listening') })`,
  ].join('\n'))
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  c.on('close', () => { fs.rmSync(dir, { recursive: true, force: true }) })
  await new Promise<void>((ok, no) => {
    c.stdout.on('data', (b: Buffer) => { if (b.toString().includes('listening')) ok() })
    c.on('close', () => { no(new Error('the server child ended before it listened')) })
  })
  return c
}

test('a client awaiting a write while its one server is killed by SIGKILL and started again 1 s later: the write settles and the child exits 0 (2.12, "A client started before its servers"; app-test finding 1)', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const first = await serverProc(port, true)
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-client-'))
  const file = path.join(dir, 'client.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    `import { startClient, stopClient } from ${src('live.ts')}`,
    `import { open } from ${src('index.ts')}`,
    'startClient(\'p\')',
    `const orders = await open('orders', { hosts: ${JSON.stringify(`127.0.0.1:${port}`)} })`,
    'console.log(\'opened\')',
    // The one thing the script does: await a write. Nothing else holds the process.
    'await orders.set([\'k\'], 1)',
    'console.log(\'wrote\')',
    'stopClient()',
  ].join('\n'))
  const t0 = performance.now()
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  let out = ''
  c.stdout.on('data', (b: Buffer) => { out += b.toString() })
  c.stderr.on('data', (b: Buffer) => { out += b.toString() })
  const exited = new Promise<{ code: number | null }>((ok) => {
    const timer = setTimeout(() => { ok({ code: null }) }, 15_000)
    c.on('close', (code) => { clearTimeout(timer); ok({ code }) })
  })
  let second: ChildProcess | null = null
  try {
    // The first server ends itself at the write. A second one listens 1 s later.
    await new Promise<void>((ok) => { first.on('close', () => { ok() }) })
    await new Promise((ok) => { setTimeout(ok, 1000) })
    second = await serverProc(port, false)
    const r = await exited
    const ms = Math.round(performance.now() - t0)
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${ms} ms, its output: ${out}`)
    assert.match(out, /^wrote$/m, `the write settled: ${out}`)
  } finally {
    c.kill('SIGKILL')
    first.kill('SIGKILL')
    second?.kill('SIGKILL')
    fs.rmSync(dir, { recursive: true, force: true })
  }
})

/**
 * A child Node process that only watches: it starts the live client, opens `orders` on `address`,
 * calls `connect()` on it and prints `watching`; it prints `value <json>` for each call of the
 * watch. Once row `k` reads 7 it ends the watch (`disconnect()`), or stops the client (`stop`).
 */
const watcher = (address: string, end: 'disconnect' | 'stop'): { exited: Promise<{ code: number | null, out: string, ms: number }>, kill: () => void, saw: (what: RegExp) => Promise<void> } => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-watch-'))
  const file = path.join(dir, 'watch.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    `import { startClient, stopClient } from ${src('live.ts')}`,
    `import { open } from ${src('index.ts')}`,
    'startClient(\'p\')',
    `const orders = await open('orders', { hosts: ${JSON.stringify(address)} })`,
    'let h',
    'h = orders.data.connect((v) => {',
    '  console.log(\'value \' + JSON.stringify(v))',
    `  if (v !== undefined && v !== null && v.k === 7) { ${end === 'stop' ? 'stopClient()' : 'h.disconnect()'} }`,
    '})',
    'console.log(\'watching\')',
  ].join('\n'))
  const t0 = performance.now()
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  let out = ''
  const waiting: { what: RegExp, ok: () => void }[] = []
  const take = (b: Buffer): void => {
    out += b.toString()
    for (const w of [...waiting]) if (w.what.test(out)) { waiting.splice(waiting.indexOf(w), 1); w.ok() }
  }
  c.stdout.on('data', take)
  c.stderr.on('data', take)
  const exited = new Promise<{ code: number | null, out: string, ms: number }>((ok) => {
    const timer = setTimeout(() => { ok({ code: null, out, ms: performance.now() - t0 }) }, 20_000)
    c.on('close', (code) => { clearTimeout(timer); ok({ code, out, ms: performance.now() - t0 }) })
  }).finally(() => { fs.rmSync(dir, { recursive: true, force: true }) })
  const saw = (what: RegExp): Promise<void> => new Promise((ok, no) => {
    if (what.test(out)) ok()
    else {
      waiting.push({ what, ok })
      setTimeout(() => { no(new Error(`the child never printed ${what}: ${out}`)) }, 10_000).unref()
    }
  })
  return { exited, kill: () => { c.kill('SIGKILL') }, saw }
}

test('a client that only watches, its one server killed by SIGKILL and started again 1 s later, stays alive and its watch gets a write made after the restart (2.12, "An open connect() holds its process until it ends")', { timeout: 40_000 }, async () => {
  const port = await freePort()
  const first = await serverProc(port, false)
  const w = watcher(`127.0.0.1:${port}`, 'stop')
  let second: ChildProcess | null = null
  try {
    await w.saw(/^watching$/m)
    // The link drops with nothing else waiting: only the open watch holds the process.
    first.kill('SIGKILL')
    await new Promise<void>((ok) => { first.on('close', () => { ok() }) })
    await new Promise((ok) => { setTimeout(ok, 1000) })
    second = await serverProc(port, false, true)
    const r = await w.exited
    assert.match(r.out, /^value \{"k":7\}$/m, `the watch saw the write made after the restart, code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
    assert.equal(r.code, 0, `the child exits 0 by itself once it stops its client: code ${r.code}, its output: ${r.out}`)
  } finally {
    w.kill()
    first.kill('SIGKILL')
    second?.kill('SIGKILL')
  }
})

test('a watch ended by disconnect() lets the process exit, its server up (2.12)', { timeout: 40_000 }, async () => {
  const port = await freePort()
  const srv = await serverProc(port, false, true)
  const w = watcher(`127.0.0.1:${port}`, 'disconnect')
  try {
    const r = await w.exited
    assert.match(r.out, /^value \{"k":7\}$/m)
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
  } finally {
    w.kill()
    srv.kill('SIGKILL')
  }
})
