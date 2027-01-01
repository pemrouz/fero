// Sends 1,000 visits, 100 at a time, and waits until the server has counted them.
import { fero } from '../../server/index.ts'

const visits = await fero('visits')
const pages = await fero('pages')

const before = (await pages.data.home.get()) ?? 0
const started = performance.now()
for (let round = 0; round < 10; round++) {
  await Promise.all(Array.from({ length: 100 }, (_, i) => visits.data[`visitor-${i}`].set({ page: 'home' })))
}
console.log(`sent 1000 visits in ${Math.round(performance.now() - started)} ms`)
try {
  await visits.data['visitor-1'].get()
} catch (e: any) {
  console.log('a visit, read back:', e.code)
}

await pages.data.home.get({ when: (count: number) => count === before + 1000 })
console.log('counted 1000 more')

await Promise.all([visits.close(), pages.close()])
