// Opens a lot: node sell.ts <name> <first price> <step> <seconds>.
import { fero, FeroError } from '../../server/index.ts'

const [name = 'teapot', ...numbers] = process.argv.slice(2)
const [price = 100, step = 10, seconds = 60] = numbers.map(Number)
const hosts = ['127.0.0.1:26461', '127.0.0.1:26462', '127.0.0.1:26463']
const link = await fero.connect('market')
const lots: any = await fero('lots', { hosts })
const board: any = await fero('board', { hosts })

const lot = { price, step, by: '', ends: Date.now() + seconds * 1000 }
try {
  // The board keeps every lot, so a name is taken once and a lot that closed never opens again.
  await board.data[name].set(lot, { if: { absent: true } })
  await lots.data[name].set(lot, { ttl: `${seconds}s` })
  console.log(`${name} is open for ${seconds} s, from ${price}, in steps of ${step}`)
} catch (e) {
  if (!(e instanceof FeroError && e.code === 'conflict')) throw e
  console.log(`there was a ${name} before: take another name`)
}
link.close()
