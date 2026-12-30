// Tells every change to the stock since it last ran.
import { fero } from '../../server/index.ts'

const stock: any = await fero('stock')
const places: any = await fero('places')

const from = (await places.data.news.get()) ?? 'earliest'
const changes = stock.data.changes({ from, to: 'latest' })
let told = 0
for await (const { rec } of changes) {
  console.log(rec.type === 'remove' ? `${rec.key[0]} is gone` : `${rec.key[0]} is ${rec.value}`)
  told++
}
if (told === 0) console.log('nothing new')
await places.data.news.set(changes.cursor)

await Promise.all([stock.close(), places.close()])
