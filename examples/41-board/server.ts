// The board's server.
import { fero } from '../../server/index.ts'

/** Lists and cards go by their `place`, lowest first. */
export type List = { title: string, place: number }
export type Card = {
  title: string
  list: string
  place: number
  tags?: string[]
  comments: Record<string, { who: string, at: number, text: string }>
}

await fero<List>('lists', { server: true })
await fero<Card>('cards', { server: true })
