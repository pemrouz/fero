// A room's partition holds its bookings (ids start with 'b'), `note` (written by
// other code) and `guard`, which every successful `book` changes in the same batch
// that stores the booking. A `book` that read the room before another one landed
// therefore fails its condition on `guard`, and reads again.

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // The guard is read before the bookings, so any booking landing after this
      // line makes the batch below conflict.
      const guard = await ctx.at.guard.get({ version: true })
      const rows = (await ctx.at.get()) ?? {}

      for (const [key, row] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < row.to && row.from < to) {
          throw new Error('taken')
        }
      }

      const count = guard?.value?.n ?? 0
      try {
        await ctx.batch([
          {
            key: [room, 'guard'],
            value: { n: count + 1 },
            if: guard?.value === undefined ? { absent: true } : { version: guard.version },
          },
          { key: [room, id], value: { from, to } },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  // Removing a booking cannot create an overlap, so it leaves the guard alone.
  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}
