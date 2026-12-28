// A run's name, and a project's as a person reads it (cli/DESIGN.md 2.2).
import test from 'node:test'
import assert from 'node:assert/strict'
import { runNamed, short } from '../place.ts'

test('a run\'s name, and a project\'s for a person', () => {
  const c = { home: null }
  assert.equal(runNamed(c, undefined), undefined)
  assert.equal(runNamed({ ...c, run: 'b' }, undefined), 'b')
  assert.equal(runNamed({ ...c, run: 'b' }, 'try-2'), 'try-2')
  for (const bad of ['../x', '-x', '.x', '']) assert.throws(() => runNamed(c, bad), /is no name for a run/, bad)
  assert.equal(short('shop-0a1b2c3d'), 'shop')
  assert.equal(short('shop-0a1b2c3d@2'), 'shop@2')
  assert.equal(short('acme-shop@try-2'), 'acme-shop@try-2')
})
