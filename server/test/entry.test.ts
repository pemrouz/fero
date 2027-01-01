// The package's entry on Node (spec/SHELL.md 2.12): `fero` is the open, with `of`, `derive`,
// `drop`, `spawn`, `now`, `id` and `world` on it, and what starts and stops a process's server or client is no user's to call.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import * as entry from '../index.ts'

test('the entry gives fero, FeroError and op, and on fero of, derive, drop, spawn, now, id and world alone', () => {
  assert.deepEqual(Object.keys(entry).sort(), ['FeroError', 'fero', 'op'])
  assert.equal(typeof entry.fero, 'function')
  assert.deepEqual(Object.keys(entry.fero).sort(), ['derive', 'drop', 'id', 'now', 'of', 'spawn', 'world'])
})
