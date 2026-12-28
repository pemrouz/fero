// The shop's server: it keeps `shop` and its rows.
import { fero } from '../../server/index.ts'

await fero.server()
await fero('shop', { server: true })
