// The bank's server.
import { isDeepStrictEqual } from 'node:util'
import { fero, FeroError, op } from '../../server/index.ts'

const bank = await fero('bank', {
  server: true,
  methods: {
    // The same `id` moves the money once, however often it is called.
    send: { at: 'row', async run({ id, from, to, amount, at }: any, ctx: any) {
      if (!Number.isSafeInteger(amount) || amount < 1) throw new Error('send a whole number, 1 or more')
      if (from === to) throw new Error('send it to someone else')
      const send = { from, to, amount, at }
      try {
        await ctx.batch([
          { key: ['all', 'sends', id], value: send, if: { absent: true } },
          { key: ['all', 'money', from], value: op.incr(-amount, { min: 0 }) },
          { key: ['all', 'money', to], value: op.incr(amount), if: { present: true } },
        ])
      } catch (e) {
        // If this very send is there, an earlier try did it, and all is well.
        const before = e instanceof FeroError && e.code === 'conflict' ? await ctx.at.sends[id].get() : undefined
        if (!isDeepStrictEqual(before, send)) throw e
      }
    } },
  },
})

// The first server to come here opens the wallets.
await bank.set(['all'], { money: { ann: 100, ben: 100, cat: 100 }, sends: {} }, { if: { absent: true } })
  .catch((e: any) => { if (e.code !== 'conflict') throw e })
