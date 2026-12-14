// J-fresh (server/DESIGN.md 2.13, as built at S5c, pick 7): the main thread's half of a fresh
// point, on a scripted line. `Main.point` makes call 9 on the resource's number and gives a
// promise a take's kind 12 settles, true for reached and false for not; a close of the resource
// settles its points false and one later kind 12 for each is passed over; a kind 12 for a point
// never asked or ended before throws, as Node's fault; and the take's reader reads kind 12 strictly.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Main, useMain } from '../main.ts'
import { FRESH, OPENED, readItems } from '../items.ts'
import { freshEnded, opened, scripted, settle, take, type Script } from './stub.ts'

/** A world, a scripted line and a main thread of three voters with `orders` open, around `fn`. */
const withOpen = async (fn: (line: Script, m: Main) => Promise<void>): Promise<void> => {
  const { line, done } = scripted()
  const m = new Main({ founding: { voters: 3 }, print: () => {} })
  useMain(m)
  try {
    const p = m.open('orders')
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    await p
    await fn(line, m)
  } finally {
    useMain(null)
    done()
  }
}

/** What a promise came to once the microtasks have run, or 'waiting'. */
const outcome = async <T>(p: Promise<T>): Promise<T | 'waiting'> => {
  let out: T | 'waiting' = 'waiting'
  void p.then((v) => { out = v })
  await settle()
  return out
}

test('a fresh point is call 9 on the resource, settled by its kind 12', async () => {
  await withOpen(async (line, m) => {
    const a = m.point('orders')
    const b = m.point('orders')
    assert.deepEqual(line.calls.filter((c) => c.call === 'fresh'), [{ call: 'fresh', res: 1 }, { call: 'fresh', res: 1 }])
    assert.equal(await outcome(a), 'waiting')
    line.takes.push(take([FRESH, freshEnded(2, false)], [FRESH, freshEnded(1, true)]))
    m.turn()
    assert.equal(await outcome(a), true)
    assert.equal(await outcome(b), false)
  })
})

test('a close settles its points not reached, and a later kind 12 for one is passed over', async () => {
  await withOpen(async (line, m) => {
    const a = m.point('orders')
    m.close('orders')
    assert.equal(await outcome(a), false)
    line.takes.push(take([FRESH, freshEnded(1, true)]))
    assert.doesNotThrow(() => { m.turn() })
  })
})

test('a kind 12 given twice is Node\'s fault, and so is a second one after a close', async () => {
  await withOpen(async (line, m) => {
    const a = m.point('orders')
    line.takes.push(take([FRESH, freshEnded(1, true)]))
    m.turn()
    assert.equal(await outcome(a), true)
    line.takes.push(take([FRESH, freshEnded(1, true)]))
    assert.throws(() => { m.turn() }, /fresh point 1 ended, which had ended before/)
  })
  await withOpen(async (line, m) => {
    m.point('orders')
    m.close('orders')
    line.takes.push(take([FRESH, freshEnded(1, false)], [FRESH, freshEnded(1, false)]))
    assert.throws(() => { m.turn() }, /fresh point 1 ended, which had ended before/)
  })
})

test('a kind 12 for a point never asked is Node\'s fault', async () => {
  await withOpen(async (line, m) => {
    line.takes.push(take([FRESH, freshEnded(1, true)]))
    assert.throws(() => { m.turn() }, /fresh point 1 ended, which this main thread never asked/)
  })
})

test('a fresh point of a resource the life has not opened throws', async () => {
  await withOpen(async (_line, m) => {
    assert.throws(() => m.point('totals'), /has not opened/)
  })
})

test('the take reader reads kind 12 strictly', () => {
  const item = (bytes: number[]): Uint8Array => take([FRESH, Uint8Array.from(bytes)])
  assert.deepEqual(readItems(item([3, 0]), 7), [{ kind: FRESH, point: 3, reached: true }])
  assert.deepEqual(readItems(item([3, 1]), 7), [{ kind: FRESH, point: 3, reached: false }])
  assert.throws(() => readItems(item([3, 2]), 7), /a state of 2/)
  assert.throws(() => readItems(item([0, 0]), 7), /point 0/)
  assert.throws(() => readItems(item([3, 0, 0]), 8), /bytes after the state/)
})
