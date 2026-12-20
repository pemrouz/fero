// A change that writes more: `twice` also writes an audit row in the other group and waits for it.
// No record holds an answer for that write, so the replay cannot tell what the new code answers.
import type { Change } from '../diff.ts'

export const change: Change = {
  name: 'twice-audit-row',
  intent: 'twice also writes an audit row and waits for it',
  methods: (write) => ({
    twice: async (v, ctx) => {
      const at = ctx.at as Parameters<typeof write>[0]
      await write(at, v as number)
      write(at, (v as number) + 1)
      const root = ctx.data as Record<string, Parameters<typeof write>[0]>
      const row = String(ctx.at).split('.')[1] === 'p0' ? 'p5' : 'p0'
      await write(root[row] as Parameters<typeof write>[0], -(v as number))
      return String(ctx.at)
    },
  }),
}
