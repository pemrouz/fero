// The client holds each line to what it gives, and prints the README's list as it goes.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  t.start('server')
  same('the client', await t.run('client'), t.readme('client.ts'))
})
