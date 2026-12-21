// A room's partition holds the bookings (ids start with 'b'), `note` (other
// code's), and `guard`: a counter that goes up with every booking stored, and is
// never removed. A booking lands only if `guard` has not moved since before the
// bookings were read, so no other booking can have slipped in between.

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // The guard is read before the bookings: the order matters.
      const seen = await ctx.at.guard.get()
      const rows = (await ctx.at.get()) ?? {}

      for (const [key, b] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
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
        // Another booking landed first: read again and check again.
        if (e.code !== 'conflict') throw e
      }
    }
  },

  // Removing a booking cannot make an overlap, so it needs no guard.
  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}
