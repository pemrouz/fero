// Adds up all wallets each time one changes.
import { fero } from '../../server/index.ts'

await fero.connect()
const bank: any = await fero('bank')

bank.data.all.money.connect((money: Record<string, number>) => {
  const sum = Object.values(money).reduce((a, b) => a + b, 0)
  console.log(`${sum} in all: ${Object.entries(money).map(([who, has]) => `${who} ${has}`).join(', ')}`)
})
