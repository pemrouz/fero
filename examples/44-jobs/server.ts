// The server that keeps the jobs.
import { fero } from '../../server/index.ts'

await fero('jobs', { server: true })
