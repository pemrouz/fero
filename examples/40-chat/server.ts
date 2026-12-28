// One of the chat's three servers: node server.ts <1|2|3>.
import fs from 'node:fs'
import { fero, op } from '../../server/index.ts'

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26401', '127.0.0.1:26402', '127.0.0.1:26403']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

const messages = await fero('messages', { server: true }) // <id>: { room, name, text, at }
const counts = await fero('counts', { server: true })     // <room>: how many messages it has
await fero('seen', { server: true })                      // <name>: { <room>: how many they were shown }
await fero('here', { server: true })                      // <room>/<name>: goes with their process
await fero('typing', { server: true })                    // <room>/<name>: goes after 3 seconds

fero.derive(messages, counts, (message: any) => {
  if (message.value) counts.set([message.value.room], op.incr(1), { from: message })
}, { name: 'counts' })
console.log(`server ${n} is up, pid ${process.pid}`)

// Say what this server leads, so you know which one to kill.
let said = ''
setInterval(() => {
  const mine = server.health().groups.filter((g) => g.role === 'leads' && g.name === 'messages')
  const line = `server ${n} leads ${mine.map((g) => `${g.name}/${g.group}`).join(', ') || 'no messages'}`
  if (line !== said) console.log(said = line)
}, 100)
