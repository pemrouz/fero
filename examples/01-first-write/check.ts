// The README's three steps: a write, then the server stopped and started again.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  const server = t.server()
  await server.sees('shop is open')
  same('the first run', await t.run('client'), t.readme('the first run'))
  await server.stop()

  await t.server().sees('shop is open')
  same('the second run', await t.run('client'), t.readme('the second run'))
})
