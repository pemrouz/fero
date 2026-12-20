// A change of behaviour: `twice` steps by 2, not 1. Its second write's value moves; its answer stays.
import type { Change } from '../diff.ts'

export const change: Change = {
  name: 'twice-plus-two',
  intent: 'twice writes v, then v + 2',
  methods: (write) => ({
    twice: async (v, ctx) => {
      const at = ctx.at as Parameters<typeof write>[0]
      await write(at, v as number)
      write(at, (v as number) + 2)
      return String(ctx.at)
    },
  }),
}
