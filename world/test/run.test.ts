// world/run.ts, the full-stack world's runner (server/DESIGN.md 2.1). With the Rust stand-in
// clients its seed lines are the Rust driver's, byte for byte, with and without readers, so its
// loop, its servers' main threads and the line over WASM make the driver's calls. With the
// TypeScript clients a seed is green and runs the same twice in one process, with other seeds
// between (TEST-02's A, B, A). A plant turns red at its monitor, and a command that would run a
// plant as a green gate is refused.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { offHits } from '../../client/src/rule.ts'
import { readArgs } from '../options.ts'
import { Red, Runner } from '../runner.ts'
import { lifeSeedOf } from '../endpoint.ts'
import { SEEDED, type ConfigName, ROOT, START, Sim, loadModule, modulePath, rustIndex } from '../wasm.ts'

const wasm = modulePath()
const module = loadModule(wasm)
const RUN = path.join(ROOT, 'world', 'run.ts')

/** The Rust driver's line of a seed, run whole in the module (`full_seed`). */
const driverLine = (config: ConfigName, seed: number, readers: boolean): string => {
  const sim = new Sim(module)
  sim.readers(readers)
  if (readers) sim.ringCap(1)
  const events = (sim.x as unknown as { full_seed(c: number, lo: number, hi: number): number }).full_seed(rustIndex(config), seed, 0)
  const c = (k: number): number => sim.count(k)
  return `${config} ${seed} ${events} ${sim.hash()} heal ${c(0)} crashes ${c(1)} cuts ${c(2)} lost ${c(3)} gains ${c(4)}`
}

/**
 * The command run in a process of its own. A red seed's trace goes to a folder of the system's
 * temporary folder, not the repo's target/world/: the tests make no trace folder of their own.
 */
const cli = (args: string[], env: Record<string, string> = {}): { code: number | null, out: string, err: string } => {
  const keep = mkdtempSync(path.join(os.tmpdir(), 'fero-run-test-'))
  try {
    const r = spawnSync(process.execPath, [RUN, ...args, '--keep', keep], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '', ...env } })
    return { code: r.status, out: r.stdout, err: r.stderr }
  } finally {
    rmSync(keep, { recursive: true, force: true })
  }
}

test('a batch a kernel thread had applied for a reader before the main thread ended it may still come', async () => {
  // Server 0's deriver stops and ends its readers. The thread its source's group 1 runs on had
  // applied a batch for one since its last gather, so the next take gives it.
  const r = new Runner(module, readArgs(['--threads', 'shared2'], {}))
  try {
    await r.load()
    assert.match(await r.seed('cut-one', 28), /^cut-one 28 /)
  } finally {
    r.close()
  }
})

test('base seed 307: the heal still writes until a client write is done', async () => {
  const r = new Runner(module, readArgs([], {}))
  try {
    await r.load()
    // Red before: no client write was told done before the heal, so none was handed to finish.
    await r.seed('base', 307)
    assert.ok(r.counts.tally.done > 0)
  } finally {
    r.close()
  }
})

test('base seed 2: a write told done while client 0\'s whole link has no picture yet reads no cursor of it', async () => {
  // Red before: a read held the row before the whole link's first picture, and M-ryw read that
  // link's cursor, which is not-ready then (client DESIGN 5.1).
  const r = new Runner(module, readArgs([], {}))
  try {
    await r.load()
    await r.seed('base', 2)
  } finally {
    r.close()
  }
})

test('base seed 166 under group: a learner\'s answer on a member link gone since counts as answering now', async () => {
  // The 1,000-seed reading: server 0's thread of group 1 took peer 2's APPENDED at tick 228 from a
  // part of a frame whose link had gone, and promoted it at 229; `promote-now` read only frames of
  // links still up, so it last heard peer 2 at 206 and called the promotion early.
  const r = new Runner(module, readArgs(['--threads', 'group'], {}))
  try {
    await r.load()
    await r.seed('base', 166)
  } finally {
    r.close()
  }
})

test('methods seed 643 under shared2: an answer to a restarted leader\'s last life raises no learner\'s match', async () => {
  // Red before: server 2 restarted, stood at once as group 1's only voter in term 3 and wrote its
  // own entry at index 10; at tick 79 it stepped peer 2's answers to its last life's appends, up
  // to that life's entry 10, and promoted peer 2, which did not hold the commit (`promote-now`).
  const r = new Runner(module, readArgs(['--threads', 'shared2'], {}))
  try {
    await r.load()
    await r.seed('methods', 643)
  } finally {
    r.close()
  }
})

test('lapse seed 3: the heal waits for client 0\'s owed stop', async () => {
  // Red before: the world settled while client 0's stop was still owed, and client 0 never
  // stopped.
  const r = new Runner(module, readArgs([], {}))
  try {
    await r.load()
    await r.seed('lapse', 3)
    assert.equal(r.counts.lease.stopped, 1)
  } finally {
    r.close()
  }
})

test('churn seed 768 under group: a take made ahead that lets a row go pays the turn it wakes', async () => {
  const r = new Runner(module, readArgs(['--threads', 'group'], {}))
  try {
    await r.load()
    // Red before: server 0's thread 4 took two `APPEND`s at tick 131. The first woke the main thread
    // and its take was made ahead; the second woke it again, its group owing a notice, while that
    // take waited for form 25. The row was removed before the next take made ahead, which let it go
    // and gave no item (spec/SURFACE.md 5.15), and the world counted rows let go only inside the
    // take's call, so it judged that take's turn woken to nothing.
    await r.seed('churn', 768)
  } finally {
    r.close()
  }
})

test('short seed 40: client 0\'s stop does not take a session whose register was refused disk-full', async () => {
  // A low `#sessions` refused its first register `disk-full`; the stop must not take that session,
  // which has no lease to lapse (spec/HEAL.md 5.1).
  const r = new Runner(module, readArgs([], {}))
  try {
    await r.load()
    await r.seed('short', 40)
    assert.equal(r.counts.lease.stopped, 1)
    assert.ok((r.counts.refused[71] ?? 0) > 0, 'a write refused disk-full')
  } finally {
    r.close()
  }
})

test('base seed 96: a stop on a session whose register ended unknown begins, its line the kept one', async () => {
  // Its register's last copy was answered `unknown` at tick 64, so it may have committed: the stop
  // takes the session at tick 631, once its next lease write is told `done` (spec/HEAL.md 5.1).
  const r = new Runner(module, readArgs([], {}))
  try {
    await r.load()
    const kept = readFileSync(path.join(ROOT, 'world', 'sweep', 'base.txt'), 'utf8').split('\n')[95]
    assert.equal(await r.seed('base', 96), kept)
    assert.equal(r.counts.lease.stopped, 1)
  } finally {
    r.close()
  }
})

test('crash seed 5: points are reached across crashes, and a read state of another life is no input', async () => {
  // Points are numbered from 1 in each life and the network carries Raft's messages across a crash,
  // so an answer to the last life's point 1 could reach this life's. Each read index's context
  // carries its life, and another life's is dropped. Node's own Raft drops it (the raft-door
  // table's D24), so no count of the world's sees it, and count 10 stays 0.
  const r = new Runner(module, readArgs([], {}))
  try {
    await r.load()
    await r.seed('crash', 5)
    assert.equal(r.sim.count(10), 0, 'no Raft drive of the world\'s')
    assert.ok(r.sim.count(8) > 0, `${r.sim.count(8)} points reached`)
  } finally {
    r.close()
  }
})

test('solo seeds 68 and 174 with the Rust stand-in: a life the heal starts gets its turn, and its open resolves', async () => {
  const r = new Runner(module, readArgs(['--clients', 'rust'], {}))
  try {
    await r.load()
    for (const seed of [68, 174]) {
      // Red before (server/DESIGN.md 2.1, "No turn owed at the end"): the heal restarted server 0 and ended in that tick, before the turn that
      // takes its kind 10 item, so `the open of orders never resolved by the end`. On these
      // two seeds the restarted life is owed its turn at the heal's
      // start (crates/sim/tests/full_world.rs), and the heal also waits for its
      // copy to lead.
      const line = await r.seed('solo', seed)
      assert.equal(line, driverLine('solo', seed, false), `solo seed ${seed}`)
    }
  } finally {
    r.close()
  }
})

test('with the Rust stand-in, each seed line is the Rust driver\'s, with and without readers', async () => {
  for (const readers of [false, true]) {
    const r = new Runner(module, readArgs(['--clients', 'rust', ...(readers ? ['--readers'] : [])], {}))
    try {
      for (const config of SEEDED) {
        for (const seed of [1, 2, 3]) assert.equal(await r.seed(config, seed), driverLine(config, seed, readers), `${config} seed ${seed}`)
      }
    } finally {
      r.close()
    }
  }
})

test('with the TypeScript clients, seeds are green and run the same with others between', async () => {
  const r = new Runner(module, readArgs([], {}))
  try {
    await r.load()
    const first = await r.seed('base', 1)
    assert.match(first, /^base 1 \d+ [0-9a-f]{16} heal \d+ crashes \d+ cuts \d+ lost \d+ gains \d+$/)
    const solo = await r.seed('solo', 1)
    await r.seed('base', 2)
    assert.equal(await r.seed('base', 1), first)
    assert.equal(await r.seed('solo', 1), solo)
    // Writes were made and answered, and client 1 sent its six scripted frames on each base seed,
    // and the one of `endpoint.ts`'s Reuse beside them.
    assert.ok(r.counts.tally.done > 0)
    assert.equal(r.counts.scripted, 21)
    // The takes were read strictly: items and bytes were counted, and the kinds the world gives
    // without readers were seen (a local reader's batch, kind 1, comes with readers alone).
    assert.ok(r.counts.items > 0 && r.counts.takeBytes > 0)
    for (const kind of [3, 7, 10]) assert.ok((r.counts.kinds[kind] ?? 0) > 0, `no take item of kind ${kind}`)
    assert.equal(r.counts.kinds[1], 0)
    assert.equal(r.counts.kinds.reduce((a, b) => a + b, 0), r.counts.items)
  } finally {
    r.close()
  }
})

test('with readers, a local reader\'s batches are read in the takes (kind 1)', async () => {
  const r = new Runner(module, readArgs(['--readers'], {}))
  try {
    await r.load()
    await r.seed('base', 1)
    // Kind 11, a reader's end, is not given in these seeds: no reader is cut off or closed.
    for (const kind of [1, 3, 7, 10]) assert.ok((r.counts.kinds[kind] ?? 0) > 0, `no take item of kind ${kind}`)
  } finally {
    r.close()
  }
})

test('a red seed names its tick and its check, and the next seed runs on a fresh instance', async () => {
  const r = new Runner(module, readArgs(['--plant', 'base'], { RULE_OFF: 'links.2:rust' }))
  try {
    await r.load()
    r.plant(true)
    await assert.rejects(r.seed('base', 1), (e: unknown) => e instanceof Red && /^(after )?tick \d+$/.test(e.tick) && e.message.startsWith('monitor: world: '))
    r.plant(false)
    assert.match(await r.seed('base', 1), /^base 1 /)
  } finally {
    r.close()
  }
})

test('a plant\'s TypeScript half: its marker is reached with the plant on, and plant(false) switches it back on', async () => {
  const r = new Runner(module, readArgs(['--plant', 'base'], { RULE_OFF: 'subscribe.15:ts' }))
  try {
    await r.load()
    // The seed may stay green or turn red; either way the marker was reached.
    const run = async (): Promise<void> => {
      try {
        await r.seed('base', 1)
      } catch (e) {
        if (!(e instanceof Red)) throw e
      }
    }
    r.plant(true)
    await run()
    const hits = offHits()
    assert.ok(hits > 0, 'the plant\'s TypeScript marker was never reached')
    r.plant(false)
    await run()
    assert.equal(offHits(), hits, 'the marker was reached with the plant off')
  } finally {
    r.close()
  }
})

test('a life\'s seed is sim\'s mix of the run\'s seed, the endpoint and the life', () => {
  const sim = new Sim(module)
  sim.begin('base', 5n)
  const s = sim.step()
  assert.equal(s.kind, START)
  assert.equal(sim.lifeSeed(s.at), lifeSeedOf(5n, s.at, sim.life(s.at)))
})

test('the command: a plant red at its monitor, one that stays green, and the refusals', () => {
  let r = cli(['--plant', 'base', '--seeds', '1..2'], { RULE_OFF: 'links.2:rust' })
  assert.equal(r.code, 0, r.out + r.err)
  assert.match(r.out, /^ok plant links\.2: red on base seed 1, monitor: world: /m)
  // `solo` has one server, so no copy is ever forwarded: N4 off stays green there. (Not
  // `subscribe.6`: the whole link on `orders` catches it.)
  r = cli(['--plant', 'solo', '--seeds', '1..1'], { RULE_OFF: 'client-sessions.14:rust' })
  assert.equal(r.code, 1, r.out + r.err)
  assert.match(r.out, /^FAIL plant client-sessions\.14: no seed of 1 red$/m)
  r = cli(['--config', 'solo', '--seeds', '1..1'], { RULE_OFF: 'links.2' })
  assert.equal(r.code, 2)
  assert.match(r.err, /RULE_OFF goes with --plant/)
  r = cli(['--plant', 'base'], { RULE_OFF: 'no-such.1' })
  assert.equal(r.code, 2)
  assert.match(r.err, /no-such\.1, which spec\/ledger\.json does not hold/)
  assert.equal(cli(['--plant', 'base']).code, 2)
  assert.equal(cli(['--seeds', '3..1']).code, 2)
  assert.equal(cli(['--clients', 'go']).code, 2)
})

test('readArgs: the defaults, a shard and RULE_OFF\'s halves', () => {
  const o = readArgs(['--config', 'solo', '--seeds', '4..9', '--shard', '1/3'], {})
  assert.deepEqual([o.configs, o.from, o.to, o.shard, o.clients], [['solo'], 4, 9, { i: 1, n: 3 }, 'typescript'])
  assert.deepEqual(readArgs(['--plant', 'base'], { RULE_OFF: 'links.5:ts' }).off, { id: 'links.5', rust: false, ts: true })
  assert.deepEqual(readArgs(['--plant', 'base'], { RULE_OFF: 'links.5' }).off, { id: 'links.5', rust: true, ts: true })
  const p = readArgs(['--plant', 'solo'], { RULE_OFF: 'links.5:rust' })
  assert.deepEqual([p.configs, p.from, p.to, p.off], [['solo'], 1, 20, { id: 'links.5', rust: true, ts: false }])
})

test('still: the sets are made and answered, and a run too short for them is red', async () => {
  const r = new Runner(module, readArgs(['--config', 'still', '--sets', '50', '--rows', '5', '--bytes', '30'], {}))
  try {
    await r.load()
    assert.match(await r.seed('still', 1), /^still 1 /)
  } finally {
    r.close()
  }
  const short = new Runner(module, readArgs(['--config', 'still', '--sets', '50000', '--rows', '2', '--bytes', '30'], {}))
  try {
    await short.load()
    await assert.rejects(() => short.seed('still', 1), /monitor: still: made \d+ of 50000 sets/)
  } finally {
    short.close()
  }
})
