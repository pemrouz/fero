// Someone in a room: node member.ts <name> <room>. Type a line to send it. Ctrl-C leaves.
import readline from 'node:readline'
import { fero, op } from '../../server/index.ts'

const [name = 'ann', room = 'tea'] = process.argv.slice(2)
const me = `${room}/${name}`
const hosts = ['127.0.0.1:26401', '127.0.0.1:26402', '127.0.0.1:26403']
const link = await fero.connect('market')
const [messages, counts, seen, here, typing] = await Promise.all(
  ['messages', 'counts', 'seen', 'here', 'typing'].map(async (what) => (await fero(what, { hosts }) as any).data))

// The writes with no answer yet. A member waits for them before they leave.
const waiting = new Set<Promise<any>>()
/** Does a write, and again if this process stood still so long that the servers gave it up. */
const write = (make: () => Promise<any>): Promise<any> => {
  const again = (): Promise<any> => make().catch((e: any) => { if (e.code === 'lapsed') return again(); throw e })
  const answer = again().finally(() => waiting.delete(answer))
  waiting.add(answer)
  return answer
}

// Every key pressed says that they are typing, once a second at most. The row ends by itself.
let quiet = 0
process.stdin.on('data', () => {
  if (Date.now() < quiet) return
  quiet = Date.now() + 1000
  typing[me].set({ name, room }, { ttl: '3s' }).catch(() => {})
})
const keys = readline.createInterface({ input: process.stdin, output: process.stdout, prompt: '' })
keys.on('line', (text) => {
  if (process.stdout.isTTY) process.stdout.write('\x1b[A\x1b[K') // it comes back as a message
  quiet = 0
  typing[me].remove().catch(() => {})
  const id = crypto.randomUUID()
  write(() => messages[id].set({ room, name, text, at: Date.now() }))
    .catch((e: any) => { print(`-- not sent (${e.code}, ${e.outcome}): ${text}`) })
})

/** Prints above the line being typed. */
const print = (line: string) => {
  if (process.stdout.isTTY) process.stdout.write('\r\x1b[K')
  console.log(line)
  keys.prompt(true)
}
const said: any = {}
const say = (what: string, text: string) => { if (said[what] !== text) print(`-- ${what}: ${said[what] = text}`) }
const names = (rows: any) => Object.values<any>(rows).filter((r) => r.room === room).map((r) => r.name).sort().join(', ')

let shown = 0
const reading = messages.connect((rows: any, c: any) => {
  const news = c.diff.filter((e: any) => e.type === 'add').map((e: any) => rows[e.key]).filter((m: any) => m.room === room)
  for (const m of news.sort((a: any, b: any) => a.at - b.at)) print(`${m.name}: ${m.text}`)
  shown += news.length
  if (c.first || news.length > 0) write(() => seen[name].set(op.merge({ [room]: shown }))).catch(() => {})
})

// Unread: what each of their other rooms has, less what they were shown there.
let has: any = {}, saw: any = {}
const unread = () => {
  const left = Object.keys(saw).filter((r) => r !== room && has[r] > saw[r]).sort()
  say('unread', left.map((r) => `${r} ${has[r] - saw[r]}`).join(', '))
}
counts.connect((rows: any) => { has = rows; unread() })
seen[name].connect((row: any) => { saw = row ?? {}; unread() })

typing.connect((rows: any) => { say('typing', names(rows)) })

// They are here once they were shown the room and that is written down, or unread would miss it.
await reading.ready
await Promise.allSettled(waiting)

// The row goes when this process dies. After a long cut it is gone too, so write it again.
let leaving = false
here.connect((rows: any, c: any) => {
  say('here', names(rows))
  if (leaving || (rows[me] && !c.first)) return
  write(() => here[me].set({ name, room }, { while: 'session' })).catch(() => {})
})

const leave = async () => {
  leaving = true
  await Promise.allSettled(waiting)
  await here[me].remove().catch(() => {})
  link.close()
  process.exit(0)
}
process.once('SIGINT', leave)
keys.once('close', leave)
