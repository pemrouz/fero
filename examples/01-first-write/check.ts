// The README's three steps: a write, then the server stopped and started again.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  const server = t.start('server')
  same('the first run', await t.run('client'), t.readme('the first run'))
  await server.stop()

  t.start('server')
  same('the second run', await t.run('client'), t.readme('the second run'))
})
