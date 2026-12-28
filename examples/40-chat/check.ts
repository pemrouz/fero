// What must hold, while several members type at once and the server that leads `messages/0` is
// killed and started again:
//
// 1. A line a member typed is shown once to everyone in the room, or its sender was told it was
//    not sent. What a member saw before their process died, everyone sees.
// 2. A message is shown in its own room alone.
// 3. A member whose process died leaves the "here" list soon. Nobody else ever leaves it: not when
//    a server dies, and not when they start again at once after a crash of their own.
// 4. Who types shows as typing, and no more once they stop, die or send.
// 5. A member whose process stood still for long is back in the list by themselves, loses no line
//    typed meanwhile, and can send at once.
// 6. The unread count is exactly what was sent since the member was last in that room.
import { fero, type Spawned } from '../../server/index.ts'
import { check, same, Terminal, until } from '../lib.ts'

/** A member whose process the check can stop for a while, or give half a line. */
const members: Spawned[] = []
const member = (name: string, room: string) => {
  const spawned = fero.spawn(`${import.meta.dirname}/member.ts`, [name, room], { stdin: 'pipe' })
  members.push(spawned)
  return { child: spawned.child, screen: new Terminal(`member ${name} ${room}`, spawned) }
}

await check(import.meta, async (t) => {
  const servers = new Map([1, 2, 3].map((n) => [n, t.server(n)]))
  for (const [n, s] of servers) await s.sees(new RegExp(`^server ${n} is up`))

  const spoken = (m: Terminal) => m.lines.filter((l) => !l.startsWith('-- '))
  const last = (m: Terminal, what: string) => m.lines.findLast((l) => l.startsWith(`-- ${what}: `))
  const shows = (m: Terminal, line: string, seconds?: number) =>
    until(`${m.name} shows ${line}`, () => last(m, line.split(' ')[1]!.slice(0, -1)) === line, seconds)

  // Ann has been in both rooms, so she has a count for each.
  const before = t.start('member', 'ann', 'cake')
  await shows(before, '-- here: ann')
  await before.stop()
  const ann = t.start('member', 'ann', 'tea')
  const bob = t.start('member', 'bob', 'tea')
  const cat = t.start('member', 'cat', 'tea')
  const dan = t.start('member', 'dan', 'cake')
  for (const m of [ann, bob, cat]) await shows(m, '-- here: ann, bob, cat')
  await shows(dan, '-- here: dan')

  // Everyone types at once, a line every 50 ms each.
  const typed: [Terminal, string][] = []
  const busy = new Map<Terminal, string>([[ann, 'ann'], [bob, 'bob'], [cat, 'cat'], [dan, 'dan']])
  let n = 0
  const typing = setInterval(() => {
    for (const [m, name] of busy) { typed.push([m, `${name}: line ${++n}`]); m.type(`line ${n}`) }
  }, 50)
  const more = (what: string) => {
    const at = spoken(ann).length
    return until(`60 more messages ${what}`, () => spoken(ann).length >= at + 60)
  }
  await more('at the start')

  const leads = await until('a leader of messages/0', () =>
    [...servers].find(([, s]) => s.lines.findLast((l) => l.includes(' leads '))?.includes('messages/0'))?.[0])
  const calm = ann.lines.length
  await servers.get(leads)!.crash()
  await more(`after server ${leads} died`)
  const again = t.server(leads)
  servers.set(leads, again)

  // Bob crashes and comes straight back. Cat crashes for good, a little later.
  busy.delete(bob)
  await bob.crash()
  const { child: bobs, screen: bob2 } = member('bob', 'tea')
  await shows(bob2, '-- here: ann, bob, cat')
  busy.delete(cat)
  await cat.crash()
  await shows(ann, '-- here: ann, bob')
  await again.sees(new RegExp(`^server ${leads} is up`))
  await more('with the server back')
  clearInterval(typing)

  // Each line typed by those still here is on their own screen, or they were told.
  const told = (m: Terminal, line: string) => m.lines.some((l) => l.startsWith('-- not sent') && l.endsWith(line.slice(line.indexOf(' '))))
  for (const m of [ann, dan]) {
    await until(`an answer for each line of ${m.name}`, () => {
      const seen = new Set(m.lines)
      return typed.every(([by, line]) => by !== m || seen.has(line) || told(m, line))
    })
  }
  await until('bob to have as many messages as ann', () => spoken(bob2).length >= spoken(ann).length)
  const tea = spoken(ann).sort()
  same('what bob was shown', spoken(bob2).sort(), tea)
  same('what ann was shown twice', tea.filter((l, i) => l === tea[i - 1]), [])
  same('what ann was shown of cake', tea.filter((l) => l.startsWith('dan')), [])
  same('what a dead member saw and ann did not', [...spoken(bob), ...spoken(cat)].filter((l) => !tea.includes(l)), [])
  same('what dan was shown twice, or of tea', spoken(dan).filter((l, i, all) => all.indexOf(l) !== i || !l.startsWith('dan')), [])
  same('who left the list', ann.lines.slice(calm).filter((l) => l.startsWith('-- here') && !/ann, bob(, cat)?$/.test(l)), [])

  // Dan's messages wait for ann. She goes there, and bob's next three wait for her in tea.
  await shows(ann, `-- unread: cake ${spoken(dan).length}`)
  await ann.stop()
  const moved = t.start('member', 'ann', 'cake')
  await shows(moved, '-- here: ann, dan')
  for (const text of ['one', 'two', 'three']) bob2.type(text)
  await shows(moved, '-- unread: tea 3')
  same('what ann was shown in cake', spoken(moved).sort(), spoken(dan).sort())

  // Bob's laptop is closed. Cat, back again, sees him go.
  const cat2 = t.start('member', 'cat', 'tea')
  await shows(cat2, '-- here: bob, cat')
  bobs.kill('SIGSTOP')

  // Eve types and does not press Enter. Then she stops, types again, and dies.
  const { child: eves, screen: eve } = member('eve', 'cake')
  await shows(dan, '-- here: ann, dan, eve')
  eves.stdin!.write('he')
  await shows(dan, '-- typing: eve')
  await shows(dan, '-- typing: ')
  eves.stdin!.write('l')
  await shows(dan, '-- typing: eve')
  await eve.crash()
  await shows(dan, '-- typing: ')
  await shows(dan, '-- here: ann, dan')

  await shows(cat2, '-- here: cat')
  cat2.type('bob?')
  await cat2.sees('cat: bob?')
  bob2.type('back')
  bobs.kill('SIGCONT')
  await cat2.sees('bob: back')
  await shows(cat2, '-- here: bob, cat')
  await until('bob to have as many messages as cat', () => spoken(bob2).length >= spoken(cat2).length)
  same('what bob was shown at the end', spoken(bob2).sort(), spoken(cat2).sort())
  await bob2.stop()
})
// One that a failed check left running would keep this process from ending.
for (const m of members) m.child.kill('SIGKILL')
