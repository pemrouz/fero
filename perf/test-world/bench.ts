// The speed lines of an app's test world (spec/WORLD.md 7): how long a test's own world takes.
//
//   node --experimental-strip-types --no-warnings perf/test-world/bench.ts
//
// - TEST-01's line: a fresh world, an open, a method's call, ten writes and the close, 220 times,
//   the first 20 left out: at most 5 ms at the 99th percentile.
// - An hour with nothing in it, a server and a client open: at most 20 ms.
//
// It reads the real clock, taken before the first world. Run it alone on a quiet machine; the
// module is the one `FERO_SOLO` names, else the repo's build (crates/wasm/README.md).
import { fero } from '../../server/index.ts'

const real = performance.now.bind(performance)
const at = (all: number[], q: number): number => all.sort((a, b) => a - b)[Math.ceil(all.length * q) - 1] as number
const line = (what: string, ms: number, most: number): void => { console.log(`${ms <= most ? 'ok' : 'FAIL'} ${what}: ${ms.toFixed(2)} ms, at most ${most}`) }

const once = async (seed: number): Promise<number> => {
  const t = real()
  const w = fero.world({ seed })
  const shop = await fero.of<{ n: number }>()('shop', {
    methods: { add: { at: 'row', async run(by: number, ctx) { await ctx.at.set({ n: ((await ctx.at.get())?.n ?? 0) + by }) } } },
  })
  const client = await fero<typeof shop>('shop')
  await client.data.a.add(1)
  const stock = await fero<{ n: number }>('stock', { server: true })
  for (let i = 0; i < 10; i++) await stock.set([`k${i}`], { n: i })
  await w.close()
  return real() - t
}
const all: number[] = []
for (let i = 0; i < 220; i++) all.push(await once(i))
const kept = all.slice(20)
console.log(`   the first ${all[0]?.toFixed(1)} ms, then the median ${at([...kept], 0.5).toFixed(2)} ms`)
line('a world, an open, a call, ten writes and the close, p99 of 200', at(kept, 0.99), 5)

const w = fero.world()
await fero('stock', { server: true })
const client = await fero('stock')
await client.data.a.get()
const t = real()
await w.advance('1h')
line('an hour with nothing in it', real() - t, 20)
await w.close()
