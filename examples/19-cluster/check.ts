// The client prints what the README shows, while the server is frozen for a moment as it says.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  const server = t.start('server')
  const client = t.start('client')
  await client.sees(/^press Ctrl-Z/)
  server.freezes()
  client.type('')
  await client.sees(/^type fg/)
  server.goesOn()
  same('the client', await client.ends(), t.readme('client.ts'))
})
