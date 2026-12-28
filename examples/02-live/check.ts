// Two boards, a price typed at each, and both boards show both.
import { check } from '../lib.ts'

await check(import.meta, async (t) => {
  await t.server().sees('shop is open')
  const [one, two] = [t.start('board'), t.start('board')]
  await one.sees('no prices yet')
  await two.sees('no prices yet')

  one.type('tea 3')
  await one.sees('tea 3')
  await two.sees('tea 3')

  two.type('tea 4')
  await one.sees('tea 4')
  await two.sees('tea 4')
})
