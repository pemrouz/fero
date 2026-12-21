// Every booking moves the room's `seq` row in the same batch that stores it, on the condition
// that `seq` is still what it was before the bookings were read. So a booking is stored only if
// no other was stored since the check; otherwise the check is made again.
export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      const seq = await ctx.at.seq.get() // read before the bookings, never after
      const rows = (await ctx.at.get()) ?? {}
      for (const [other, b] of Object.entries<any>(rows)) {
        // booking ids start with `b`; `note`, `seq` and the like are not bookings
        if (other.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
      }
      try {
        await ctx.batch([
          {
            key: [room, 'seq'],
            value: (seq ?? 0) + 1,
            if: seq === undefined ? { absent: true } : { equals: seq },
          },
          { key: [room, id], value: { from, to } },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
        // another booking landed first: read again
      }
    }
  },

  // Removing a booking cannot make two others overlap, so `seq` stays as it is.
  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}
