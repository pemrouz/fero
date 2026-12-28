// The shop's server.
import { fero } from '../../server/index.ts'

await fero.server()
await fero('shop', { server: true })
