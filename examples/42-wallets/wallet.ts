// One person's wallet: node wallet.ts <ann|ben|cat>. Type `ben 5` to send, or `history`.
import readline from 'node:readline'
import { fero } from '../../server/index.ts'

const me = process.argv[2] ?? 'ann'
const hosts = ['127.0.0.1:26421', '127.0.0.1:26422', '127.0.0.1:26423']
const link = await fero.connect('market')
const bank: any = await fero('bank', { hosts })
const all = bank.data.all

all.money[me].connect((money: number) => { console.log(`${me} has ${money}`) })

const send = async (to: string, amount: number) => {
  const send = { id: crypto.randomUUID(), from: me, to, amount, at: Date.now() }
  for (;;) {
    try {
      return await all.send(send)
    } catch (e: any) {
      // Unknown: the money may have moved. Asking again is safe, since it is the same send.
      if (e.outcome !== 'unknown') throw e
      console.log('no answer, asking again')
    }
  }
}

for await (const line of readline.createInterface({ input: process.stdin })) {
  const [to = '', amount] = line.split(' ')
  if (to === 'history') {
    const { money, sends } = await all.get()
    for (const s of Object.values<any>(sends).sort((a, b) => a.at - b.at)) {
      if (s.from === me) console.log(`history: -${s.amount} to ${s.to}`)
      if (s.to === me) console.log(`history: +${s.amount} from ${s.from}`)
    }
    console.log(`history: 100 at first, ${money[me]} now`)
    continue
  }
  try {
    await send(to, Number(amount))
    console.log(`sent ${amount} to ${to}`)
  } catch (e: any) {
    console.log(`not sent: ${e.code === 'conflict' ? 'too little money, or no such wallet' : e.reason ?? e.message}`)
  }
}
link.close()
