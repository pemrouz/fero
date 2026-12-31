// The bank's server.
import { isDeepStrictEqual } from 'node:util'
import { fero } from '../../server/index.ts'

const bank = await fero('bank', {
  server: true,
  methods: {
    // The same `id` moves the money once, however often it is called.
    send: { at: 'row', async run({ id, from, to, amount, at }: any, ctx: any) {
      if (!Number.isSafeInteger(amount) || amount < 1) throw new Error('send a whole number, 1 or more')
      if (from === to) throw new Error('send it to someone else')
      const send = { from, to, amount, at }
      const before = await ctx.at.sends[id].get()
      // If this very send is there, an earlier call did it, and all is well.
      if (isDeepStrictEqual(before, send)) return
      if (before) throw new Error('that id is another send')
      const money = await ctx.at.money.get()
      if (!(to in money)) throw new Error(`no wallet for ${to}`)
      if (!(money[from] >= amount)) throw new Error('too little money')
      ctx.at.sends[id].set(send)
      ctx.at.money[from].set(money[from] - amount)
      ctx.at.money[to].set(money[to] + amount)
    } },
  },
})

// The first server to come here opens the wallets.
await bank.set(['all'], { money: { ann: 100, ben: 100, cat: 100 }, sends: {} }, { if: { absent: true } })
  .catch((e: any) => { if (e.code !== 'conflict') throw e })
