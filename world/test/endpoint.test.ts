// world/endpoint.ts, a client endpoint of the full-stack world (server/DESIGN.md 2.1): a client
// that closes a link reaches the world through `finish`, and a step the world names for another
// endpoint throws.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { install, uninstall } from '../../client/src/world.ts'
import { useClient } from '../../client/src/index.ts'
import type { OpenOptions } from '../../client/src/types.ts'
import { Endpoint } from '../endpoint.ts'
import { History } from '../history.ts'
import { type ConfigName, CLIENT_TICK, START_MS, Sim, loadModule, modulePath } from '../wasm.ts'

const module = loadModule(modulePath())

/**
 * A seed's first client steps until it has dialed a link, then `run` with the endpoint and the
 * link; gives the world's closes it was told and its hash. One world is installed at a time.
 */
const world = <T>(run: (sim: Sim, e: Endpoint, link: number) => T): { out: T, closes: [number, number][], hash: string } => {
  const sim = new Sim(module)
  sim.begin('solo', 1n)
  let now = sim.now()
  let cur: Endpoint | null = null
  install({ now: () => now, fill: (b) => { if (cur === null) throw new Error('bytes drawn outside a step'); cur.fill(b) }, binds: () => true })
  try {
    const e = new Endpoint(sim, 'solo', 0, 1n, now, (p) => { cur = p }, new History())
    const closes: [number, number][] = []
    const close = sim.close.bind(sim)
    sim.close = (client, link): void => { closes.push([client, link]); close(client, link) }
    let link = -1
    const dial = sim.dial.bind(sim)
    sim.dial = (client, l, address): void => { link = l; dial(client, l, address) }
    for (let k = 0; k < 20 && link < 0; k++) {
      const s = sim.step()
      now = sim.now()
      if (s.kind === CLIENT_TICK) {
        cur = e
        e.step(s.kind, s.at, now, now - START_MS, false)
        e.finish()
        cur = null
      }
    }
    assert.ok(link >= 0, 'the client dialed no link')
    const out = run(sim, e, link)
    // The close is in the trace, which `finish` hashes.
    sim.finish()
    return { out, closes, hash: sim.hash() }
  } finally {
    uninstall()
  }
}

/** The client is fed a frame it cannot read; `end` is what ends the step. */
const badFrame = (e: Endpoint, link: number, end: (e: Endpoint) => void): string | null => {
  useClient(e.client)
  try {
    e.client.deliver(link, Uint8Array.of(0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff))
  } finally {
    useClient(null)
  }
  end(e)
  return e.fault
}

test('a client that closes a link: the close reaches the world, and the world takes it', () => {
  // The same world twice: one step drains with `finish`, the other drops the drain.
  const a = world((_, e, link) => badFrame(e, link, (x) => { x.finish() }))
  const b = world((_, e, link) => badFrame(e, link, (x) => { x.client.drain() }))
  assert.match(a.out ?? '', /^monitor: frames: client \d+ link \d+: /)
  assert.equal(a.closes.length, 1)
  assert.equal(a.closes[0]?.[0], 1)
  assert.deepEqual(b.closes, [])
  assert.notEqual(a.hash, b.hash, 'the world did not take the close')
})

test('a step the world names for another endpoint throws', () => {
  world((_, e) => {
    assert.throws(() => { e.step(CLIENT_TICK, e.at + 1, 0, 0, false) }, /a step of endpoint \d+ went to endpoint \d+/)
  })
})

test('each client of churn draws its linger.ms, 0 or the default, and no other configuration\'s does (client DESIGN 5.5)', () => {
  const sim = new Sim(module)
  const drawn = (config: ConfigName, index: number, seed: bigint): OpenOptions => {
    let cur: Endpoint | null = null
    install({ now: () => 0, fill: (b) => { cur?.fill(b) }, binds: () => true })
    try {
      return new Endpoint(sim, config, index, seed, 0, (p) => { cur = p }, new History()).app.keys
    } finally {
      uninstall()
    }
  }
  sim.begin('churn', 1n)
  const pairs = new Map<string, number>()
  for (let seed = 1n; seed <= 200n; seed++) {
    const both = [0, 1].map((k) => drawn('churn', k, seed))
    for (const o of both) assert.ok(o.linger === undefined || o.linger.ms === 0)
    const pair = both.map((o) => (o.linger === undefined ? 'default' : '0')).join(' ')
    pairs.set(pair, (pairs.get(pair) ?? 0) + 1)
  }
  // Each of the four pairs is a quarter of the seeds, give or take.
  assert.equal(pairs.size, 4)
  for (const [pair, n] of pairs) assert.ok(n >= 30 && n <= 70, `${pair}: ${n} of 200 seeds`)
  assert.deepEqual(drawn('churn', 0, 7n), drawn('churn', 0, 7n), 'the seed\'s own')
  for (const config of ['base', 'short'] as const) for (let seed = 1n; seed <= 20n; seed++) assert.deepEqual(drawn(config, 0, seed), {})
})
