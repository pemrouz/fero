// What a signal does to a process that runs a server (server/signals.ts), in this process, whose
// `exit` is stood in for. Over a real server and a real signal: exit.test.ts.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { onStop } from '../signals.ts'
import { settle } from './stub.ts'

test('a signal runs every stop, waits for them, then ends the process with 0; with a listener of the app\'s it leaves the end to the app (open.7)', async (t) => {
  const exits: unknown[] = []
  const exit = process.exit
  process.exit = ((code: unknown) => { exits.push(code) }) as typeof process.exit
  t.after(() => { process.exit = exit })
  const before = process.listenerCount('SIGTERM')
  const said: string[] = []
  let letGo = (): void => {}
  const off = [
    onStop(() => {}),
    onStop(() => new Promise<void>((ok) => { said.push('asked'); letGo = ok })),
    onStop(() => Promise.reject(new Error('a stop that fails holds no other'))),
  ]
  assert.equal(process.listenerCount('SIGTERM'), before + 1, 'one listener for all')
  process.emit('SIGTERM', 'SIGTERM')
  await settle()
  assert.deepEqual([said, exits], [['asked'], []], 'it waits')
  letGo()
  await settle()
  assert.deepEqual(exits, [0])

  const own = (): void => { said.push('own') }
  process.on('SIGTERM', own)
  process.emit('SIGTERM', 'SIGTERM')
  letGo()
  await settle()
  assert.deepEqual([said, exits], [['asked', 'asked', 'own'], [0]])
  process.off('SIGTERM', own)
  for (const f of off) f()
  assert.equal(process.listenerCount('SIGTERM'), before, 'none is left with nothing to stop')

  // One the app gave by `once`, and before anything was opened.
  process.once('SIGTERM', own)
  const last = onStop(() => {})
  process.emit('SIGTERM', 'SIGTERM')
  await settle()
  assert.deepEqual([said.at(-1), exits], ['own', [0]])
  last()
})
