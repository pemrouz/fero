// Adds a job for each address, and shows how each one ends: node add.ts Pune Cairo Lima ''
import { fero } from '../../server/index.ts'

const hosts = ['127.0.0.1:26441', '127.0.0.1:26442', '127.0.0.1:26443']
const link = await fero.connect('market')
const jobs: any = await fero('jobs', { hosts })

await Promise.all(process.argv.slice(2).map(async (address) => {
  const id = crypto.randomUUID().slice(0, 8)
  // The deadline is how long one try may take, in ms.
  await jobs.data[id].set({ address, deadline: 3000, state: 'waiting', tries: 0 })
  console.log(`${id} added: a label for '${address}'`)
  await new Promise<void>((ended) => {
    jobs.data[id].connect((job: any) => {
      if (job.state === 'done') console.log(`${id} done: ${job.label}, by ${job.worker} on try ${job.tries}`)
      if (job.state === 'failed') console.log(`${id} failed after ${job.tries} tries`)
      if (job.state === 'done' || job.state === 'failed') ended()
    })
  })
}))
link.close()
