// Ana and Bob talk in the room `tea`, and Cy in `cake`.
import { fero } from '../../server/index.ts'
import type { Chat } from './server.ts'

const chat = await fero<Chat>('chat')
const { tea, cake } = chat.data
await Promise.all([tea.clear(), cake.clear()])

// A live link on one room: what happens in `cake` never comes here.
const heard: string[] = []
tea.connect((rows, c) => {
  for (const e of c.diff) heard.push(`${e.type} ${e.key}`)
})

// Both speak at once, and no number is given twice.
const numbers = await Promise.all([
  tea.say({ by: 'ana', text: 'a pot for two?' }),
  tea.say({ by: 'bob', text: 'yes please' }),
  cake.say({ by: 'cy', text: 'lemon or plum?' }),
])
console.log('ana, bob and cy got the numbers', numbers.join(', '))

await tea.m2.edit('yes please, green')
console.log('message 2:', await tea.m2.text.get())
console.log('in tea:', Object.keys(await tea.get() ?? {}).join(', '))

await tea.clear()
console.log('tea, cleared:', await tea.get())
console.log('cake:', await cake.get())
console.log('heard in tea:', heard.join(', '))
await chat.close()
