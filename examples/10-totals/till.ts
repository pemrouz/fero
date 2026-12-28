// A till. Type what you sold, and how many: tea 2. It shows the totals of every till, live.
import readline from 'node:readline'
import { fero } from '../../server/index.ts'

await fero.connect()
const sales: any = await fero('sales')
const totals: any = await fero('totals')

totals.data.connect((sold: any) => {
  console.log('sold:', Object.keys(sold).sort().map((what) => `${sold[what]} ${what}`).join(', ') || 'nothing yet')
})

for await (const line of readline.createInterface({ input: process.stdin })) {
  const [what, n] = line.split(' ')
  // A sale is a row of its own, never changed again.
  if (what && n) await sales.data[crypto.randomUUID()].set({ what, n: Number(n) })
}
