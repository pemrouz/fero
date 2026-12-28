// server/derive/DESIGN.md 1.2: `derive()` on a server's main thread, on the scripted line.
// The seams it finds there: the source's id from kind 10, fresh sub numbers and a close for call
// 3, the marks' reads over call 6 in forms 1, 3 and 5, a wait for the next take (no listen: a notice
// wakes the main thread anyway), and a tick at each step's start. The deriver's lives themselves
// are loop.test.ts's; the world runs them whole.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import { SUB_BASE, Main, useMain } from '../main.ts'
import { ANSWERS, BATCH, ENDED, NOTICES, OPENED } from '../items.ts'
import { answer, answerItem, aroundMain, batch, ended, notices, opened, scripted, settle, take, type Script } from './stub.ts'
import { type ReadQuery } from '../line.ts'
import { Client } from '../../client/src/client.ts'
import { FeroError } from '../../client/src/error.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { putPosition } from '../../client/src/codec/version.ts'
import { putSteps, readSteps, type Step } from '../../client/src/codec/change.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { END, MESSAGE_HEAD } from '../../client/src/codec/frame.ts'
import { LOG, WHOLE, putSub, readEnd, readSub } from '../../client/src/codec/flow.ts'
import { putBatch } from '../../client/src/codec/batch.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { DONE, END_CODE } from '../../client/src/codec/code.ts'
import { layout } from '../../client/test/script.ts'
import { type Entry } from '../derive/derive.ts'
import { GROUPS } from '../../client/src/key.ts'
import { localOf, readMarks, readOne, readPass } from '../derive/local.ts'
import { derive } from '../derive/index.ts'
import { namePart } from '../derive/issue.ts'

/** A main thread with its client, around `fn`, and the lines it said. */
const withMain = (fn: (line: Script, m: Main, said: string[]) => Promise<void>, client = true): Promise<void> => {
  const said: string[] = []
  return aroundMain({
    say: (s) => { said.push(s) },
    ...(client ? { client: (o) => new Client({ ...o, project: 'shop', lease: false }) } : {}),
  }, (line, m) => fn(line, m, said))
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

/** One row as form 3 gives it: 1, its key, its row number, its version and its value. */
const passRow = (w: Writer, key: readonly Step[], n: number, seq: number, value: unknown): void => {
  w.u8(1)
  putSteps(w, key)
  w.varint(n)
  putPosition(w, 0, seq)
  putValue(w, value)
}

/** A pass's end: 0, then the cursor to go on from. */
const passEnd = (w: Writer, cursor: number): void => {
  w.u8(0)
  w.varint(cursor)
}

/** A SUB message of a local reader, `sub` on group 0 of `id`. */
const subOf = (sub: number, id: Uint8Array): Uint8Array => {
  const w = new Writer(64)
  putSub(w, { sub, resource: id, selector: WHOLE, mode: LOG, group: 0, cursor: [{ slot: 1, at: { epoch: 0, seq: 0 } }], key: null })
  return w.copy()
}

test('call 6\'s forms read strictly: marks to the end, one row or none, a pass\'s rows with their keys and its cursor', () => {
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
  passRow(pass, ['p', 'j:1:2'], 3, 1, { s: 1 })
  passRow(pass, ['p', 'j:1:9'], 4, 2, { s: 1 })
  passEnd(pass, 17)
  const got = readPass(pass.copy())
  assert.deepEqual(got.rows.map((x) => [x.key, x.row.value]), [[['p', 'j:1:2'], { s: 1 }], [['p', 'j:1:9'], { s: 1 }]])
  assert.equal(got.cursor, 17)
  assert.deepEqual(readPass(Uint8Array.of(0, 0)), { rows: [], cursor: 0 })
  assert.throws(() => readPass(Uint8Array.of(0)), 'a pass with no cursor')
  assert.throws(() => readPass(Uint8Array.of(0, 0, 0)), /after its cursor/, 'more after the cursor')
  const noRow = new Writer(64)
  noRow.u8(2)
  putSteps(noRow, ['p', 'j:1:2'])
  passEnd(noRow, 0)
  assert.throws(() => readPass(noRow.copy()), /gave 2 before a row/, 'each row starts with 1')
})

test('Local reads marks on the target, a row by key and a partition pass after pass on #groups; a read past its room throws', async () => {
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
        passRow(w, ['part', `j:${q.cursor}:1`], 1, 1, { n: q.cursor })
        passEnd(w, q.cursor < 2 ? q.cursor + 1 : 0)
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
    for (const key of [['other', 'j:1:1'], ['part'], ['part', 'j:1:1', 'x']]) {
      line.answer = () => { const w = new Writer(64); passRow(w, key, 1, 1, 1); passEnd(w, 0); return w.copy() }
      assert.throws(() => [...l.rows('part')], /gave the key/, JSON.stringify(key))
    }
  })
})

test('the main thread keeps each id, gives fresh sub numbers above app code\'s, closes a reader with END end and drops what still names it', async () => {
  await withMain(async (line, m) => {
    await handle(line, m, 'orders', 1)
    assert.deepEqual(m.idOf('orders'), Uint8Array.from({ length: 16 }, (_, k) => k + 1), 'kind 10\'s id')
    assert.equal(m.idOf('totals'), undefined)
    assert.equal(m.nextSub(), SUB_BASE + 1)
    const id = m.idOf('orders') as Uint8Array
    let batches = 0
    let ends = 0
    m.sub(subOf(4, id), { batch: () => { batches++ }, end: () => { ends++ } })
    assert.equal(m.nextSub(), SUB_BASE + 1, 'app code\'s own numbers stay below')
    m.sub(subOf(SUB_BASE + 1, id), { batch: () => {}, end: () => {} })
    assert.equal(m.nextSub(), SUB_BASE + 2, 'one above the highest made')
    m.sub(subOf(7, id), { batch: () => {}, end: () => {} })
    assert.equal(m.nextSub(), SUB_BASE + 2, 'a lower number made later moves nothing')
    m.unsub(4)
    const last = line.calls[line.calls.length - 1] as { call: 'sub', body: Uint8Array }
    assert.equal(last.call, 'sub')
    assert.equal(last.body[0], END)
    assert.deepEqual(readEnd(last.body.subarray(MESSAGE_HEAD)), { sub: 4, code: END_CODE, where: null, earliest: null })
    line.takes.push(take([BATCH, batch(4, 0, 1)], [ENDED, ended(4, 142)]))
    m.turn()
    assert.deepEqual([batches, ends], [0, 0], 'dropped')
    // However late: the group's thread gathers by itself, so turns with others' items may pass first.
    for (let i = 0; i < 3; i++) m.turn()
    line.takes.push(take([BATCH, batch(4, 0, 2)], [ENDED, ended(4, 142)]))
    m.turn()
    assert.deepEqual([batches, ends], [0, 0], 'dropped, however late')
    m.unsub(9)
    assert.equal(line.calls.filter((c) => c.call === 'sub').length, 4, 'a sub never made sends nothing')
  })
})

test('the next take settles at the end of a turn whose takes gave bytes; each step\'s begin() ticks with the step\'s time', async () => {
  await withMain(async (line, m) => {
    let taken = false
    void m.nextTake().then(() => { taken = true })
    m.turn()
    await settle()
    assert.equal(taken, false, 'a turn that took nothing')
    // A notice: an item that settles no promise of app code's by itself.
    line.takes.push(take([NOTICES, notices(0, [0])]))
    m.turn()
    assert.equal(m.started(), true, 'the wait\'s reaction runs inside the step')
    await settle()
    assert.equal(taken, true)
    const ticks: number[] = []
    let due: number | null = 5
    const off = m.ticker({ tick: (now) => { ticks.push(now); return now > 0 }, due: () => due })
    m.finish()
    assert.deepEqual(ticks, [], 'finish() ticks no deriver')
    assert.equal(m.due(), 5)
    m.begin()
    assert.equal(m.started(), true, 'a tick that moved something may leave app code a reaction')
    due = null
    assert.equal(m.due(), null)
    off()
    m.begin()
    assert.deepEqual(ticks, [1_700_000_000_000])
  })
})

test('derive() refuses what is not a server handle, and a life with no client; it opens #groups and never listens there', async () => {
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    const fn = (): void => undefined
    const fake = { name: 'orders', set: () => {}, remove: () => {}, destroy: () => {} }
    for (const [s, t] of [[orders, {}], [{}, totals], [orders, { name: 'totals' }], [fake, totals]] as const) {
      assert.throws(() => derive(s, t, fn), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg')
    }
    assert.throws(() => derive(orders, totals, fn, { from: 'latest' }), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg')
    assert.equal(line.calls.filter((c) => c.call === 'open' && c.name === GROUPS).length, 0, 'nothing opened for a refusal')
    const run = derive(orders, totals, fn, { name: 'by-day' })
    const groups = m.number(GROUPS)
    assert.ok(groups !== undefined, '#groups opened')
    await settle()
    const marks = line.calls.find((c) => c.call === 'read')
    assert.deepEqual(marks, { call: 'read', res: 2, q: { form: 'marks', name: Number(namePart('by-day')) } }, 'the start reads the target\'s marks')
    const two = derive(orders, totals, fn, { name: 'other' })
    await run.stop()
    await two.stop()
    await settle()
    // A notice wakes the main thread whether or not something listens, so no deriver listens:
    // a listen would make each notice carry its row's bytes.
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen'), [])
  })
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    assert.throws(() => derive(orders, totals, () => undefined), (e: unknown) => e instanceof FeroError && e.code === 'config')
  }, false)
  assert.throws(() => derive({ name: 'a' }, { name: 'b' }, () => undefined), (e: unknown) => e instanceof FeroError && e.code === 'config', 'no main thread')
  // A destroyed handle is no handle.
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    await orders.destroy()
    assert.throws(() => derive(orders, totals, () => undefined), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg')
  })
})

/**
 * A whole life on the scripted line, through the main thread: each step is the world's, its
 * start ticked, a turn when takes wait, the reactions, then the finish; the line refuses a call
 * outside a step. Own asks are answered as their leaders would: a hint with the layout, a write
 * to `#groups` applied to the rows the reads give, a marked write and a bare mark done.
 */
test('a deriver\'s life runs whole through the main thread, every line call inside a step: start, SUBs, fn, a life\'s end, the pause, the next life', { timeout: 30_000 }, async () => {
  let now = 1_700_000_000_000
  const { line, done } = scripted(() => true, () => now)
  const said: string[] = []
  const printed: string[] = []
  const m = new Main({ founding: { voters: 3 }, print: (where) => { printed.push(where) }, say: (s) => { said.push(s) }, client: (o) => new Client({ ...o, project: 'shop', lease: false }) })
  useMain(m)
  let inStep = false
  const outside: string[] = []
  line.guard = (call) => { if (!inStep) outside.push(call) }
  try {
    inStep = true
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    inStep = false
    /** Ids the hints' answers give each name; `#groups`' rows, committed and read at once. */
    const ids = new Map<string, Uint8Array>([['orders', Uint8Array.from({ length: 16 }, (_, k) => k + 1)], ['totals', new Uint8Array(16).fill(0x71)], [GROUPS, new Uint8Array(16).fill(0x70)], ['#sessions', new Uint8Array(16).fill(0x72)]])
    const rows = new Map<string, { seq: number, value: unknown }>()
    let seq = 0
    /** `#groups`' rows reads see: a write's row only from the step after its answer, with a notice, as a copy that applies it then and listens. */
    let visible = 0
    let notice: number | null = null
    let soon: number | null = null
    const groupsNo = (): number => m.number(GROUPS) as number
    line.answer = (res, q) => {
      const w = new Writer(256)
      if (res === groupsNo() && q.form === 'key') {
        const [p, r] = readSteps(new Reader(q.keys[0] as Uint8Array)) as [string, string]
        const x = rows.get(`${p}\n${r}`)
        if (x === undefined || x.seq > visible) w.u8(0)
        else row(w, 1, x.seq, x.value)
      } else if (res === groupsNo() && q.form === 'pass') {
        const [p] = readSteps(new Reader(q.partition as Uint8Array)) as [string]
        for (const [k, x] of rows) {
          const [kp, kr] = k.split('\n') as [string, string]
          if (kp !== p || x.seq > visible) continue
          passRow(w, [kp, kr], 1, x.seq, x.value)
        }
        passEnd(w, 0)
      }
      return w.copy()
    }
    const sameId = (a: Uint8Array, b: Uint8Array | undefined): boolean => b !== undefined && a.every((x, i) => x === b[i])
    const marked: [string, bigint][] = []
    const bares: bigint[] = []
    /** One server step, as the world runs it, answering what it handed in at the next. */
    const step = async (): Promise<void> => {
      inStep = true
      if (notice !== null) {
        visible = notice
        line.takes.push(take([NOTICES, notices(0, [0])]))
      }
      notice = soon
      soon = null
      m.begin()
      if (line.takes.length > 0) m.turn()
      await settle()
      const from = line.calls.length
      m.finish()
      inStep = false
      const own = line.calls.slice(from).flatMap((c) => (c.call === 'handIn' ? c.own : []))
      const items: [number, Uint8Array][] = []
      for (const o of own) {
        const a = o.ask
        if (a.kind === 'hint') {
          if (!ids.has(a.check?.name ?? '')) throw new Error(`a hint for ${String(a.check?.name)}`)
          items.push([ANSWERS, answerItem(0, answer(a.ask, DONE, { check: { ...layout(), resource: ids.get(a.check?.name ?? '') as Uint8Array } }))])
          continue
        }
        if (a.item?.kind === 'mark') {
          bares.push(a.numbers.number as bigint)
          items.push([ANSWERS, answerItem(0, answer(a.ask, DONE))])
          continue
        }
        const wr = a.item?.kind === 'write' ? a.item.write : null
        if (wr === null) throw new Error('an own ask with no write')
        const at = ++seq
        if (sameId(a.resource, ids.get(GROUPS))) {
          const [p, r] = wr.change.rows as [string, string]
          rows.set(`${p}\n${r}`, { seq: at, value: wr.change.value })
          soon = at
        } else {
          marked.push([String(wr.change.rows[0]), a.numbers.number as bigint])
        }
        items.push([ANSWERS, answerItem(0, answer(a.ask, DONE, { version: { epoch: 0, seq: at } }))])
      }
      if (items.length > 0) line.takes.push(take(...items))
    }
    const steps = async (n: number): Promise<void> => { for (let i = 0; i < n; i++) await step() }
    const runs: string[] = []
    inStep = true
    const run = derive(orders, totals, (e: Entry) => {
      runs.push(`${e.partition} ${e.version}`)
      if (e.value === 'boom') throw new Error('fn threw')
      void totals.set([`o:${e.partition}`], e.value, { from: e }).then(undefined, () => undefined)
    }, { name: 'by-k' })
    inStep = false
    await steps(12)
    const subs = line.calls.filter((c) => c.call === 'sub').map((c) => (c as { body: Uint8Array }).body)
    assert.equal(subs.length, 2, 'one SUB a source group')
    const made = subs.map((b) => readSub(b.subarray(MESSAGE_HEAD)))
    assert.deepEqual(made.map((x) => [x.sub, x.group, x.mode]), [[SUB_BASE + 1, 0, LOG], [SUB_BASE + 2, 1, LOG]])
    // A record of group 0's, on its SUB.
    const k = ((): string => { for (let i = 0; ; i++) if (slotOfText(`k${i}`) < 2048) return `k${i}` })()
    const b = new Writer(128)
    putBatch(b, { resource: ids.get('orders') as Uint8Array, group: 0, term: 1, base: 1, time: now }, [
      { seq: 1, more: new Uint8Array(0), body: { kind: 'change', numbers: { stream: 1n, number: 1, floor: 0 }, change: { type: 'update', rows: [k], path: [], at: null, value: 7 } }, tail: new Uint8Array(0) },
    ])
    const itemOf = (bytes: Uint8Array): Uint8Array => {
      const item = new Writer(256)
      item.varint(SUB_BASE + 1); item.raw(ids.get('orders') as Uint8Array); item.u16(0); item.raw(bytes)
      return item.copy()
    }
    line.takes.push(take([BATCH, itemOf(b.copy())]))
    await steps(12)
    assert.deepEqual(runs, [`${k} ${versionText(0, 1)}`], 'fn ran once, on the record')
    assert.deepEqual(marked, [[`o:${k}`, 256n]], 'its write, marked, numbered by its record')
    // fn throws on the next record: printed, the life ends, both SUBs are closed, and the pause begins.
    const b2 = new Writer(128)
    putBatch(b2, { resource: ids.get('orders') as Uint8Array, group: 0, term: 1, base: 2, time: now }, [
      { seq: 2, more: new Uint8Array(0), body: { kind: 'change', numbers: { stream: 1n, number: 2, floor: 0 }, change: { type: 'update', rows: [k], path: [], at: null, value: 'boom' } }, tail: new Uint8Array(0) },
    ])
    line.takes.push(take([BATCH, itemOf(b2.copy())]))
    await steps(2)
    assert.deepEqual(printed, ['deriver'], 'fn\'s throw went to the main thread\'s printer')
    assert.match(said[0] ?? '', /ended a life: fn threw/)
    const ends = line.calls.filter((c) => c.call === 'sub' && (c as { body: Uint8Array }).body[0] === END)
    assert.deepEqual(ends.map((c) => readEnd((c as { body: Uint8Array }).body.subarray(MESSAGE_HEAD)).sub), [SUB_BASE + 1, SUB_BASE + 2])
    assert.ok(m.due() !== null, 'the pause asks for a step at its end')
    // The reader's own marks: each start also reads its done streams', with bit 50 of the name part
    // set.
    const marksReads = (): number => line.calls.filter((c) => c.call === 'read' && c.q.form === 'marks' && c.q.name < 2 ** 50).length
    const before = marksReads()
    await steps(2)
    assert.equal(marksReads(), before, 'no life before the pause ends')
    now += 100
    await steps(4)
    assert.equal(marksReads(), before + 1, 'the next life reads the marks')
    assert.equal(line.calls.filter((c) => c.call === 'sub' && (c as { body: Uint8Array }).body[0] !== END).length, 4, 'and subscribes again')
    assert.equal(m.due(), null)
    assert.deepEqual(outside, [], 'no line call outside a step')
    assert.equal(said.length, 1, 'no start failed')
    inStep = true
    await run.stop()
    await settle()
    inStep = false
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen'), [])
    assert.equal(m.ticking, 0, 'its ticker is gone')
    assert.equal(line.calls.filter((c) => c.call === 'close').length, 0, 'the app\'s handles still hold both')
    inStep = true
    await orders.destroy()
    await totals.destroy()
    inStep = false
    assert.deepEqual(line.calls.filter((c) => c.call === 'close').map((c) => (c as { res: number }).res), [1, 2])
    assert.deepEqual(outside, [])
  } finally {
    useMain(null)
    done()
  }
})

test('the deriver holds the source and the target: an app that destroys its handles leaves them open until the deriver stops', async () => {
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    const run = derive(orders, totals, () => undefined, { name: 'n' })
    await orders.destroy()
    await totals.destroy()
    assert.equal(line.calls.filter((c) => c.call === 'close').length, 0)
    await run.stop()
    await settle()
    assert.deepEqual(line.calls.filter((c) => c.call === 'close').map((c) => (c as { res: number }).res), [1, 2])
  })
})

// A name's streams are kept per client, so one runner of a name at a time.
test('derive() refuses a name that already derives on the main thread, until its runner has stopped', async () => {
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    const run = derive(orders, totals, () => undefined, { name: 'n' })
    assert.throws(() => derive(orders, totals, () => undefined, { name: 'n' }), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg')
    const other = derive(orders, totals, () => undefined, { name: 'm' })
    await run.stop()
    await settle()
    const again = derive(orders, totals, () => undefined, { name: 'n' })
    await again.stop()
    await other.stop()
    await settle()
  })
})

test('derive() refuses a name with no UTF-8 form bad-arg before it opens or holds anything (2.1)', async () => {
  await withMain(async (line, m) => {
    const orders = await handle(line, m, 'orders', 1)
    const totals = await handle(line, m, 'totals', 2)
    for (let i = 0; i < 2; i++) {
      assert.throws(() => derive(orders, totals, () => undefined, { name: 'by-\ud800' }), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg' && !/already runs/.test(e.message))
    }
    assert.equal(line.calls.filter((c) => c.call === 'open' && c.name === GROUPS).length, 0, 'nothing opened for a refusal')
    await orders.destroy()
    await totals.destroy()
    assert.deepEqual(line.calls.filter((c) => c.call === 'close').map((c) => (c as { res: number }).res), [1, 2], 'nothing held: the app\'s destroy closes both')
  })
})
