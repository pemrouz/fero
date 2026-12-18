// A client process's live link on Node (spec/SHELL.md 2.12, "As built at H9", pick 3): the cut
// of a socket's bytes into frames, world.ts's dial, timer and child process, and their refusals
// under a world. The live client against a real server is the server's test (server/test/
// live.test.ts), since only the server's tests may start one.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import net from 'node:net'
import { Cutter, startClient, stopClient } from '../src/live.ts'
import { CAP, HEAD } from '../src/codec/frame.ts'
import { child, dial } from '../src/node.ts'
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
