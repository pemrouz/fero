// The ways to write a row, whole or in part.
import { fero, FeroError, op } from '../../server/index.ts'
import type { Goods } from './server.ts'

const shop = await fero<Goods>('shop')
const tea = shop.data.tea

await tea.set({ price: 3, from: { country: 'Kenya' } })
console.log('whole:', await tea.get())

await tea.price.set(4)
await tea.from.farm.set('Kericho')
console.log('by field:', await tea.get())

await tea.set(op.merge({ price: 5, stock: 10 }))
console.log('merged:', await tea.get())

await tea.from.remove()
console.log('a field removed:', await tea.get())

await tea.tags.set(op.push('new'))
console.log('a tag added:', await tea.get())

await tea.remove()
console.log('the row removed:', await tea.get())

try {
  await tea.price.set(6)
} catch (e) {
  if (!(e instanceof FeroError)) throw e
  console.log('a field of no row:', e.code)
}

await shop.close()
