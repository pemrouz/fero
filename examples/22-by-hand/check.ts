// The client counts on with any one server down, and with a dead one back while another is down.
import fs from 'node:fs'
import path from 'node:path'
import { check, same, sleep } from '../lib.ts'

await check(import.meta, async (t) => {
  const start = (n: number) => {
    const dir = path.resolve(`.fero/check/${n}`)
    fs.mkdirSync(dir, { recursive: true })
    return t.start('server', String(n), `--fero.dir=${dir}`)
  }
  const [one, two, three] = [start(1), start(2), start(3)]
  for (const [i, s] of [one, two, three].entries()) await s.sees(new RegExp(`^server ${i + 1} is up`))
  same('the first run', await t.run('client'), t.readme('client.ts'))

  // One server starts out holding the rows alone. The others get their copies within about a second,
  // and nothing a client or a server prints shows it, so this waits by the clock.
  await sleep(5000)

  await two.crash()
  same('with one server down', await t.run('client'), ['visits: 2'])
  await start(2).sees(/^server 2 is up/)
  await one.stop()
  same('with that one back and another down', await t.run('client'), ['visits: 3'])
})
