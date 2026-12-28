// The client prints what the README shows.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  await t.server().sees('shop is open')
  same('what the client prints', await t.run('client'), t.readme('client.ts'))
})
