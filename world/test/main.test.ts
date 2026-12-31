// The servers' main threads in the world (server/DESIGN.md 2.10): each life runs the product's
// turn and open, its takes are read again by the world's own reader, and the counted pins hold
// on every seed. Each plant of the main thread's rules turns red at its row's monitor (4.2): J5, J6, J8, J10, J13,
// J9 with readers, N7 at `turn`, and J11 at `same-bytes`. A server life's own writes cross the
// line on `base`, and J7 turns red at `open`.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import path from 'node:path'
import { readArgs } from '../options.ts'
import { Red, Runner } from '../runner.ts'
import { MORE } from '../items.ts'
import { type ConfigName, ROOT, loadModule, modulePath } from '../wasm.ts'

const wasm = modulePath()
const module = loadModule(wasm)

test('the main threads take until empty a turn, hand in only own asks, and read every take strictly', async () => {
  const r = new Runner(module, readArgs(['--readers'], {}))
  try {
    await r.load()
    await r.seed('solo', 1)
    // A client's plain write makes no crossing: on solo no server writes, so no hand-in and no
    // call or answer item.
    assert.equal(r.counts.handIns, 0)
    assert.equal((r.counts.kinds[2] ?? 0) + (r.counts.kinds[9] ?? 0), 0)
    await r.seed('base', 1)
    const c = r.counts
    assert.ok(c.turns > 0)
    // Each turn that woke takes until a take ends without kind 13 (SHAPES 10.3): one take, and
    // one more after each take that ended with kind 13; a turn that only fell due, a ticker's
    // (the fresh points on base), takes nothing.
    const more = c.kinds[MORE] ?? 0
    assert.equal(c.takes, c.turns - c.dueTurns + more, `${c.takes} takes in ${c.turns} turns, ${c.dueTurns} only due, ${more} kind 13 items`)
    assert.ok(c.dueTurns < c.turns, `${c.dueTurns} of ${c.turns} turns only due`)
    // On base each life's own writes cross: hand-ins of own asks, and kind 9 items answering
    // them (node-asks holds each to one), and no call item.
    assert.ok(c.handIns > 0 && (c.kinds[9] ?? 0) > 0, `${c.handIns} hand-ins, ${c.kinds[9] ?? 0} kind 9 items`)
    assert.equal(c.kinds[2] ?? 0, 0)
    // Each life's two own writes told done went to finish.
    assert.ok(c.ownDone >= 2, `${c.ownDone} own writes done`)
    // Each reader's first batch in a life threw: one fault line each, and the turn went on.
    assert.ok(c.faults > 0)
  } finally {
    r.close()
  }
})

/** A plant's first red, in this process, on five seeds of `config` from `first`. */
const plantRed = async (off: string, config: ConfigName, more: string[] = [], first = 1): Promise<string> => {
  const r = new Runner(module, readArgs(['--plant', config, ...more], { RULE_OFF: off }))
  try {
    await r.load()
    for (let seed = first; seed < first + 5; seed++) {
      r.plant(true)
      try {
        await r.seed(config, seed)
      } catch (e) {
        if (e instanceof Red) return e.message
        throw e
      }
    }
    return 'green'
  } finally {
    r.plant(false)
    r.close()
  }
}

test('each plant of the main thread\'s rules turns red at its row\'s monitor', async () => {
  assert.match(await plantRed('open.1:ts', 'base'), /^monitor: open: server \d: orders refused: /)
  assert.match(await plantRed('open.2:ts', 'base'), /^monitor: open: server \d: orders resolved before the world read kind 10/)
  assert.match(await plantRed('open.8:ts', 'solo'), /^monitor: open: server 0: orders refused: fero: config \(refused\): listen asks for 3 voters, and this world has 1/)
  assert.match(await plantRed('world.1:ts', 'base'), /^monitor: world: server \d opened nowhere, a name the world does not bind/)
  assert.match(await plantRed('main-wake.1:ts', 'base'), /^monitor: turn: server \d took with no wake/)
  assert.match(await plantRed('fault.1:ts', 'base', ['--readers']), /^monitor: turn: server \d's turn threw: /)
  // Under several threads a thread gathers as it wakes (spec/ROWSTORE.md part 2), so a second wake
  // for an item already taken needs a step that holds what a gather leaves: base seed 13 is the first.
  assert.match(await plantRed('main-wake.1:rust', 'base', [], 13), /^monitor: turn: server \d woke to nothing/)
})

test('J7 (open.6) off turns base red at open: a write in flight at close() goes on', async () => {
  assert.match(await plantRed('open.6:ts', 'base'), /^monitor: open: server \d life \d+: its own write to srv\dx ended done, not closed/)
})

test('world.2 off: a planted seed gives two lines, and same-bytes is red', () => {
  const r = spawnSync(process.execPath, [path.join(ROOT, 'world', 'run.ts'), '--plant', 'base', '--seeds', '1..1'],
    { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: 'world.2:ts' } })
  assert.equal(r.status, 0, r.stdout + r.stderr)
  assert.match(r.stdout, /^ok plant world\.2: red on base seed 1, monitor: same-bytes: the seed gave two lines: /m)
})
