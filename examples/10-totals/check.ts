// Two tills and one total; and after the server has stopped and started, no sale counts twice.
import { check } from '../lib.ts'

await check(import.meta, async (t) => {
  const server = t.server()
  await server.sees('shop is open')
  const [one, two] = [t.start('till'), t.start('till')]
  await one.sees('sold: nothing yet')
  await two.sees('sold: nothing yet')

  one.type('tea 2')
  await two.sees('sold: 2 tea')
  two.type('tea 1')
  await one.sees('sold: 3 tea')
  one.type('cake 1')
  await two.sees('sold: 1 cake, 3 tea')

  await server.stop()
  await t.server().sees('shop is open')
  two.type('tea 1')
  await one.sees('sold: 1 cake, 4 tea')
})
