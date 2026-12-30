// Each change is told once and in its order: on a first run, on a second, after the server stopped
// and started, and when hundreds came at once.
import { fero } from '../../server/index.ts'
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  const server = t.start('server')
  for (const left of ['10', '7', '4']) await t.run('stock', 'tea', left)
  same('the news', await t.run('news'), t.readme('news.ts'))

  await t.run('stock', 'tea', '2')
  await server.stop()
  t.start('server')
  await t.run('stock', 'tea')
  same('the news after a new start', await t.run('news'), t.readme('news.ts again'))
  same('the news once more', await t.run('news'), ['nothing new'])

  const stock: any = await fero('stock')
  const { tea } = stock.data
  const live = tea.changes()
  const counts = Array.from({ length: 200 }, (_, n) => n)
  await Promise.all(counts.flatMap((n) => ['tea', 'cake'].map((name) => stock.data[name].set(n))))
  const seen: number[] = [], last: number[] = []
  for await (const { rec } of live) if (seen.push(rec.value) === counts.length) break
  for (const n of [200, 201, 202]) await tea.set(n)
  for await (const { rec } of tea.changes({ from: -3, to: 'latest' })) last.push(rec.value)
  await stock.close()
  same('what a loop with no end was given of tea', seen, counts)
  same('the last three of tea', last, [200, 201, 202])

  const news = await t.run('news')
  for (const name of ['tea', 'cake']) same(`the news of ${name}`, news.filter((l) => l.startsWith(name)), [...counts, ...name === 'tea' ? last : []].map((n) => `${name} is ${n}`))
})
