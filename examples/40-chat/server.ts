// The chat's server.
import { fero, op } from '../../server/index.ts'

export type Message = { name: string, text: string }

// These three are kept in rooms: a row is <room>.<id> or <room>.<name>.
const messages = await fero<Message>('messages', { server: true, rows: 'grouped' })
await fero<true>('here', { server: true, rows: 'grouped' }) // goes with their process
await fero<true>('typing', { server: true, rows: 'grouped' }) // goes after 3 seconds
const counts = await fero<number>('counts', { server: true }) // <room>: how many messages it has
await fero<Record<string, number>>('seen', { server: true }) // <name>: how many they were shown, by room

fero.derive(messages, counts, (message) => {
  if (message.value) counts.set([message.partition], op.incr(1), { from: message })
}, { name: 'counts' })
