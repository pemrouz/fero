// The words of a command line (cli/DESIGN.md 1.1), as tables.
import test from 'node:test'
import assert from 'node:assert/strict'
import { Asked, type Command, read } from '../ask.ts'

const command = (more: Partial<Command>): Command => ({ name: 'set', words: '<resource> <row> [field...] <value>', about: '', run: () => Promise.resolve(0), ...more })

test('names, flags, settings and the user\'s own words are told apart', () => {
  const c = command({ name: 'run', words: '[file]', passes: true, flags: { copies: { value: '<n>', about: '' }, quiet: { about: '' } } })
  const a = read(c, ['server.ts', '--copies', '3', '--fero.dir', '/d', '--fero.server', '--quiet', '--json', '--', '--copies', '9', '--'])
  assert.deepEqual(a.names, ['server.ts'])
  assert.deepEqual(a.flags, { copies: '3', quiet: '', json: '' })
  assert.deepEqual(a.settings, ['--fero.dir', '/d', '--fero.server'])
  assert.deepEqual(a.rest, ['--copies', '9', '--'])
  assert.equal(a.json, true)
  assert.equal(read(c, ['--copies=3']).flags['copies'], '3')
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
  assert.equal(said(['orders', 'o-1', '3', '--jsn']), 'fero set <resource> <row> [field...] <value> has no flag --jsn | Did you mean --json?')
  assert.equal(said(['orders', 'o-1', '3', '--zzzzzz']), 'fero set <resource> <row> [field...] <value> has no flag --zzzzzz | See fero help set.')
  assert.equal(said(['orders', 'o-1', '3', '--as']), '--as needs a value | Give it as --as <name>.')
  assert.equal(said(['orders', 'o-1', '3', '--as=a', '--as=b']), '--as was given twice | Give it once.')
  assert.equal(said(['orders', 'o-1', '3', '--json=1']), '--json takes no value | Give --json alone.')
  assert.equal(said(['--help']), 'passed', 'help needs no other word')
  const none = command({ name: 'ls', words: '[resource]' })
  assert.throws(() => read(none, ['a', 'b']), /fero ls takes no "b"/)
  assert.throws(() => read(none, ['--constructor']), /has no flag --constructor/)
})
