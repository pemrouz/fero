// A server for the live client's tests that answers every write done, and a port nothing listens on.
import net from 'node:net'
import { Cutter } from '../src/live.ts'
import { ASK, HELLO, beginFrame, readFrame, sealFrame } from '../src/codec/frame.ts'
import { Writer } from '../src/codec/num.ts'
import { putHello } from '../src/codec/link.ts'
import { readAsk } from '../src/codec/ask.ts'
import { type CheckAnswer, ROWS } from '../src/codec/answer.ts'
import { putAnswer } from './server-half.ts'
import { DONE } from '../src/codec/code.ts'

/**
 * A server on loopback, written here, at `port`: it answers the client's HELLO, and each ask
 * `done`, a check with a layout of one member, itself, as leader of both groups, a write with a
 * version. `close` ends its sockets and stops it listening.
 */
export const doneServer = async (port: number): Promise<{ close: () => void }> => {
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
            groups: [0, 1].map((number) => ({ number, incarnation: 1, members: [{ peer: 1n, id: new Uint8Array(16).fill(1), address }], leader: 0 })), shape: ROWS,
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
export const freePort = async (): Promise<number> => {
  const s = net.createServer()
  await new Promise<void>((ok) => { s.listen(0, '127.0.0.1', ok) })
  const port = (s.address() as net.AddressInfo).port
  await new Promise<void>((ok) => { s.close(() => { ok() }) })
  return port
}
