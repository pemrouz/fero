// A change that should move nothing: `twice` written another way, the same writes in the same order.
import type { Change } from '../diff.ts'

export const change: Change = {
  name: 'same-refactor',
  intent: 'rewrite twice without changing what it does',
  methods: (write) => ({
    twice: async (v, ctx) => {
      const n = v as number
      const at = ctx.at as Parameters<typeof write>[0]
      for (const x of [n, n + 1]) {
        const h = write(at, x)
        if (x === n) await h
      }
      return String(ctx.at)
    },
  }),
}
