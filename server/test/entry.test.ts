// The package's entry on Node (spec/SHELL.md 2.12, "As built at N1"): `fero` gives `server`,
// `connect`, `derive` and `spawn`, and the six names a live process used to start by are no
// longer exports. A live server and link are the next file's (live.test.ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import * as entry from '../index.ts'

test('the entry gives fero.server, fero.connect, fero.derive and fero.spawn, and none of the six old names', () => {
  for (const k of ['server', 'connect', 'derive', 'spawn'] as const) assert.equal(typeof entry.fero[k], 'function', `fero.${k}`)
  assert.equal(typeof entry.fero, 'function', 'fero is still the open')
  assert.equal(typeof entry.FeroError, 'function')
  const out = entry as unknown as Record<string, unknown>
  for (const k of ['startShell', 'stopShell', 'health', 'startClient', 'stopClient', 'derive']) {
    assert.equal(out[k], undefined, `${k} is not exported`)
    assert.ok(!(k in out), `${k} is not a key of the entry`)
  }
})
