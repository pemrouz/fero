// Every visit is counted once, on a first run and on a second.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  await t.server().sees('shop is open')
  for (const run of ['the first run', 'the second run']) {
    const lines = await t.run('client')
    same(run, lines.slice(1), t.readme('client.ts').slice(1))
  }
})
