// Sells a tea every 50 ms, and shows the total the servers keep. Type stop to end the day.
import readline from 'node:readline'
import { fero } from '../../server/index.ts'

const hosts = ['127.0.0.1:26201', '127.0.0.1:26202', '127.0.0.1:26203']
const link = await fero.connect('market')
const sales: any = await fero('sales', { hosts })
const totals: any = await fero('totals', { hosts })

const sold: string[] = []
const answers: Promise<void>[] = []
let failed = 0, total = 0
totals.data.tea.connect((n: number) => { total = n ?? 0 })

const selling = setInterval(() => {
  const id = crypto.randomUUID()
  answers.push(sales.data[id].set(1).then(() => { sold.push(id) }, () => { failed++ }))
}, 50)
const telling = setInterval(() => { console.log(`sold ${sold.length}, failed ${failed}, total ${total}`) }, 250)

// The end of the day: every sale answered is on the books, and the total is the books' own.
readline.createInterface({ input: process.stdin }).on('line', async (line) => {
  if (line !== 'stop') return
  clearInterval(selling)
  await Promise.all(answers)
  let books: any = {}
  sales.data.connect((rows: any) => { books = rows })
  const settling = setInterval(() => {
    const kept = Object.keys(books).length
    if (kept < sold.length || total !== kept) return
    clearInterval(settling)
    clearInterval(telling)
    const lost = sold.filter((id) => books[id] !== 1).length
    console.log(`the day: sold ${sold.length}, failed ${failed}, on the books ${kept}, total ${total}, lost ${lost}`)
    link.close()
    process.exit(0)
  }, 100)
})
