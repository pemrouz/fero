// Three buyers at once: between them they buy the 60 teas, no more and no fewer.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  // A client waits for the server, but not for the teas.
  await t.start('server').sees('60 teas on the shelf')
  const buyers = await Promise.all([1, 2, 3].map(() => t.run('buyer')))
  const bought = buyers.map((lines) => Number(/^none left: I bought (\d+)$/.exec(lines.at(-1) as string)?.[1]))
  same('what they bought together', bought.reduce((a, b) => a + b), 60)
  // Each count from 59 down to 0 was seen once, by one buyer.
  const left = buyers.flat().flatMap((l) => /, (\d+) left$/.exec(l)?.[1] ?? []).map(Number)
  same('the counts they saw', left.sort((a, b) => b - a), Array.from({ length: 60 }, (_, i) => 59 - i))
})
