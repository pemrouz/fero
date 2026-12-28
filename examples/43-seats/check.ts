// Six buyers want the same seats, and the leader of the show's group dies while they do. What must hold:
//   1. A seat is sold once. From then on every plan anyone sees has it sold to that buyer, also
//      after the 20 seconds of its hold are over.
//   2. Seats are held and sold all together or not at all.
//   3. A buyer who was told `paid` has those seats at the end, and nobody has a seat they did not pay for.
//   4. A hold whose buyer died goes by itself after 20 seconds. One with more time asked for stays.
//   5. Every buyer sees the same plan in the end, one who comes late too.
//   6. The buyers go on within 10 seconds of the kill.
import { check, same, sleep, type Terminal, until } from '../lib.ts'

/** A line of the plan as seat and state, or nothing if it is another line. */
const planOf = (line: string) => line.startsWith('A1 ') ? line.split('  ').map((s) => s.split(' ') as [string, string]) : []
const planNow = (t: Terminal) => t.lines.findLast((l) => l.startsWith('A1 ')) ?? ''
const seatsOf = (line: string, state: string) => planOf(line).filter(([, s]) => s === state).map(([seat]) => seat).join(' ')

await check(import.meta, async (t) => {
  const servers = new Map<number, Terminal>()
  const start = (n: number) => servers.set(n, t.server(n))
  for (const n of [1, 2, 3]) start(n)
  for (const [n, s] of servers) await s.sees(new RegExp(`^server ${n} is up`))

  // Ann pays for A1 and holds A2 before zoe holds. So when zoe's hold goes, both of ann's first
  // 20 seconds are over too.
  const ann = t.start('buyer', 'ann'), zoe = t.start('buyer', 'zoe')
  ann.type('hold A1')
  await ann.sees('you hold A1')
  ann.type('pay')
  await ann.sees('paid A1')
  ann.type('hold A2')
  await ann.sees('you hold A2')
  zoe.type('hold A3 A4')
  await zoe.sees('you hold A3 A4')
  const held = performance.now()
  await zoe.crash()

  // The others fight over rows B and C. Most holds are dropped, so that the fight goes on.
  let holds = 0, sales = 1, over = false
  const asked = new Map<string, Set<string>>(), paid = new Map<string, string[]>()
  const crowd = new Map(['bob', 'cat', 'dan', 'eve', 'fay', 'gus'].map((who) => [who, t.start('buyer', who)]))
  const shop = async (who: string, me: Terminal) => {
    await me.sees(/^A1 /)
    for (;;) {
      const open = planOf(planNow(me)).filter(([seat, s]) => seat > 'B' && (s === '-' || s.endsWith('?')))
      if (open.length === 0) return
      const seats = open.map(([seat]) => seat).sort(() => Math.random() - 0.5).slice(0, 1 + Math.floor(Math.random() * 3)).sort().join(' ')
      asked.set(who, (asked.get(who) ?? new Set()).add(seats))
      me.type(`hold ${seats}`)
      const answer = await me.sees(/^(you hold|no hold)/)
      if (answer === `you hold ${seats}`) {
        holds++
        const pays = over || sales-- > 0
        me.type(pays ? 'pay' : 'drop')
        same(`what ${who} is told`, await me.sees(/^(paid|dropped|no |you )/), `${pays ? 'paid' : 'dropped'} ${seats}`)
        if (pays) paid.set(who, [...paid.get(who) ?? [], ...seats.split(' ')])
      } else same(`what ${who} is told`, answer, 'no hold: conflict')
      await sleep(50)
    }
  }
  const shopping = Promise.all([...crowd].map(([who, me]) => shop(who, me)))
  shopping.catch(() => {})

  await until('30 holds', () => holds >= 30)
  // The row `hamlet` is in group 0.
  const leader = await until('a leader of shows/0', () =>
    [...servers].find(([, s]) => s.lines.findLast((l) => l.includes(' leads '))?.includes('shows/0'))?.[0])
  await servers.get(leader)?.crash()
  const before = holds
  sales = 1
  await until('20 more holds after the kill', () => holds >= before + 20, 10)
  start(leader)
  await servers.get(leader)?.sees(new RegExp(`^server ${leader} is up`))

  await sleep(held + 12_000 - performance.now())
  ann.type('more')
  await ann.sees('20 seconds more')
  await until('the seats of the dead buyer are free', () => seatsOf(planNow(ann), '-').includes('A3 A4'), 25)
  same('the dead buyer had 20 seconds', performance.now() - held > 19_000, true)
  ann.type('pay')
  await ann.sees('paid A2')
  paid.set('ann', ['A1', 'A2'])

  over = true
  await shopping
  const late = t.start('buyer', 'late')
  const end = await late.sees(/^A1 /)
  const all = [...crowd.values(), ann, late]
  for (const me of all) await until(`${me.name} sees the last plan`, () => planNow(me) === end)
  for (const [who, seats] of paid) same(`what ${who} has`, seatsOf(end, who), seats.sort().join(' '))
  same('the seats left', seatsOf(end, '-'), 'A3 A4')
  for (const me of all) {
    const sold = new Map<string, string>()
    for (const line of me.lines) {
      for (const [seat, s] of planOf(line)) {
        if (sold.has(seat)) same(`${seat}, once sold, for ${me.name}`, s, sold.get(seat))
        if (s !== '-' && !s.endsWith('?')) sold.set(seat, s)
      }
      for (const [who, sets] of asked) {
        const some = seatsOf(line, `${who}?`)
        same(`${some}, held by ${who} for ${me.name}, is all they asked for`, some === '' || sets.has(some), true)
      }
    }
  }
})
