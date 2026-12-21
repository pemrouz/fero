// A room's partition holds its bookings (ids start with 'b'), `note`, and `guard`:
// a count of the bookings ever made. Every booking is written in one batch with a
// bump of `guard`, on condition that `guard` is still what it was before the
// bookings were read. So no other booking can have landed unseen.
export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // `guard` must be read before the bookings.
      const seen: number | undefined = await ctx.at.guard.get()
      const rows: any = (await ctx.at.get()) ?? {}

      for (const [key, row] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < row.to && row.from < to) throw new Error('taken')
      }

      try {
        await ctx.batch([
          {
            key: [room, 'guard'],
            value: (seen ?? 0) + 1,
            if: seen === undefined ? { absent: true } : { equals: seen },
          },
          { key: [room, id], value: { from, to } },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
        // Another booking landed first: read again.
      }
    }
  },

  // Removing a booking cannot make two others overlap, so it needs no guard.
  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}
