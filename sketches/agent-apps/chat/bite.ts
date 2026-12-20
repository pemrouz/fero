// Shows the promises can fail: takes a recorded run's states and answers, breaks each promise
// once, and checks that `broken` names it.
//
//   node bite.ts [<run dir>]      (default /tmp/fero-sketch-chat/run-record)
import fs from 'node:fs'
import path from 'node:path'
import { CLIENTS } from './gen.ts'
import { broken, type State } from './promises.ts'

const dir = process.argv[2] ?? '/tmp/fero-sketch-chat/run-record'
const load = () => ({
  st: new Map(CLIENTS.map((c) => [c, JSON.parse(fs.readFileSync(path.join(dir, `state-${c}.json`), 'utf8')) as State])),
  ans: new Map(CLIENTS.map((c) => [c, fs.readFileSync(path.join(dir, `answers-${c}.jsonl`), 'utf8').split('\n').filter((l) => l !== '').map((l) => JSON.parse(l))])),
})
const base = load()
if (broken(base.st, base.ans) !== undefined) { console.log(`FAIL the run itself breaks a promise: ${broken(base.st, base.ans)}`); process.exit(1) }
const cases: [string, RegExp, (x: ReturnType<typeof load>) => void][] = [
  ['a done post missing at c2', /promise [12]/, (x) => { const s = x.st.get('c2') as State; const room = Object.keys(s.orders)[0] as string; s.orders[room] = (s.orders[room] as string[]).slice(1) }],
  ['two messages swapped at c3', /promise 2/, (x) => { const s = x.st.get('c3') as State; const ids = s.orders.dev as string[]; [ids[3], ids[4]] = [ids[4] as string, ids[3] as string] }],
  ['swapped at every client', /promise 2/, (x) => { for (const s of x.st.values()) { const ids = s.orders.dev as string[]; const i = ids.findIndex((id, k) => k > 0 && (ids[k - 1] as string).split('-')[0] === id.split('-')[0]); [ids[i - 1], ids[i]] = [ids[i] as string, ids[i - 1] as string] } }],
  ['a message twice', /promise 1/, (x) => { for (const s of x.st.values()) (s.orders.dev as string[]).push((s.orders.dev as string[])[0] as string) }],
  ['an unread count off by one', /promise 3/, (x) => { const s = x.st.get('c3') as State; s.unread.dev = (s.unread.dev ?? 0) + 1 }],
  ['a read mark fero lost', /promise 3/, (x) => { for (const s of x.st.values()) { const k = Object.keys(s.reads).find((r) => r.startsWith('c1~') && s.reads[r]?.v !== '') as string; (s.reads[k] as { v: string }).v = '' } }],
]
let bad = 0
for (const [what, want, f] of cases) {
  const x = load(); f(x)
  const why = broken(x.st, x.ans)
  const hit = why !== undefined && want.test(why)
  if (!hit) bad++
  console.log(`${hit ? 'caught' : 'MISSED'} ${what}: ${why ?? 'no promise broken'}`)
}
console.log(bad === 0 ? 'ok bite' : `FAIL bite: ${bad} missed`)
process.exitCode = bad === 0 ? 0 : 1
