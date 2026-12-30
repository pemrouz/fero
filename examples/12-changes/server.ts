// The shop's server. It keeps what is in stock, and how far the news has read.
import { fero } from '../../server/index.ts'

await fero('stock', { server: true })
await fero('places', { server: true })
