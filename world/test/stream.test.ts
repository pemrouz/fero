// TEST-08's viewer on a real run with a resource that keeps no rows (spec/SURFACE.md 5.18): one
// server in this process, a client that writes to the resource, then one of another make, on a plain
// socket, that subscribes to it, as fero's own refuses to (`no-rows`): its picture has no row. Then
// `io`'s example `trace` and the viewer's check in its real mode.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { port, until } from '../../server/test/real.ts'
import { putAsk } from '../../client/src/codec/ask.ts'
import { readAnswer } from '../../client/src/codec/answer.ts'
import { STATE, WHOLE, putSub, readSnap } from '../../client/src/codec/flow.ts'
import { ANSWER, SNAP, beginFrame, readFrame, sealFrame } from '../../client/src/codec/frame.ts'
import { putHello } from '../../client/src/codec/link.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { Cutter } from '../../client/src/live.ts'
import { fero, type Opened, type Served } from '../../server/index.ts'
import { readReal } from '../trace.ts'
import { checkTrace } from '../view.ts'
import { ROOT } from '../wasm.ts'

const ZERO = new Uint8Array(16)

/** How many rows the picture of each group of `name` has, asked on a plain socket. */
const picturesOf = async (at: number, name: string, project: string): Promise<number[]> => {
  const peer = net.connect(at, '127.0.0.1'), cut = new Cutter()
  const rows: number[] = []
  const send = (put: (w: Writer) => void): void => {
    const w = new Writer()
    beginFrame(w)
    put(w)
    sealFrame(w)
    peer.write(w.copy())
  }
  peer.on('data', (b) => {
    for (const m of cut.push(new Uint8Array(b as Buffer)).flatMap((f) => readFrame(f).messages)) {
      const check = m.verb === ANSWER ? readAnswer(m.flags, m.body).check : null
      for (const { number: group } of check?.groups ?? []) send((w) => putSub(w, { sub: group + 1, resource: check?.resource as Uint8Array, selector: WHOLE, mode: STATE, group, cursor: [], key: null }))
      if (m.verb === SNAP) rows.push(readSnap(m.flags, m.body).rows.length)
    }
  })
  send((w) => putHello(w, { project, version: 1, lowest: 1, role: 'client', member: ZERO, disk: ZERO, nonce: ZERO, hashes: [], folds: [] }))
  send((w) => putAsk(w, {
    ask: 1, kind: 'hint', resource: ZERO, check: { name, version: 1, incarnation: 0 }, numbers: { stream: 77n, number: 0, floor: 0, before: 0 },
    copy: 0, callId: 0, timeLeft: 5_000, stage: 0, rows: [], path: [], item: null, call: null,
  }))
  await until('a picture of both groups', () => rows.length === 2)
  peer.destroy()
  return rows
}

test('TEST-08 on a real run: a picture of a resource with rows: false holds no row, and the check takes it', { skip: process.platform !== 'linux' && 'Linux only' }, async (t) => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-real-stream-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  const dir = path.join(at, 's0'), views = path.join(at, 'views')
  mkdirSync(dir)
  const hosts = [`127.0.0.1:${await port()}`]
  const served = await fero('visits', { server: true, rows: false, project: 'view', hosts, me: 0, dir }) as unknown as Served
  const writer = await fero('visits', { hosts, server: false }) as Opened
  await writer.set(['v0'], { page: 'home' })
  await writer.close()
  const pictures = await picturesOf(Number((hosts[0] as string).split(':')[1]), 'visits', 'view')
  assert.deepEqual(pictures, [0, 0], 'the picture of each group has no row')
  await served.close()
  const built = spawnSync('cargo', ['run', '-q', '--release', '-p', 'io', '--example', 'trace', '--', '--out', views, dir], { cwd: ROOT, encoding: 'utf8' })
  assert.equal(built.status, 0, built.stdout + built.stderr)
  assert.equal(checkTrace(readReal(views)).red, null)
})
