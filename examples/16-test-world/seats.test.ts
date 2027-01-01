// The theatre's tests: hours of its time in a moment of yours, with no server to start first.
import { afterEach, beforeEach, test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type World } from '../../server/index.ts'
import { openSeats, type Seats } from './seats.ts'

let world: World
beforeEach(() => { world = fero.world() })
afterEach(() => world.close())

/** A server with the seats, and a client of it. */
const open = async () => {
  await openSeats()
  return await fero<Seats>('seats')
}

test('a hold ends after ten minutes', async () => {
  const seats = await open()
  await seats.data.a1.hold('ann')
  await world.advance('9m')
  assert.equal((await seats.data.a1.get())?.by, 'ann')
  await world.advance('1m')
  assert.equal(await seats.data.a1.get(), undefined)
})

test('a paid seat stays', async () => {
  const seats = await open()
  await seats.data.a1.hold('ann')
  await seats.data.a1.pay('ann')
  await world.advance('7d')
  assert.deepEqual(await seats.data.a1.get(), { by: 'ann', paid: true })
})

test('a held seat is nobody else\'s, until its hold ends', async () => {
  const seats = await open()
  await seats.data.a1.hold('ann')
  await assert.rejects(seats.data.a1.hold('bob'), /taken/)
  await world.advance('10m')
  await seats.data.a1.hold('bob')
  assert.equal((await seats.data.a1.get())?.by, 'bob')
})

test('a timer of your own runs in the world\'s time', async () => {
  const seats = await open()
  const log: string[] = []
  setTimeout(() => { log.push(`reminded at ${new Date().toISOString()}`) }, 8 * 60_000)
  seats.data.a1.connect((seat) => { if (!seat) log.push(`free at ${new Date().toISOString()}`) })
  await seats.data.a1.hold('ann')
  await world.advance('1h')
  assert.deepEqual(log.slice(-2), ['reminded at 2030-01-01T00:08:00.000Z', 'free at 2030-01-01T00:10:00.000Z'])
})
