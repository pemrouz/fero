// SKETCH, throwaway: the dashboard sketch's client (sketches/dashboard/client.ts) with two
// mistakes an app makes now and then, so the studio's recording holds refusals: every 40th
// order also sets a field `note` on its row, which holds a number (refused `bad-shape`), and
// every 30th `stamp` call passes a value below 0, which the method refuses (`threw`). A
// field write prints `f <k> <code> <ms>`. Nothing here is a promise or an API.
//
//   node sketches/studio/client.ts [<port base>]
//
// What follows is the dashboard sketch's own note:

// The hosting sketch's client cut down: one order every 50 ms to `orders`, and a call to
// `stamp` every 250 ms on a row of its own. It prints a line for each answer, so the dashboard
// can show live traffic:
//   w <k> <code> <ms>        a write answered (`done` or a refusal's code)
//   c <j> <answer> <ms>      a call answered (its value, or a refusal's code)
//   total <sum> from <count> orders; made <m>; all to <k>; done <d>; calls <c>
// `stop` on its input stops writing and settles, as the example's client does.
import readline from 'node:readline'
import { FeroError, fero } from '../../server/index.ts'

const PROJECT = 'sketch-dashboard'
const base = Number(process.argv[2] ?? 47401)
const HOSTS = [0, 1, 2].map((i) => `127.0.0.1:${base + i}`)
const PACE_MS = 50
const CALL_MS = 250
const amount = (k: number): number => 1 + (k % 9)

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => {
  link?.close()
  process.exit(0)
})
// Keeps the process alive while no server is up yet (the hosting sketch's finding 5).
const keep = setInterval(() => {}, 1000)
link = await fero.connect(PROJECT)
const orders = await fero('orders', { hosts: HOSTS })
const ordersAt = orders.data as unknown as Record<string, { stamp(v: number): PromiseLike<unknown> }>
const totals = await fero('totals', { hosts: HOSTS })
clearInterval(keep)
console.log('opened')

let rows: Record<string, unknown> = {}
interface Live { connect(fn: (value: Record<string, unknown>) => void): unknown }
;(totals.data as Live).connect((value) => { rows = value })

const answers = new Map<number, string>()
const calls = new Map<number, string>()
let made = 0
let called = 0
let noted = 0
const notes = new Map<number, string>()
const code = (e: unknown): string => (e instanceof FeroError ? e.code : String(e).replace(/\s+/g, '_'))
const writing = setInterval(() => {
  const k = ++made
  const t = performance.now()
  orders.set([`order-${k}`], amount(k)).then(
    () => { answers.set(k, 'done'); console.log(`w ${k} done ${Math.round(performance.now() - t)}`) },
    (e: unknown) => { answers.set(k, code(e)); console.log(`w ${k} ${code(e)} ${Math.round(performance.now() - t)}`) },
  )
  if (k % 40 === 0) {
    noted++
    const tf = performance.now()
    orders.set([`order-${k}`, 'note'], 'gift').then(
      () => { notes.set(k, 'done'); console.log(`f ${k} done ${Math.round(performance.now() - tf)}`) },
      (e: unknown) => { notes.set(k, code(e)); console.log(`f ${k} ${code(e)} ${Math.round(performance.now() - tf)}`) },
    )
  }
}, PACE_MS)
const calling = setInterval(() => {
  const j = ++called
  const t = performance.now()
  const target = ordersAt[`call-${j}`] as { stamp(v: number): PromiseLike<unknown> }
  target.stamp(j % 30 === 0 ? -j : j).then(
    (v) => { calls.set(j, String(v)); console.log(`c ${j} ${String(v)} ${Math.round(performance.now() - t)}`) },
    (e: unknown) => { calls.set(j, code(e)); console.log(`c ${j} ${code(e)} ${Math.round(performance.now() - t)}`) },
  )
}, CALL_MS)

const total = (): { sum: number, count: number } => {
  let sum = 0, count = 0
  for (const [k, v] of Object.entries(rows)) {
    if (!k.startsWith('o:')) continue
    sum += Number(v)
    count++
  }
  return { sum, count }
}
let allTo = 0
let said = ''
setInterval(() => {
  while (allTo < made) {
    const next = allTo + 1
    const answer = answers.get(next)
    if (rows[`o:order-${next}`] === undefined && (answer === undefined || answer === 'done')) break
    allTo = next
  }
  const t = total()
  let done = 0
  for (const a of answers.values()) if (a === 'done') done++
  const line = `total ${t.sum} from ${t.count} orders; made ${made}; all to ${allTo}; done ${done}; calls ${called}`
  if (line !== said) {
    said = line
    console.log(line)
  }
}, 250)

readline.createInterface({ input: process.stdin }).on('line', (line) => {
  if (line.trim() !== 'stop') return
  clearInterval(writing)
  clearInterval(calling)
  const settle = setInterval(() => {
    if (answers.size < made || calls.size < called || notes.size < noted) return
    for (const [k, a] of answers) if (a === 'done' && rows[`o:order-${k}`] === undefined) return
    clearInterval(settle)
    const t = total()
    console.log(`settled: made ${made}, total ${t.sum} from ${t.count} orders`)
  }, 100)
})
