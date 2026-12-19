// The first example's client (spec/SHELL.md 2.12):
//
//   node examples/01/client.ts
//
// It writes one order every 50 ms to `orders` on the three servers: the row `order-<k>`, for k
// from 1, holds its amount, 1 + (k % 9). It reads `totals`, which the servers derive, live
// through `connect`, and prints, when it changes:
//   total <sum> from <count> orders; made <m>; all to <k>; done <d>
// where <k> is the highest order such that every order up to it is in the total, or was
// refused, and <d> counts the writes answered `done` (a refusal moves <k>, never <d>). It keeps its own record of each write: answered `done`, or refused with a code.
//
// Type `stop` and Enter: it stops writing, waits until every write has its answer and every
// `done` one is in the total, and prints its record and the rows it reads, as two lines of JSON,
// then `settled`. Ctrl-C stops it.
import readline from 'node:readline'
import { FeroError, fero } from '../../server/index.ts'

const PROJECT = 'example-01'
const HOSTS = ['127.0.0.1:47101', '127.0.0.1:47102', '127.0.0.1:47103']
const PACE_MS = 50

const amount = (k: number): number => 1 + (k % 9)

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => {
  link?.close()
  process.exit(0)
})

link = await fero.connect(PROJECT)
const orders = await fero('orders', { hosts: HOSTS })
const totals = await fero('totals', { hosts: HOSTS })

let rows: Record<string, unknown> = {}
interface Live { connect(fn: (value: Record<string, unknown>) => void): unknown }
;(totals.data as Live).connect((value) => { rows = value })

// The record: how many orders were made, and each answer, `done` or a refusal's code.
let made = 0
const answers = new Map<number, string>()
const writing = setInterval(() => {
  const k = ++made
  orders.set([`order-${k}`], amount(k)).then(
    () => { answers.set(k, 'done') },
    (e: unknown) => { answers.set(k, e instanceof FeroError ? e.code : String(e)) },
  )
}, PACE_MS)

/** The total over `totals`' `o:` rows. */
const total = (): { sum: number, count: number } => {
  let sum = 0, count = 0
  for (const [k, v] of Object.entries(rows)) {
    if (!k.startsWith('o:')) continue
    sum += Number(v)
    count++
  }
  return { sum, count }
}

// Every order up to `allTo` is in the total or was refused.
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
  const line = `total ${t.sum} from ${t.count} orders; made ${made}; all to ${allTo}; done ${done}`
  if (line !== said) {
    said = line
    console.log(line)
  }
}, 250)

readline.createInterface({ input: process.stdin }).on('line', (line) => {
  if (line.trim() !== 'stop') return
  clearInterval(writing)
  const settle = setInterval(() => {
    if (answers.size < made) return
    for (const [k, a] of answers) if (a === 'done' && rows[`o:order-${k}`] === undefined) return
    clearInterval(settle)
    const done = [...answers].filter(([, a]) => a === 'done').map(([k]) => k)
    const refused = Object.fromEntries([...answers].filter(([, a]) => a !== 'done'))
    const t = total()
    console.log([
      `stopped: made ${made}, done ${done.length}, refused ${made - done.length}; total ${t.sum} from ${t.count} orders`,
      `record ${JSON.stringify({ made, done, refused })}`,
      `rows ${JSON.stringify(rows)}`,
      'settled',
    ].join('\n'))
  }, 100)
})
