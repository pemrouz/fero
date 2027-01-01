// The auction's server.
import { fero } from '../../server/index.ts'

export type Lot = { price: number, step: number, by: string, ends: number, sold?: boolean }

// After each bid a lot stays open for at least this long, so there is time to answer it.
const ANSWER_MS = 5000

// `lots` holds the open lots. A lot's row has a ttl, and its end is the close.
const lots = await fero.of<Lot>()('lots', {
  server: true,
  methods: {
    start: { at: 'row', async run(lot: Lot, ctx) { await ctx.at.set(lot, { ttl: lot.ends - ctx.now() }) } },
    // It acts alone on the lot: no other bid comes between what it reads and what it writes.
    bid: { at: 'row', async run({ who, amount }: { who: string, amount: number }, ctx) {
      const name = String(ctx.at).slice('lots.'.length)
      const lot = await ctx.at.get()
      if (!lot) throw new Error('not open')
      // Sent twice, a bid is taken once.
      if (lot.by === who && lot.price === amount) return
      const lowest = lot.by ? lot.price + lot.step : lot.price
      if (!Number.isInteger(amount) || amount < lowest) throw new Error(`bid ${lowest} or more`)
      const ends = Math.max(lot.ends, ctx.now() + ANSWER_MS)
      await ctx.at.set({ ...lot, price: amount, by: who, ends }, { ttl: ends - ctx.now() })
      console.log(`took ${amount} from ${who} for ${name}`)
    } },
  },
})
export type Lots = typeof lots

// `board` is what people watch: each lot as it is, and then `sold`. It keeps the lots that closed.
const board = await fero<Lot>('board', { server: true })
fero.derive(lots, board, (e) => {
  if (e.value) board.set([e.partition], e.value, { from: e })
  else board.set([e.partition, 'sold'], true, { from: e })
}, { name: 'board' })
