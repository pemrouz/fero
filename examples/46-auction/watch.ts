// Shows every lot's price live, and who won it: node watch.ts.
import { fero } from '../../server/index.ts'

const hosts = ['127.0.0.1:26461', '127.0.0.1:26462', '127.0.0.1:26463']
await fero.connect('market')
const board: any = await fero('board', { hosts })

board.data.connect((rows: any, c: any) => {
  for (const { key } of c.diff) {
    const { price, by, ends, sold } = rows[key]
    const left = Math.max(0, Math.round((ends - Date.now()) / 1000))
    if (!sold) console.log(`${key}: ${price}${by && ` from ${by}`}, ${left} s left`)
    else console.log(by ? `${key}: sold to ${by} for ${price}` : `${key}: not sold`)
  }
})
