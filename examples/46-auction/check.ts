// Five bidders bid on two lots at once, and two servers die: one in the middle of the bidding, one
// just before the close it would have decided. What must hold:
// - Each lot is sold once, and it stays so: every watcher sees the same winner, a late watcher too.
// - The winner is the highest bid that a bidder was told is taken.
// - Each bid taken is at least one step above the one before. A bid sent twice is taken once.
// - A watcher sees the price go up alone, and only prices that were taken. A bidder whose answer died
//   with a server may hear that someone has bid more since: once each, for the one server that died.
// - A lot stays open for 5 seconds after its last bid. After the close no bid is taken, and the
//   name does not open again.
import { check, same, sleep, type Terminal, until } from '../lib.ts'

await check(import.meta, async (t) => {
  const servers = await t.servers(3)
  // Asked for early: on a busy machine `fero ls` may take longer than a lot stays open.
  let all = await servers.ls('lots')
  const watcher = t.start('watch')
  const watchers = [watcher, t.start('watch')]

  const bidders = [['ann', 'teapot'], ['bob', 'teapot'], ['cat', 'teapot'], ['ann', 'cup'], ['bob', 'cup']]
    .map(([who = '', lot = ''], i) => ({ who, lot, more: 10 + i % 2 * 10, typed: 0, says: t.start('bid', who, lot) }))
  for (const b of bidders) await b.says.sees(/may bid/)
  // The bidders are ready before the lots open, since nobody waits for one that starts late.
  await Promise.all(['teapot', 'cup'].map(async (lot) => {
    same('the seller\'s lines', await t.run('sell', lot, '100', '10', '6'), [`${lot} is open for 6 s, from 100, in steps of 10`])
  }))

  type Bidder = typeof bidders[number]
  const type = (b: Bidder, amount: number) => { b.says.type(String(amount)); b.typed++ }
  const answered = (b: Bidder) => b.says.lines.length === b.typed + 1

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
  /** Kills the server that took the teapot's highest bid, and gives it. */
  const kill = async () => {
    const top = taken('teapot').at(-1)
    const said = ` took ${top?.price} from ${top?.who} for teapot`
    const n = parseInt(await until('a server says it took the highest bid', () => servers.lines.findLast((l) => l.endsWith(said))))
    const leader = all.find((s) => s.server === n)!
    await servers.kill(leader)
    return leader
  }

  await bidUntil('30 bids on the teapot', ['teapot', 'cup'], () => taken('teapot').length >= 30 && taken('cup').length >= 10)
  const first = await kill()
  // Nobody bids on the cup any more, so it closes about 5 seconds later, whoever leads it by then.
  await bidUntil('the cup is sold', ['teapot'], () => isSold(watcher, 'cup'))
  await bidUntil('the server is back', ['teapot'], () => servers.lines.some((l) => new RegExp(`^${first.server} +up again`).test(l)))
  all = []
  void servers.ls('lots').then((now) => { all = now })
  await bidUntil('`fero ls` answers', ['teapot'], () => all.length > 0)

  await until('every bid is answered', () => bidders.every(answered))
  const winner = bidders[0]!, price = taken('teapot').at(-1)!.price + 10
  const last = performance.now()
  type(winner, price)
  type(winner, price)
  await until('the last bid is answered twice', () => answered(winner))
  same('the answers to the same bid sent twice', winner.says.lines.slice(-2), [`${price}: taken`, `${price}: taken`])

  // The last bid is in. The server that would decide the winner dies less than a second before it.
  await sleep(last + 4300 - performance.now())
  same('the teapot is sold in the 5 seconds after a bid', isSold(watcher, 'teapot'), false)
  await kill()
  await until('the teapot is sold', () => watchers.every((w) => isSold(w, 'teapot')))
  same('the teapot stayed open for 5 seconds', performance.now() - last > 4900, true)

  same('the bids with no answer', bidders.flatMap((b) => b.says.lines).filter((l) => l.endsWith('no answer')), [])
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
      const untold = seen.filter(([p, who]) => who && !bids.some((b) => b.price === Number(p) && b.who === who))
      same('a price that nobody was told is taken', untold.filter(([, who], i) => untold.findIndex((u) => u[1] === who) !== i), [])
      same('the answer to it', untold.map(([p, who]) => bidders.find((b) => b.lot === lot && b.who === who)?.says.lines.some((l) => l.startsWith(`${p}: refused, bid `))), untold.map(() => true))
      same('the prices a watcher saw', seen, seen.toSorted(([a], [b]) => Number(a) - Number(b)))
    }
  }
})
