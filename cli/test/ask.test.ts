// The words of a command line (cli/DESIGN.md 1.1), as tables.
import test from 'node:test'
import assert from 'node:assert/strict'
import { Asked, type Command, read } from '../ask.ts'
import { valueOf } from '../rows.ts'

const command = (more: Partial<Command>): Command => ({ name: 'set', words: '<resource> <row> [field...] <value>', about: '', run: () => Promise.resolve(0), ...more })

test('names, flags, settings and the user\'s own words are told apart', () => {
  const c = command({ name: 'run', words: '[file]', passes: 'after --', flags: { servers: { value: '<n>', about: '', was: 'copies' }, quiet: { about: '' } } })
  const a = read(c, ['server.ts', '--servers', '3', '--fero.dir', '/d', '--fero.server', '--quiet', '--json', '--', '--servers', '9', '--'])
  assert.deepEqual(a.names, ['server.ts'])
  assert.deepEqual(a.flags, { servers: '3', quiet: '', json: '' })
  assert.deepEqual(a.settings, ['--fero.dir', '/d', '--fero.server'])
  assert.deepEqual(a.rest, ['--servers', '9', '--'])
  assert.equal(a.json, true)
  assert.equal(read(c, ['--servers=3']).flags['servers'], '3')
  assert.throws(() => read(c, ['--copies', '3']), (e) => e instanceof Asked && /has no flag --copies/.test(e.message) && e.hint === 'Did you mean --servers?', 'a flag by the name it had')
})

test('a command that starts a program hands on every word from its name', () => {
  const c = command({ name: 'exec', words: '<program> [word...]', passes: 'from the first name', flags: { as: { value: '<name>', about: '' } } })
  const words = ['node', 'x.ts', '--as', 'b', '--fero.dir=/d', '--', '--help']
  for (const before of [['--as', 'a'], ['--as', 'a', '--']]) {
    const a = read(c, [...before, ...words])
    assert.deepEqual([a.names, a.flags['as'], a.settings], [words, 'a', []])
  }
  assert.throws(() => read(c, ['--as', 'a']), /fero exec needs more words/)
})

test('a step of a key is a word, whatever it holds, and a number is never a flag', () => {
  const c = command({})
  assert.deepEqual(read(c, ['orders', 'a/b.c@d', 'qty', '-3']).names, ['orders', 'a/b.c@d', 'qty', '-3'])
  assert.deepEqual(read(c, ['orders', 'o-1', '-']).names, ['orders', 'o-1', '-'])
  assert.deepEqual(read(c, ['orders', 'o-1', '--', '--odd']).names, ['orders', 'o-1', '--odd'], 'after -- a word may look like a flag')
})

test('what is asked wrongly says what to do', () => {
  const c = command({ flags: { as: { value: '<name>', about: '' } } })
  const said = (words: string[]): string => {
    try { read(c, words) } catch (e) {
      assert.ok(e instanceof Asked)
      return `${e.message} | ${e.hint}`
    }
    return 'passed'
  }
  assert.equal(said(['orders', 'o-1']), 'fero set needs more words | Type fero set <resource> <row> [field...] <value>')
  assert.equal(said(['orders', 'o-1', '3', '--jsn']), 'fero set <resource> <row> [field...] <value> has no flag --jsn | Did you mean --json? Put -- before a word that starts with a dash.')
  assert.equal(said(['orders', 'o-1', '3', '--zzzzzz']), 'fero set <resource> <row> [field...] <value> has no flag --zzzzzz | See fero help set. Put -- before a word that starts with a dash.')
  assert.equal(said(['orders', 'o-1', '3', '--as']), '--as needs a value | Give it as --as <name>.')
  assert.equal(said(['orders', 'o-1', '3', '--as=a', '--as=b']), '--as was given twice | Give it once.')
  assert.equal(said(['orders', 'o-1', '3', '--json=1']), '--json takes no value | Give --json alone.')
  assert.equal(said(['--help']), 'passed', 'help needs no other word')
  const none = command({ name: 'ls', words: '[resource]' })
  assert.throws(() => read(none, ['a', 'b']), /fero ls takes no "b"/)
  assert.throws(() => read(none, ['--constructor']), /has no flag --constructor/)
})

test('a word is a value: JSON, or text, and never something else than what was typed', () => {
  for (const [word, v] of [['3', 3], ['-0.5', -0.5], ['1e21', 1e21], ['tea', 'tea'], ['"3"', '3'], ['007', '007'], ['', ''], ['null', null], ['{"a":[1]}', { a: [1] }], ['9007199254740991', 9007199254740991]] as const) assert.deepEqual(valueOf(word), v, word)
  for (const bad of ['{"item":"tea",}', '[1', '"tea', ' {x}']) assert.throws(() => valueOf(bad), /is no JSON/, bad)
  for (const big of ['12345678901234567890', '-9007199254740993', '1e999', '{"id":12345678901234567890}']) assert.throws(() => valueOf(big), /is too large a number to keep as it is/, big)
})
