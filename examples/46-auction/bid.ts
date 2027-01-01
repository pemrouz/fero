// Bids on a lot: node bid.ts <who> <lot>. Type an amount and Enter.
import readline from 'node:readline'
import { fero, FeroError } from '../../server/index.ts'
import type { Lots } from './server.ts'

const [who = 'ann', lot = 'teapot'] = process.argv.slice(2)
const lots = await fero<Lots>('lots')

const bid = async (amount: number): Promise<string> => {
  try {
    // Asked again if the server dies before it answers: the same bid is never taken twice.
    await lots.data[lot].bid({ who, amount }, { retry: true })
    return 'taken'
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    return e.reason ? `refused, ${e.reason}` : 'no answer'
  }
}

console.log(`${who} may bid on the ${lot}`)
for await (const line of readline.createInterface({ input: process.stdin })) {
  console.log(`${line}: ${await bid(Number(line))}`)
}
await lots.close()
