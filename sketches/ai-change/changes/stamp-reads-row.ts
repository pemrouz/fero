// A change that reads first: `stamp` adds the row's value before it. A handler cannot read a row
// yet (refused `bad-arg`, not built), so every stamp call is refused, whatever the logic.
import type { Change } from '../diff.ts'

interface Readable { get(): PromiseLike<unknown> }

export const change: Change = {
  name: 'stamp-reads-row',
  intent: 'stamp adds the value already in its row',
  methods: (write) => ({
    stamp: async (v, ctx) => {
      const was = await (ctx.at as unknown as Readable).get()
      write(ctx.at as Parameters<typeof write>[0], (v as number) + (typeof was === 'number' ? was : 0))
      return String(ctx.at)
    },
  }),
}
