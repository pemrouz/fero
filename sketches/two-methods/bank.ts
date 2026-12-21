// The one-log demo: node bank.ts. Sixty-four callers move money between eight rows of one group, each
// move one step on two rows; then the same with the group's leader killed. The sum must stay.
import path from 'node:path'
import { cluster, sleep } from './cluster.ts'
const c = await cluster({ port: 57300, app: 'bank', resource: 'bank', deep: false, variant: 'step', dials: { wide: true }, from: path.join(import.meta.dirname, 'bank-app.ts') })
const all = Array.from({ length: 60 }, (_, i) => `a${i}`)
await Promise.all(all.map((k) => c.data[k].init(100)))
const near: string[] = []
for (const k of all) if (k !== 'a0') { try { await c.data.a0.send({ to: k, much: 0 }); near.push(k) } catch (e: any) { if (near.length < 2) console.log(k, String(e.message).slice(0, 160)) } }
const keys = ['a0', ...near].slice(0, 8)
console.log(near.length, 'rows share the group of a0; used', keys.join(' '))
for (const kill of [false, true]) {
  let ok = 0, no = 0, other = 0; const why: Record<string, number> = {}
  const end = Date.now() + 5000
  const before = c.tally()
  if (kill) setTimeout(() => { void (async () => { const g = 0; await c.kill(c.leader(g)) })() }, 1500)
  await Promise.all(Array.from({ length: 64 }, async () => {
    while (Date.now() < end) {
      const [f, t] = [keys[Math.floor(Math.random() * 8)] as string, keys[Math.floor(Math.random() * 8)] as string]
      if (f === t) continue
      try { await c.data[f].send({ to: t, much: 1 + Math.floor(Math.random() * 60) }); ok++ } catch (e: any) { if (e.reason === 'not enough') no++; else { other++; why[e.code ?? e.message] = (why[e.code ?? e.message] ?? 0) + 1 } }
    }
  }))
  await sleep(500)
  const has = await Promise.all(keys.map((k) => c.data[k].show()))
  const now = c.tally()
  console.log(JSON.stringify({ kill, ok, no, other, why, has, sum: has.reduce((a: number, b: number) => a + b, 0), runs: (now.runs ?? 0) - (before.runs ?? 0), calls: (now.calls ?? 0) - (before.calls ?? 0), clashes: (now.clashes ?? 0) - (before.clashes ?? 0) }))
}
await c.stop(); process.exit(0)
