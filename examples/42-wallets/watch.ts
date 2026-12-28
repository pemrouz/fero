// Adds up all wallets each time one changes.
import { fero } from '../../server/index.ts'

const hosts = ['127.0.0.1:26421', '127.0.0.1:26422', '127.0.0.1:26423']
await fero.connect('market')
const bank: any = await fero('bank', { hosts })

bank.data.all.money.connect((money: Record<string, number>) => {
  const sum = Object.values(money).reduce((a, b) => a + b, 0)
  console.log(`${sum} in all: ${Object.entries(money).map(([who, has]) => `${who} ${has}`).join(', ')}`)
})
