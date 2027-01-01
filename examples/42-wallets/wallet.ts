// One person's wallet: node wallet.ts <ann|ben|cat>. Type `ben 5` to send, or `history`.
import readline from 'node:readline'
import { fero } from '../../server/index.ts'
import type { Bank } from './server.ts'

const me = process.argv[2] ?? 'ann'
const bank = await fero<Bank>('bank')
const all = bank.data.all

all.money[me].connect((money) => { console.log(`${me} has ${money}`) })

for await (const line of readline.createInterface({ input: process.stdin })) {
  const [to = '', amount] = line.split(' ')
  if (to === 'history') {
    const { money, sends } = (await all.get())!
    for (const s of Object.values(sends).sort((a, b) => a.at - b.at)) {
      if (s.from === me) console.log(`history: -${s.amount} to ${s.to}`)
      if (s.to === me) console.log(`history: +${s.amount} from ${s.from}`)
    }
    console.log(`history: 100 at first, ${money[me]} now`)
    continue
  }
  const send = { id: crypto.randomUUID(), from: me, to, amount: Number(amount), at: Date.now() }
  try {
    // If its server dies the money may have moved. Asking again is safe, since the send has an id.
    await all.send(send, { retry: true })
    console.log(`sent ${amount} to ${to}`)
  } catch (e: any) {
    // A reason is the method's own answer, on a second call too. Anything else is none.
    console.log(e.reason ? `not sent: ${e.reason}` : 'no answer: `history` shows if it was sent')
  }
}
await bank.close()
