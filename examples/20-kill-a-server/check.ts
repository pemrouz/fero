// Two servers die, one after the other, while a till sells without a stop. It keeps selling
// within 10 seconds of each death, and at the end no sale it was told of is lost, and the total
// counts each sale on the books once.
//
// The first to die leads `sales/0`, and comes back. The second is another one, so from then on
// a majority needs the one that came back: it must have caught up.
import { check, same, type Server, until } from '../lib.ts'

await check(import.meta, async (t) => {
  const servers = await t.servers(3)

  const till = t.start('till')
  /** What the till said last. */
  const day = () => {
    const [sold = 0, failed = 0, total = 0] = till.lines.findLast((l) => l.startsWith('sold'))?.match(/\d+/g)?.map(Number) ?? []
    return { sold, failed, total }
  }
  await until('20 teas sold', () => day().sold >= 20 && day().total >= 20)

  const kill = async (s: Server) => {
    const at = day()
    await servers.kill(s)
    await until(`20 more teas sold after server ${s.server} died`, () => day().sold >= at.sold + 20 && day().total >= at.total + 20, 10)
  }

  const first = await servers.leader('sales/0')
  await kill(first)
  await servers.back(first)
  const others = (await servers.ls('sales')).filter((s) => s.server !== first.server)
  await kill(others.find((s) => s.leads.includes(0)) ?? others[0]!)

  till.type('stop')
  const end = /^the day: sold (\d+), failed (\d+), on the books (\d+), total (\d+), lost (\d+)$/.exec(await till.sees(/^the day/))
  const [sold, failed, kept, total, lost] = (end ?? []).slice(1).map(Number) as [number, number, number, number, number]
  same('the sales lost', lost, 0)
  same('the total', total, kept)
  // A sale that failed with `unknown` may still be on the books.
  same('the books hold no sale nobody made', kept <= sold + failed, true)
})
