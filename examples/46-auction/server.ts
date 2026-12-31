// The auction's server.
import { fero, FeroError } from '../../server/index.ts'

// After each bid a lot stays open for at least this long, so there is time to answer it.
const ANSWER_MS = 5000

// `lots` holds the open lots. A lot's row has a ttl, and its end is the close.
const lots = await fero('lots', {
  server: true,
  methods: {
    start: { at: 'row', async run(lot: any, ctx: any) { await ctx.at.set(lot, { ttl: lot.ends - Date.now() }) } },
    bid: { at: 'row', async run({ who, amount }: { who: string, amount: number }, ctx: any) {
      const name = String(ctx.at).slice('lots.'.length)
      for (;;) {
        const now = await ctx.at.get({ version: true })
        if (!now) throw new Error('not open')
        const { value: lot, version } = now
        // Sent twice, a bid is taken once.
        if (lot.by === who && lot.price === amount) return
        const lowest = lot.by ? lot.price + lot.step : lot.price
        if (!Number.isInteger(amount) || amount < lowest) throw new Error(`bid ${lowest} or more`)
        const ends = Math.max(lot.ends, ctx.now() + ANSWER_MS)
        try {
          // The guard takes the bid only if nobody changed the lot since it was read.
          await ctx.at.set({ ...lot, price: amount, by: who, ends }, { ttl: ends - ctx.now(), if: { version } })
          console.log(`took ${amount} from ${who} for ${name}`)
          return
        } catch (e) {
          // Another bid came first, or the close did: look again.
          if (!(e instanceof FeroError && e.code === 'conflict')) throw e
        }
      }
    } },
  },
})

// `board` is what people watch: each lot as it is, and then `sold`. It keeps the lots that closed.
const board = await fero('board', { server: true })
fero.derive(lots, board, (e: any) => {
  if (e.value) board.set([e.partition], e.value, { from: e })
  else board.set([e.partition, 'sold'], true, { from: e })
}, { name: 'board' })
