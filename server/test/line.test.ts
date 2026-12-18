// server/line.ts: a test world's line is put in place once, and only under a world; line()
// gives it, and throws before it is in place. A live server's, the addon's, is refused under a
// world (server/test/addon.test.ts holds the addon's line itself).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { installLine, uninstallLine, line, startLine, lineRoom, hostSeam, type Line } from '../line.ts'
import { install, uninstall, seeded } from '../../client/src/world.ts'
import { FeroError } from '../../client/src/error.ts'

const stub = (): Line => ({
  handIn: () => 0, take: () => 0, sub: () => 0, health: () => 0, drainTape: () => 0, read: () => 0,
  listen: () => {}, open: () => 1, close: () => {}, fresh: () => 1,
})

test('outside a world there is no line to install, and none to get', () => {
  assert.throws(() => line(), /no line is installed/)
  assert.throws(() => installLine(stub()), /only a test world installs a line/)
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
    // The addon's line is a live server's: refused under a world, before any load.
    assert.throws(() => startLine({ project: 'p', hosts: ['127.0.0.1:1'], me: 0, dir: '/nowhere' }, () => {}), /test world installs its own line/)
    assert.equal(line(), m)
    assert.equal(lineRoom(), null)
  } finally {
    uninstallLine()
    uninstall()
  }
  assert.throws(() => line(), /no line is installed/)
})

test('off Linux x64 a live server is refused no-server-here before any load, at every start', () => {
  // Through the loader's seam (spec/SHELL.md 2.8, "H8's review fixes", plant K): an addon that
  // throws if it is ever opened.
  const opened: string[] = []
  const open = (file: string): never => { opened.push(file); throw new Error('the addon was loaded') }
  const settings = { project: 'p', hosts: ['127.0.0.1:1'], me: 0, dir: '/nowhere' }
  try {
    for (const [platform, arch] of [['linux', 'arm64'], ['darwin', 'x64'], ['win32', 'x64'], ['darwin', 'arm64']] as const) {
      hostSeam({ platform, arch, open })
      assert.throws(() => startLine(settings, () => {}), (e: unknown) =>
        e instanceof FeroError && e.code === 'no-server-here' && e.message.includes(`a server on ${platform} ${arch}`))
    }
    assert.deepEqual(opened, [], 'nothing was loaded')
    // On Linux x64 the loader goes on to load, so the refusal above is the host's alone.
    hostSeam({ platform: 'linux', arch: 'x64', open })
    assert.throws(() => startLine(settings, () => {}), /the addon was loaded/)
    assert.equal(opened.length, 1)
  } finally {
    hostSeam(null)
  }
  assert.throws(() => line(), /no line is installed/)
  assert.equal(lineRoom(), null)
})

