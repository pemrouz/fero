// The one-log demo: money moves between two rows of one group in one step.
export const apps = { bank: { resource: 'bank', step: {
  init: async (n: number, ctx: any) => { ctx.at.set({ has: n }) },
  send: async (x: { to: string, much: number }, ctx: any) => {
    const from = await ctx.at.get(), to = await ctx.data[x.to].get()
    if (from.has < x.much) throw new Error('not enough')
    ctx.at.has.set(from.has - x.much)
    ctx.data[x.to].has.set(to.has + x.much)
    return from.has - x.much
  },
  show: async (_: unknown, ctx: any) => (await ctx.at.get()).has,
} } }
