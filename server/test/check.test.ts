// The app's check of a resource's writes (spec/RULES.md; server/check.ts): what the open takes, a
// look answered by one word in the step that took it, what a check may say, and a method's own
// writes checked at its end.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CALL, CHECK, LEADERSHIP, OPENED } from '../items.ts'
import type { Check } from '../check.ts'
import type { Main } from '../main.ts'
import { fero } from '../open.ts'
import { op } from '../index.ts'
import { aroundMain, callItem, leadership, opened, settle, take, type Script } from './stub.ts'
import { P0, asked, anywhere, finish } from './runs.ts'
import { SAID } from '../handler/ask.ts'
import { FeroError } from '../../client/src/error.ts'
import { RULE, RULE_THREW, THREW } from '../../client/src/codec/code.ts'
import { putSteps } from '../../client/src/codec/change.ts'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { putValue, readValue } from '../../client/src/codec/value.ts'

/** A row in a look: its value, `undefined` for none, or `LEFT`, as the pair before left it. */
const LEFT = Symbol('left')
type Pair = readonly [before: unknown, after: unknown]

/** What a look says of `writes`, each its pairs. */
const looked = (...writes: Pair[][]): Uint8Array => {
  const w = new Writer(64)
  for (const pairs of writes) {
    for (const [k, pair] of pairs.entries()) {
      putSteps(w, [`k${k}`])
      for (const v of pair) {
        w.u8(v === undefined ? 0 : v === LEFT ? 3 : 2)
        if (v !== undefined && v !== LEFT) putValue(w, v)
      }
    }
    w.varint(0)
  }
  return w.copy()
}

/** A kind 16 item of look `look` of slot 7 of resource `number`: `part`, and whether another follows. */
const item = (part: Uint8Array, look = 1, more = false, number = 1): [number, Uint8Array] => {
  const w = new Writer(64)
  w.varint(number)
  w.u16(7)
  w.varint(look)
  w.u8(more ? 1 : 0)
  w.raw(part)
  return [CHECK, w.copy()]
}

const said: string[] = []
/** `orders` opened with `check`, held, and its group led. */
const withCheck = (check: Check, fn: (line: Script, m: Main) => Promise<void> | void, more: object = {}): Promise<void> =>
  aroundMain({ print: (where, e) => { said.push(`${where}: ${e instanceof Error ? e.message : String(e)}`) } }, async (line, m) => {
    said.length = 0
    const p = fero('orders', { server: true, check, ...more })
    line.takes.push(take([LEADERSHIP, leadership(0, true, 1)], [OPENED, opened(1)]))
    m.turn()
    await p
    await fn(line, m)
  })

/** What `check` is told of `writes`, and the word it gives. */
const told = async (check: Check, ...writes: Pair[][]): Promise<{ seen: unknown[][], word: unknown, row: unknown }> => {
  const seen: unknown[][] = []
  let word: unknown, row: unknown
  await withCheck((next, now) => { seen.push([next, now]); return check(next, now) }, (line, m) => {
    line.takes.push(take(item(looked(...writes))))
    m.turn()
    m.finish()
    const all = line.words()
    assert.equal(all.length, 1, 'one word a look')
    word = [all[0]!.taken, all[0]!.no]
    row = all[0]!.row
  })
  return { seen, word, row }
}

test('a look is answered in the step that took it, by one word: the writes the check takes, and the refusal of the first it does not (leader-code.2)', async () => {
  const check: Check = (next) => (next as { n: number }).n < 3 || 'too many'
  assert.deepEqual(await told(check, [[undefined, { n: 1 }]], [[LEFT, { n: 2 }]]), {
    seen: [[{ n: 1 }, undefined], [{ n: 2 }, { n: 1 }]], word: [2, null], row: null,
  })
  // What the look says of those behind the refused one no longer holds.
  assert.deepEqual(await told(check, [[undefined, { n: 1 }]], [[LEFT, { n: 3 }]], [[LEFT, { n: 1 }]]), {
    seen: [[{ n: 1 }, undefined], [{ n: 3 }, { n: 1 }]], word: [1, [RULE, 'too many']], row: ['k0'],
  })
})

test('a remove has no next, and each row a batch changes is checked, up to the first refused, which the word names', async () => {
  const all: Pair[][] = [[[{ n: 1 }, undefined]], [[1, 2], [3, 4], [5, 6]]]
  assert.deepEqual(await told((next) => next !== 4 || 'four', ...all), { seen: [[undefined, { n: 1 }], [2, 1], [4, 3]], word: [1, [RULE, 'four']], row: ['k1'] })
})

test('true takes a write, false and a text refuse it; anything else is a throw, and so is a promise, which is not awaited (leader-code.1)', async () => {
  const one = async (check: Check): Promise<unknown> => (await told(check, [[undefined, 1]])).word
  assert.deepEqual(await one(() => true), [1, null])
  assert.deepEqual(await one(() => 'no'), [0, [RULE, 'no']])
  assert.deepEqual(await one(() => ''), [0, [RULE, '']])
  assert.deepEqual(await one(() => false), [0, [RULE, '']])
  assert.deepEqual(await one(() => 'cut \ud83d'), [0, [RULE, 'cut \ufffd']], 'half a character')
  assert.deepEqual(said, [])
  assert.deepEqual(await one(() => { throw new Error('boom') }), [0, [RULE_THREW, 'boom']])
  assert.deepEqual(said, ['the check of orders: boom'], 'the server says it too')
  for (const [what, gives] of [['undefined', undefined], ['number', 1], ['object', null]] as const) {
    assert.deepEqual(await one(() => gives), [0, [RULE_THREW, `it gave ${what}: true takes the write, and a text refuses it`]])
  }
  const late = Promise.reject(new Error('late'))
  assert.deepEqual(await one(() => late), [0, [RULE_THREW, 'it gave a promise, and is not awaited: true takes the write, and a text refuses it']])
})

test('a check cannot change what is written: its rows are frozen', async () => {
  const deep: Check = (next) => { (next as { a: { b: number } }).a.b = 2; return true }
  const { word } = await told(deep, [[undefined, { a: { b: 1 } }]])
  assert.equal((word as [number, [number, string]])[1][0], RULE_THREW)
})

test('a look in parts is answered once its last part is in, over takes too', async () => {
  await withCheck((next) => next === 'x'.repeat(100) || 'no', (line, m) => {
    const all = looked([[undefined, 'x'.repeat(100)]])
    line.takes.push(take(item(all.subarray(0, 1), 1, true), item(all.subarray(1, 50), 1, true)), take(item(all.subarray(50))))
    m.turn()
    m.finish()
    assert.deepEqual(line.words().map((w) => [w.look, w.taken, w.no]), [[1, 1, null]])
    line.takes.push(take(item(all, 2)))
    m.turn()
    m.finish()
    assert.deepEqual(line.words().map((w) => w.look), [1, 2])
  })
})

test('a look of a resource this life closed is let go', async () => {
  await withCheck(() => assert.fail('it is not asked'), async (line, m) => {
    void m.close('orders')
    line.takes.push(take(item(looked([[undefined, 1]]))))
    m.turn()
    m.finish()
    assert.deepEqual(line.words(), [])
  })
})

test('check is given at a resource\'s first open, as methods are: Node hears only that there is one', async () => {
  await withCheck(() => true, async (line, m) => {
    const call = line.calls.find((c) => c.call === 'open')
    assert.ok(call?.call === 'open')
    assert.deepEqual(readValue(new Reader(call.opts)), { check: true })
    const config = async (o: object): Promise<string> => fero('orders', { server: true, ...o }).then(() => 'opened', (e: FeroError) => `${e.code}: ${e.message}`)
    assert.equal(await config({}), 'opened', 'one beside it gives none')
    assert.match(await config({ check: () => true }), /^config: .*methods or a check other than its first open/)
    assert.match(await config({ check: 'yes' }), /^config: .*check that is not a function/)
    void m.close('orders')
    assert.match(await config({}), /^config: .*methods or a check other than its first open/, 'none after its close')
  })
})

type Lens = { set(v: unknown): PromiseLike<unknown>, remove(): PromiseLike<unknown>, touch(o: unknown): PromiseLike<unknown>, get(): Promise<any>, [k: string]: any }

/** `orders` with `check` and one method on a row, called once on a row of `now`: what its step asked, and what its call ends with. */
const stepped = async (check: Check, now: unknown, run: (at: Lens, line: Script) => unknown, judge: (line: Script) => void = () => {}): Promise<{ asked: unknown[], seen: unknown[][] }> => {
  const seen: unknown[][] = []
  let got: unknown[] = []
  await withCheck((next, was) => { seen.push([next, was]); return check(next, was) }, async (line, m) => {
    if (now !== undefined) line.judge.put([P0], now)
    judge(line)
    line.takes.push(take([CALL, callItem(9, 0, 'go', null, [P0])]))
    m.turn()
    await settle()
    got = line.judge.calls.flat().map(asked)
    assert.deepEqual(finish(line, m), [])
  }, { methods: anywhere({ go: (_: unknown, ctx: any) => { let line: any; return run(ctx.at, line) } }) })
  return { asked: got, seen }
}

test('a method\'s writes are checked together at its end: the row as it found it, and as it leaves it', async () => {
  const both = await stepped((next: any, now: any) => next.a + next.b === now.a + now.b || 'lost some', { a: 3, b: 0 }, (at) => {
    at['a'].set(op.incr(-1))
    at['b'].set(op.incr(1))
    return 'moved'
  })
  assert.deepEqual(both.seen, [[{ a: 2, b: 1 }, { a: 3, b: 0 }]], 'never the row between')
  const writes = [['a', -1], ['b', 1]]
  assert.deepEqual(both.asked, [['look', ['row']], ['look', ['row'], ...writes], ['ended', 'moved', ...writes]])
})

test('one refused ends the call by its code and reason, and nothing of it lands', async () => {
  const no = await stepped(() => 'closed today', undefined, (at) => { at.set({ n: 1 }); return 1 })
  assert.deepEqual(no.seen, [[{ n: 1 }, undefined]])
  assert.deepEqual(no.asked.at(-1), [RULE, 'closed today'])
  const threw = await stepped(() => { throw new Error('boom') }, 1, (at) => { at.remove(); return 1 })
  assert.deepEqual(threw.seen, [[undefined, 1]])
  assert.deepEqual(threw.asked.at(-1), [RULE_THREW, 'boom'])
})

test('a method that writes nothing, only touches, or throws asks for no check', async () => {
  const check: Check = () => assert.fail('it is not asked')
  assert.deepEqual((await stepped(check, 1, (at) => at.get())).asked, [['look', ['row']], ['ended', 1]])
  assert.deepEqual((await stepped(check, 1, (at) => { at.touch({ ttl: '1h' }) })).asked.length, 1)
  assert.deepEqual((await stepped(check, 1, (at) => { at.set(2); throw new Error('no') })).asked, [[THREW, 'no']])
})

test('a write to the row after the check read it runs the method again, and its check on the row as it is', async () => {
  let once = true
  const check: Check = (next) => { if (once) { once = false; moved() } return next === 7 || 'not seven' }
  let moved = (): void => {}
  const got = await stepped(check, 1, (at) => { at.set(7); return 'done' }, (line) => { moved = () => { line.judge.put([P0], 2) } })
  assert.deepEqual(got.seen, [[7, 1], [7, 2]])
  assert.deepEqual(got.asked.map((q) => (q as unknown[])[0]), ['look', 'look', 'ended', 'look', 'look', 'ended'])
})

test('rows too long for the room are read again in a room that holds them', async () => {
  let short = 2
  const long = 'x'.repeat(200_000)
  const got = await stepped((next) => next === long || 'cut', 1, (at) => { at.set(long); return 1 }, (line) => {
    line.judge.instead = () => {
      if (short-- <= 0) return null
      const w = new Writer(8)
      w.u8(SAID.short)
      w.varint(200_100)
      return w.copy()
    }
  })
  assert.deepEqual(got.seen, [[long, 1]])
  assert.equal(got.asked.length, 5)
})
