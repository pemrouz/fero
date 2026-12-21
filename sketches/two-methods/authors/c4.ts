// A room's partition holds its bookings (ids start with 'b'), `note` (written by
// other code), and `guard`: a number that goes up with every booking stored.
// book() writes its booking only if `guard` is still what it was when the room
// was read, so no other booking can have slipped in between. Removing a booking
// cannot create an overlap, so cancel() leaves `guard` alone.

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // One read: the guard and the bookings it covers.
      const rows: any = (await ctx.at.get()) ?? {}
      const overlaps = Object.keys(rows).some(
        (k) => k.startsWith('b') && from < rows[k].to && rows[k].from < to,
      )
      if (overlaps) throw new Error('taken')

      const seen = rows.guard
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
        // Another booking landed first: read the room again. Each conflict
        // means some other call got through, so the room as a whole advances.
        if (e.code !== 'conflict') throw e
      }
    }
  },

  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}
