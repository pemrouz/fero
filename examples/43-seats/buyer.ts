// One buyer: node buyer.ts <name>. Type hold A1 A2, then pay, drop, or more for more time.
import readline from 'node:readline'
import { fero } from '../../server/index.ts'

const who = process.argv[2] ?? 'ann'
const hosts = ['127.0.0.1:26431', '127.0.0.1:26432', '127.0.0.1:26433']
await fero.connect('market')
const shows: any = await fero('shows', { hosts })
const holds: any = await fero('holds', { hosts })

let plan: any = {}
let seats: string[] = []
let hold = ''

// The plan, again at each change: - is free, ann? is held by ann, ann is sold to ann.
shows.data.hamlet.connect((row: any = {}) => {
  plan = row
  console.log(Object.entries<any>(plan).map(([seat, s]) => `${seat} ${s.hold ? `${s.hold.split(' ')[0]}?` : s.sold ?? '-'}`).join('  '))
})

const holding = () => Object.values<any>(plan).some((s) => s.hold === hold)

/** Changes all my seats, or none: each one must still be `from`. */
const change = (from: object, to: object) =>
  shows.batch(seats.map((seat) => ({ key: ['hamlet', seat], value: to, if: { equals: from } })))

const commands: Record<string, (words: string[]) => Promise<string>> = {
  async hold(words) {
    if (words.length < 1 || words.length > 4) return 'ask for one to four seats'
    if (holding()) return 'pay or drop first'
    seats = words
    hold = [who, crypto.randomUUID().slice(0, 8), ...seats].join(' ')
    // The hold comes first: if this buyer dies between the two writes, its end still frees the seats.
    await holds.data[hold].set({ who }, { ttl: '20s' })
    await change({}, { hold })
    // The 20 seconds start here. If the hold went while the servers were away, give the seats back.
    await holds.data[hold].touch().catch(async (e: any) => { await change({ hold }, {}); throw e })
    return `you hold ${seats.join(' ')}`
  },
  async more() {
    if (!holding()) return 'you hold nothing'
    await holds.data[hold].touch()
    return '20 seconds more'
  },
  async pay() {
    if (!holding()) return 'you hold nothing'
    await change({ hold }, { sold: who })
    return `paid ${seats.join(' ')}`
  },
  async drop() {
    if (!holding()) return 'you hold nothing'
    await change({ hold }, {})
    return `dropped ${seats.join(' ')}`
  },
}

readline.createInterface({ input: process.stdin }).on('line', async (line) => {
  const [name = '', ...words] = line.trim().split(/ +/)
  try {
    console.log(await commands[name]?.(words) ?? 'type hold, more, pay or drop')
  } catch (e: any) {
    console.log(`no ${name}: ${e.code}`)
  }
})
