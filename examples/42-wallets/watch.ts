// Adds up all wallets each time one changes.
import { fero } from '../../server/index.ts'
import type { Bank } from './server.ts'

const bank = await fero<Bank>('bank')

bank.data.all.money.connect((money = {}) => {
  const sum = Object.values(money).reduce((a, b) => a + b, 0)
  console.log(`${sum} in all: ${Object.entries(money).map(([who, has]) => `${who} ${has}`).join(', ')}`)
})
