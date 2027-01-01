// The shop's server. It says what a row of the shop holds.
import { fero } from '../../server/index.ts'

export type Goods = { price: number, stock?: number, from?: { country: string, farm?: string }, tags?: string[] }

await fero<Goods>('shop', { server: true })
