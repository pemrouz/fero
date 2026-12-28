// The board's server.
import { fero } from '../../server/index.ts'

await fero.server()
await fero('lists', { server: true })
await fero('cards', { server: true })
