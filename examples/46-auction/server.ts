// One of the auction's three servers: node server.ts <1|2|3>.
import fs from 'node:fs'
import { fero, FeroError } from '../../server/index.ts'

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26461', '127.0.0.1:26462', '127.0.0.1:26463']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

// After each bid a lot stays open for at least this long, so there is time to answer it.
const ANSWER_MS = 5000

// `lots` holds the open lots. A lot's row has a ttl, and its end is the close. `open.lots` is a
// copy of its rows on this server, kept up to date.
const open: any = {}
const lots: any = await fero('lots', {
  server: true,
  methods: {
    async bid({ who, amount }: { who: string, amount: number }, ctx: any) {
      const name = String(ctx.at).slice('lots.'.length)
      for (;;) {
        const lot = open.lots?.[name]
        if (!lot) throw new Error('not open')
        // Sent twice, a bid is taken once.
        if (lot.by === who && lot.price === amount) return
        const lowest = lot.by ? lot.price + lot.step : lot.price
        if (!Number.isInteger(amount) || amount < lowest) throw new Error(`bid ${lowest} or more`)
        const ends = Math.max(lot.ends, Date.now() + ANSWER_MS)
        try {
          // `open` may be a little behind. The guard takes the bid only if nothing changed since.
          await ctx.at.set({ ...lot, price: amount, by: who, ends }, { ttl: ends - Date.now(), if: { equals: lot } })
          console.log(`server ${n} took ${amount} from ${who} for ${name}`)
          return
        } catch (e) {
          // Another bid came first, or the close did: look again.
          if (!(e instanceof FeroError && e.code === 'conflict')) throw e
        }
      }
    },
  },
})
lots.data.connect(open, 'lots')

// `board` is what people watch: each lot as it is, and then `sold`. It keeps the lots that closed.
const board = await fero('board', { server: true })
fero.derive(lots, board, (e: any) => {
  if (e.value) board.set([e.partition], e.value, { from: e })
  else board.set([e.partition, 'sold'], true, { from: e })
}, { name: 'board' })
console.log(`server ${n} is up, pid ${process.pid}`)
