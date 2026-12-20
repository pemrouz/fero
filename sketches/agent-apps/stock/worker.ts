// A worker: takes jobs from the queue, works each (a short sleep), and marks it done.
//
//   node worker.ts <name>
//
// The queue is `jobsv`, which the servers derive from `jobs`: each job with its version. A job
// is open while it has no `done` and no claim, or its claim's `until` has passed. To take one,
// the worker writes `claim` with a version guard on the version it read: of two workers that
// read the same version, one wins and the other is answered `conflict`. To end it, it writes
// `done` with a guard on the version its own claim got, so a worker whose claim ran out and was
// taken by another cannot mark the job done too. It prints:
//   took <job>  /  working <job>  /  done <job>  /  lost <job> <why>
// Type `stop` to stop after the job in hand; Ctrl-C stops it at once.
import readline from 'node:readline'
import { fero, FeroError } from '../../../server/index.ts'
import { HOSTS, LEASE_MS, PROJECT, WORK_MS } from './shared.ts'

const me = process.argv[2]
if (me === undefined) {
  console.error('usage: node worker.ts <name>')
  process.exit(2)
}
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => { link?.close(); process.exit(0) })

link = await fero.connect(PROJECT)
const jobs = await fero('jobs', { hosts: HOSTS })
const jobsv = await fero('jobsv', { hosts: HOSTS })

interface Job { what?: { item: string, qty: number }, claim?: { by: string, until: number }, done?: { by: string, at: number }, v: string }
let rows: Record<string, Job> = {}
;(jobsv.data as any).connect((v: Record<string, Job>) => { rows = v })

let stopping = false
readline.createInterface({ input: process.stdin }).on('line', (line) => {
  if (line.trim() === 'stop') stopping = true
})

const codeOf = (e: unknown): string => (e instanceof FeroError ? e.code : String(e))
const uncertain = (code: string): boolean => code === 'unknown' || code === 'timeout'
const open = (j: Job, now: number): boolean => j.what !== undefined && j.done === undefined && (j.claim === undefined || j.claim.until < now)

/** Waits up to `ms` for the mirror's row `key` to pass `f`. */
const waitRow = async (key: string, ms: number, f: (j: Job | undefined) => boolean): Promise<Job | undefined> => {
  const end = Date.now() + ms
  while (!f(rows[key]) && Date.now() < end) await sleep(25)
  return rows[key]
}

/** Claims `key` at the version read; gives the version the claim made, or undefined. */
const claim = async (key: string, j: Job): Promise<string | undefined> => {
  const until = Date.now() + LEASE_MS
  try {
    const ack = await jobs.set([key, 'claim'], { by: me, until }, { if: { version: j.v } })
    return ack.version
  } catch (e) {
    const code = codeOf(e)
    if (code === 'conflict') {
      if (process.env.STOCK_DEBUG) console.log(`conflict ${key} at ${j.v}, now ${(e as FeroError & { current?: string }).current}`)
      return undefined
    }
    if (!uncertain(code)) { console.log(`lost ${key} claim ${code}`); return undefined }
    // It may have committed: the mirror says, once it moves past the version we read.
    const now = await waitRow(key, 3000, (r) => r !== undefined && r.v !== j.v)
    if (now?.claim?.by === me && now.claim.until === until && now.done === undefined) return now.v
    return undefined
  }
}

/** Marks `key` done under the claim's version; true when this worker's mark is the one. */
const finish = async (key: string, version: string): Promise<boolean | string> => {
  for (let tries = 0; tries < 5; tries++) {
    try {
      await jobs.set([key, 'done'], { by: me, at: Date.now() }, { if: { version } })
      return true
    } catch (e) {
      const code = codeOf(e)
      if (!uncertain(code)) return code
      const now = await waitRow(key, 3000, (r) => r !== undefined && r.v !== version)
      if (now?.done?.by === me) return true
      if (now !== undefined && now.v !== version) return 'moved'
      // Not committed, and the row is still at our version: try again.
    }
  }
  return 'gave up'
}

for (;;) {
  if (stopping) break
  const now = Date.now()
  const open_ = Object.keys(rows).filter((k) => open(rows[k] as Job, now))
  if (open_.length === 0) { await sleep(50); continue }
  const key = open_[Math.floor(Math.random() * open_.length)] as string
  const seen = (rows[key] as Job).v
  const version = await claim(key, rows[key] as Job)
  if (version === undefined) {
    // Lost the race, or the mirror is behind: wait until it moves on this job (or a moment).
    await waitRow(key, 500, (r) => r?.v !== seen)
    continue
  }
  console.log(`took ${key}${process.env.STOCK_DEBUG ? ` at ${version}` : ""}`)
  console.log(`working ${key}`)
  await sleep(WORK_MS)
  const r = await finish(key, version)
  console.log(r === true ? `done ${key}` : `lost ${key} ${r}`)
}
console.log(`worker ${me} stopped`)
link.close()
process.exit(0)
