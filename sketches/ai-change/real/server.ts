// One of three servers (a sketch, from examples/01/server.ts): `orders` with the old `place`
// method, and nothing else, so each step of its main thread is one the tape shows.
//
//   node sketches/ai-change/real/server.ts <n> <root>
import fs from 'node:fs'
import path from 'node:path'
import { fero } from '../../../server/index.ts'
import { oldMethods } from './app.ts'

export const PROJECT = 'ai-change-sketch'
export const HOSTS = ['127.0.0.1:47201', '127.0.0.1:47202', '127.0.0.1:47203']

const n = Number(process.argv[2])
const dir = path.join(process.argv[3] as string, String(n))
fs.mkdirSync(dir, { recursive: true })
const server = await fero.server({ project: PROJECT, hosts: HOSTS, me: n - 1, dir })
const stop = (): void => {
  server.stop()
  console.log(`server ${n} stopped`)
  process.exit(0)
}
process.on('SIGINT', stop)
process.on('SIGTERM', stop)
await fero('orders', { server: true, methods: oldMethods })
console.log(`server ${n} up, pid ${process.pid}`)
