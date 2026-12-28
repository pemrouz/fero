// Three people edit one board, and the server that leads cards is killed on the way. What must hold:
// 1. An edit that was answered is kept: every comment and every tag, each once.
// 2. Edits of different parts of one card are all kept: a rename undoes no move, comment or tag.
// 3. A card that two people move at once is always where one of them put it, never half moved.
// 4. Everyone ends with the same board in the same order, and so does one who comes later.
// 5. A removed card stays away, also when someone moves it at that moment.
// 6. All of it goes on within 10 seconds of a crash. The first server to die comes back. Then
//    another one dies, so the first must have caught up for a majority.
import { check, same, sleep, type Terminal, until } from '../lib.ts'

await check(import.meta, async (t) => {
  const servers = new Map<number, Terminal>()
  const start = (n: number) => servers.set(n, t.server(n))
  for (const n of [1, 2, 3]) start(n)
  for (const [n, s] of servers) await s.sees(new RegExp(`^server ${n} is up`))
  /** The server that said last that it leads `group`. */
  const leader = (group: string) => until(`a leader of ${group}`, () =>
    [...servers].find(([, s]) => s.lines.findLast((l) => l.includes(' leads '))?.includes(group))?.[0])

  const people = ['ann', 'bob', 'cat'].map((name) => t.start('person', name))
  const [ann, bob, cat] = people as [Terminal, Terminal, Terminal]
  /** What this person sees of a card, once all they typed before is answered. */
  const show = async (p: Terminal, id: string) => {
    p.type(`show ${id}`)
    const line = await p.sees(new RegExp(`^${id} is `))
    return line === `${id} is undefined` ? undefined : JSON.parse(line.slice(id.length + 4))
  }

  // First what the README says to type, and the board it shows for it.
  for (const p of people) await p.sees('no lists yet')
  for (const line of t.readme('ann types')) ann.type(line)
  await until('the board of the README', () => people.every((p) => p.lines.length >= t.readme('the board').length))
  for (const p of people) same(`the board of ${p.name}`, p.lines, t.readme('the board'))
  for (const line of t.readme('ann edits')) ann.type(line)
  for (const line of t.readme('bob edits')) bob.type(line)
  for (const p of people) await p.sees(t.readme('the card both edited')[0]!)
  ann.type('remove tea')

  ann.type('list done Done')
  for (const id of ['tea', 'a1', 'a2']) ann.type(`add ${id} doing ${id}`)
  for (const id of ['b1', 'b2']) ann.type(`add ${id} done ${id}`)
  for (const id of ['c1', 'c2', 'c3', 'c4']) ann.type(`add ${id} todo ${id}`)
  await show(ann, 'c4')
  for (const p of people) await until(`${p.name} sees every card`, () => p.lines.some((l) => l.includes('c4 "c4"')))

  // Each person edits, round after round, and says how far they are.
  const rounds = [0, 0, 0]
  let open = true
  const work = people.map(async (p, who) => {
    while (open) {
      const n = rounds[who]! + 1
      p.type(`comment tea ${n}`)
      p.type(`tag tea ${p.name.at(-1)}${n}`)
      // Ann alone renames it. Bob and cat pull it two ways: to the front of one list, the end of another.
      p.type(p === ann ? `rename tea title ${n}` : p === bob ? `move tea doing ${n % 2 ? 'a1' : 'a2'}` : 'move tea done')
      // All three shuffle the same four cards.
      p.type(`move c${(n + who) % 4 + 1} todo c${(n + who + 1) % 4 + 1}`)
      await show(p, 'tea')
      rounds[who] = n
      await sleep(20)
    }
  })
  const tenMore = async (when: string) => {
    const from = [...rounds]
    await until(`ten more rounds of each ${when}`, () => rounds.every((n, i) => n >= from[i]! + 10), 10)
  }
  const crash = async (n: number) => {
    await servers.get(n)?.crash()
    servers.delete(n)
    await tenMore(`after server ${n} died`)
  }

  await tenMore('at the start')
  const first = await leader('cards/0')
  await crash(first)
  start(first)
  await servers.get(first)?.sees(new RegExp(`^server ${first} is up`))
  const now = await leader('cards/0')
  await crash(now === first ? first % 3 + 1 : now)
  open = false
  await Promise.all(work)

  for (let n = 0; n < 20; n++) {
    ann.type(`add gone${n} todo soon gone`)
    await show(ann, `gone${n}`)
    await until('bob and cat see it', () => [bob, cat].every((p) => p.lines.some((l) => l.includes(`gone${n} "`))))
    ann.type(`remove gone${n}`)
    bob.type(`move gone${n} doing`)
    cat.type(`rename gone${n} still here`)
    await Promise.all(people.map((p) => show(p, 'tea')))
  }

  // The last edit of all: who sees it has seen the rest of that card.
  ann.type('rename tea the end')
  people.push(t.start('person', 'dan'))
  const boardOf = (p: Terminal) => p.lines.findLast((l) => l.startsWith('To do: ')) ?? ''
  await until('all see the last title', () => people.every((p) => boardOf(p).includes('"the end"')))
  await until('no removed card is on a board', () => people.every((p) => !boardOf(p).includes('gone')))
  const boards = people.map(boardOf)
  for (const [i, p] of people.entries()) same(`the board of ${p.name}`, boards[i], boards[0])
  const cards = await Promise.all(people.map((p) => show(p, 'tea')))
  for (const [i, p] of people.entries()) same(`the card of ${p.name}`, cards[i], cards[0])

  // Rule 1. What is lost first, so a failure is short. Then the number, so nothing is there twice.
  const upTo = (n: number) => Array.from({ length: n }, (_, i) => i + 1)
  const wrote = ['ann', 'bob', 'cat'].flatMap((name, i) => upTo(rounds[i]!).map((n) => `${name} ${n}`))
  const tags = ['n', 'b', 't'].flatMap((letter, i) => upTo(rounds[i]!).map((n) => letter + n))
  const comments = Object.values<any>(cards[0].comments).map((c) => `${c.who} ${c.text}`)
  same('the comments lost', wrote.filter((c) => !comments.includes(c)), [])
  same('the number of comments', comments.length, wrote.length)
  same('the tags lost', tags.filter((x) => !cards[0].tags.includes(x)), [])
  same('the number of tags', cards[0].tags.length, tags.length)
  // Bob puts tea before a1 or a2, cat puts it last in Done. No board anyone saw had it elsewhere.
  const boardsSeen = people.flatMap((p) => p.lines).filter((l) => l.includes('Done: ') && l.includes('tea "'))
  same('the boards with tea half moved', boardsSeen.filter((l) => !/Doing: (a1 "a1", )?tea "/.test(l) && !/Done: .*, tea "[^"]*"( \([^)]*\))?$/.test(l)).slice(0, 3), [])
  // Only an edit of a card somebody removed may be refused.
  same('the edits refused', people.flatMap((p) => p.lines).filter((l) => l.startsWith('not done') && !l.includes(' gone')), [])
})
