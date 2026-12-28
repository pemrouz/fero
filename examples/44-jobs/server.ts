// The server that keeps the jobs.
import { fero } from '../../server/index.ts'

await fero.server()
await fero('jobs', { server: true })
