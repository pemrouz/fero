// How long an answer is waited for (cli/DESIGN.md 2.5).
import test from 'node:test'
import assert from 'node:assert/strict'
import { Failed } from '../ask.ts'
import { within } from '../rows.ts'

const never = new Promise<never>(() => {})
const after = <T>(ms: number, value: T): Promise<T> => new Promise((resolve) => { setTimeout(resolve, ms, value) })

test('an answer that comes in parts is waited for while they come, however long it takes', async () => {
  let parts = 0
  const more = setInterval(() => { parts++ }, 10)
  try {
    assert.equal(await within(after(1000, 'all of it'), 'reading orders', 'See.', () => parts, 200), 'all of it')
  } finally { clearInterval(more) }
})

test('silence ends the wait, and the words say whether a part came', async () => {
  const says = (e: unknown): boolean => e instanceof Failed && e.hint === 'See.'
  await assert.rejects(within(never, 'the write', 'See.', undefined, 50), (e: Error) => says(e) && e.message === 'the write: no server answered in 0.05 s')
  // Parts of an earlier answer do not count.
  let parts = 7
  await assert.rejects(within(never, 'reading orders', 'See.', () => parts, 50), (e: Error) => says(e) && e.message === 'reading orders: no server answered in 0.05 s')
  setTimeout(() => { parts++ }, 10)
  await assert.rejects(within(never, 'reading orders', 'See.', () => parts, 50), (e: Error) => says(e) && e.message === 'reading orders: a part of it came, then nothing for 0.05 s')
})
