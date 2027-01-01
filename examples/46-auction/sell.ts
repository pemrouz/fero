// Opens a lot: node sell.ts <name> <first price> <step> <seconds>.
import { fero, FeroError } from '../../server/index.ts'
import type { Lot, Lots } from './server.ts'

const [name = 'teapot', ...numbers] = process.argv.slice(2)
const [price = 100, step = 10, seconds = 60] = numbers.map(Number)
const lots = await fero<Lots>('lots')
const board = await fero<Lot>('board')

const lot = { price, step, by: '', ends: Date.now() + seconds * 1000 }
try {
  // The board keeps every lot, so a name is taken once and a lot that closed never opens again.
  await board.data[name].set(lot, { if: { absent: true } })
  await lots.data[name].start(lot)
  console.log(`${name} is open for ${seconds} s, from ${price}, in steps of ${step}`)
} catch (e) {
  if (!(e instanceof FeroError && e.code === 'conflict')) throw e
  console.log(`there was a ${name} before: take another name`)
}
await Promise.all([lots.close(), board.close()])
