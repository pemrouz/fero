// How a command prints (cli/DESIGN.md 1.3), as tables.
import test from 'node:test'
import assert from 'node:assert/strict'
import { change, json, rowsTable, shown, span, table } from '../out.ts'

test('a value for a person, and for a program', () => {
  const v = { item: 'tea', tags: ['a', 1], at: { x: null }, none: {} }
  assert.equal(shown(v), '{ "item": "tea", "tags": ["a", 1], "at": { "x": null }, "none": {} }')
  assert.equal(json(v), '{"item":"tea","tags":["a",1],"at":{"x":null},"none":{}}')
  assert.equal(json(new Uint8Array([1, 2, 3])), '"AQID"', 'bytes, as base64')
  assert.equal(shown({ b: new Uint8Array([1, 2, 3]) }), '{ "b": "AQID" }')
  assert.equal(json({ b: [Buffer.from([1, 2, 3])] }), '{"b":["AQID"]}', 'a Buffer as any bytes')
})

test('columns are as wide as their longest cell, and a line is cut at the width', () => {
  assert.deepEqual(table(['a', 'long'], [['xyz', 1], ['é', undefined]]), ['a    long', 'xyz  1', 'é'])
  assert.deepEqual(table(['a'], [['0123456789']], 5), ['a', '0123…'])
  assert.equal(table(['a'], Array.from({ length: 200_000 }, () => ['x'])).length, 200_001, 'however many rows')
})

test('rows are a table of their fields, or of their values when one is no object', () => {
  assert.deepEqual(rowsTable([[['o-1'], { item: 'tea', qty: 3 }], [['o-2'], { item: 'two\nlines\x1b[2J', note: { a: 1 } }]], ['row']),
    ['row  item           qty  note', 'o-1  tea            3', 'o-2  two lines [2J       { "a": 1 }'])
  assert.deepEqual(rowsTable([[['a'], 1], [['b'], { x: 1 }]], ['row']), ['row  value', 'a    1', 'b    { "x": 1 }'])
  assert.deepEqual(rowsTable([[['general', 'm1'], { by: 'ana' }]], ['room', 'row']), ['room     row  by', 'general  m1   ana'])
})

test('a change names each leaf that differs', () => {
  const at = (type: 'add' | 'update' | 'remove', prev: unknown, row: unknown): string | null => change('o-1', { type, prev, row })
  assert.equal(at('add', undefined, { qty: 1 }), 'o-1     added { "qty": 1 }')
  assert.equal(at('update', { qty: 3, a: { b: 1 }, old: 'x' }, { qty: 4, a: { b: 2 }, note: 'hi' }), 'o-1     qty 3 -> 4, a b 1 -> 2, old removed, note added "hi"')
  assert.equal(at('update', 3, 4), 'o-1     3 -> 4')
  assert.equal(at('update', { qty: 3 }, 4), 'o-1     { "qty": 3 } -> 4')
  assert.equal(at('remove', { qty: 3 }, undefined), 'o-1     removed')
  assert.equal(at('update', { qty: 3 }, { qty: 3 }), null, 'nothing changed')
})

test('a length of time is in one unit', () => {
  assert.deepEqual([-5, 400, 59_400, 60_000, 3_600_000, 200_000_000].map(span), ['0 s', '0 s', '59 s', '1 min', '1 h', '2 days'])
})
