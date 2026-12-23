// Writes under a selection, against the scripted server (client DESIGN 2.3, "The handle and the
// answer"): a write's `done` waits for the selection that holds its row. Each test goes red on
// the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { BAD_CURSOR } from '../src/codec/code.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { versionText } from '../src/codec/version.ts'
import { EPOCH_MS, settle, settled } from './script.ts'
import { K, J, X, slot, NONE, start, go, whole, change } from './reading.ts'


test('a write under a selection resolves once the selection has its version, and shows then (subscribe.25, .26; write-surface.10)', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  s.auto.deltas = false
  let shown: unknown = 'not yet'
  const w = f.set([K], { n: 1 })
  w.then(() => { shown = h.value[K] })
  await settle()
  assert.ok(s.kind('write').at(-1)!.answered, 'its done came')
  assert.equal(await settled(w), false, 'it waits for the selection')
  assert.equal(h.value[K], undefined, 'no optimistic copy')
  s.deltaOf(whole(s, 0), [s.book().batches.at(-1)!])
  await go(s)
  assert.equal((await w).version, versionText(0, 1))
  assert.deepEqual(shown, { n: 1 }, 'it shows when it resolves')
})


test('a write under a selection whose picture is still to come waits for it, for a whole and for a partition (subscribe.25)', async () => {
  for (const which of ['part', 'whole'] as const) {
    const { s, f } = await start()
    s.auto.subs = false
    const h = which === 'part' ? f.data[K].connect() : f.data.connect()
    await settle()
    const w = f.set([K], 1)
    await settle()
    assert.ok(s.kind('write').at(-1)!.answered, `${which}: its done came`)
    assert.equal(await settled(w), false, `${which}: it waits for the selection's picture`)
    for (const ss of s.subs) if (!ss.live) s.answer(ss)
    await go(s)
    assert.equal(await settled(w), true, `${which}: the picture holds it`)
    assert.equal(which === 'part' ? h.value : h.value[K], 1)
  }
})


test('a write whose record lands in a DELTA\'s first run resolves then, though a later run of that DELTA is a gap or a skipped record', async () => {
  for (const later of ['gap', 'skipped'] as const) {
    const { s, f } = await start()
    const h = f.data.connect()
    await h.ready
    s.auto.deltas = false
    const w = f.set([K], { n: 1 })
    await settle()
    assert.equal(await settled(w), false, `${later}: it waits for the selection`)
    // No answer to the SUB that follows: the write must resolve by the DELTA alone.
    s.auto.subs = false
    const w0 = whole(s, 0)
    const second: LogRecord = later === 'gap' ? change(J, 3, 'gap') : { seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }
    s.delta(w0.link, {
      sub: w0.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }, { slot: slot(J), at: { epoch: 0, seq: later === 'gap' ? 3 : 1 } }],
      runs: [{ timeStep: EPOCH_MS, records: [change(K, 1, { n: 1 })] }, { timeStep: 1, records: [second] }],
    })
    await go(s)
    assert.deepEqual(h.value[K], { n: 1 }, `${later}: the first run is in`)
    assert.equal(s.ends.length, 1, `${later}: the second run sends the subscription again`)
    assert.equal(await settled(w), true, `${later}: its version is in the store, so it resolves now`)
  }
})


test('a write resolves at its answer where no selection holds it, and when its holder ends first (subscribe.24)', async () => {
  const { s, f } = await start()
  s.auto.deltas = false
  await f.set([K], 1)
  const h = f.data.connect()
  await h.ready
  const w = f.set([K], 2)
  await settle()
  assert.equal(await settled(w), false)
  h.disconnect()
  await settle()
  assert.equal(await settled(w), true, 'its holder ended: its answer came, so it resolves')
  const p = f.data[X].connect()
  await p.ready
  const x = f.set([X], 3)
  const y = f.set([J], 4)
  await settle()
  assert.equal(await settled(x), false, 'a ready partition holds X')
  assert.equal(await settled(y), true, 'J is held by none')
})


test('a write in a group whose whole subscription stopped resolves at its answer: a stopped subscription holds nothing', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  const ack = f.set([K], { n: 2 })
  await settle()
  assert.ok(s.kind('write').at(-1)!.answered)
  assert.equal(await settled(ack), true, 'it waits for no place that never moves')
})
