// A new check: `stamp` refuses an odd value and writes nothing. Some answers turn from a value to a
// refusal, and their writes go; `relay`, `chain` and `fan` call `stamp`, so theirs move too.
import type { Change } from '../diff.ts'

export const change: Change = {
  name: 'stamp-refuses-odd',
  intent: 'stamp refuses an odd value',
  methods: (write) => ({
    stamp: (v, ctx) => {
      if ((v as number) % 2 === 1) throw new Error('odd')
      write(ctx.at as Parameters<typeof write>[0], v as number)
      return String(ctx.at)
    },
  }),
}
