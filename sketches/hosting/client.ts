// SKETCH, throwaway (card 0021, question 4, sketch 3). Nothing here is a promise or an API.
//
// The first example's client, with what a hosting test needs to see:
//
//   node sketches/hosting/client.ts [<port base>] [<orders>] [<from>]
//
// It writes one order every 50 ms (all of them, or only <orders> of them, numbered from
// <from>, 1 unless given) and, every 250 ms while it writes, calls `stamp` on a row of its own
// (`call-<j>`), which answers the build that ran it. It keeps, for each write and each call,
// its answer and how long the answer took. It prints the example's line when it changes, and
// `first done <ms> ms after start` once. On `stop` it stops, waits for every answer and every
// `done` order to be in the total, and prints its record (`record {...}`), the rows it reads
// (`rows {...}`) and `settled`.
import readline from 'node:readline'
import { FeroError, fero } from '../../server/index.ts'

const t0 = performance.now()
const PROJECT = 'sketch-hosting'
const base = Number(process.argv[2] ?? 47201)
const limit = process.argv[3] === undefined ? Infinity : Number(process.argv[3])
const from = Number(process.argv[4] ?? 1)
const HOSTS = [0, 1, 2].map((i) => `127.0.0.1:${base + i}`)
const PACE_MS = 50
const CALL_MS = Number(process.env['SKETCH_CALL_MS'] ?? 250)

const amount = (k: number): number => 1 + (k % 9)

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => {
  link?.close()
  process.exit(0)
})

// A stand-in: keeps the process alive while every server is down. Without it a client that
// starts while no server listens exits at once, its open never settled (the timers the client
// sets are unref'd, and no socket is left open). Finding 5 in FINDINGS.md.
const keep = process.env['SKETCH_NO_KEEP'] === '1' ? undefined : setInterval(() => {}, 1000)
link = await fero.connect(PROJECT)
const orders = await fero('orders', { hosts: HOSTS })
const ordersAt = orders.data as unknown as Record<string, { stamp(v: number): PromiseLike<unknown> }>
const totals = await fero('totals', { hosts: HOSTS })
console.log(`opened ${Math.round(performance.now() - t0)} ms after start`)
if (keep !== undefined) clearInterval(keep)

let rows: Record<string, unknown> = {}
interface Live { connect(fn: (value: Record<string, unknown>) => void): unknown }
;(totals.data as Live).connect((value) => { rows = value })

const answers = new Map<number, string>()
const writeMs = new Map<number, number>()
const calls = new Map<number, string>()
const callMs = new Map<number, number>()
let made = 0
let called = 0
let firstDone = false
const code = (e: unknown): string => (e instanceof FeroError ? e.code : String(e))
const writing = setInterval(() => {
  if (made >= limit) return
  const k = from + made++
  const t = performance.now()
  orders.set([`order-${k}`], amount(k)).then(
    () => {
      answers.set(k, 'done')
      writeMs.set(k, performance.now() - t)
      if (!firstDone) {
        firstDone = true
        console.log(`first done ${Math.round(performance.now() - t0)} ms after start, took ${Math.round(performance.now() - t)} ms`)
      }
    },
    (e: unknown) => { answers.set(k, code(e)); writeMs.set(k, performance.now() - t) },
  )
}, PACE_MS)
const calling = setInterval(() => {
  if (made >= limit) return
  const j = ++called
  const t = performance.now()
  const target = ordersAt[`call-${j}`] as { stamp(v: number): PromiseLike<unknown> }
  target.stamp(j).then(
    (v) => { calls.set(j, String(v)); callMs.set(j, performance.now() - t) },
    (e: unknown) => { calls.set(j, code(e)); callMs.set(j, performance.now() - t) },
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

let allTo = from - 1
let said = ''
setInterval(() => {
  while (allTo < from + made - 1) {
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
    if (answers.size < made || calls.size < called) return
    for (const [k, a] of answers) if (a === 'done' && rows[`o:order-${k}`] === undefined) return
    clearInterval(settle)
    const done = [...answers].filter(([, a]) => a === 'done').map(([k]) => k)
    const refused = Object.fromEntries([...answers].filter(([, a]) => a !== 'done'))
    const t = total()
    console.log([
      `stopped: made ${made}, done ${done.length}, refused ${made - done.length}; total ${t.sum} from ${t.count} orders`,
      `record ${JSON.stringify({ made, from, done, refused, writeMs: Object.fromEntries(writeMs), calls: Object.fromEntries(calls), callMs: Object.fromEntries(callMs) })}`,
      `rows ${JSON.stringify(rows)}`,
      'settled',
    ].join('\n'))
  }, 100)
})
