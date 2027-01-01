// The client prints what the README shows.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  t.start('server')
  same('the client', await t.run('client'), t.readme('client.ts'))
  // A second day: the menu has a longer past, and the same things happen in it.
  same('the client again', await t.run('client'), t.readme('client.ts'))
})
