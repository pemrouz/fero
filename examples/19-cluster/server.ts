// The bakery's server. It keeps the cakes and their prices.
import { fero } from '../../server/index.ts'

const cakes = await fero<{ price: number }>('cakes', { server: true })

/** What a client needs to know: the rows. */
export type Cakes = typeof cakes
