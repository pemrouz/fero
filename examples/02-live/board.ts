// A price board. It shows every price, live, and sets the price you type.
import readline from 'node:readline'
import { fero } from '../../server/index.ts'

await fero.connect('market')
const shop: any = await fero('shop', { hosts: ['127.0.0.1:26021'] })

shop.data.connect((rows: any) => {
  console.log(Object.keys(rows).map((name) => `${name} ${rows[name].price}`).join(', ') || 'no prices yet')
})

for await (const line of readline.createInterface({ input: process.stdin })) {
  const [name, price] = line.split(' ')
  if (name && price) await shop.data[name].set({ price: Number(price) })
}
