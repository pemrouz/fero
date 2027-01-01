// Shows every lot's price live, and who won it: node watch.ts.
import { fero } from '../../server/index.ts'
import type { Lot } from './server.ts'

const board = await fero<Lot>('board')

board.data.connect((_rows, c) => {
  for (const { key, row } of c.diff) {
    if (!row) continue
    const { price, by, ends, sold } = row
    const left = Math.max(0, Math.round((ends - Date.now()) / 1000))
    if (!sold) console.log(`${key}: ${price}${by && ` from ${by}`}, ${left} s left`)
    else console.log(by ? `${key}: sold to ${by} for ${price}` : `${key}: not sold`)
  }
})
