// Two servers die, one after the other, while a till sells without a stop. It keeps selling
// within 10 seconds of each death, and at the end no sale it was told of is lost, and the total
// counts each sale on the books once.
//
// The first to die leads `sales/0`, and comes back. The second is another one, so from then on
// a majority needs the one that came back: it must have caught up.
import { check, same, type Terminal, until } from '../lib.ts'

await check(import.meta, async (t) => {
  const servers = new Map<number, Terminal>()
  const start = (n: number) => servers.set(n, t.server(n))
  for (const n of [1, 2, 3]) start(n)
  for (const [n, s] of servers) await s.sees(new RegExp(`^server ${n} is up`))
  /** The server that said last that it leads `group`. */
  const leader = (group: string) => until(`a leader of ${group}`, () =>
    [...servers].find(([, s]) => s.lines.findLast((l) => l.includes(' leads '))?.includes(group))?.[0])

  const till = t.start('till')
  /** What the till said last. */
  const day = () => {
    const [sold = 0, failed = 0, total = 0] = till.lines.findLast((l) => l.startsWith('sold'))?.match(/\d+/g)?.map(Number) ?? []
    return { sold, failed, total }
  }
  await until('20 teas sold', () => day().sold >= 20 && day().total >= 20)

  const crash = async (n: number) => {
    const at = day()
    await servers.get(n)?.crash()
    servers.delete(n)
    await until(`20 more teas sold after server ${n} died`, () => day().sold >= at.sold + 20 && day().total >= at.total + 20, 10)
  }

  const first = await leader('sales/0')
  await crash(first)
  start(first)
  await servers.get(first)?.sees(new RegExp(`^server ${first} is up`))
  const now = await leader('sales/0')
  await crash(now === first ? first % 3 + 1 : now)

  till.type('stop')
  const end = /^the day: sold (\d+), failed (\d+), on the books (\d+), total (\d+), lost (\d+)$/.exec(await till.sees(/^the day/))
  const [sold, failed, kept, total, lost] = (end ?? []).slice(1).map(Number) as [number, number, number, number, number]
  same('the sales lost', lost, 0)
  same('the total', total, kept)
  // A sale that failed with `unknown` may still be on the books.
  same('the books hold no sale nobody made', kept <= sold + failed, true)
})
