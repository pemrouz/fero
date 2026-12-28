// Five bidders bid on two lots at once, and two servers die: one in the middle of the bidding, one
// just before the close it would have decided. What must hold:
// - Each lot is sold once, and it stays so: every watcher sees the same winner, a late watcher too.
// - The winner is the highest bid that a bidder was told is taken.
// - Each bid taken is at least one step above the one before. A bid sent twice is taken once.
// - A watcher sees the price go up alone, and only prices that were taken. A bidder who had to ask
//   again may hear that someone has bid more since.
// - A lot stays open for 5 seconds after its last bid. After the close no bid is taken, and the
//   name does not open again.
import { check, same, sleep, type Terminal, until } from '../lib.ts'

await check(import.meta, async (t) => {
  const servers = [1, 2, 3].map((n) => t.server(n))
  for (const s of servers) await s.sees(/^server . is up/)
  const watcher = t.start('watch')
  const watchers = [watcher, t.start('watch')]
  for (const lot of ['teapot', 'cup']) {
    same('the seller\'s lines', await t.run('sell', lot, '100', '10', '6'), [`${lot} is open for 6 s, from 100, in steps of 10`])
  }

  const bidders = [['ann', 'teapot'], ['bob', 'teapot'], ['cat', 'teapot'], ['ann', 'cup'], ['bob', 'cup']]
    .map(([who = '', lot = ''], i) => ({ who, lot, more: 10 + i % 2 * 10, typed: 0, says: t.start('bid', who, lot) }))
  for (const b of bidders) await b.says.sees(/may bid/)
  type Bidder = typeof bidders[number]
  const type = (b: Bidder, amount: number) => { b.says.type(String(amount)); b.typed++ }
  const askedAgain = (b: Bidder, price: string) => b.says.lines.includes(`${price}: no answer, asking again`)
  const answered = (b: Bidder) => b.says.lines.filter((l) => !l.endsWith('asking again')).length === b.typed + 1

  /** The bids on a lot that were answered `taken`, lowest first, as a watcher prints them. */
  const taken = (lot: string) => bidders.filter((b) => b.lot === lot)
    .flatMap((b) => [...new Set(b.says.lines.filter((l) => l.endsWith(': taken')))].map((l) => ({ price: parseInt(l), who: b.who })))
    .sort((a, b) => a.price - b.price)
  /** What a watcher printed about a lot. */
  const about = (w: Terminal, lot: string) => w.lines.filter((l) => l.startsWith(`${lot}: `))
  const isSold = (w: Terminal, lot: string) => about(w, lot).some((l) => l.includes('sold'))

  /** The bidders on `lots` bid over the price a watcher sees, again and again, until `done`. */
  const bidUntil = async (what: string, lots: string[], done: () => boolean) => {
    const busy = bidders.filter((b) => lots.includes(b.lot))
    await until(what, () => {
      if (done()) return true
      for (const b of busy.filter(answered)) {
        type(b, Number(about(watcher, b.lot).at(-1)?.match(/\d+/)?.[0]) + b.more)
      }
      return false
    }, 30)
  }
  /** Kills the server that took the teapot's highest bid, and gives its place in the list. */
  const crash = async () => {
    const top = taken('teapot').at(-1)
    const said = ` took ${top?.price} from ${top?.who} for teapot`
    const leader = await until('a server says it took the highest bid', () => servers.find((s) => s.lines.some((l) => l.endsWith(said))))
    await leader.crash()
    return servers.indexOf(leader)
  }

  await bidUntil('30 bids on the teapot', ['teapot', 'cup'], () => taken('teapot').length >= 30 && taken('cup').length >= 10)
  const first = await crash()
  // The cup closes while that server is away. It finds the close in the log when it is back.
  await bidUntil('the cup is sold', ['teapot'], () => isSold(watcher, 'cup'))
  const back = servers[first] = t.server(first + 1)
  await bidUntil('the server is back', ['teapot'], () => back.lines.some((l) => l.includes(' is up')))

  await until('every bid is answered', () => bidders.every(answered))
  const top = taken('teapot').at(-1)
  const winner = bidders.find((b) => b.lot === 'teapot' && b.who === top?.who) as Bidder
  type(winner, top?.price ?? 0)
  await until('the same bid is answered', () => answered(winner))
  same('the answer to the same bid sent again', winner.says.lines.at(-1), `${top?.price}: taken`)

  // The last bid is in. The server that would decide the winner dies less than a second before it.
  const last = performance.now()
  await sleep(4300)
  same('the teapot is sold in the 5 seconds after a bid', isSold(watcher, 'teapot'), false)
  await crash()
  await until('the teapot is sold', () => watchers.every((w) => isSold(w, 'teapot')))
  same('the teapot stayed open for 5 seconds', performance.now() - last > 4900, true)

  watchers.push(t.start('watch'))
  for (const lot of ['teapot', 'cup']) {
    const bids = taken(lot)
    const end = `${lot}: sold to ${bids.at(-1)?.who} for ${bids.at(-1)?.price}`
    const late = bidders.find((b) => b.lot === lot)
    late?.says.type('1000000')
    await late?.says.sees('1000000: refused, not open')
    same('the seller\'s line', await t.run('sell', lot, '1', '1', '6'), [`there was a ${lot} before: take another name`])
    await until(`every watcher sees the end of the ${lot}`, () => watchers.every((w) => isSold(w, lot)))

    same('each bid is a step above the one before', bids.every((b, i) => b.price >= (bids[i - 1]?.price ?? 90) + 10), true)
    for (const w of watchers) {
      const [close, ...before] = about(w, lot).reverse()
      same('the end a watcher saw', close, end)
      const seen = before.reverse().map((l) => /^\w+: (\d+)(?: from (\w+))?, \d+ s left$/.exec(l)?.slice(1) ?? [l])
      same('a price that nobody was told is taken', seen.filter(([p, who]) => who && !bids.some((b) => b.price === Number(p) && b.who === who) && !bidders.some((b) => b.lot === lot && b.who === who && askedAgain(b, p!))), [])
      same('the prices a watcher saw', seen, seen.toSorted(([a], [b]) => Number(a) - Number(b)))
    }
  }
})
