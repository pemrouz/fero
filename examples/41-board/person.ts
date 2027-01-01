// One person at the board: node person.ts <name>. It prints the board at each change.
import readline from 'node:readline'
import { fero, op, type Rows } from '../../server/index.ts'
import type { Card, List } from './server.ts'

const who = process.argv[2] ?? 'someone'
const both = [await fero<List>('lists'), await fero<Card>('cards')] as const
const [list, card] = [both[0].data, both[1].data]

// The board as it is now: fero calls back with every row at each change.
let lists: Rows<List> = {}, cards: Rows<Card> = {}, ready = false
const live = [
  list.connect((rows) => { lists = rows; draw() }),
  card.connect((rows) => { cards = rows; draw() }),
]
await Promise.all(live.map((l) => l.ready))
ready = true
draw()

// By place. Two cards on one place go by their id, so everyone has the same order.
function sorted<Row extends { place: number }>(rows: Rows<Row>) {
  return (Object.entries(rows) as [string, Row][]).sort(([a, x], [b, y]) => x.place - y.place || (a < b ? -1 : 1))
}

function notes({ tags = [], comments }: Card) {
  const n = Object.keys(comments).length
  return tags.length + n ? ` (tags ${tags.length}, comments ${n})` : ''
}

function draw() {
  if (!ready) return
  console.log(sorted(lists).map(([l, { title }]) => {
    const inside = sorted(cards).filter(([, c]) => c.list === l)
    return `${title}: ${inside.map(([id, c]) => `${id} "${c.title}"${notes(c)}`).join(', ') || '-'}`
  }).join(' | ') || 'no lists yet')
}

// A place between two neighbours is a number between theirs, so a move writes no other card.
function placeIn(l: string, id: string, before?: string) {
  if (!lists[l]) throw new Error(`there is no list ${l}`)
  const others = sorted(cards).filter(([k, c]) => c.list === l && k !== id)
  const at = before ? others.findIndex(([k]) => k === before) : others.length
  if (at < 0) throw new Error(`there is no card ${before} in ${l}`)
  const low = others[at - 1]?.[1].place ?? 0
  const high = others[at]?.[1].place ?? low + 3
  // Not the middle: two people who put cards in one gap at once get two places.
  return low + (high - low) * (1 + Math.random()) / 3
}

const commands: Record<string, (id: string, ...words: string[]) => unknown> = {
  // A merge makes the row if it is new, and leaves its other fields alone if it is not.
  list: (l, ...title) => list[l].set(op.merge({ title: title.join(' '), place: lists[l]?.place ?? Date.now() })),
  add: (id, l, ...title) => card[id].set({ title: title.join(' '), list: l, place: placeIn(l, id), comments: {} }, { if: { absent: true } }),
  rename: (id, ...title) => card[id].title.set(title.join(' ')),
  // List and place change together. A merge would make a removed card again: `present` stops that.
  move: (id, l, before) => card[id].set(op.merge({ list: l, place: placeIn(l, id, before) }), { if: { present: true } }),
  // Each comment is a field of its own in the card's `comments`, so two at once never meet.
  comment: (id, ...text) => card[id].comments[crypto.randomUUID()].set({ who, at: Date.now(), text: text.join(' ') }),
  // The new tags depend on the old ones. If someone tags in between, fero runs this again.
  tag: (id, tag) => card[id].tags.set((tags = []) => !tag || tags.includes(tag) ? undefined : [...tags, tag]),
  remove: (id) => card[id].remove(),
  show: (id) => { console.log(`${id} is ${JSON.stringify(cards[id])}`) },
}

// One line after the other: by the time a write is answered, `cards` has it.
for await (const line of readline.createInterface({ input: process.stdin })) {
  const [name = '', id, ...words] = line.trim().split(/ +/)
  try {
    if (!id || !Object.hasOwn(commands, name)) throw new Error(`type one of ${Object.keys(commands).join(', ')}, and an id`)
    await commands[name]!(id, ...words)
  } catch (e) {
    console.log(`not done: ${line}: ${(e as Error).message}`)
  }
}
await Promise.all(both.map((resource) => resource.close()))
