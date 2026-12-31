// Adds a job for each address, and shows how each one ends: node add.ts Pune Cairo Lima ''
import { fero } from '../../server/index.ts'

const jobs: any = await fero('jobs')

await Promise.all(process.argv.slice(2).map(async (address) => {
  const id = crypto.randomUUID().slice(0, 8)
  // The deadline is how long one try may take, in ms.
  await jobs.data[id].set({ address, deadline: 3000, state: 'waiting', tries: 0 })
  console.log(`${id} added: a label for '${address}'`)
  const job = await jobs.data[id].get({ when: (now: any) => now.state === 'done' || now.state === 'failed' })
  console.log(job.state === 'done' ? `${id} done: ${job.label}, by ${job.worker} on try ${job.tries}` : `${id} failed after ${job.tries} tries`)
}))
await jobs.close()
