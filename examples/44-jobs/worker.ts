// Takes jobs, one at a time, and does them: node worker.ts <name>. Start as many as you like.
import { setTimeout as sleep } from 'node:timers/promises'
import { fero } from '../../server/index.ts'

const name = process.argv[2]
const hosts = ['127.0.0.1:26441', '127.0.0.1:26442', '127.0.0.1:26443']
await fero.connect('market')
const jobs: any = await fero('jobs', { hosts })

/** The work: a label for a parcel. One with no address can never be made. */
const print = async (address: string) => {
  await sleep(500)
  if (address === '') throw new Error('no address')
  return `TO ${address.toUpperCase()}`
}

// The jobs to take: those that wait, and those that nobody has ended by their deadline.
// Each worker measures the deadline from when it saw the job taken, so no two clocks must agree.
const free = new Map<string, { job: any, version: string }>()
const timers = new Map<string, NodeJS.Timeout>()
jobs.data.connect((rows: any, c: any) => {
  for (const { key, version } of c.diff) {
    const job = rows[key]
    free.delete(key)
    clearTimeout(timers.get(key))
    if (job?.state === 'waiting') free.set(key, { job, version })
    if (job?.state === 'taken') timers.set(key, setTimeout(() => free.set(key, { job, version }), job.deadline))
  }
})
console.log(`${name} is up, pid ${process.pid}`)

for (;;) {
  await sleep(20)
  const [next] = free
  if (!next) continue
  const [id, { job, version }] = next

  // Only one worker can write over the version they all saw. The others look for another job.
  const mine = job.tries === 3 ? { ...job, state: 'failed' } : { ...job, state: 'taken', worker: name, tries: job.tries + 1 }
  const took = await jobs.data[id].set(mine, { if: { version } }).catch(() => undefined)
  if (!took || mine.state === 'failed') continue
  console.log(`${name} takes ${id}, try ${mine.tries}`)

  const end = await print(job.address).then((label) => ({ state: 'done', label }), () => ({ state: 'waiting' }))
  // The job is still ours only if nobody has written it since we took it.
  await jobs.data[id].set({ ...mine, ...end }, { if: { version: took.version } }).then(
    () => console.log(`${name} ${end.state === 'done' ? 'has done' : 'gives back'} ${id}`),
    (e: any) => console.log(`${name} is too late for ${id}: ${e.code}`))
}
