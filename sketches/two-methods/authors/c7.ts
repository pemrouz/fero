export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // The guard is read BEFORE the bookings: every successful book changes it, so if one
      // lands after this line, the batch below is refused and the check is done again.
      const guard = await ctx.at.guard.get({ version: true })
      const absent = guard?.value === undefined
      const rows = (await ctx.at.get()) ?? {}
      for (const [key, row] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < row.to && row.from < to) throw new Error('taken')
      }
      try {
        await ctx.batch([
          {
            key: [room, 'guard'],
            value: { n: absent ? 1 : guard.value.n + 1 },
            if: absent ? { absent: true } : { version: guard.version },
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
