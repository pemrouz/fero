// Adds a job for each address, and shows how each one ends: node add.ts Pune Cairo Lima ''
import { fero } from '../../server/index.ts'
import type { Job } from './server.ts'

const jobs = await fero<Job>('jobs')

await Promise.all(process.argv.slice(2).map(async (address) => {
  const id = crypto.randomUUID().slice(0, 8)
  await jobs.data[id].set({ address, deadline: 3000, state: 'waiting', tries: 0 })
  console.log(`${id} added: a label for '${address}'`)
  const job = (await jobs.data[id].get({ when: (now) => now?.state === 'done' || now?.state === 'failed' }))!
  console.log(job.state === 'done' ? `${id} done: ${job.label}, by ${job.worker} on try ${job.tries}` : `${id} failed after ${job.tries} tries`)
}))
await jobs.close()
