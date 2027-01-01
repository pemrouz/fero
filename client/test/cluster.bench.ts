// What `f.cluster` costs (spec/CLUSTER.md, "The costs"), against the scripted server: its value read
// while nothing changed, and made anew with 1,000 links open. Each has a bar, on the middle of 15
// readings; run it alone on a quiet machine.
//
//   node --experimental-strip-types --no-warnings client/test/cluster.bench.ts
import { type Any, Script, opened, settle } from './script.ts'

const LINKS = 1_000
const s = new Script()
const f: Any = await opened(s)
s.auto.subs = false

/** The middle of 15 readings of `n` runs of `fn`, in µs a run. */
const read = (n: number, fn: () => unknown): number => {
  const once = (): number => {
    const t = performance.now()
    for (let i = 0; i < n; i++) fn()
    return (performance.now() - t) / n * 1_000
  }
  once()
  return Array.from({ length: 15 }, once).sort((a, b) => a - b)[7] as number
}
const bar = (what: string, got: number, most: number): void => {
  if (got > most) process.exitCode = 1
  console.log(`${got <= most ? 'ok' : 'FAIL'} ${what}: ${got.toFixed(3)} µs, at most ${most}`)
}

bar('the value again', read(1e5, () => f.cluster.value), 0.1)
for (let i = 0; i < LINKS; i++) f.data[`k${i}`].connect()
await settle()
const link = (): void => { f.data.k1.connect().disconnect() }
const alone = read(300, link)
bar(`the value anew with ${LINKS} links open`, read(300, () => { link(); return f.cluster.value }) - alone, 500)
