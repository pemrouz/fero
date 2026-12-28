// Bids on a lot: node bid.ts <who> <lot>. Type an amount and Enter.
import readline from 'node:readline'
import { fero, FeroError } from '../../server/index.ts'

const [who = 'ann', lot = 'teapot'] = process.argv.slice(2)
const hosts = ['127.0.0.1:26461', '127.0.0.1:26462', '127.0.0.1:26463']
const link = await fero.connect('market')
const lots: any = await fero('lots', { hosts })

const bid = async (amount: number): Promise<string> => {
  try {
    await lots.data[lot].bid({ who, amount })
    return 'taken'
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    if (e.outcome === 'unknown') {
      // The server died before it answered. The same bid is never taken twice, so ask again.
      console.log(`${amount}: no answer, asking again`)
      return bid(amount)
    }
    return `refused, ${e.reason ?? e.hint}`
  }
}

console.log(`${who} may bid on the ${lot}`)
for await (const line of readline.createInterface({ input: process.stdin })) {
  console.log(`${line}: ${await bid(Number(line))}`)
}
link.close()
