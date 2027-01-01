// The theatre's seats: one is held for ten minutes, and is free again if nobody pays by then.
import { fero } from '../../server/index.ts'

type Seat = { by: string, paid: boolean }

/** Opens the seats on this server: server.ts calls it, and so does each test. */
export const openSeats = () => fero.of<Seat>()('seats', {
  methods: {
    hold: {
      at: 'row',
      async run(by: string, ctx) {
        if (await ctx.at.get()) throw new Error('that seat is taken')
        await ctx.at.set({ by, paid: false }, { ttl: '10m' })
      },
    },
    pay: {
      at: 'row',
      async run(by: string, ctx) {
        const seat = await ctx.at.get()
        if (seat?.by !== by) throw new Error('that seat is not yours')
        // Written again with no ttl, the row stays.
        await ctx.at.set({ by, paid: true })
      },
    },
  },
})

/** What a client needs to know: the seats, and the methods. */
export type Seats = Awaited<ReturnType<typeof openSeats>>
