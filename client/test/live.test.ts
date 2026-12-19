// A client process's live link on Node (spec/SHELL.md 2.12, "As built at H9", pick 3): the cut
// of a socket's bytes into frames, world.ts's dial, timer and child process, and their refusals
// under a world. The live client against a real server is the server's test (server/test/
// live.test.ts), since only the server's tests may start one.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import net from 'node:net'
import { Cutter, Links, TICK_MS, connect, startClient, stopClient, type Sink } from '../src/live.ts'
import { open } from '../src/index.ts'
import { CAP, HEAD } from '../src/codec/frame.ts'
import { child, dial, type Dialed, type Ends } from '../src/node.ts'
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

test('later runs once; what it gives back stops it', async () => {
  let n = 0
  const stop = later(1, () => { n++ })
  later(5, () => { n += 10 })()
  await new Promise((ok) => { setTimeout(ok, 30) })
  stop()
  assert.equal(n, 1)
})

test('under a world no socket is dialed, no timer set, no child started, and no live client made', () => {
  install({ now: () => 0, fill: seeded(1n), binds: () => true })
  try {
    assert.throws(() => dial('127.0.0.1:1', { up() {}, data() {}, down() {} }), /no socket is dialed under a world/)
    assert.throws(() => later(1, () => {}), /no timer is set under a world/)
    assert.throws(() => child('x.ts', [], 'ignore'), /no child process is started under a world/)
    assert.throws(() => startClient('p'), /no timer is set under a world/)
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
const fakes = (): { dialer: (address: string, ends: Ends) => Dialed, made: Fake[], said: string[], sink: Sink } => {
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
  const links = new Links(t.sink, t.dialer)
  links.open(4, '127.0.0.1:1')
  links.open(5, '127.0.0.1:2')
  assert.deepEqual(t.made.map((f) => f.address), ['127.0.0.1:1', '127.0.0.1:2'])
  assert.equal(links.size, 2)
  t.made[1]?.ends.up()
  t.made[1]?.ends.data(cat(frame(3, 1), frame(2, 2).subarray(0, 5)))
  t.made[1]?.ends.data(frame(2, 2).subarray(5))
  assert.deepEqual(t.said, ['up 5', `frame 5 ${HEAD + 3}`, `frame 5 ${HEAD + 2}`])
  links.write(4, Uint8Array.of(1))
  links.write(9, Uint8Array.of(2))
  assert.deepEqual(t.made[0]?.sent, [Uint8Array.of(1)], 'a link that is not open takes nothing')
})

test('links: close ends the socket and forgets the link; an up that comes after is not the client\'s, and the down is said once', () => {
  const t = fakes()
  const links = new Links(t.sink, t.dialer)
  links.open(4, 'a:1')
  const f = t.made[0] as Fake
  links.close(4)
  assert.equal(f.closed, 1, 'the socket was closed')
  assert.equal(links.size, 0)
  links.close(4)
  assert.equal(f.closed, 1, 'a second close reaches no socket')
  f.ends.up()
  assert.deepEqual(t.said, [], 'an up from a link that is gone is not said')
  f.ends.down()
  f.ends.down()
  assert.deepEqual(t.said, ['down 4'], 'down is said once, however often the socket says it')
})

test('links: a down is said once and nothing comes after it, frames of the same push included', () => {
  const t = fakes()
  const links = new Links(t.sink, t.dialer)
  links.open(7, 'a:1')
  const ends = (t.made[0] as Fake).ends
  ends.up()
  ends.down()
  ends.down()
  ends.data(frame(1, 1))
  assert.deepEqual(t.said, ['up 7', 'down 7'])
  assert.equal(links.size, 0)
  // A down in the middle of a push stops the frames after it.
  const u = fakes()
  const more = new Links({ ...u.sink, deliver: (id, f) => { u.said.push(`frame ${id} ${f.length}`); (u.made[0] as Fake).ends.down() } }, u.dialer)
  more.open(8, 'a:1')
  ;(u.made[0] as Fake).ends.data(cat(frame(1, 1), frame(1, 2)))
  assert.deepEqual(u.said, [`frame 8 ${HEAD + 1}`, 'down 8'], 'the second frame of the push is not given')
})

test('links: closeAll ends every socket; a dial that throws is a link down at once', async () => {
  const t = fakes()
  const links = new Links(t.sink, t.dialer)
  links.open(1, 'a:1')
  links.open(2, 'a:2')
  links.closeAll()
  assert.deepEqual(t.made.map((f) => f.closed), [1, 1])
  assert.equal(links.size, 0)
  const said: string[] = []
  const bad = new Links({ up: () => {}, deliver: () => {}, down: (id) => { said.push(`down ${id}`) } }, () => { throw new Error('no port') })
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

test('connect gives a handle whose close ends the link: twice is nothing, and a stale handle leaves a later link alone', async () => {
  const a = await connect('p')
  await assert.rejects(connect('p'), /already runs/)
  a.close()
  a.close()
  const b = await connect('p')
  a.close()
  await assert.rejects(connect('p'), /already runs/, 'the stale close left b running')
  b.close()
  const c = await connect('p')
  c.close()
})

test('under a world connect rejects, as startClient threw', async () => {
  install({ now: () => 0, fill: seeded(1n), binds: () => true })
  try {
    await assert.rejects(connect('p'), /no timer is set under a world/)
  } finally {
    uninstall()
  }
})

test('the tick is fine enough for the lease\'s renews and a call\'s deadline: 1 to 50 ms', () => {
  assert.ok(Number.isInteger(TICK_MS) && TICK_MS >= 1 && TICK_MS <= 50, `TICK_MS is ${TICK_MS}`)
})
