// The shop's server, which looks at each change of an order before it lands.
import { fero } from '../../server/index.ts'

type Order = { cups: number, paid?: boolean }

await fero<Order>('orders', {
  server: true,
  // `next` is the row as the write would leave it, `now` the row as it is. `true` lets it land;
  // a text turns it down, and its writer reads the text.
  check(next, now) {
    if (now?.paid && !next?.paid) return 'a paid order stays'
    if (next === undefined) return true
    if (!Number.isInteger(next.cups) || next.cups < 1) return 'order 1 cup or more'
    if (now?.paid && next.cups !== now.cups) return 'it is paid: order again for more'
    return true
  },
})
