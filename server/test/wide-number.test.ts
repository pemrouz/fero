// A client of another make, on a plain socket to a real server (SHAPES 7.5 fields 6 and 7): a write
// whose number is one a JavaScript number does not hold exactly goes into the log, and every other
// client must still read the batch that holds it (SHAPES 7.6). One server a process, so a file of
// its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import { join } from 'node:path'
import { fero } from '../index.ts'
import { port, until } from './real.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { ANSWER, ASK, beginFrame, beginMessage, endMessage, readFrame, sealFrame } from '../../client/src/codec/frame.ts'
import { putHello } from '../../client/src/codec/link.ts'
import { putAsk, putAskWrite } from '../../client/src/codec/ask.ts'
import { type Answer, readAnswer } from '../../client/src/codec/answer.ts'
import { Cutter } from '../../client/src/live.ts'

const ZERO = new Uint8Array(16)
const scratch = fs.mkdtempSync(join(os.tmpdir(), 'fero-wide-'))
// Inside the scratch folder, so its store (beside the dir, HEAL 2.3) goes with the folder.
const dir = join(scratch, 'dir')
fs.mkdirSync(dir)
/** What the test opened, closed at its end, whichever way it ends. */
const opened: (() => void)[] = []
after(() => {
  for (const end of opened.reverse()) end()
  fs.rmSync(scratch, { recursive: true, force: true })
})

/** A frame of the one message `put` writes. */
const frame = (put: (w: Writer) => void): Uint8Array => {
  const w = new Writer()
  beginFrame(w)
  put(w)
  sealFrame(w)
  return w.copy()
}

/**
 * A first write of `row`, its number and floor any `u64`, as SHAPES 7.5 draws the ask. The
 * client's own writer refuses a number of 2^53 or more, so the head is put by hand.
 */
const write = (resource: Uint8Array, row: string, number: bigint, floor: bigint): Uint8Array => frame((w) => {
  const at = beginMessage(w, ASK, 0)
  w.varint(2)
  w.u8(1)
  w.raw(resource)
  w.u64(77n)
  w.varintBig(number)
  w.varintBig(floor)
  for (const v of [0, 1, 5_000, 0, 0, 0, 0, 1]) w.varint(v)
  putAskWrite(w, { change: { type: 'update', rows: [row], path: [], at: null, value: 1 }, guard: { kind: 'none' } })
  endMessage(w, at)
})

test('a write whose number is 2^53 or more keeps no other client from its resource', { timeout: 60_000 }, async () => {
  const p = await port()
  const host = `127.0.0.1:${p}`
  const s = await fero.server({ project: 'wide', hosts: [host], me: 0, dir })
  opened.push(() => { s.stop() })
  await fero('orders', { server: true })
  await until('both groups led here', () => s.health().groups.filter((g) => g.name === 'orders' && g.role === 'leads' && g.leader === 1).length === 2)
  const l = await fero.connect('wide')
  opened.push(() => { l.close() })
  const orders = await fero('orders', { hosts: host })
  let rows = ''
  const faults: string[] = []
  const print = console.error
  console.error = (...a: unknown[]) => { faults.push(a.map(String).join(' ')) }
  opened.push(() => { console.error = print })
  ;(orders.data as { connect(fn: (v: unknown) => void): unknown }).connect((v) => { rows = JSON.stringify(v) })
  await orders.set(['a'], 1)
  await until('the first row seen', () => rows === '{"a":1}')

  const answers: Answer[] = []
  const cut = new Cutter()
  const peer = net.connect(p, '127.0.0.1')
  opened.push(() => { peer.destroy() })
  peer.on('data', (b) => { for (const f of cut.push(new Uint8Array(b as Buffer))) for (const m of readFrame(f).messages) if (m.verb === ANSWER) answers.push(readAnswer(m.flags, m.body)) })
  let closed = false
  peer.on('close', () => { closed = true })
  peer.write(frame((w) => putHello(w, { project: 'wide', version: 1, lowest: 1, role: 'client', member: ZERO, disk: ZERO, nonce: ZERO, hashes: [], folds: [] })))
  peer.write(frame((w) => putAsk(w, {
    ask: 1, kind: 'hint', resource: ZERO, check: { name: 'orders', version: 1, incarnation: 0 }, numbers: { stream: 77n, number: 0, floor: 0, before: 0 },
    copy: 0, callId: 0, timeLeft: 5_000, stage: 0, rows: [], path: [], item: null, call: null,
  })))
  await until('the hint answered', () => answers.length === 1)
  const resource = answers[0]?.check?.resource
  assert.ok(resource !== undefined, 'the hint\'s answer names the resource')
  peer.write(write(resource, 'b', 2n ** 53n, 0n))
  // The server may take the write or refuse it: either way the other client goes on.
  await until('the write answered, or its link closed', () => closed || answers.length === 2)
  const taken = answers[1]?.code === 0
  const want = taken ? '{"a":1,"b":1}' : '{"a":1}'
  for (let k = 0; k < 400 && (rows !== want || !taken) && faults.length < 3; k++) await new Promise((ok) => { setTimeout(ok, 5) })
  assert.deepEqual([rows, faults], [want, []], 'the other client reads on, its link never closed')
})
