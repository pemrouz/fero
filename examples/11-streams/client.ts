// Sends 1,000 visits, 100 at a time, and waits until the server has counted them.
import { fero } from '../../server/index.ts'

const link = await fero.connect()
const visits: any = await fero('visits')
const pages: any = await fero('pages')

const before = (await pages.data.home.get()) ?? 0
const started = performance.now()
for (let round = 0; round < 10; round++) {
  await Promise.all(Array.from({ length: 100 }, (_, i) => visits.data[`visitor-${i}`].set({ page: 'home' })))
}
console.log(`sent 1000 visits in ${Math.round(performance.now() - started)} ms`)
console.log('a visit, read back:', await visits.data['visitor-1'].get())

const counting = pages.data.home.connect((count: number) => {
  if (count !== before + 1000) return
  console.log('counted 1000 more')
  counting.disconnect()
  link.close()
})
