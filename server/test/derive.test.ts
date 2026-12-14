// R4a (server/derive/DESIGN.md 6.4): `derive()` on a server's main thread, on the scripted line.
// The seams it finds there: the source's id from kind 10, fresh sub numbers and a close for call
// 3, R2's reads over call 6 in forms 1, 3 and 5, a wait for the next take, a listen on
// `#groups` while a deriver runs, and a tick at each step's end. The deriver's lives themselves
// are R3's (loop.test.ts); the world runs them whole from R4b.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import { Main, useMain } from '../main.ts'
import { BATCH, ENDED, OPENED } from '../items.ts'
import { type Script, batch, ended, opened, scripted, settle, take } from './stub.ts'
import { type ReadQuery } from '../line.ts'
import { Client } from '../../client/src/client.ts'
import { FeroError } from '../../client/src/error.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { putPosition } from '../../client/src/codec/version.ts'
import { putSteps, readSteps } from '../../client/src/codec/change.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { END, MESSAGE_HEAD } from '../../client/src/codec/frame.ts'
import { ENDED as END_ENDED, LOG, WHOLE, putSub, readEnd } from '../../client/src/codec/flow.ts'
import { GROUPS } from '../../client/src/write.ts'
import { localOf, readMarks, readOne, readPass } from '../derive/local.ts'
import { derive } from '../derive/index.ts'
import { namePart } from '../derive/issue.ts'

/** A world, a scripted line and a main thread of three voters with its client, around `fn`. */
const withMain = async (fn: (line: Script, m: Main, said: string[]) => Promise<void>, client = true): Promise<void> => {
  const { line, done } = scripted()
  const said: string[] = []
  const m = new Main({
    founding: { voters: 3 },
    print: () => {},
    say: (s) => { said.push(s) },
    ...(client ? { client: (o) => new Client({ ...o, project: 'shop' }) } : {}),
  })
  useMain(m)
  try {
    await fn(line, m, said)
  } finally {
    useMain(null)
    done()
  }
}

/** A server handle of `name`, opened as resource `number` and resolved. */
const handle = async (line: Script, m: Main, name: string, number: number): Promise<ServerOpened> => {
  const p = fero(name, { server: true })
  line.takes.push(take([OPENED, opened(number)]))
  m.turn()
  return await p as ServerOpened
}

/** One row as form 1 gives it: 1, its row number, its version and its value. */
const row = (w: Writer, n: number, seq: number, value: unknown): void => {
  w.u8(1)
  w.varint(n)
  putPosition(w, 0, seq)
  putValue(w, value)
}

/** A row key's bytes. */
const keyOf = (...steps: string[]): Uint8Array => {
  const w = new Writer(32)
  putSteps(w, steps)
  return w.copy()
}

/** A SUB message of a local reader, `sub` on group 0 of `id`. */
const subOf = (sub: number, id: Uint8Array): Uint8Array => {
  const w = new Writer(64)
  putSub(w, { sub, resource: id, selector: WHOLE, mode: LOG, group: 0, cursor: [{ slot: 1, at: { epoch: 0, seq: 0 } }], key: null })
  return w.copy()
}

test('call 6\'s forms read strictly: marks to the end, one row or none, a pass\'s rows with their keys and its cursor (pick 4)', () => {
  const w = new Writer(64)
  w.u16(7); w.u64(1n << 63n | 5n); w.varintBig(3n * 256n + 255n)
  w.u16(4095); w.u64(1n << 63n | 9n); w.varintBig(1n << 60n)
  assert.deepEqual(readMarks(w.copy()), [
    { slot: 7, stream: 1n << 63n | 5n, mark: 3n * 256n + 255n },
    { slot: 4095, stream: 1n << 63n | 9n, mark: 1n << 60n },
  ])
  assert.deepEqual(readMarks(new Uint8Array(0)), [])
  assert.throws(() => readMarks(Uint8Array.of(0, 7, 1)), 'a stream cut short')
  const one = new Writer(64)
  row(one, 12, 4, { slot: 9 })
  assert.deepEqual(readOne(one.copy()), { version: { epoch: 0, seq: 4 }, value: { slot: 9 } })
  assert.equal(readOne(Uint8Array.of(0)), null)
  assert.throws(() => readOne(Uint8Array.of(2)))
  assert.throws(() => readOne(Uint8Array.of(0, 0)), 'two answers for one key')
  const pass = new Writer(64)
  putSteps(pass, ['p', 'j:1:2'])
  row(pass, 3, 1, { s: 1 })
  putSteps(pass, ['p', 'j:1:9'])
  row(pass, 4, 2, { s: 1 })
  pass.varint(17)
  const got = readPass(pass.copy())
  assert.deepEqual(got.rows.map((x) => [x.key, x.row.value]), [[['p', 'j:1:2'], { s: 1 }], [['p', 'j:1:9'], { s: 1 }]])
  assert.equal(got.cursor, 17)
  assert.deepEqual(readPass(Uint8Array.of(0)), { rows: [], cursor: 0 })
})

test('Local reads marks on the target, a row by key and a partition pass after pass on #groups; a read past its room throws (pick 4)', async () => {
  await withMain(async (line, m) => {
    await handle(line, m, 'totals', 1)
    m.system(GROUPS)
    const passes: number[] = []
    line.answer = (res: number, q: ReadQuery): Uint8Array => {
      const w = new Writer(128)
      if (q.form === 'marks') { w.u16(3); w.u64(1n << 63n); w.varintBig(256n) }
      if (q.form === 'key') row(w, 1, 2, { slot: 3 })
      if (q.form === 'pass') {
        passes.push(q.cursor)
        putSteps(w, ['part', `j:${q.cursor}:1`])
        row(w, 1, 1, { n: q.cursor })
        w.varint(q.cursor < 2 ? q.cursor + 1 : 0)
      }
      assert.equal(res, q.form === 'marks' ? 1 : 2, 'marks on the target, rows on #groups')
      return w.copy()
    }
    const l = localOf(m, 'totals', GROUPS)
    assert.deepEqual([...l.marks(5n)], [{ slot: 3, stream: 1n << 63n, mark: 256n }])
    assert.deepEqual(l.row('part', 'home'), { version: { epoch: 0, seq: 2 }, value: { slot: 3 } })
    assert.deepEqual([...l.rows('part')], [['j:0:1', { n: 0 }], ['j:1:1', { n: 1 }], ['j:2:1', { n: 2 }]])
    assert.deepEqual(passes, [0, 1, 2], 'pass after pass until the cursor is 0')
    const reads = line.calls.filter((c) => c.call === 'read').map((c) => c.q)
    assert.deepEqual(reads[0], { form: 'marks', name: 5 })
    assert.equal(reads[1]?.form, 'key')
    assert.deepEqual(readSteps(new Reader((reads[1] as { keys: readonly Uint8Array[] }).keys[0] as Uint8Array)), ['part', 'home'])
    assert.deepEqual(readSteps(new Reader((reads[2] as { partition: Uint8Array }).partition)), ['part'])
    // Node gives 0 for a read past its room.
    line.answer = () => new Uint8Array(2 << 20)
    assert.throws(() => l.row('part', 'home'), /past its room/)
    assert.throws(() => [...l.rows('part')], /past its room/)
    // A pass that names another partition's row is refused.
    line.answer = () => { const w = new Writer(64); putSteps(w, ['other', 'j:1:1']); row(w, 1, 1, 1); w.varint(0); return w.copy() }
    assert.throws(() => [...l.rows('part')], /gave the key/)
  })
})

test('the main thread keeps each id, gives fresh sub numbers, closes a reader with END ended and drops what still names it (picks 2, 3)', async () => {
  await withMain(async (line, m) => {
    await handle(line, m, 'orders', 1)
    assert.deepEqual(m.idOf('orders'), Uint8Array.from({ length: 16 }, (_, k) => k + 1), 'kind 10\'s id')
    assert.equal(m.idOf('totals'), undefined)
    assert.equal(m.fresh(), 1)
    const id = m.idOf('orders') as Uint8Array
    let batches = 0
    let ends = 0
    m.sub(subOf(4, id), { batch: () => { batches++ }, end: () => { ends++ } })
    assert.equal(m.fresh(), 5, 'one above the highest made')
    m.unsub(4)
    const last = line.calls[line.calls.length - 1] as { call: 'sub', body: Uint8Array }
    assert.equal(last.call, 'sub')
    assert.equal(last.body[0], END)
    assert.deepEqual(readEnd(last.body.subarray(MESSAGE_HEAD)), { sub: 4, code: END_ENDED, where: null, earliest: null })
    line.takes.push(take([BATCH, batch(4, 0, 1)], [ENDED, ended(4, 142)]))
    m.turn()
    assert.deepEqual([batches, ends], [0, 0], 'dropped')
    assert.throws(() => m.sub(subOf(4, id), { batch: () => {}, end: () => {} }), /closed/)
    m.unsub(9)
    assert.equal(line.calls.filter((c) => c.call === 'sub').length, 2, 'a sub never made sends nothing')
  })
})

test('the next take settles at the end of a turn whose takes gave bytes; each finish() ticks with the step\'s time (picks 2, 4)', async () => {
  await withMain(async (line, m) => {
    let taken = false
    void m.nextTake().then(() => { taken = true })
    m.turn()
    await settle()
    assert.equal(taken, false, 'a turn that took nothing')
    m.system('x')
    line.takes.push(take([OPENED, opened(m.number('x') ?? 0)]))
    m.turn()
    await settle()
    assert.equal(taken, true)
    const ticks: number[] = []
    const off = m.ticker((now) => { ticks.push(now) })
    m.finish()
    off()
    m.finish()
    assert.deepEqual(ticks, [1_700_000_000_000])
  })
})

test('derive() refuses what is not a server handle, and a life with no client; it opens #groups and listens there while it runs (picks 2, 5)', async () => {
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    const fn = (): void => undefined
    for (const [s, t] of [[orders, {}], [{}, totals], [orders, { name: 'totals' }]] as const) {
      assert.throws(() => derive(s, t, fn), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg')
    }
    assert.throws(() => derive(orders, totals, fn, { from: 'latest' }), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg')
    assert.equal(line.calls.filter((c) => c.call === 'open' && c.name === GROUPS).length, 0, 'nothing opened for a refusal')
    const run = derive(orders, totals, fn, { name: 'by-day' })
    const groups = m.number(GROUPS)
    assert.ok(groups !== undefined, '#groups opened')
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen'), [{ call: 'listen', res: groups, on: true, fields: null }])
    await settle()
    const marks = line.calls.find((c) => c.call === 'read')
    assert.deepEqual(marks, { call: 'read', res: 2, q: { form: 'marks', name: Number(namePart('by-day')) } }, 'the start reads the target\'s marks')
    // A second deriver: one listen.
    const two = derive(orders, totals, fn, { name: 'other' })
    assert.equal(line.calls.filter((c) => c.call === 'listen').length, 1)
    await run.stop()
    await settle()
    assert.equal(line.calls.filter((c) => c.call === 'listen').length, 1, 'still one deriver runs')
    await two.stop()
    await settle()
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen').at(-1), { call: 'listen', res: groups, on: false, fields: null })
  })
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    assert.throws(() => derive(orders, totals, () => undefined), (e: unknown) => e instanceof FeroError && e.code === 'config')
  }, false)
  assert.throws(() => derive({ name: 'a', set: () => {}, remove: () => {}, destroy: () => {} }, { name: 'b', set: () => {}, remove: () => {}, destroy: () => {} }, () => undefined), (e: unknown) => e instanceof FeroError && e.code === 'config', 'no main thread')
})
