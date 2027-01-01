// The chat's server.
import { fero, op } from '../../server/index.ts'

export type Message = { room: string, name: string, text: string, at: number }
export type Member = { room: string, name: string }

const messages = await fero<Message>('messages', { server: true }) // by an id of its own
const counts = await fero<number>('counts', { server: true }) // <room>: how many messages it has
await fero<Record<string, number>>('seen', { server: true }) // <name>: how many they were shown, by room
await fero<Member>('here', { server: true }) // <room>/<name>: goes with their process
await fero<Member>('typing', { server: true }) // <room>/<name>: goes after 3 seconds

fero.derive(messages, counts, (message) => {
  if (message.value) counts.set([message.value.room], op.incr(1), { from: message })
}, { name: 'counts' })
