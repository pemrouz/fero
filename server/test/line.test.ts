// server/line.ts: the line is put in place once, and only under a test world in slice 1a;
// line() gives it, and throws before it is in place.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { installLine, uninstallLine, line, type Line } from '../line.ts'
import { install, uninstall, seeded } from '../../client/src/world.ts'

const stub = (): Line => ({
  handIn: () => 0, take: () => 0, sub: () => 0, drainTape: () => 0, read: () => 0,
  listen: () => {}, open: () => 1, close: () => {}, fresh: () => 1,
})

test('outside a world there is no line to install, and none to get', () => {
  assert.throws(() => line(), /no line is installed/)
  assert.throws(() => installLine(stub()), /only a test world installs the line/)
  assert.throws(() => line(), /no line is installed/)
})

test('under a world the line goes in once, and comes out between seeds', () => {
  install({ now: () => 0, fill: seeded(1n), binds: () => true })
  try {
    const l = stub()
    installLine(l)
    assert.equal(line(), l)
    assert.throws(() => installLine(stub()), /already installed/)
    assert.equal(line(), l)
    uninstallLine()
    assert.throws(() => line(), /no line is installed/)
    const m = stub()
    installLine(m)
    assert.equal(line(), m)
  } finally {
    uninstallLine()
    uninstall()
  }
  assert.throws(() => line(), /no line is installed/)
})
