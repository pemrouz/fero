// Rows in groups on the command line (cli/DESIGN.md 2.5; spec/GROUPED.md): two words name a row, one
// its room, over a real server.
import test from 'node:test'
import assert from 'node:assert/strict'
import { until } from '../../server/test/real.ts'
import { ENTRY, FERO, node, project } from './project.ts'

test('two words name a row of a room and one a room, to read, write, watch and call', async (t) => {
  const p = await project(t)
  p.write('server.ts', `import { fero } from ${ENTRY}
await fero('notes', { server: true, rows: 'grouped' })
await fero('chat', { server: true, rows: 'grouped', methods: {
  say: { at: 'partition', run: (text, { at }) => at.m1.set({ text }).then(() => 'said') },
  edit: { at: 'row', run: (text, { at }) => at.text.set(text).then(() => 'changed') },
  motto: (who) => who === undefined ? 'be kind' : who + ', be kind',
} })
console.log('up')
`)
  await node(p)
  const said = async (...words: string[]): Promise<[number | null, string]> => { const { code, out, err } = await p.fero(...words); return [code, out + err] }
  assert.deepEqual(await said('get', 'notes'), [0, 'notes has no rows'])
  assert.deepEqual(await said('get', 'notes', 'general'), [1, 'notes has no room general'])
  const w = p.start([FERO, 'watch', 'notes', '--json']), one = p.start([FERO, 'watch', 'notes', 'general', 'm1'])
  await until('both watch', () => w.err.length + one.err.length === 2)
  assert.deepEqual(one.err, ['watching notes general m1; Ctrl-C stops it'])
  assert.deepEqual(await said('set', 'notes', 'general', 'm1', '{"text":"hi"}'), [0, 'done  notes general m1'])
  assert.deepEqual(await said('set', 'notes', 'general', 'm1', 'text', 'ho'), [0, 'done  notes general m1 text'])
  assert.deepEqual(await said('set', 'notes', 'help', '{"m1":{"text":"help!"},"m2":{"text":"me too"}}'), [0, 'done  notes help, a room of 2 rows now'])
  assert.deepEqual(await said('set', 'notes', 'help', 'me'), [2, 'fero: help is a room of notes, and holds rows\n      Type fero set notes help <row> [field...] <value>'])
  await Promise.all([
    said('get', 'notes').then((a) => { assert.deepEqual(a, [0, 'room     row  text\ngeneral  m1   ho\nhelp     m1   help!\nhelp     m2   me too']) }),
    said('get', 'notes', '--json').then((a) => { assert.deepEqual(a, [0, '{"general":{"m1":{"text":"ho"}},"help":{"m1":{"text":"help!"},"m2":{"text":"me too"}}}']) }),
    said('get', 'notes', 'help').then((a) => { assert.deepEqual(a, [0, 'row  text\nm1   help!\nm2   me too']) }),
    said('get', 'notes', 'general', 'm1', 'text').then((a) => { assert.deepEqual(a, [0, 'ho']) }),
    said('get', 'notes', 'general', 'm2').then((a) => { assert.deepEqual(a, [1, 'notes has no row general m2']) }),
    said('watch', 'notes', 'general', 'm1', 'text').then((a) => { assert.deepEqual(a, [2, 'fero: fero watch notes takes no "text"\n      Watch the row: it prints each field that changes.']) }),
  ])
  assert.deepEqual(await said('remove', 'notes', 'help'), [0, 'done  notes help removed'])
  await until('each change is told', () => w.out.length === 6)
  assert.deepEqual(w.out.map((l) => { const { version: _, time, ...rest } = JSON.parse(l) as Record<string, unknown>; assert.equal(typeof time, 'number'); return rest }).slice(0, 2),
    [{ type: 'add', room: 'general', row: 'm1', value: { text: 'hi' } }, { type: 'update', room: 'general', row: 'm1', value: { text: 'ho' } }])
  assert.deepEqual(one.out, ['general m1  added { "text": "hi" }', 'general m1  text "hi" -> "ho"'])

  assert.deepEqual(await said('call', 'chat', 'general', 'say', 'hi'), [0, 'said'])
  assert.deepEqual(await said('call', 'chat', 'general', 'm1', 'edit', 'ho'), [0, 'changed'])
  assert.deepEqual(await said('call', 'chat', 'motto'), [0, 'be kind'])
  assert.deepEqual(await said('call', 'chat', 'motto', 'Ann'), [0, 'Ann, be kind'], 'no room motto: a method of the whole, and its value')
  assert.deepEqual(await said('call', 'chat', 'general', 'edit', 'ho'), [2, 'fero: edit is called on a row\n      Type fero call chat <room> <row> edit [value]'])
  assert.deepEqual(await said('call', 'chat', 'general', 'm1', 'say', 'hi'), [2, 'fero: say is called on a room\n      Type fero call chat <room> say [value]'])
  assert.deepEqual(await said('call', 'chat', 'general', 'm1', 'edit', 'ho', 'x'), [2, 'fero: fero call chat takes no "x"\n      Type fero call chat [room] [row] <method> [value]'])
})
