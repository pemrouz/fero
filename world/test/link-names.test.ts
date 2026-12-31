// The same link messages through both codecs (client DESIGN 3.3, "Refusals"; SHAPES 7.2 to 7.6):
// wire's golden messages, good and bad, each cut at every byte and changed by a seeded draw, the
// message's length made right. Both take a message or both refuse it by the same name. The client
// parts from wire in three places alone, each on its page: a whole number past 2^53
// (UnsafeNumber) in bytes wire takes, a listing of machines, and a PING's flags of a member.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { binary } from '../guard.ts'
import { GOLDEN, parse } from '../../client/test/golden.ts'
import { bytes, hex, lcg } from '../../client/test/bytes.ts'
import { Reader, Refused } from '../../client/src/codec/num.ts'
import { ANSWER, ASK, DELTA, END, HELLO, LISTING, PING, SNAP, SUB, readMessage } from '../../client/src/codec/frame.ts'
import { readHello, readPing } from '../../client/src/codec/link.ts'
import { MACHINES, readListing } from '../../client/src/codec/heal.ts'
import { readAsk } from '../../client/src/codec/ask.ts'
import { readAnswer } from '../../client/src/codec/answer.ts'
import { readDelta, readEnd, readSnap, readSub } from '../../client/src/codec/flow.ts'

/** The verbs both codecs read. */
const VERBS: readonly number[] = [HELLO, PING, LISTING, ASK, ANSWER, SUB, SNAP, DELTA, END]

/** Runs of bytes a change puts in: varints at their edges, out of form and past 2^53, floats, text that is not UTF-8. */
const RUNS = [
  '00', '01', '02', '7f', '8000', 'ffff03', '8080808080808010', 'ffffffffffffff0f', 'ffffffffffffffffff01', 'ffffffffffffffffff02',
  '8020', 'ff1f', '0b00', '0bff', '06000000000000f87f', '06000000000000f0ff', '060000000000000080', '0700', '0801', '0901', 'efbbbf', 'eda080', 'c080', 'f09f9880', '0101610100',
].map(bytes)

/** What the client's codec says of one message: `ok`, or its refusal's name. */
const says = (b: Uint8Array): string => {
  try {
    const r = new Reader(b)
    const m = readMessage(r)
    if (!r.done()) return 'Trailing'
    switch (m.verb) {
      case HELLO: readHello(m.body); break
      case PING: readPing(m.flags, m.body); break
      case LISTING: readListing(m.body); break
      case ASK: readAsk(m.flags, m.body); break
      case ANSWER: readAnswer(m.flags, m.body); break
      case SUB: readSub(m.flags, m.body); break
      case SNAP: readSnap(m.flags, m.body); break
      case DELTA: readDelta(m.flags, m.body); break
      default: readEnd(m.flags, m.body)
    }
    return 'ok'
  } catch (e) {
    if (e instanceof Refused) return e.why
    throw e
  }
}

/** Whether a listing's kind is the machines', which a client never asks. */
const ofMachines = (b: Uint8Array): boolean => {
  try {
    const r = new Reader(b, 6)
    r.varintOrBig()
    return r.u8() === MACHINES
  } catch {
    return false
  }
}

test('a changed link message is taken by both codecs or refused by both, by one name', () => {
  const good = readdirSync(GOLDEN).filter((f) => /^(bad-)?(msg|heal-link-listing)-.*\.txt$/.test(f)).sort()
    .map((f) => parse(f, readFileSync(new URL(f, GOLDEN), 'utf8')).bytes).filter((b) => VERBS.includes(b[0] as number))
  assert.ok(good.length >= 100, `only ${good.length} messages`)
  const next = lcg(53)
  // An lcg's low bits repeat soon, so a draw takes its high ones.
  const below = (n: number): number => Math.floor((next() / 2 ** 32) * n)
  const inputs: Uint8Array[] = []
  for (const g of good) {
    for (let n = 0; n <= g.length && n < 200; n++) inputs.push(g.slice(0, n))
    for (let k = 0; k < 150; k++) {
      const b = Array.from(g)
      for (let c = 1 + below(2); c > 0; c--) {
        const at = 6 + below(b.length - 5)
        const from = good[below(good.length)] as Uint8Array
        const start = below(from.length)
        const run = below(2) === 0 ? RUNS[below(RUNS.length)] as Uint8Array : from.subarray(start, start + below(12))
        switch (below(4)) {
          case 0: b.splice(at, 1 + below(3)); break
          case 1: b.splice(at, 0, ...run); break
          case 2: b.splice(at, 1, ...run); break
          default: if (at < b.length) b[at] = below(256)
        }
      }
      const u = Uint8Array.from(b)
      if (u.length >= 6) new DataView(u.buffer).setUint32(2, u.length - 6, true)
      inputs.push(u)
    }
  }
  const r = spawnSync(binary(), ['link'], { input: inputs.map((b) => `${hex(b)}\n`).join(''), encoding: 'utf8', maxBuffer: 1 << 28 })
  assert.equal(r.status, 0, r.stderr)
  const wire = r.stdout.trimEnd().split('\n')
  assert.equal(wire.length, inputs.length)
  const names = new Set<string>()
  let taken = 0
  inputs.forEach((b, i) => {
    const w = wire[i] as string
    const c = says(b)
    names.add(w)
    if (w === 'ok') taken++
    if (c === 'UnsafeNumber' && w === 'ok') return
    if (b[0] === LISTING && c === 'BadKind' && ofMachines(b)) return
    if (b[0] === PING && c === 'BadFlags' && ((b[1] as number) & 0b1100) !== 0) return
    assert.equal(c, w, `the client says ${c}, wire ${w}: ${hex(b)}`)
  })
  assert.ok(taken > 2_000 && names.size >= 25, `${taken} of ${inputs.length} taken, ${names.size} names`)
})
