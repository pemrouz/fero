// The client prints what the README shows, on a first run and on a second.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  await t.server().sees('shop is open')
  same('the first run', await t.run('client'), t.readme('client.ts'))
  same('the second run', await t.run('client'), t.readme('client.ts'))
})
