export const rooms = {
  // Called on the room. Every booking is added in one batch together with a bump of the room's
  // `guard` row, on the condition that `guard` has not changed since before the bookings were read.
  // So if another booking landed in between, the batch is refused and we read and check again.
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // Read the guard first, then the bookings.
      const guard = await ctx.at.guard.get({ version: true })
      const missing = guard?.value === undefined
      const rows = (await ctx.at.get()) ?? {}

      for (const [key, row] of Object.entries<any>(rows)) {
        // Only booking rows: `note` and `guard` are not bookings.
        if (key.startsWith('b') && from < row.to && row.from < to) throw new Error('taken')
      }

      try {
        await ctx.batch([
          {
            key: [room, 'guard'],
            value: { n: missing ? 1 : guard.value.n + 1 },
            if: missing ? { absent: true } : { version: guard.version },
          },
          { key: [room, id], value: { from, to } },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  // Removing a booking cannot create an overlap, so it needs no guard.
  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}
