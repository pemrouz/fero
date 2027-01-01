// Bob types a wrong price. The row's own past says what it was before, and what happened today.
import { setTimeout as pause } from 'node:timers/promises'
import { fero } from '../../server/index.ts'
import type { Menu } from './server.ts'

const menu = await fero<Menu>('menu')
const { tea } = menu.data

await tea.set({ price: 3, by: 'ana' })
await pause(20)
const morning = new Date()
await pause(20)

await tea.set({ price: 4, by: 'ana' })
const slip = await tea.set({ price: 45, by: 'bob' })

// What was there right before Bob's write: one step back from it.
const wrong = await tea.past(slip.version)
const right = wrong.step(-1)?.value
console.log('bob wrote', wrong.value, 'over', right)
if (right !== undefined) await tea.set(right)
console.log('tea now:', await tea.get())

// The day: the price this morning, and each change since with the row it left.
const day = await tea.past(morning, { to: 'latest' })
console.log('this morning:', day.value)
for (const [row, c] of day) console.log(c.version === slip.version ? 'the slip:' : 'then:', row)

// A field has a past of its own: what the price was before its last three changes.
console.log('three prices ago:', (await tea.price.past(-3)).value)
await menu.close()
