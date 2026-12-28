// Ann sees bob come. Bob's process dies, and he is gone from ann's screen by himself.
import { check } from '../lib.ts'

await check(import.meta, async (t) => {
  await t.server().sees('shop is open')
  const ann = t.start('visitor', 'ann')
  await ann.sees('here: ann')
  const bob = t.start('visitor', 'bob')
  await ann.sees('here: ann, bob')
  await bob.crash()
  await ann.sees('here: ann')
})
