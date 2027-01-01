// J11 (`world.2`; server/DESIGN.md 2.10): under a world the clocks and random bytes every
// fero file reads are the world's, so a seed runs the same twice; live they are the
// platform's. The marker sits in client/src/world.ts, the one file that reads them.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import path from 'node:path'
import { collected, install, mono, now, randomBytes, seeded, uninstall } from '../../client/src/world.ts'

test('under a world, now(), mono() and randomBytes() are the world\'s (world.2)', () => {
  const want = new Uint8Array(24)
  seeded(9n)(want)
  install({ now: () => 1_700_000_000_123, fill: seeded(9n), binds: () => true })
  try {
    assert.equal(now(), 1_700_000_000_123)
    assert.equal(mono(), 1_700_000_000_123)
    const got = new Uint8Array(24)
    got.set(randomBytes(8), 0)
    got.set(randomBytes(16), 8)
    assert.deepEqual(got, want)
  } finally {
    uninstall()
  }
  // Live, the platform's: the wall clock, and bytes that are not the seed's.
  const t = now()
  assert.ok(Math.abs(t - Date.now()) < 60_000)
  assert.notDeepEqual(randomBytes(24), want)
})

test('C10 a world gives no registry of the collector, so no seed sees when it runs (spec/READS.md pick 14)', () => {
  assert.notEqual(collected(() => {}), null)
  install({ now: () => 0, fill: seeded(1n), binds: () => true })
  try {
    assert.equal(collected(() => {}), null)
  } finally {
    uninstall()
  }
})

test('C10 a live process whose second link on a path is lost says so in development, and not in production (link-ends.6)', () => {
  // No server answers there: the open goes on without one, and the link waits for its picture.
  const app = `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
const f = await fero('orders', { hosts: ['127.0.0.1:9'], project: 'sources-test', connect: { wait: 100 } })
const drop = () => { f.data['o-1'].total.connect(() => {}) }
drop()
drop()
for (let i = 0; i < 2; i++) { await new Promise((ok) => setTimeout(ok, 0)); gc() }
await new Promise((ok) => setTimeout(ok, 0))
process.exit(0)
`
  for (const [is, want] of [[undefined, 1], ['test', 1], ['production', 0]] as const) {
    const { NODE_ENV: _, ...env } = process.env
    const run = spawnSync(process.execPath, ['--expose-gc', '--experimental-strip-types', '--no-warnings', '--input-type=module', '--eval', app], { encoding: 'utf8', env: is === undefined ? env : { ...env, NODE_ENV: is } })
    assert.equal(run.status, 0, run.stderr)
    assert.deepEqual(run.stderr.split('\n').filter((l) => l.includes('collected')), new Array<string>(want).fill('fero: another link on orders.o-1.total was collected while open, with no signal, until or parent; each of them still runs. End such a link with disconnect(), a signal or until.'), `NODE_ENV ${is}`)
  }
})
