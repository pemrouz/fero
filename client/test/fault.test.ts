// The fault printer (fault.1's client half): one line per bug, never a throw.
import { test } from 'node:test'
import assert from 'node:assert/strict'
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

test('past 64 stack reads at one place and kind, a stack is read once in 1,024 throws', () => {
  const { lines, say } = collect()
  // 64 throws from 64 places: each read and printed.
  const at = (i: number): Error => {
    const e = new TypeError('x')
    Object.defineProperty(e, 'stack', { value: `TypeError: x\n    at app (file:///app/a.ts:${i}:1)` })
    return e
  }
  for (let i = 1; i <= 64; i++) say('cb', at(i))
  assert.equal(lines.length, 64)
  say('cb', at(65))
  assert.equal(lines.length, 64, 'the 65th throw is not read')
  for (let i = 66; i < 1_024; i++) say('cb', at(i))
  assert.equal(lines.length, 64)
  say('cb', at(1_024))
  assert.equal(lines.length, 65, 'the 1,024th is read')
})

test('clean cuts long text with a mark', () => {
  assert.equal(clean('abc', 10), 'abc')
  assert.equal(clean('abcdefghijk', 5), 'abcd…')
})
