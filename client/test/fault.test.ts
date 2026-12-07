// The fault printer (fault.1's client half): one line per bug, never a throw.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { runInNewContext } from 'node:vm'
import { printer, errText, kindOf, placeIn, clean, CLIENT_ROOT } from '../src/fault.ts'

const collect = (own?: string[]): { lines: string[], say: ReturnType<typeof printer> } => {
  const lines: string[] = []
  return { lines, say: printer(l => { lines.push(l) }, own) }
}

const thrower = (msg: string): Error => new TypeError(msg)

test('one line per bug: the same place and kind print once, whatever the message', () => {
  const { lines, say } = collect()
  for (let i = 0; i < 10_000; i++) say('connect callback', thrower(`row ${i} is bad`))
  assert.equal(lines.length, 1)
  assert.match(lines[0] ?? '', /^fero: connect callback threw \(TypeError: row 0 is bad, at .*fault\.test\.ts:\d+:\d+\); fero carried on$/)
})

test('another place, another kind or another caller is another bug', () => {
  const { lines, say } = collect()
  say('connect callback', thrower('a'))
  say('connect callback', new RangeError('a'))
  say('a listener', thrower('a'))
  say('connect callback', (() => new TypeError('b'))())
  assert.equal(lines.length, 4)
})

test('a line has no line break and is cut', () => {
  const { lines, say } = collect()
  say('cb\n\u2028x', new Error(`a\nb\r\u0007${'z'.repeat(1_000)}`))
  assert.equal(lines.length, 1)
  assert.doesNotMatch(lines[0] ?? '', /[\n\r\u0007\u2028]/)
  assert.ok((lines[0] ?? '').length < 600)
})

test('the printer never throws, whatever was thrown', () => {
  const { lines, say } = collect()
  const hostile = new Proxy({}, { get() { throw new Error('trap') }, getPrototypeOf() { throw new Error('trap') } })
  const getter = Object.defineProperty(new Error('x'), 'message', { get() { throw new Error('getter') } })
  const values: unknown[] = [undefined, null, 0, 'text', Symbol('s'), 10n, {}, Object.create(null), hostile, getter, () => {}]
  for (const v of values) assert.doesNotThrow(() => say('cb', v))
  assert.ok(lines.length >= values.length - 1)
  const bad = printer(() => { throw new Error('the sink throws') })
  assert.doesNotThrow(() => bad('cb', new Error('x')))
})

test('errText and kindOf are total', () => {
  assert.equal(errText(new TypeError('m')), 'TypeError: m')
  assert.equal(errText('s'), 's')
  assert.equal(errText(undefined), 'undefined')
  assert.equal(errText({ message: 5 }), 'a thrown Object')
  assert.equal(errText(Object.create(null)), 'a thrown object')
  assert.equal(kindOf(new RangeError('x')), 'RangeError')
  assert.equal(kindOf(null), 'null')
  assert.equal(kindOf(3), 'number')
})

test('a place skips fero\'s own frames and frames with no file', () => {
  const stack = [
    'TypeError: x',
    `    at fold (${CLIENT_ROOT}fold.ts:10:3)`,
    '    at node:internal/process/task_queues:105:5',
    '    at Array.map (<anonymous>)',
    '    at app (file:///home/app/shop.ts:4:11)',
  ].join('\n')
  assert.equal(placeIn(stack, [CLIENT_ROOT]), 'file:///home/app/shop.ts:4:11')
  assert.equal(placeIn(stack, [CLIENT_ROOT, 'file:///home/app/']), '')
  assert.equal(placeIn('Error: x\n    at file:///a/b.js:1:2', []), 'file:///a/b.js:1:2')
})

test('past 64 stack reads at one place and kind, about one throw in 64 has its stack read', () => {
  const { lines, say } = collect()
  // Each throw from its own line: a read stack is a new place, so a new line.
  const at = (i: number): Error => {
    const e = new TypeError('x')
    Object.defineProperty(e, 'stack', { value: `TypeError: x\n    at app (file:///app/a.ts:${i}:1)` })
    return e
  }
  for (let i = 1; i <= 64; i++) say('cb', at(i))
  assert.equal(lines.length, 64)
  for (let i = 65; i <= 64 + 64_000; i++) say('cb', at(i))
  const read = lines.length - 64
  assert.ok(read >= 900 && read <= 1_100, `${read} stacks read in 64,000 throws, not about 1,000`)
})

test('a second bug interleaved with a first that throws on and on still gets its line', () => {
  const at = (place: string): Error => {
    const e = new TypeError('x')
    Object.defineProperty(e, 'stack', { value: `TypeError: x\n    at app (file:///app/${place}:1:1)` })
    return e
  }
  // A and B in turn, after A threw 500 times.
  const one = collect()
  for (let i = 0; i < 500; i++) one.say('cb', at('a.ts'))
  for (let i = 0; i < 2_000 && one.lines.length < 2; i++) { one.say('cb', at('a.ts')); one.say('cb', at('b.ts')) }
  assert.match(one.lines[1] ?? '', /b\.ts/, 'B in turn with A was never printed')
  // B once, then A 63 times, turn after turn: B's throws all fall on one count modulo 64.
  const two = collect()
  for (let i = 0; i < 64; i++) two.say('cb', at('a.ts'))
  for (let turn = 0; turn < 1_000 && two.lines.length < 2; turn++) {
    two.say('cb', at('b.ts'))
    for (let k = 0; k < 63; k++) two.say('cb', at('a.ts'))
  }
  assert.match(two.lines[1] ?? '', /b\.ts/, 'B once in 64 was never printed')
})

test('a second bug at a place and kind gets its line, even after a first bug threw on and on', () => {
  const { lines, say } = collect()
  const at = (place: string): Error => {
    const e = new TypeError('x')
    Object.defineProperty(e, 'stack', { value: `TypeError: x\n    at app (file:///app/${place}:1:1)` })
    return e
  }
  for (let i = 0; i < 500; i++) say('cb', at('a.ts'))
  assert.equal(lines.length, 1)
  for (let i = 0; i < 64; i++) say('cb', at('b.ts'))
  assert.equal(lines.length, 2, 'bug b never printed')
  assert.match(lines[1] ?? '', /b\.ts/)
})

test('a thrown value that cannot be looked at prints one line, however often it is thrown', () => {
  const { lines, say } = collect()
  const { proxy, revoke } = Proxy.revocable({}, {})
  revoke()
  const trap = new Proxy({}, { getPrototypeOf () { throw new Error('no') } })
  for (let i = 0; i < 1_000; i++) { say('cb', proxy); say('cb', trap) }
  assert.equal(lines.length, 1)
  const failing = printer(() => { throw new Error('stderr is gone') })
  for (let i = 0; i < 10; i++) failing('cb', new Error('x'))
})

test('an Error of another realm is read as an Error, with its place', () => {
  const { lines, say } = collect()
  const e = runInNewContext('new TypeError("x")') as object
  Object.defineProperty(e, 'stack', { value: 'TypeError: x\n    at app (file:///app/other.ts:3:4)' })
  say('cb', e)
  assert.match(lines[0] ?? '', /other\.ts:3:4/)
})

test('a line keeps no C1 control character and no line separator', () => {
  const { lines, say } = collect()
  say(`cb${String.fromCharCode(0x85)}x`, new Error(`a${String.fromCharCode(0x9b)}b${String.fromCharCode(0x2028)}c`))
  for (const c of lines[0] ?? '') {
    const n = c.charCodeAt(0)
    assert.ok(!(n < 0x20 || (n >= 0x7f && n <= 0x9f) || n === 0x2028 || n === 0x2029), `control character ${n} kept`)
  }
})

test('the printer forgets its keys past 1,000, so its memory stays bounded', () => {
  const { lines, say } = collect()
  for (let i = 0; i < 1_000; i++) say(`cb ${i}`, 'x')
  assert.equal(lines.length, 1_000)
  say('cb 0', 'x')
  assert.equal(lines.length, 1_000, 'a key still held printed again')
  say('cb 1000', 'x')
  say('cb 0', 'x')
  assert.equal(lines.length, 1_002, 'past 1,000 keys the set starts again')
})

test('clean cuts long text with a mark', () => {
  assert.equal(clean('abc', 10), 'abc')
  assert.equal(clean('abcdefghijk', 5), 'abcd…')
})
