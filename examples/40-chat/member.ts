// Someone in a room: node member.ts <name> <room>. Type a line to send it. Ctrl-C leaves.
import readline from 'node:readline'
import { fero, op, type Rows } from '../../server/index.ts'
import type { Message } from './server.ts'

const [name = 'ann', room = 'tea'] = process.argv.slice(2)
// Only this room's messages come here, and who is in it.
const messages = (await fero<Message>('messages', { rows: 'grouped' })).data[room]
const here = (await fero<true>('here', { rows: 'grouped' })).data[room]
const typing = (await fero<true>('typing', { rows: 'grouped' })).data[room]
const counts = (await fero<number>('counts')).data
const seen = (await fero<Record<string, number>>('seen')).data

// The writes with no answer yet. A member waits for them before they leave.
const waiting = new Set<Promise<unknown>>()
/** Does a write, and again if this process stood still so long that the servers gave it up. */
const write = (make: () => Promise<unknown>): Promise<unknown> => {
  const again = (): Promise<unknown> => make().catch((e) => { if (e.code === 'lapsed') return again(); throw e })
  const answer = again().finally(() => waiting.delete(answer))
  waiting.add(answer)
  return answer
}

// Every key pressed says that they are typing, once a second at most. The row ends by itself.
let quiet = 0
process.stdin.on('data', () => {
  if (Date.now() < quiet) return
  quiet = Date.now() + 1000
  typing[name].set(true, { ttl: '3s' }).catch(() => {})
})
const keys = readline.createInterface({ input: process.stdin, output: process.stdout, prompt: '' })
keys.on('line', (text) => {
  if (process.stdout.isTTY) process.stdout.write('\x1b[A\x1b[K') // it comes back as a message
  quiet = 0
  typing[name].remove().catch(() => {})
  const id = fero.id()
  write(() => messages[id].set({ name, text }))
    .catch((e) => { print(`-- not sent (${e.code}, ${e.outcome}): ${text}`) })
})

/** Prints above the line being typed. */
const print = (line: string) => {
  if (process.stdout.isTTY) process.stdout.write('\r\x1b[K')
  console.log(line)
  keys.prompt(true)
}
const said: Record<string, string> = {}
const say = (what: string, text: string) => { if (said[what] !== text) print(`-- ${what}: ${said[what] = text}`) }
const names = (rows: Rows<true>) => Object.keys(rows).sort().join(', ')

let shown = 0
const reading = messages.connect((_rows, c) => {
  // In a room a later write has a higher version, so everyone sees one order.
  const news = c.diff.filter((e) => e.type === 'add').sort((a, b) => a.version! < b.version! ? -1 : 1)
  for (const { row } of news) print(`${row!.name}: ${row!.text}`)
  shown += news.length
  if (c.first || news.length > 0) write(() => seen[name].set(op.merge({ [room]: shown }))).catch(() => {})
})

// Unread: what each of their other rooms has, less what they were shown there.
let has: Rows<number> = {}, saw: Record<string, number> = {}
const unread = () => {
  const left = Object.keys(saw).filter((r) => r !== room && (has[r] ?? 0) > saw[r]).sort()
  say('unread', left.map((r) => `${r} ${(has[r] ?? 0) - saw[r]}`).join(', '))
}
counts.connect((rows) => { has = rows; unread() })
seen[name].connect((row) => { saw = row ?? {}; unread() })

typing.connect((rows) => { say('typing', names(rows)) })

// They are here once they were shown the room and that is written down, or unread would miss it.
await reading.ready
await Promise.allSettled(waiting)

// The row goes when this process ends. After a long cut it is gone too, so write it again.
here.connect((rows, c) => {
  say('here', names(rows))
  if (rows[name] && !c.first) return
  write(() => here[name].set(true, { while: 'session' })).catch(() => {})
})

const leave = async () => {
  await Promise.allSettled(waiting)
  process.exit(0)
}
process.once('SIGINT', leave)
keys.once('close', leave)
