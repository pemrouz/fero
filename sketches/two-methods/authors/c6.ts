import { op } from './op.ts'

// `guard` is a row of the room that counts its bookings ever made. Every booking moves it in the
// same batch that stores the row, on condition that it has not moved since it was read, so no
// other booking can have landed between the overlap check and the write.
export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    // A conflict means another booking landed, so read again: some call always gets through.
    for (;;) {
      // The guard is read before the bookings: a booking made after this read fails the batch.
      const seen = await ctx.at.guard.get()
      const rows = (await ctx.at.get()) ?? {}
      for (const [key, b] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
      }
      try {
        await ctx.batch([
          {
            key: [room, 'guard'],
            value: op.incr(1),
            if: seen === undefined ? { absent: true } : { equals: seen },
          },
          { key: [room, id], value: { from, to } },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  // Removing a booking cannot make two others overlap, so it needs no guard.
  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}
