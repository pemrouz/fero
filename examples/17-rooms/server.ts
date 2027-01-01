// The chat's server. A row is a message, and the rows are in groups: one a room.
import { fero } from '../../server/index.ts'

/** What a row holds. */
type Message = { by: string, text: string }

const chat = await fero.of<Message>()('chat', {
  server: true,
  rows: 'grouped',
  methods: {
    // Called on a room, where it acts alone: nobody else speaks there between its read and its write.
    say: { at: 'partition', async run({ by, text }: Message, ctx) {
      const number = Object.keys(await ctx.at.get() ?? {}).length + 1
      await ctx.at[`m${number}`].set({ by, text })
      return number
    } },
    clear: { at: 'partition', async run(_: undefined, ctx) { await ctx.at.remove() } },
    // Called on one message, where it acts alone too.
    edit: { at: 'row', async run(text: string, ctx) { await ctx.at.text.set(text) } },
  },
})

/** What a client needs to know: the rows, that they are in rooms, and the methods. */
export type Chat = typeof chat
