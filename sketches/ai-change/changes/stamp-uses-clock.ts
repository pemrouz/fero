// A change that reads the clock: `stamp` keeps the time it ran in its answer. A handler has no
// `ctx.now()` yet, so it reads the process clock, which the replay cannot give back as it was.
import type { Change } from '../diff.ts'

export const change: Change = {
  name: 'stamp-uses-clock',
  intent: 'stamp answers with the time it ran',
  methods: (write) => ({
    stamp: (v, ctx) => {
      write(ctx.at as Parameters<typeof write>[0], v as number)
      return { at: String(ctx.at), ranAt: Date.now() }
    },
  }),
}
