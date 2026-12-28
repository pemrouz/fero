// The client prints what the README shows, on a first run and on a second.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  t.start('server')
  same('the first run', await t.run('client'), t.readme('client.ts'))
  same('the second run', await t.run('client'), t.readme('client.ts'))
})
