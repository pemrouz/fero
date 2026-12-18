// The live shell's stepping (server/shell.ts, stepper(); spec/SHELL.md 2.8, "As built at H8",
// pick 12, and "H8's review fixes", plant E), with a macrotask queue of the test's own, so the
// order is held exactly: one step at a time, a step's finish() one macrotask after its turn,
// and a wake or a want that comes during a step taken by a step at that step's finish.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { stepper, watchSteps, type Steps } from '../shell.ts'

/** A Main that writes down what it was asked, and a queue of macrotasks run one at a time. */
const rig = (): { log: string[], m: Steps, queue: (() => void)[], soon: (fn: () => void) => void, next: () => void, drain: () => void } => {
  const log: string[] = []
  const queue: (() => void)[] = []
  const next = (): void => {
    const f = queue.shift()
    assert.ok(f !== undefined, 'a macrotask to run')
    f()
  }
  return {
    log,
    m: { begin: () => { log.push('begin') }, turn: () => { log.push('turn') }, finish: () => { log.push('finish') } },
    queue,
    soon: (fn) => { queue.push(fn) },
    next,
    drain: () => { for (let i = 0; queue.length > 0; i++) { assert.ok(i < 100, 'the queue ends'); next() } },
  }
}

test('a wake steps with a turn, and its finish comes one macrotask later', () => {
  const r = rig()
  const s = stepper(r.soon)
  s.run(r.m)
  s.wake()
  assert.deepEqual(r.log, ['begin', 'turn'])
  s.wake()
  assert.deepEqual(r.log, ['begin', 'turn'], 'one step at a time')
  r.drain()
  assert.deepEqual(r.log, ['begin', 'turn', 'finish', 'begin', 'turn', 'finish'], 'the wake during the step is taken at its finish')
})

test('a want that comes during a step, after an earlier want\'s macrotask ran in it, is taken at the step\'s finish', () => {
  const r = rig()
  const s = stepper(r.soon)
  s.run(r.m)
  s.want() // an own write outside a step: its macrotask is queued
  s.wake() // a wake comes first: a step with a turn runs, and takes that want
  s.want() // app code reacting to the turn writes again: the earlier macrotask is still queued, so none is added
  assert.equal(r.queue.length, 2)
  r.next() // the earlier want's macrotask runs while the step is busy: no step
  assert.deepEqual(r.log, ['begin', 'turn'])
  r.next() // the step's finish: the want that came during it is taken now
  assert.deepEqual(r.log, ['begin', 'turn', 'finish', 'begin'], 'a step at the finish, for the want')
  r.drain()
  assert.deepEqual(r.log, ['begin', 'turn', 'finish', 'begin', 'finish'])
})

test('a want outside any step steps once, soon; a stop ends the stepping', () => {
  const r = rig()
  const s = stepper(r.soon)
  s.run(r.m)
  s.want()
  s.want()
  assert.equal(r.queue.length, 1, 'one macrotask for wants that come together')
  r.drain()
  assert.deepEqual(r.log, ['begin', 'finish'])
  s.wake()
  s.stop()
  r.drain()
  s.wake()
  s.step()
  assert.deepEqual(r.log, ['begin', 'finish', 'begin', 'turn'], 'no finish and no step after the stop')
})

test('before run(), a wake waits for the first step', () => {
  const r = rig()
  const s = stepper(r.soon)
  s.wake()
  assert.deepEqual(r.log, [])
  s.run(r.m)
  s.step()
  assert.deepEqual(r.log, ['begin', 'turn'], 'the start\'s own step takes the wake that came before it')
  r.drain()
})

test('a watcher sees each step start, with whether it turns, before begin(), and end after finish()', () => {
  const r = rig()
  const s = stepper(r.soon)
  s.run(r.m)
  watchSteps({ start: (turns) => { r.log.push(turns ? 'start turn' : 'start') }, end: () => { r.log.push('end') } })
  try {
    s.wake()
    s.want()
    r.drain()
    assert.deepEqual(r.log, ['start turn', 'begin', 'turn', 'finish', 'end', 'start', 'begin', 'finish', 'end'])
    watchSteps(null)
    s.step()
    r.drain()
    assert.deepEqual(r.log.slice(9), ['begin', 'finish'], 'no watcher after null')
  } finally {
    watchSteps(null)
  }
})
