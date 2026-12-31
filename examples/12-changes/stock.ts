// Says how many of a thing the shop has: `node stock.ts tea 10`. With no number the thing is gone.
import { fero } from '../../server/index.ts'

const [name = 'tea', left] = process.argv.slice(2)
const stock: any = await fero('stock')

if (left === undefined) await stock.data[name].remove()
else await stock.data[name].set(Number(left))

await stock.close()
