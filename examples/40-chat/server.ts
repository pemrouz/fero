// The chat's server.
import { fero, op } from '../../server/index.ts'

await fero.server()
const messages = await fero('messages', { server: true }) // <id>: { room, name, text, at }
const counts = await fero('counts', { server: true })     // <room>: how many messages it has
await fero('seen', { server: true })                      // <name>: { <room>: how many they were shown }
await fero('here', { server: true })                      // <room>/<name>: goes with their process
await fero('typing', { server: true })                    // <room>/<name>: goes after 3 seconds

fero.derive(messages, counts, (message: any) => {
  if (message.value) counts.set([message.value.room], op.incr(1), { from: message })
}, { name: 'counts' })
