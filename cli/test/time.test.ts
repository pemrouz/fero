// A time as a person types it, and as it is shown (cli/DESIGN.md 1.1).
import test from 'node:test'
import assert from 'node:assert/strict'
import { Asked } from '../ask.ts'
import { clockOf, momentOf } from '../time.ts'

const NOW = new Date(2027, 0, 31, 14, 5, 30).getTime()
const at = (word: string): number => momentOf('at', word, NOW).getTime()

test('a length is that long ago, a time of day the last one there was, a date that day', () => {
  assert.equal(at('1h'), NOW - 3_600_000)
  assert.equal(at('2d'), NOW - 172_800_000)
  assert.equal(at('14:05'), new Date(2027, 0, 31, 14, 5).getTime())
  assert.equal(at('9:30:15'), new Date(2027, 0, 31, 9, 30, 15).getTime())
  assert.equal(at('14:06'), new Date(2027, 0, 30, 14, 6).getTime(), 'yesterday, since today it is still to come')
  assert.equal(at('2027-01-30'), new Date(2027, 0, 30).getTime(), 'a day begins here, not in Greenwich')
  assert.equal(at('2027-01-30 08:00'), new Date(2027, 0, 30, 8).getTime())
  assert.equal(at('2027-01-30T08:00:00Z'), Date.UTC(2027, 0, 30, 8))
})

test('what is no time is refused, and one still to come', () => {
  const says = (word: string, what: string): void => { assert.throws(() => at(word), (e: unknown) => e instanceof Asked && e.message === what && e.hint.startsWith('Give it as 14:05')) }
  for (const word of ['yesterday', '24:00', '14:60', '14', '2027-02-31', '2026-13-01', '2027-01-30 25:00', '-1h']) says(word, `--at ${word} is no time`)
  says('2027-02-01', '--at 2027-02-01 is still to come')
})

test('a moment is shown to the second, with its date unless it is today\'s', () => {
  assert.equal(clockOf(NOW, NOW), '14:05:30')
  assert.equal(clockOf(new Date(2027, 0, 30, 9, 1, 2).getTime(), NOW), '2027-01-30 09:01:02')
})
