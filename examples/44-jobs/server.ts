// The server that keeps the jobs.
import { fero } from '../../server/index.ts'

export type Job = {
  address: string
  /** How long one try may take, in ms. */
  deadline: number
  state: 'waiting' | 'taken' | 'done' | 'failed'
  tries: number
  worker?: string
  label?: string
}

await fero<Job>('jobs', { server: true })
