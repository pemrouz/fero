// The theatre's server.
import { fero } from '../../server/index.ts'

// A show is one row, with a field for each seat, so a batch can change several seats at once.
// A seat is {} when it is free, { hold } when it is held and { sold } when it is sold.
export type Show = Record<string, { hold?: string, sold?: string }>

const shows = await fero<Show>('shows', { server: true })
const holds = await fero<{ who: string }>('holds', { server: true })

// When a hold goes, its seats are free again. The guard leaves a seat alone that was sold since.
// A row that is gone has no value left, so the hold's key says which seats it had.
fero.derive(holds, shows, (e) => {
  if (e.rec.type !== 'remove') return
  const [_who, _id, ...seats] = e.partition.split(' ')
  for (const seat of seats) {
    shows.set(['hamlet', seat], {}, { from: e, if: { equals: { hold: e.partition } } }).catch(() => {})
  }
}, { name: 'free-seats' })

// Each server tries to put the show up, and the first one does.
const seats = ['A1', 'A2', 'A3', 'A4', 'B1', 'B2', 'B3', 'B4', 'C1', 'C2', 'C3', 'C4']
await shows.set(['hamlet'], Object.fromEntries(seats.map((seat) => [seat, {}])), { if: { absent: true } })
  .catch((e: any) => { if (e.code !== 'conflict') throw e })
