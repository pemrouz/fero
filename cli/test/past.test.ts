// Back in time on the command line (cli/DESIGN.md 2.5; spec/PAST.md): a row as it was, and every change
// since, over a real server.
import test from 'node:test'
import assert from 'node:assert/strict'
import { setTimeout as pause } from 'node:timers/promises'
import { until } from '../../server/test/real.ts'
import { ENTRY, FERO, node, project } from './project.ts'

test('a row, a field and a room are read as they were, and the changes since with what was before each', async (t) => {
  const p = await project(t)
  p.write('server.ts', `import { fero } from ${ENTRY}
await fero('orders', { server: true })
await fero('notes', { server: true, rows: 'grouped' })
console.log('up')
`)
  await node(p)
  const said = async (...words: string[]): Promise<[number | null, string]> => { const { code, out, err } = await p.fero(...words); return [code, out + err] }
  await Promise.all([p.fero('set', 'orders', 'o-1', '{"item":"tea","qty":2}'), p.fero('set', 'orders', 'gone', '5'), p.fero('set', 'notes', 'general', 'm1', '{"text":"hi"}')])
  await pause(20)
  const then = new Date().toISOString()
  await pause(20)
  await p.fero('set', 'orders', 'o-1', 'qty', '3')
  for (const words of [['remove', 'orders', 'gone'], ['set', 'orders', 'o-2', 'milk'], ['remove', 'notes', 'general']]) await p.fero(...words)

  const live = p.start([FERO, 'watch', 'orders', '--since', then])
  await until('the changes since are told', () => live.out.length === 3)
  await p.fero('set', 'orders', 'o-1', 'qty', '4')
  await until('and the next one', () => live.out.length === 4)
  const lines = live.out.map((l) => /^\d\d:\d\d:\d\d {2}(.*)$/.exec(l.replace(/^\d{4}-\d\d-\d\d /, ''))?.[1])
  // Two rows' order is their groups' own: each row's lines stand in the order they were written.
  assert.deepEqual(lines.toSorted(), ['gone    removed', 'o-1     qty 2 -> 3', 'o-1     qty 3 -> 4', 'o-2     added "milk"'])
  assert.ok(lines.indexOf('o-1     qty 2 -> 3') < 3)

  await Promise.all([
    said('get', 'orders', 'o-1', '--at', then).then((a) => { assert.deepEqual(a, [0, '{ "item": "tea", "qty": 2 }']) }),
    said('get', 'orders', 'o-1', 'qty', '--at', then).then((a) => { assert.deepEqual(a, [0, '2']) }),
    said('get', 'notes', 'general', '--at', then).then((a) => { assert.deepEqual(a, [0, 'row  text\nm1   hi']) }),
    said('get', 'orders', 'o-2', '--at', then).then(([code, text]) => { assert.equal(code, 1); assert.match(text, /^orders had no row o-2 at .*\d\d:\d\d:\d\d$/) }),
    said('get', 'orders', '--at', '1h').then((a) => { assert.deepEqual(a, [2, 'fero: fero get --at reads one row\n      Name it, or see every change since then: fero watch orders --since "1h"']) }),
    said('watch', 'orders', '--since', 'noon').then(([code, text]) => { assert.equal(code, 2); assert.match(text, /^fero: --since noon is no time\n/) }),
  ])
  const one = p.start([FERO, 'watch', 'notes', '--since', '1h', '--json'])
  await until('a room\'s changes', () => one.out.length === 2)
  assert.deepEqual(one.out.map((l) => { const { version: _, time, ...rest } = JSON.parse(l) as Record<string, unknown>; return [typeof time, rest] }),
    [['number', { type: 'add', room: 'general', row: 'm1', value: { text: 'hi' } }], ['number', { type: 'remove', room: 'general', row: 'm1' }]])
})
